#!/usr/bin/env bash
# medha-lint.sh - validate Medha project files against docs/protocol.md.
#
# Usage: medha-lint.sh <project.md> [<project.md> ...]
#
# Prints one `file:line: message` diagnostic per problem and exits non-zero
# if any file has a problem. Also prints `file:line: warning: message` for
# soft issues (a description over 600 chars, a project folder without notes/,
# a project with tasks in review and no verify.md, a review task whose
# **Trace:** names nothing that can be checked); warnings never change the exit
# status. A task in review with no **Baseline:** is an error; a done one without it is
# only a warning, because tasks closed before the rule have none. Silent and exit 0 when every file is valid and clean.
#
# The two review warnings are only raised where the evidence could be checked:
# when the note's `repo:` is a git repository on this machine (a path, or a URL
# or owner/name whose last segment is found under $MEDHA_REPOS, default
# ~/projects). A board whose clone lives elsewhere, or that names no repository,
# is not told that it lacks something nobody here could run.
# Requires only bash and awk; git is used for that one check when it is there.

set -u

# shellcheck source=medha-budget.sh
. "$(dirname "$0")/medha-budget.sh"

if [ "$#" -eq 0 ]; then
  echo "usage: ${0##*/} <project.md> [<project.md> ...]" >&2
  exit 2
fi

# lint_loop <project.md>: a KPI is a lens, and every lens hides something. `loop.md` lives
# next to the project note and declares the KPI once, as `kpi: "<command> --direction <up|down>"`
# in its frontmatter; the body carries `- blind:: <sentence>` for what the number cannot see.
# A KPI without a blind spot is either trivial or misunderstood, so the missing line is an error
# and a placeholder ("none", "n/a", five words) is the same error.
lint_loop() {
  local note="$1" dir loop
  dir="$(dirname "$note")"
  loop="$dir/loop.md"
  [ -f "$loop" ] || return 0
  awk '
    function words(s,   n) { n = split(s, a, /[ \t]+/); return n }
    function scalar(v,   q, at) {
      sub(/^[ \t]+/, "", v)
      sub(/[ \t]+$/, "", v)
      q = substr(v, 1, 1)
      if (q == "\"" || q == "\047") {
        at = index(substr(v, 2), q)
        if (at > 0) return substr(v, 2, at - 1)
      }
      sub(/[ \t]+#.*$/, "", v)
      sub(/[ \t]+$/, "", v)
      return v
    }
    NR == 1 && $0 != "---" { next }
    NR == 1 { front = 1; next }
    front && /^---[ \t\r]*$/ { front = 0; body = 1; next }
    !front && !body { next }
    front && /^kpi[ \t]*:/ {
      v = $0; sub(/^kpi[ \t]*:[ \t]*/, "", v)
      kpi = scalar(v)
      sub(/[ \t]+--direction[ \t]+[^ \t]+$/, "", kpi)
      kpi_line = NR
      next
    }
    front { next }
    !blind_seen && /^[ \t]*(-[ \t]+)?blind::/ {
      blind_seen = 1
      blind = $0
      sub(/^[ \t]*(-[ \t]+)?blind::[ \t]*/, "", blind)
      sub(/[ \t]+$/, "", blind)
      blind_line = NR
      next
    }
    END {
      if (kpi == "") {
        printf "%s:1: error: no kpi: in the frontmatter (that is where the loop'"'"'s KPI is declared)\n", FILENAME
        exit 1
      }
      if (!blind_seen) {
        printf "%s:%d: error: kpi %s has no blind:: line; a KPI with no blind spot is a metric whose cost is invisible\n", FILENAME, kpi_line, kpi
        exit 1
      }
      if (words(blind) < 6) {
        printf "%s:%d: error: kpi %s declares a blind:: of %d words; a placeholder is not a blind spot\n", FILENAME, blind_line, kpi, words(blind)
        exit 1
      }
    }
  ' "$loop" || return 1
  return 0
}

# repo_here <file>: true when the frontmatter `repo:` of the note names a git
# repository that exists on this machine. Same mapping as scripts/medha-review.sh.
repo_here() {
  local file="$1" raw dir name
  raw="$(awk '
    NR == 1 && $0 != "---" { exit }
    /^---[[:space:]]*$/ { n++; if (n == 2) exit; next }
    /^repo[[:space:]]*:/ {
      sub(/^repo[[:space:]]*:[[:space:]]*/, "")
      sub(/[[:space:]]+#.*$/, "")
      sub(/[[:space:]]+$/, "")
      gsub(/^["'"'"']|["'"'"']$/, "")
      print
      exit
    }
  ' "$file" 2>/dev/null)"
  [ -n "$raw" ] || return 1
  case "$raw" in
    /*) dir="$raw" ;;
    "~/"*) dir="$HOME/${raw#"~/"}" ;;
    *)
      dir="$(dirname "$file")/$raw"
      if [ ! -d "$dir" ]; then
        name="${raw%/}"
        name="${name%.git}"
        name="${name##*/}"
        name="${name##*:}"
        [ -n "$name" ] || return 1
        dir="${MEDHA_REPOS:-$HOME/projects}/$name"
      fi
      ;;
  esac
  git -C "$dir" rev-parse --git-dir >/dev/null 2>&1
}

lint_skill() {
  local f="$1"
  awk -v file="$f" '
    function warn(line, msg) { printf "%s:%d: warning: %s\n", file, line, msg }
    # The description can be inline or folded over indented lines; both are the same field.
    NR == 1 && $0 != "---" {
      warn(1, "missing frontmatter (a skill must start with ---)")
      bad = 1
      exit
    }
    NR == 1 { infm = 1; next }
    infm && /^---$/ { infm = 0; done = 1; next }
    infm && /^name:/ { has_name = 1; next }
    infm && /^description:/ {
      has_desc = 1
      line = NR
      rest = $0
      sub(/^description:[ ]*[>|]?[ ]*/, "", rest)
      text = rest
      next
    }
    infm && has_desc && /^[ ]+/ { text = text " " $0; next }
    infm && has_desc && /^[^ ]/ { finish = 1 }
    END {
      if (bad) exit 1
      if (!done) { warn(1, "frontmatter is not closed"); exit 1 }
      if (!has_name) warn(1, "frontmatter missing \"name\"")
      if (!has_desc) { warn(1, "frontmatter missing \"description\""); exit 1 }
      # A trigger is either the convention "Use when ..." or a phrase in quotes that a
      # person would actually type: "add a task", "run the next one".
      if (tolower(text) !~ /use when/ && text !~ /"[^"]+"/)
        warn(line, "description has no trigger: say \"Use when the user says \\\"...\\\"\" so a reader knows when to load it")
    }
  ' "$f"
}

status=0
for f in "$@"; do
  if [ ! -r "$f" ]; then
    echo "$f:0: cannot read file"
    status=1
    continue
  fi
  # A SKILL.md is linted for the one thing a reader decides on: the description is the
  # trigger, and an agent loads the skill from that line alone. Warnings only.
  if [ "$(basename "$f")" = "SKILL.md" ]; then
    lint_skill "$f" || status=1
    continue
  fi

  # A project folder is a directory that holds a project.md. Warn, never fail:
  # vaults created before notes/ existed stay valid.
  dir="${f%/*}"
  [ "$dir" = "$f" ] && dir="."
  if [ "$dir" = "." ]; then pm="project.md"; else pm="${dir}/project.md"; fi
  if [ -f "$pm" ] && [ ! -d "${dir}/notes" ]; then
    echo "$pm:0: warning: project folder has no notes/ (one note per subject; see docs/protocol.md section 9)"
  fi
  # verify.md is looked for beside a project.md only: a loose fixture or an example
  # file has no project folder to hold one.
  checkable=0
  if repo_here "$f"; then checkable=1; fi
  wants_verify=0
  if [ "$checkable" = 1 ] && [ "${f##*/}" = "project.md" ] && [ ! -f "${dir}/verify.md" ]; then wants_verify=1; fi
  awk -v file="$f" -v wants_verify="$wants_verify" -v checkable="$checkable" "$MEDHA_BUDGET_AWK"'
    function err(line, msg) { printf "%s:%d: %s\n", file, line, msg; bad = 1 }
    # Warnings never change the exit status.
    function warn(line, msg) { printf "%s:%d: warning: %s\n", file, line, msg }

    # An acceptance item has to name the command that decides it, in backticks: "the board
    # shows the tasks" is a wish, `bash tests/run.sh` is a criterion. Only a review task is
    # checked, and only as a warning: a board written before the rule must not go red.
    function has_command(s,   inner, first, head) {
      while (match(s, /`[^`]+`/)) {
        inner = substr(s, RSTART + 1, RLENGTH - 2)
        # The first word of the inline code decides: `medha status` is a command,
        # `the board` is a noun phrase. A path is a command even without a word.
        head = inner
        sub(/^[ ]+/, "", head)
        # Strip globs and options that precede the program name, as in `./x.sh --flag`.
        split(head, w, /[ ]/)
        first = w[1]
        sub(/^.*\//, "", first)
        if (first in BIN) return 1
        if (inner ~ /\// || inner ~ /\.(sh|py|js|ts|json|md|toml|yaml)$/) return 1
        s = substr(s, RSTART + RLENGTH)
      }
      return 0
    }

    # Return 1 when value v is one of the |-separated words in list.
    function oneof(v, list,    n, a, i) {
      n = split(list, a, "|")
      for (i = 1; i <= n; i++) if (a[i] == v) return 1
      return 0
    }

    # Return 1 when line s has a tag-like token (<name>, </name>, <name attrs>)
    # outside inline code. Odd-numbered backtick-split parts are outside code.
    function has_bare_tag(s,    n, part, i) {
      n = split(s, part, "`")
      for (i = 1; i <= n; i += 2)
        if (part[i] ~ /<\/?[A-Za-z][A-Za-z0-9._:-]*([ \t][^<>`]*)?\/?>/) return 1
      return 0
    }

    # Return 1 when a **Trace:** line names something a person can check: a commit
    # sha (7 to 40 hex digits), an issue or PR number, an https:// URL or a log under
    # .verify/. Prose alone ("tests pass") is a claim, not evidence.
    function verifiable(s,    n, tok, i) {
      if (s ~ /#[0-9]+/) return 1
      if (s ~ /https:\/\/[^ \t]/) return 1
      if (s ~ /(^|[^A-Za-z0-9_])\.verify\//) return 1
      n = split(s, tok, /[^A-Za-z0-9]+/)
      for (i = 1; i <= n; i++)
        if (length(tok[i]) >= 7 && length(tok[i]) <= 40 && tok[i] ~ /^[0-9a-f]+$/) return 1
      return 0
    }

    # Validate the task collected so far, then reset the task state.
    function finish_task(    box_done) {
      if (!in_task) return
      in_task = 0

      if (d_len > 600)
        warn(d_line, "description is " d_len " chars (over 600); move the detail to the odd/ task document and keep a short summary")
      d_len = 0; d_line = 0; in_desc = 0

      # Required fields and allowed values.
      if (!("owner" in f_))    err(t_line, "missing field \"owner\"")
      else if (!oneof(f_["owner"], "me|agent"))
        err(t_line, "invalid owner \"" f_["owner"] "\" (me|agent)")
      if (!("priority" in f_)) err(t_line, "missing field \"priority\"")
      else if (!oneof(f_["priority"], "high|medium|low"))
        err(t_line, "invalid priority \"" f_["priority"] "\" (high|medium|low)")
      if (!("type" in f_))     err(t_line, "missing field \"type\"")
      else if (!oneof(f_["type"], "feature|fix|research|review|chore"))
        err(t_line, "invalid type \"" f_["type"] "\" (feature|fix|research|review|chore)")

      if (!("slug" in f_)) err(t_line, "missing field \"slug\"")
      else {
        s = f_["slug"]
        if (s !~ /^[a-z0-9]+(-[a-z0-9]+)*$/) err(t_line, "slug \"" s "\" is not kebab-case")
        if (s in seen) err(t_line, "duplicate slug \"" s "\" (first used on line " seen[s] ")")
        else seen[s] = t_line
      }

      if (!("status" in f_)) err(t_line, "missing field \"status\"")
      else {
        st = f_["status"]
        if (oneof(st, "planning|approved"))
          err(t_line, "retired state \"" st "\" (use backlog|in-progress|review|done|blocked)")
        else if (!oneof(st, "backlog|in-progress|review|done|blocked"))
          err(t_line, "invalid status \"" st "\" (backlog|in-progress|review|done|blocked)")
        else {
          # The checkbox mirrors the status: [x] if and only if done.
          if (st == "done" && !t_checked) err(t_line, "checkbox must be [x] when status is done")
          if (st != "done" && t_checked)  err(t_line, "checkbox must be [ ] when status is " st)
          if (st == "in-progress" && !has_run)
            err(t_line, "status in-progress requires **Run:**")
          if ((st == "review" || st == "done") && !has_trace && f_["owner"] != "me")
            err(t_line, "status " st " requires **Trace:**")
          if (st == "review") reviews++
          if (st == "review" && !has_baseline)
            err(t_line, "status review requires **Baseline:**")
          if (st == "done" && !has_baseline)
            warn(t_line, "status done has no **Baseline:** (closed before the rule, or never started with medha-start.sh)")
          # owner::me is exempt here as it is from the Trace rule itself: its commits
          # may be empty.
          if (checkable && st == "review" && has_trace && !trace_ok && f_["owner"] != "me")
            warn(t_line, "status review has a **Trace:** with no verifiable identifier (a commit sha, #<number>, an https:// URL or a .verify/ path)")
        }
      }

      if (f_["status"] == "review" && acc_text != "") {
        # Markers are numbered in order, so item N ends where " N+1. " starts. Splitting on
        # /[0-9]+\. / instead cut "exits 0. 2. ..." in the middle of item one.
        rest = acc_text
        for (k = 1; k <= 30; k++) {
          marker = k "\\. "
          if (!match(rest, "(^|[ ])" marker)) break
          tail = substr(rest, RSTART + RLENGTH)
          split(tail, parts, "[ ]" (k + 1) "\\. ")
          if (!has_command(parts[1]))
            warn(acc_line, f_["slug"] " acceptance item " k " names no command; write the one that decides it, in backticks")
          rest = tail
        }
      }
      # A second attempt that records nothing refused is a second attempt that learned nothing:
      # the reason the reviewer gave lives nowhere, so the next round repeats it.
      if (runs > 1 && !has_rejected)
        warn(t_line, f_["slug"] " has " runs " runs and no **Rejected:** line; the next attempt cannot know what was already refused")
      runs = 0; has_rejected = 0
      acc_text = ""; acc_line = 0
      delete f_
      has_run = has_trace = has_baseline = 0
      trace_ok = 0; in_trace = 0
    }

    BEGIN {
      bad = 0; in_task = 0; fm = 0
      split("medha bash sh python python3 node npm npx uv uvx gh git curl docker make pytest jq grep awk sed tar zip sha256sum ls cat", b, " ")
      for (bi = 1; bi <= length(b); bi++) BIN[b[bi]] = 1
    }

    # Frontmatter: must open on line 1 and close before the body.
    NR == 1 {
      if ($0 == "---") fm = 1
      else { err(1, "missing frontmatter (file must start with ---)"); fm = -1 }
      next
    }
    fm == 1 {
      if ($0 == "---") { fm = 2
        if (!has_project) err(NR, "frontmatter missing \"project\"")
        if (!has_status)  err(NR, "frontmatter missing \"status\"")
        next }
      if ($0 ~ /^project:[ ]*[^ ]/) has_project = 1
      if ($0 ~ /^status:/) {
        has_status = 1
        v = $0; sub(/^status:[ ]*/, "", v)
        if (!oneof(v, "active|paused|done|archived"))
          err(NR, "invalid project status \"" v "\" (active|paused|done|archived)")
      }
      next
    }

    # Ignore fenced code blocks (examples in documentation).
    /^```/ { fence = !fence; next }
    fence { next }

    # Body text (task continuation lines, headings, quotes included): a bare
    # tag-like token makes Obsidian stop rendering below it. No `next` here, so
    # the task rules below still see the line.
    has_bare_tag($0) {
      err(NR, "bare <tag> outside backticks (Obsidian reads it as an unclosed HTML tag and stops rendering below it); wrap it in backticks")
    }

    # A task line starts a new task block and ends the previous one.
    /^- \[[ xX]\] #task([ ]|$)/ {
      finish_task()
      in_task = 1; t_line = NR
      t_checked = ($0 ~ /^- \[[xX]\]/)
      n = split($0, tok, /[ ]+/)
      for (i = 1; i <= n; i++)
        if (index(tok[i], "::") > 0) {
          k = substr(tok[i], 1, index(tok[i], "::") - 1)
          f_[k] = substr(tok[i], index(tok[i], "::") + 2)
        }
      # A cap that cannot be read is a cap nobody enforces, so it is an error here.
      msg = budget_of_line($0, caps)
      if (msg != "") err(NR, msg)
      next
    }

    # Indented lines belong to the current task; any other text ends it.
    # Description length (continuation lines count) for the long-description warning.
    in_task && /^[ \t]+\*\*Description:\*\*/ {
      d = $0; sub(/^[ \t]+\*\*Description:\*\*[ ]*/, "", d)
      d_line = NR; d_len = length(d); in_desc = 1; in_trace = 0; next
    }
    in_task && /^[ \t]+\*\*/ { in_desc = 0; in_trace = 0 }
    in_task && in_desc && /^[ \t]+[^ \t]/ {
      d = $0; sub(/^[ \t]+/, "", d); d_len += 1 + length(d); next
    }
    in_task && /^[ \t]+\*\*Acceptance:\*\*/ {
      a = $0; sub(/^[ \t]+\*\*Acceptance:\*\*[ ]*/, "", a)
      acc_text = a; acc_line = NR; next
    }
    in_task && /^[ \t]+\*\*Rejected:\*\*/ { has_rejected = 1; next }
    in_task && /^[ \t]+\*\*Baseline:\*\*[ \t]*[^ \t]/ { has_baseline = 1; next }
    in_task && /^[ \t]+\*\*Run:\*\*/   { has_run = 1; runs++; if ($0 ~ /\boutcome[ \t]+(passed|failed|budget-stop|aborted)\b/) has_outcome = 1; next }
    # A harvested transcript is quoted material written by another model. Citing it as the
    # trace of an outcome is citing the accused as the witness.
    in_task && /^[ \t]+\*\*Trace:\*\*/ && /(private\/)?sessions\/[a-z0-9_.-]+\// {
      printf "%s:%d: warning: %s traces to a session transcript; that is quoted material, not evidence of an outcome\n", FILENAME, NR, f_["slug"]
    }
    in_task && /^[ \t]+\*\*Trace:\*\*/ { has_trace = 1; in_trace = 1; if (verifiable($0)) trace_ok = 1; next }
    in_task && in_trace && /^[ \t]+[^ \t]/ { if (verifiable($0)) trace_ok = 1; next }
    in_task && /^[ \t]/ { next }
    /^[ \t]*$/ { next }
    { finish_task() }

    END {
      if (fm == 1) err(NR, "frontmatter is not closed")
      finish_task()
      if (wants_verify && reviews > 0)
        warn(0, "project has " reviews " task(s) in review and no verify.md beside project.md (the acceptance command a person writes; scripts/medha-verify.sh refuses to run without it)")
      exit bad
    }
  ' "$f" || status=1
done

  # Dependencies: a blocked_by naming nothing, or a cycle, makes "ready" a lie.
  awk '
    /^- \[[ xX]\] #task/ {
      n++; ln[n] = NR; cur = n
      if (match($0, /slug::[a-z0-9-]+/))     slug[n] = substr($0, RSTART + 6, RLENGTH - 6)
      if (match($0, /blocked_by::[^ ]+/))    deps[n] = substr($0, RSTART + 12, RLENGTH - 12)
      if (match($0, /status::[a-z-]+/))      st[n] = substr($0, RSTART + 8, RLENGTH - 8)
      next
    }
    cur > 0 && /^[ \t]+\*\*Run:\*\*/ && /outcome[ \t]+(passed|failed|budget-stop|aborted)/ { out[cur] = 1 }
    cur > 0 && /^[ \t]+\*\*Run:\*\*/ { outfail[cur] = ($0 ~ /outcome[ \t]+failed/) }
    END {
      for (i = 1; i <= n; i++) if (slug[i] != "") known[slug[i]] = 1
      # Whoever names a slug in blocked_by is waiting on it; only they care whether
      # its review carries a verdict.
      for (i = 1; i <= n; i++) {
        if (deps[i] == "") continue
        m = split(deps[i], d, ",")
        for (j = 1; j <= m; j++) awaited[d[j]] = 1
      }
      bad = 0
      for (i = 1; i <= n; i++) {
        if (deps[i] == "") continue
        m = split(deps[i], d, ",")
        for (j = 1; j <= m; j++) {
          if (d[j] == slug[i]) {
            printf "%s:%d: error: task %s is blocked_by itself\n", FILENAME, ln[i], slug[i]; bad = 1
          } else if (d[j] !~ /^external:/ && !(d[j] in known)) {
            printf "%s:%d: error: %s is blocked_by %s, which is not a task in this project\n", FILENAME, ln[i], slug[i], d[j]; bad = 1
          }
        }
      }
      # `external:<name>` is a fact about the world, not a slug: it neither resolves nor
      # errors here, and `medha status` is what reports it.
      for (i = 1; i <= n; i++) {
        # A review is a claim that the work passes its own acceptance command. A failed receipt
        # under `review` is a contradiction and that is an error; a missing one is only worth
        # naming when something is waiting on the task, or every old board turns yellow at once.
        if (st[i] == "review" && !out[i] && (slug[i] in awaited))
          printf "%s:%d: warning: %s is in review with no outcome, so nothing blocked by it can start (scripts/medha-verify.sh)\n", FILENAME, ln[i], slug[i]
        else if (st[i] == "review" && outfail[i])
          { printf "%s:%d: error: %s is in review with a failed outcome; a review of known-broken work is a claim, not a verdict\n", FILENAME, ln[i], slug[i]; bad = 1 }
      }
      # Kahn: a node whose blockers have all resolved is done; anything left is a cycle.
      for (i = 1; i <= n; i++) if (deps[i] == "") resolved[slug[i]] = 1
      changed = 1
      while (changed) {
        changed = 0
        for (i = 1; i <= n; i++) {
          if (slug[i] == "" || (slug[i] in resolved)) continue
          m = split(deps[i], d, ","); ok = 1
          for (j = 1; j <= m; j++) if ((d[j] in known) && !(d[j] in resolved)) ok = 0
          if (ok) { resolved[slug[i]] = 1; changed = 1 }
        }
      }
      for (i = 1; i <= n; i++) {
        if (slug[i] != "" && !(slug[i] in resolved)) {
          printf "%s:%d: error: dependency cycle includes %s\n", FILENAME, ln[i], slug[i]; bad = 1
        }
      }
      exit bad
    }
  ' "$f" || status=1
  lint_loop "$f" || status=1

exit "$status"
