#!/usr/bin/env bash

digest_write() {
  local file="$OUT/digest-$(date +%F).md"
  python3 - "$file" "$PROJECT" "$LOG" "$OUT/run.start" "$OUT/accepted.out" "$ROUND_OPEN" \
    "$(grep -v "loop ended" "$LOG/run.log" 2>/dev/null | tail -1 | cut -d" " -f2-)" <<'PY' 2>>"$LOG/run.log"
import datetime, glob, json, os, subprocess, sys

file, project, log, start, accepted, round_open, ended = sys.argv[1:8]
since = os.path.getmtime(start) if os.path.exists(start) else 0
RED = {"FAILURE", "ERROR", "TIMED_OUT", "CANCELLED", "ACTION_REQUIRED", "STARTUP_FAILURE"}
WAITING = {"WAITING", "PENDING", "QUEUED", "IN_PROGRESS", "REQUESTED"}


def receipt(path):
    fields = {}
    for line in open(path):
        key, sep, value = line.partition(": ")
        if sep and key not in fields:
            fields[key] = value.strip()
    return fields


def pull(number):
    try:
        out = subprocess.run(
            ["gh", "pr", "view", number, "--json", "state,statusCheckRollup"],
            capture_output=True, text=True, timeout=60, check=True).stdout
        return json.loads(out)
    except (OSError, subprocess.SubprocessError, ValueError):
        return None


rows, waits = [], []
for path in sorted(glob.glob(f"{log}/*.receipt")):
    if os.path.getmtime(path) < since:
        continue
    r = receipt(path)
    slug, verdict, number = r.get("task", "?"), r.get("verdict", "?"), r.get("pr", "")
    state = "-"
    if number:
        info = pull(number)
        state = info["state"].lower() if info else "unknown"
        for check in (info or {}).get("statusCheckRollup") or []:
            name = check.get("name") or check.get("context") or "?"
            status = check.get("status") or check.get("state") or ""
            result = check.get("conclusion") or status
            if name == "owner_merge" and result.upper() in WAITING and state == "open":
                waits.append(f"PR #{number} ({slug}): `owner_merge` is waiting for you")
            elif result.upper() in RED:
                waits.append(f"PR #{number} ({slug}): check `{name}` is red")
    elif verdict in ("red", "driver-failed"):
        waits.append(f"`{slug}` ended {verdict} with no pull request")
    rows.append((slug, verdict, f"#{number}" if number else "-", state))

closed = open(accepted).read().strip() if os.path.exists(accepted) else ""
if round_open == "1":
    waits.append("the round is still open: run `medha loop round-end`")

lines = [
    f"# Night digest {datetime.date.today()}", "",
    f"- project: {project}",
    f"- ended: {ended}",
    f"- attempts: {len(rows)}", "",
    "## Tasks", "",
]
if rows:
    lines += ["| task | verdict | PR | merge state |", "|---|---|---|---|"]
    lines += [f"| {' | '.join(row)} |" for row in rows]
else:
    lines.append("none")
lines += ["", "## Rows a person can close", "", closed or "none", "", "## What waits on you", ""]
lines += [f"- {item}" for item in waits] or ["nothing waits on you"]
open(file, "w").write("\n".join(lines) + "\n")
PY
}

digest_finish() {
  lease_drop
  [ -n "${NIGHT_STARTED:-}" ] && digest_write
  return 0
}
