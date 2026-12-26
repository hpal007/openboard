#!/usr/bin/env bash
# Finishes the review comment, or says why there is no new review.
# Run by .github/workflows/pr-agent.yml, which sets the variables.
set -e

short_sha="${HEAD_SHA:0:7}"
drop_start() {
  if [ -n "$START_COMMENT_ID" ]; then
    gh api --method DELETE "repos/$GH_REPO/issues/comments/$START_COMMENT_ID" < /dev/null || echo "::warning::Could not delete comment $START_COMMENT_ID"
  fi
}
comments="$RUNNER_TEMP/comments.json"
gh api --paginate "repos/$GH_REPO/issues/$PR_NUMBER/comments" \
  --jq '.[] | select(.user.login == "github-actions[bot]") | {id, html_url, updated_at, body}' > "$comments"
# Comments are already limited to the bot; the latest PR Reviewer Guide wins.
review=$(jq -c 'select((.body | contains("<!-- pr-agent:review:full -->")) or (.body | startswith("## PR Reviewer Guide")))' "$comments" | tail -n 1)

if [ "$UNCHANGED" = "true" ]; then
  # PR-Agent reacts with 👀 to the /review comment when it runs; add it here since it does not.
  if [ -n "$COMMENT_ID" ]; then
    gh api --method POST "repos/$GH_REPO/issues/comments/$COMMENT_ID/reactions" -f content=eyes > /dev/null || true
  fi
  review_url=$(jq -r '.html_url // empty' <<< "$review")
  if [ -n "$review_url" ]; then see="See the [PR Reviewer Guide]($review_url)."; else see="See the PR Reviewer Guide above."; fi
  notice="🤔 No new commits since the last review of \`$short_sha\`, so the review was not run again. $see"

elif [ "$PRAGENT_OUTCOME" = "failure" ]; then
  notice="❌ Code review failed for commit \`$short_sha\`. See the [workflow run]($RUN_URL); comment /review to retry."

elif [ "$PRAGENT_OUTCOME" = "success" ]; then
  updated_at=$(jq -r '.updated_at // empty' <<< "$review")
  if [ -z "$updated_at" ] || [[ "$updated_at" < "$STARTED_AT" ]] ||
     jq -e '.body | contains("<!-- pr-agent-placeholder -->")' <<< "$review" > /dev/null; then
    echo "PR-Agent did not update the PR Reviewer Guide in this run; nothing to report."
    drop_start
    exit 0
  fi
  review_id=$(jq -r '.id' <<< "$review")

  # Swap the heading's 🔍 (hardcoded in PR-Agent) for 🕵️‍♂️ and add the reviewed commit under the intro
  # line, with the hidden record the check step reads. PR-Agent finds the comment by its hidden
  # marker, not the heading, and rewrites the heading each round; this step swaps it back.
  jq -r '.body' <<< "$review" > "$RUNNER_TEMP/review-body.md"
  python3 "$(dirname "$0")/guide.py" "$RUNNER_TEMP/review-body.md"

  # The guide lives in one comment at the top: the start comment on the first review, otherwise the
  # oldest guide. The fresh content goes there; if PR-Agent wrote another copy, that copy goes away.
  keep_id="$START_COMMENT_ID"
  if [ -z "$keep_id" ]; then
    keep_id=$(jq -r 'select((.body | contains("<!-- pr-agent:review:full -->")) or (.body | startswith("## PR Reviewer Guide"))) | .id' "$comments" | head -n 1)
  fi
  if [ -z "$keep_id" ] ||
     ! gh api --method PATCH "repos/$GH_REPO/issues/comments/$keep_id" -F "body=@$RUNNER_TEMP/review-body.md" > /dev/null; then
    drop_start
    keep_id="$review_id"
    gh api --method PATCH "repos/$GH_REPO/issues/comments/$keep_id" -F "body=@$RUNNER_TEMP/review-body.md" > /dev/null
  fi

  # Keep exactly one guide: delete every other copy.
  jq -r 'select((.body | contains("<!-- pr-agent:review:full -->")) or (.body | startswith("## PR Reviewer Guide"))) | .id' "$comments" |
    while read -r id; do
      [ "$id" = "$keep_id" ] || gh api --method DELETE "repos/$GH_REPO/issues/comments/$id" < /dev/null || echo "::warning::Could not delete comment $id"
    done

  # The guide is the result; earlier "failed" / "no new commits" notices are obsolete.
  jq -r 'select(.body | test("<!-- pr-agent-(notice|unchanged|status) -->")) | .id' "$comments" |
    while read -r id; do
      [ "$id" = "$START_COMMENT_ID" ] || gh api --method DELETE "repos/$GH_REPO/issues/comments/$id" < /dev/null || echo "::warning::Could not delete comment $id"
    done
  exit 0

else
  echo "PR-Agent step outcome: $PRAGENT_OUTCOME; no notice."
  drop_start
  exit 0
fi

body="$notice
<!-- pr-agent-notice -->"

# Edit the start comment into the result; fall back to replacing the previous notice.
if [ -n "$START_COMMENT_ID" ] &&
   gh api --method PATCH "repos/$GH_REPO/issues/comments/$START_COMMENT_ID" -f body="$body" > /dev/null; then
  exit 0
fi

jq -r 'select(.body | test("<!-- pr-agent-(notice|unchanged|status) -->")) | .id' "$comments" |
  while read -r id; do
    gh api --method DELETE "repos/$GH_REPO/issues/comments/$id" < /dev/null || echo "::warning::Could not delete comment $id"
  done

gh api "repos/$GH_REPO/issues/$PR_NUMBER/comments" --method POST -f body="$body" > /dev/null
