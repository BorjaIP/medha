#!/usr/bin/env bash
# medha-log.sh - append-only monthly logs for a Medha project (docs/protocol.md, "Logs").
#
# Usage:
#   medha-log.sh event   <project-dir> <event> <slug> [text...]
#   medha-log.sh archive <project-dir> <project.md> <slug>
#
# event    appends `- <YYYY-MM-DD HH:MM> · <event> · <slug>[ · <text>]` to
#          <project-dir>/logs/<YYYY-MM>.md, creating the directory and the file
#          (header `# Log <YYYY-MM>`) when missing. `slug` may be `-` for
#          project-level events. Allowed events: init, created, run-started,
#          run-finished, blocked, review, done, reopened, archived, migrated.
# archive  moves the complete block of a done task from project.md to the month
#          log under `## <timestamp> · archived · <slug>`, verbatim, and removes
#          it (and one trailing blank line) from project.md. Both files are
#          written to temp files first and moved into place only on success.
#
# MDN_NOW="YYYY-MM-DD HH:MM" overrides the clock (tests).
# Every write runs under the vault lock from medha-lock.sh, so two agents cannot
# interleave a task block with its log line.
#
# Secret hygiene (docs/protocol.md, "Secrets"). The log is plain text in a vault
# that may be replicated or exported, so medha-log.sh is the one place where a
# credential can be stopped:
#   - refused: an event whose text names a credential file (.env, id_rsa,
#     credentials.json, *.pem, *.key, .netrc, secrets.yml) or carries a
#     secret-bearing value (Bearer <token>, sk-..., ghp_..., xox?-..., AKIA...,
#     a PEM private key header, a JWT, or an UPPER_CASE assignment such as
#     HASS_TOKEN=...). Nothing is appended, the caller still gets exit 0, and one
#     warning line on stderr names what was dropped.
#   - redacted: a secret inside text that is logged, so the receipt survives and
#     the value does not. A long opaque token becomes [redacted]; an `X=value`
#     pair keeps the key and loses the value (api_key=... -> api_key=[redacted]).
#     Archive blocks are redacted line by line and otherwise stay verbatim.
#
# Exit status: 0 ok, 2 usage/argument error, 3 lock timeout or task missing or
#              not done, 4 already archived in that month.
# Requires bash, awk, date, mv, mktemp and medha-lock.sh.

set -u

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [ ! -r "$here/medha-lock.sh" ]; then
  echo "${0##*/}: cannot load $here/medha-lock.sh; reinstall Medha" >&2
  exit 2
fi
# shellcheck source=medha-lock.sh
. "$here/medha-lock.sh"

die() { echo "${0##*/}: $*" >&2; exit "${2:-2}"; }

usage() {
  echo "usage: ${0##*/} event <project-dir> <event> <slug> [text...]" >&2
  echo "       ${0##*/} archive <project-dir> <project.md> <slug>" >&2
  exit 2
}

EVENTS=" init created run-started run-finished blocked review done reopened archived migrated "

now="${MDN_NOW:-$(date '+%Y-%m-%d %H:%M')}"
case "$now" in
  [0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]\ [0-9][0-9]:[0-9][0-9]) ;;
  *) die "invalid timestamp \"$now\" (expected YYYY-MM-DD HH:MM)" ;;
esac
month="${now:0:7}"

# safe_text <text>: wraps every tag-like token (<name>, </name>, <name attrs>,
# <name/>) found outside inline code in backticks, so Obsidian does not read it
# as an unclosed HTML tag. Idempotent; leaves `a < b`, `<3`, autolinks and text
# already in backticks alone (docs/protocol.md, "Text safety").
safe_text() {
  MDN_TXT="$1" awk '
    function wrap(seg,    out, pos) {
      out = ""
      while (match(seg, /<\/?[A-Za-z][A-Za-z0-9._:-]*([ \t][^<>`]*)?\/?>/)) {
        out = out substr(seg, 1, RSTART - 1) "`" substr(seg, RSTART, RLENGTH) "`"
        seg = substr(seg, RSTART + RLENGTH)
      }
      return out seg
    }
    BEGIN {
      n = split(ENVIRON["MDN_TXT"], part, "`")
      out = ""
      # Odd-numbered parts are outside inline code; with an odd number of
      # backticks the last part is code and stays untouched.
      for (i = 1; i <= n; i++)
        out = out (i > 1 ? "`" : "") (i % 2 == 1 ? wrap(part[i]) : part[i])
      printf "%s", out
    }'
}

valid_slug() { [ "$1" = "-" ] || printf '%s' "$1" | grep -Eq '^[a-z0-9]+(-[a-z0-9]+)*$'; }

# Secret hygiene (docs/protocol.md, "Secrets"). One awk program, two modes:
# MDN_MODE=line reads MDN_TXT and prints `OK <text>` with the secrets redacted,
# or `REFUSE <what>` when the text names a credential at all; MDN_MODE=file
# redacts MDN_FILE line by line. No dependency beyond awk.
MDN_AWK='
function trunc(s,   n) {
  n = 48
  if (length(s) > n) return substr(s, 1, n) "..."
  return s
}

function clean(s) {
  sub(/^[ \t]+/, "", s)
  sub(/[ \t]+$/, "", s)
  return trunc(s)
}

# Return the offending substring when s names a credential, "" otherwise.
function refusal(s,   m) {
  # A credential file, by name or by path.
  if (match(s, /(^|[^A-Za-z0-9._-])\.env([^A-Za-z0-9_-]|$)/))                     return clean(substr(s, RSTART, RLENGTH))
  if (match(s, /(^|[^A-Za-z0-9_-])id_(rsa|dsa|ecdsa|ed25519)([^A-Za-z0-9_-]|$)/))  return clean(substr(s, RSTART, RLENGTH))
  if (match(s, /(^|[^A-Za-z0-9_-])credentials\.json([^A-Za-z0-9_-]|$)/))           return clean(substr(s, RSTART, RLENGTH))
  if (match(s, /[A-Za-z0-9._\/-]*\.(pem|key|p12|pfx)([^A-Za-z0-9_-]|$)/))          return clean(substr(s, RSTART, RLENGTH))
  if (match(s, /(^|[^A-Za-z0-9_-])(\.netrc|\.pgpass|\.npmrc)([^A-Za-z0-9_-]|$)/))  return clean(substr(s, RSTART, RLENGTH))
  if (match(s, /(^|[^A-Za-z0-9_-])secrets?\.(ya?ml|json|toml)/))                   return clean(substr(s, RSTART, RLENGTH))
  # A provider-shaped credential value.
  if (match(s, /[Bb]earer[ \t]+[A-Za-z0-9._~+\/-]{8,}/))                           return clean(substr(s, RSTART, RLENGTH))
  if (match(s, /sk-[A-Za-z0-9_-]{16,}/))                                           return clean(substr(s, RSTART, RLENGTH))
  if (match(s, /gh[pousr]_[A-Za-z0-9]{16,}/))                                      return clean(substr(s, RSTART, RLENGTH))
  if (match(s, /github_pat_[A-Za-z0-9_]{20,}/))                                    return clean(substr(s, RSTART, RLENGTH))
  if (match(s, /xox[abprs]-[A-Za-z0-9-]{10,}/))                                    return clean(substr(s, RSTART, RLENGTH))
  if (match(s, /AKIA[0-9A-Z]{16}/))                                                return clean(substr(s, RSTART, RLENGTH))
  if (match(s, /-----BEGIN[A-Z ]*PRIVATE KEY-----/))                               return clean(substr(s, RSTART, RLENGTH))
  if (match(s, /eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}/))                          return clean(substr(s, RSTART, RLENGTH))
  # A shell-style assignment to a secret-shaped name (HASS_TOKEN=, DB_PASSWORD=).
  if (match(s, /(^|[^A-Za-z0-9_])[A-Z][A-Z0-9_]*(TOKEN|SECRET|PASSWORD|PASSWD|API_KEY|ACCESS_KEY|PRIVATE_KEY)=[^ \t`]+/)) return clean(substr(s, RSTART, RLENGTH))
  return ""
}

# Replace the value of one `key=value` token, or return it unchanged.
function kv(tok,   eq, key, val, lk) {
  eq = index(tok, "=")
  if (eq <= 1) return tok
  key = substr(tok, 1, eq - 1)
  val = substr(tok, eq + 1)
  if (val == "") return tok
  if (val ~ /[\\<>"`@]/) return tok
  # A secret-shaped name keeps the key and loses the value, whatever the shape.
  lk = tolower(key)
  if (lk ~ /(token|secret|pass|pwd|key|auth|cookie|session|credential)/ && length(val) >= 4)
    return key "=[redacted]"
  # Paths, URLs, numbers, ranges and commit hashes are not secrets.
  if (val ~ /[\/\\]/) return tok
  if (val ~ /^[0-9.,:%-]+$/) return tok
  if (val ~ /^[0-9a-fA-F]+$/) return tok
  if (length(val) >= 12 && val ~ /[A-Za-z]/ && val ~ /[0-9]/)
    return key "=[redacted]"
  return tok
}

# A long opaque word is a token; a hex hash, a timestamp, a path or a word with
# no digits is not.
function opaque(tok,   t) {
  t = tok
  sub(/^[._+=+-]+/, "", t)
  sub(/[._+=+-]+$/, "", t)
  if (length(t) < 20) return tok
  if (t !~ /[0-9]/ || t !~ /[A-Za-z]/) return tok
  if (t ~ /^[0-9a-fA-F]+$/) return tok
  if (t ~ /^[0-9]{4}-[0-9]{2}-[0-9]{2}/) return tok
  return "[redacted]"
}

function redact(s,   out, pre, tok) {
  out = ""
  while (match(s, /[A-Za-z_][A-Za-z0-9_.-]*=[^ \t`]+/)) {
    pre = substr(s, 1, RSTART - 1)
    tok = substr(s, RSTART, RLENGTH)
    s = substr(s, RSTART + RLENGTH)
    out = out pre kv(tok)
  }
  s = out s
  out = ""
  while (match(s, /[A-Za-z0-9][A-Za-z0-9+_=.-]{19,}/)) {
    pre = substr(s, 1, RSTART - 1)
    tok = substr(s, RSTART, RLENGTH)
    s = substr(s, RSTART + RLENGTH)
    out = out pre opaque(tok)
  }
  return out s
}

BEGIN {
  if (ENVIRON["MDN_MODE"] == "file") {
    file = ENVIRON["MDN_FILE"]
    while ((getline ln < file) > 0) print redact(ln)
    close(file)
    exit 0
  }
  s = ENVIRON["MDN_TXT"]
  bad = refusal(s)
  if (bad != "") { printf "REFUSE %s", bad; exit 0 }
  printf "OK %s", redact(s)
  exit 0
}
'

# filter_text <text>: sets MDN_TEXT_OK (redacted) and returns 0, or sets
# MDN_REFUSAL and returns 1 when the text names a credential.
filter_text() {
  local res
  res="$(MDN_MODE=line MDN_TXT="$1" awk "$MDN_AWK")"
  case "$res" in
    "REFUSE "*) MDN_REFUSAL="${res#REFUSE }"; return 1 ;;
    "OK "*)     MDN_TEXT_OK="${res#OK }";     return 0 ;;
  esac
  # awk failed: keep the text rather than lose the receipt.
  MDN_TEXT_OK="$1"
  return 0
}

# redact_file <file>: the same redaction, one line at a time, on stdout.
redact_file() { MDN_MODE=file MDN_FILE="$1" awk "$MDN_AWK"; }

[ "$#" -ge 1 ] || usage
cmd="$1"; shift

case "$cmd" in
  event)
    [ "$#" -ge 3 ] || usage
    dir="$1"; ev="$2"; slug="$3"; shift 3
    [ -d "$dir" ] || die "not a directory: $dir"
    case "$EVENTS" in *" $ev "*) ;; *) die "invalid event \"$ev\"" ;; esac
    valid_slug "$slug" || die "invalid slug \"$slug\""
    line="- $now · $ev · $slug"
    if [ "$#" -gt 0 ]; then
      # One event is one line: a newline in the text would append a line of its own,
      # including a forged "- <date> · done · <slug>" that the health report would read.
      text="$(printf '%s' "$*" | tr -d '\000-\010\013\014\016-\037' | tr '\n\r' '  ')"
      # A credential named in the text refuses the whole event: the receipt is
      # not worth the leak. Logging never blocks the caller, so this is exit 0
      # with the reason on stderr, before the lock and before anything is written.
      if ! filter_text "$text"; then
        echo "${0##*/}: warning: not logged: text names a credential ($MDN_REFUSAL); refusing to record \"$ev · $slug\", nothing appended" >&2
        exit 0
      fi
      if [ "$MDN_TEXT_OK" != "$text" ]; then
        echo "${0##*/}: warning: redacted a secret in the text of \"$ev · $slug\"" >&2
      fi
      line="$line · $(safe_text "$MDN_TEXT_OK")"
    fi
    # Take the lock only after the arguments are valid, so a bad call never
    # touches the vault. The EXIT trap in medha_lock_acquire releases it.
    medha_lock_acquire "$dir" || exit $?
    mkdir -p "$dir/logs" || die "cannot create $dir/logs"
    f="$dir/logs/$month.md"
    [ -e "$f" ] || printf '# Log %s\n\n' "$month" > "$f" || die "cannot write $f"
    printf '%s\n' "$line" >> "$f" || die "cannot write $f"
    ;;

  archive)
    [ "$#" -eq 3 ] || usage
    dir="$1"; proj="$2"; slug="$3"
    [ -d "$dir" ] || die "not a directory: $dir"
    [ -r "$proj" ] || die "cannot read $proj"
    valid_slug "$slug" && [ "$slug" != "-" ] || die "invalid slug \"$slug\""
    medha_lock_acquire "$dir" || exit $?
    f="$dir/logs/$month.md"
    heading="## $now · archived · $slug"
    # Same slug already archived this month (any day/time).
    if [ -e "$f" ] && grep -qE "^## .* · archived · $slug\$" "$f"; then
      die "already archived in $month: $slug" 4
    fi

    tb="$(mktemp "$dir/.medha-block.XXXXXX")" || die "cannot create temp file"
    tr_="$(mktemp "$dir/.medha-rest.XXXXXX")" || { rm -f "$tb"; die "cannot create temp file"; }
    tl="$(mktemp "$dir/.medha-log.XXXXXX")" || { rm -f "$tb" "$tr_"; die "cannot create temp file"; }
    trd="$(mktemp "$dir/.medha-red.XXXXXX")" || { rm -f "$tb" "$tr_" "$tl"; die "cannot create temp file"; }
    cleanup() { rm -f "$tb" "$tr_" "$tl" "$trd"; }
    # Keep both cleanups on the one EXIT trap: temp files on an abort, and the
    # vault lock (medha_lock_release is a no-op when it was already released).
    trap 'cleanup; medha_lock_release' EXIT

    # Split project.md into the task block and the rest.
    awk -v slug="$slug" -v blk="$tb" -v rest="$tr_" '
      function drop_one_blank(   i) {
        for (i = 2; i <= np; i++) print pend[i] > rest
        np = 0
      }
      mode == 0 && /^- \[[ xX]\] #task([ ]|$)/ {
        n = split($0, tok, /[ ]+/); hit = 0; isdone = 0
        for (i = 1; i <= n; i++) {
          if (tok[i] == "slug::" slug) hit = 1
          if (tok[i] == "status::done") isdone = 1
        }
        if (hit) {
          found = 1
          if (!($0 ~ /^- \[[xX]\]/ && isdone)) notdone = 1
          mode = 1; np = 0; print > blk; next
        }
      }
      mode == 1 {
        if ($0 ~ /^[ \t]+[^ \t]/) {
          for (i = 1; i <= np; i++) print pend[i] > blk
          np = 0; print > blk; next
        }
        if ($0 ~ /^[ \t]*$/) { pend[++np] = $0; next }
        drop_one_blank(); mode = 2
      }
      { print > rest }
      END {
        if (mode == 1) drop_one_blank()
        if (!found) exit 10
        if (notdone) exit 11
      }
    ' "$proj"
    rc=$?
    if [ "$rc" -eq 10 ] || [ "$rc" -eq 11 ]; then
      cleanup
      [ "$rc" -eq 10 ] && die "task not found: $slug" 3
      die "task is not done: $slug" 3
    elif [ "$rc" -ne 0 ]; then
      cleanup; die "cannot parse $proj" 3
    fi

    # Build the new month log: existing content (or header) + section.
    # Secrets inside the moved block are redacted line by line; every other line
    # stays verbatim. A redaction is reported, never silent.
    sum_before="$(cksum < "$tb")"
    redact_file "$tb" > "$trd" || { cleanup; die "cannot read $tb" 3; }
    if [ "$sum_before" != "$(cksum < "$trd")" ]; then
      echo "${0##*/}: warning: redacted a secret in the archived block of \"$slug\"" >&2
    fi
    mv "$trd" "$tb" || { cleanup; die "cannot write $tb" 3; }
    if [ -s "$f" ]; then cat "$f" > "$tl"; else printf '# Log %s\n\n' "$month" > "$tl"; fi
    if [ -n "$(tail -n 1 "$tl")" ]; then printf '\n' >> "$tl"; fi
    { printf '%s\n' "$heading"; cat "$tb"; printf '\n'; } >> "$tl"

    mkdir -p "$dir/logs" || { cleanup; die "cannot create $dir/logs"; }
    mv "$tl" "$f" || { cleanup; die "cannot write $f"; }
    mv "$tr_" "$proj" || { rm -f "$tb"; die "log written but cannot update $proj (task is now in both)" 3; }
    rm -f "$tb"
    ;;

  *) usage ;;
esac
