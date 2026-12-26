#!/usr/bin/env bash
# Checks a pull request and merges it, for the "/merge-windows" comment. Run by
# .github/workflows/merge-windows.yml, which sets the variables: GH_TOKEN, GH_REPO, OWNER, PR, COMMENT,
# COMMENTED_AT, and BLOCKED (what only the owner merges).
set -euo pipefail
# The command alone; spaces and line breaks after it are fine.
[[ $(tr -d '[:space:]' <<< "$COMMENT") == /merge-windows ]] || { echo "Not the command."; exit 0; }

api="repos/$GH_REPO"
answer() { echo "$1"; gh api --method POST "$api/issues/$PR/comments" -f body="$1" > /dev/null; }
refuse() { answer "Not merged: $1"; exit 0; }

pr=$(gh api "$api/pulls/$PR")
sha=$(jq -r '.head.sha' <<< "$pr")
[[ $(jq -r '.base.ref' <<< "$pr") == main ]] || refuse "it doesn't target \`main\`."

# Every changed file, and the old name of a renamed one. GitHub lists at most 3,000 files, so a
# list shorter than the pull request's own count is refused.
files=$(gh api --paginate "$api/pulls/$PR/files?per_page=100" --jq '.[] | [.filename, .previous_filename // .filename]' | jq -s '.')
[[ $(jq 'length' <<< "$files") == $(jq '.changed_files' <<< "$pr") ]] || refuse "its list of changed files is incomplete."
blocked=$(jq -r --arg rules "$BLOCKED" '
  ($rules | ascii_downcase | split("\n") | map(select(. != ""))) as $rules
  | map(.[]) | unique
  | map(select(ascii_downcase as $file | any($rules[]; . as $rule
      | if endswith("/") then $file | startswith($rule)
        elif startswith("*") then $file | endswith($rule[1:])
        elif endswith("*") then $file | startswith($rule[:-1])
        else $file == $rule end)))
  | .[:10] | map("- `" + gsub("[`\n\r]"; "?") + "`") | join("\n")' <<< "$files")
[[ -z "$blocked" ]] || refuse "only @$OWNER can merge changes to these files:"$'\n\n'"$blocked"

# The owner's last approval or request for changes counts.
verdict=$(gh api --paginate "$api/pulls/$PR/reviews?per_page=100" --jq '.[] | [.user.login, .state]' \
  | jq -rs --arg owner "$OWNER" 'map(select(.[0] == $owner and .[1] != "COMMENTED")) | last | .[1]? // ""')
[[ "$verdict" != CHANGES_REQUESTED ]] || refuse "@$OWNER requested changes."

# The newest run of each workflow for the last commit must have passed, and at least one must be
# older than the comment: with none, the commit was pushed after it.
runs=$(gh api --paginate "$api/actions/runs?head_sha=$sha&event=pull_request&per_page=100" \
  --jq '.workflow_runs[] | {workflow_id, name, run_number, conclusion, created_at}' | jq -s '.')
[[ $(jq 'length' <<< "$runs") != 0 ]] || refuse "no checks have run for its last commit."
jq -e --arg at "$COMMENTED_AT" 'any(.[]; .created_at <= $at)' <<< "$runs" > /dev/null \
  || refuse "new commits were pushed after your comment. Look at them, then comment \`/merge-windows\` again."
waiting=$(jq -r 'group_by(.workflow_id) | map(max_by(.run_number))
  | map(select(.conclusion | IN("success", "skipped", "neutral") | not) | .name) | join(", ")' <<< "$runs")
[[ -z "$waiting" ]] || refuse "its checks haven't passed ($waiting)."

# The names and contents of the workflow files at a commit or branch.
workflows() { gh api "$api/contents/.github/workflows?ref=$1" --jq '[.[] | [.name, .sha]] | sort'; }

# GitHub itself refuses a closed or draft pull request, conflicts, and, with "sha", newer commits.
# Its own words go in the answer (only stderr is kept).
if ! error=$(gh api --method PUT "$api/pulls/$PR/merge" -f merge_method=merge -f sha="$sha" 2>&1 > /dev/null); then
  reason="GitHub refused the merge: \`$(printf %s "$error" | tr '`\n\r' "'  ")\`"
  # A branch behind main's workflow files can be refused too: this token may not change them.
  if ours=$(workflows main) && theirs=$(workflows "$sha") && [[ "$ours" != "$theirs" ]]; then
    reason+=$'\n\n'"This branch's \`.github/workflows\` differs from \`main\`'s, which is the likely reason. "
    reason+="Merge \`main\` into the branch, wait for the checks, then comment \`/merge-windows\` again."
  fi
  refuse "$reason"
fi
answer "Merged."
