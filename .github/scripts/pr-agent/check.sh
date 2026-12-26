#!/usr/bin/env bash
# Finds out whether the pull request's head commit was already reviewed, as step outputs.
# Run by .github/workflows/pr-agent.yml, which sets the variables.
set -e

# Only a review comment updated after this point counts as this run's review (1 min clock margin).
echo "started_at=$(date -u -d '-1 minute' +%Y-%m-%dT%H:%M:%SZ)" >> "$GITHUB_OUTPUT"

head_sha=$(gh api "repos/$GH_REPO/pulls/$PR_NUMBER" --jq '.head.sha')
echo "head_sha=$head_sha" >> "$GITHUB_OUTPUT"

# A push that only merges another branch into the previous head: PR-Agent skips it
# (push_trigger_ignore_merge_commits), so post no notice for it.
if [ "$EVENT_ACTION" = "synchronize" ] && [ -n "$BEFORE_SHA" ]; then
  parents=$(gh api "repos/$GH_REPO/commits/$head_sha" --jq '[.parents[].sha] | join(" ")')
  if [ "$(wc -w <<< "$parents")" -gt 1 ] && grep -qw "$BEFORE_SHA" <<< "$parents"; then
    echo "merge_only=true" >> "$GITHUB_OUTPUT"
  fi
fi

# The reviewed commit recorded in the latest PR Reviewer Guide. PR-Agent rewrites that comment on
# every review, so a failed or partial run leaves no record and the next /review runs again.
guides=$(gh api --paginate "repos/$GH_REPO/issues/$PR_NUMBER/comments" \
  --jq '.[] | select(.user.login == "github-actions[bot]" and ((.body | contains("<!-- pr-agent:review:full -->")) or (.body | startswith("## PR Reviewer Guide")))) | .body')
if [ -n "$guides" ]; then
  echo "has_guide=true" >> "$GITHUB_OUTPUT"
fi
reviewed_sha=$(grep -o 'pr-agent-reviewed-sha:[0-9a-f]*' <<< "$guides" | tail -n 1 | cut -d: -f2 || true)
if [ -n "$reviewed_sha" ] && [ "$reviewed_sha" = "$head_sha" ]; then
  echo "Commit $head_sha was already reviewed; the review will not run again."
  echo "unchanged=true" >> "$GITHUB_OUTPUT"
fi
