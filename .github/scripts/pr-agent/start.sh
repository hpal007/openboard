#!/usr/bin/env bash
# Posts the "Starting code review" comment, which PR-Agent then fills with its review.
# Run by .github/workflows/pr-agent.yml, which sets the variables.
set -e

gh api --paginate "repos/$GH_REPO/issues/$PR_NUMBER/comments" \
  --jq '.[] | select(.user.login == "github-actions[bot]" and (.body | test("<!-- pr-agent-(notice|unchanged|status) -->"))) | .id' |
  while read -r id; do
    gh api --method DELETE "repos/$GH_REPO/issues/comments/$id" < /dev/null || echo "::warning::Could not delete comment $id"
  done

comment_id=$(gh api "repos/$GH_REPO/issues/$PR_NUMBER/comments" --method POST \
  -f body="<!-- pr-agent:review:full -->

🕵️‍♂️ Starting code review…

<img width=\"720\" alt=\"A magnifying glass scanning binary code\" src=\"https://github.com/$GH_REPO/blob/main/.github/assets/review-lens.png?raw=true\" />
<!-- pr-agent-placeholder -->" --jq '.id')
echo "comment_id=$comment_id" >> "$GITHUB_OUTPUT"
