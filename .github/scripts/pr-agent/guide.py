"""Swaps the review heading's emoji and adds the reviewed commit. Run by result.sh."""
import os, re, sys

path = sys.argv[1]
body = open(path, encoding="utf-8").read().rstrip("\n")
sha = os.environ["HEAD_SHA"]
line = (f"🧾 **Reviewed commit:** [`{sha[:7]}`]({os.environ['COMMIT_URL']})"
        f" <!-- pr-agent-reviewed-sha:{sha} -->")

body = re.sub(r"^(## (?:Incremental )?PR Reviewer Guide) 🔍", "\\1 🕵️‍♂️", body, count=1, flags=re.M)
body = re.sub(r"\n*🧾 \*\*Reviewed commit:\*\*[^\n]*pr-agent-reviewed-sha:[0-9a-f]+ -->", "", body)
intro = "Here are some key observations to aid the review process:"
if intro in body:
    body = body.replace(intro, f"{intro}\n\n{line}", 1)
elif "<table>" in body:
    body = body.replace("<table>", f"{line}\n\n<table>", 1)
else:
    body = f"{body}\n\n{line}"
open(path, "w", encoding="utf-8").write(body + "\n")
