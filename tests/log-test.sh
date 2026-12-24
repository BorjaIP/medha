#!/usr/bin/env bash
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/tests/shims}"
log="$MEDHA_SCRIPTS/medha-log.sh"
lint="bash $MEDHA_SCRIPTS/medha-lint.sh"
fx="$root/tests/fixtures"
tmp="$(mktemp -d)"
export XDG_STATE_HOME="$tmp/state"
trap 'rm -rf "$tmp"' EXIT
fail=0

pass() { printf 'ok   %s\n' "$1"; }
bad()  { printf 'FAIL %s\n' "$1"; fail=$((fail + 1)); }
check() { if [ "$2" = 0 ]; then pass "$1"; else bad "$1"; fi; }
same() { [ "$(cat "$1"; printf x)" = "$(printf '%s' "$2"; printf x)" ]; }

SEP=' · '

p="$tmp/proj"; mkdir -p "$p"
MDN_NOW="2026-10-10 14:05" "$log" event "$p" created fix-login "Created by me"; rc=$?
check "event: exit 0" "$rc"
same "$p/logs/2026-10.md" "# Log 2026-10

- 2026-10-10 14:05${SEP}created${SEP}fix-login${SEP}Created by me
"; check "event: creates dir, file, header and line" "$?"

MDN_NOW="2026-10-10 15:00" "$log" event "$p" run-started fix-login
MDN_NOW="2026-10-11 09:30" "$log" event "$p" blocked fix-login waiting for access
same "$p/logs/2026-10.md" "# Log 2026-10

- 2026-10-10 14:05${SEP}created${SEP}fix-login${SEP}Created by me
- 2026-10-10 15:00${SEP}run-started${SEP}fix-login
- 2026-10-11 09:30${SEP}blocked${SEP}fix-login${SEP}waiting for access
"; check "event: second and third event append" "$?"

before="$(cksum < "$p/logs/2026-10.md")"
MDN_NOW="2026-11-01 00:01" "$log" event "$p" done fix-login
same "$p/logs/2026-11.md" "# Log 2026-11

- 2026-11-01 00:01${SEP}done${SEP}fix-login
"; check "rollover: new month file" "$?"
[ "$before" = "$(cksum < "$p/logs/2026-10.md")" ]; check "rollover: old month untouched" "$?"

for e in init created run-started run-finished blocked review done reopened released archived migrated; do
  MDN_NOW="2026-12-01 10:00" "$log" event "$p" "$e" - >/dev/null 2>&1 || { bad "event: $e rejected"; }
done
[ "$(grep -c "^- 2026-12-01 10:00${SEP}" "$p/logs/2026-12.md")" = 11 ]; check "event: all eleven allowed events" "$?"
grep -qxF -- "- 2026-12-01 10:00${SEP}init${SEP}-" "$p/logs/2026-12.md"; check "event: '-' slug kept" "$?"

q="$tmp/invalid"; mkdir -p "$q"
MDN_NOW="2026-10-10 14:05" "$log" event "$q" exploded fix-login >/dev/null 2>&1; rc=$?
[ "$rc" = 2 ] && [ ! -e "$q/logs" ]; check "event: invalid event exits 2, creates nothing" "$?"
"$log" event >/dev/null 2>&1; [ $? = 2 ]; check "event: missing args exit 2" "$?"
"$log" bogus >/dev/null 2>&1; [ $? = 2 ]; check "unknown subcommand exits 2" "$?"
MDN_NOW="2026-10-10 14:05" "$log" event "$tmp/nope" created x >/dev/null 2>&1; [ $? = 2 ]; check "event: missing project dir exits 2" "$?"
MDN_NOW="nonsense" "$log" event "$q" created x >/dev/null 2>&1; [ $? = 2 ]; check "event: bad MDN_NOW exits 2" "$?"

r="$tmp/clock"; mkdir -p "$r"
env -u MDN_NOW "$log" event "$r" init - 
grep -qE "^- [0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2}${SEP}init${SEP}-$" "$r"/logs/*.md; check "event: real clock timestamp format" "$?"

a="$tmp/arch"; mkdir -p "$a/notes"; printf -- '- 2026-12-01 · a receipt that says failed and nobody re-reads the diff\n- 2026-12-01 · a board of tasks nobody dares to delete\n- 2026-12-01 · a release note for a feature nobody uses\n' > "$a/notes/anti-vision.md"; cp "$fx/with-notes/notes/taste.md" "$a/notes/taste.md"; cp "$fx/valid.md" "$a/project.md"
MDN_NOW="2026-10-12 08:15" "$log" archive "$a" "$a/project.md" compare-parsers; rc=$?
check "archive: exit 0" "$rc"
same "$a/logs/2026-10.md" "# Log 2026-10

## 2026-10-12 08:15${SEP}archived${SEP}compare-parsers
- [x] #task owner::agent status::done priority::low type::research slug::compare-parsers
  **Title:** Compare parsers
  **Description:** Pick a parser.
  **Run:** started 2026-10-09 10:00${SEP}ended 2026-10-09 11:00${SEP}repo /home/user/projects/sample${SEP}branch main
  **Baseline:** green · exit 0 · 5d6e7f8${SEP}2026-10-09 10:00${SEP}\`bash tests/run.sh\`
  **Trace:** [notes](\\\\wsl.localhost\\Arch\\home\\user\\notes.md)${SEP}commits abc1234

"; check "archive: verbatim block under dated heading" "$?"
! grep -q 'compare-parsers' "$a/project.md"; check "archive: block removed from project.md" "$?"
diff <(grep -v -e '^$' "$fx/valid.md" | grep -v -e 'compare-parsers' -e 'Compare parsers' -e 'Pick a parser' -e 'started 2026-10-09 10:00' -e '5d6e7f8' -e '\[notes\]') <(grep -v '^$' "$a/project.md") >/dev/null; check "archive: other tasks untouched" "$?"
out="$(MDN_NOW="2026-10-10 15:00" $lint "$a/project.md" 2>&1)"; rc=$?
[ "$rc" = 0 ] && [ -z "$out" ]; check "archive: lint still OK on project.md" "$?"
! grep -Pzq '\n\n\n' "$a/project.md"; check "archive: no double blank lines" "$?"

cp "$fx/valid.md" "$a/project.md"; rm -rf "$a/logs"
sum="$(cksum < "$a/project.md")"
MDN_NOW="2026-10-12 08:15" "$log" archive "$a" "$a/project.md" fix-login >/dev/null 2>&1; rc=$?
[ "$rc" = 3 ] && [ "$sum" = "$(cksum < "$a/project.md")" ] && [ ! -e "$a/logs" ]; check "archive: non-done task exits 3, unchanged" "$?"
MDN_NOW="2026-10-12 08:15" "$log" archive "$a" "$a/project.md" ghost >/dev/null 2>&1; rc=$?
[ "$rc" = 3 ] && [ "$sum" = "$(cksum < "$a/project.md")" ] && [ ! -e "$a/logs" ]; check "archive: missing slug exits 3, unchanged" "$?"

MDN_NOW="2026-10-12 08:15" "$log" archive "$a" "$a/project.md" compare-parsers
cp "$fx/valid.md" "$a/project.md"
sum="$(cksum < "$a/project.md")"; lsum="$(cksum < "$a/logs/2026-10.md")"
MDN_NOW="2026-10-20 09:00" "$log" archive "$a" "$a/project.md" compare-parsers >/dev/null 2>&1; rc=$?
[ "$rc" = 4 ] && [ "$sum" = "$(cksum < "$a/project.md")" ] && [ "$lsum" = "$(cksum < "$a/logs/2026-10.md")" ]; check "archive: duplicate slug exits 4, unchanged" "$?"

b="$tmp/mixed"; mkdir -p "$b/notes"; printf -- '- 2026-12-01 · a receipt that says failed and nobody re-reads the diff\n- 2026-12-01 · a board of tasks nobody dares to delete\n- 2026-12-01 · a release note for a feature nobody uses\n' > "$b/notes/anti-vision.md"; cp "$fx/with-notes/notes/taste.md" "$b/notes/taste.md"
cat > "$b/project.md" <<'MD'
---
title: T
project: t
status: active
---
# T

## Tasks

- [ ] #task owner::me status::backlog priority::low type::chore slug::keep-me
  **Title:** Keep me

- [x] #task owner::me status::done priority::low type::chore slug::last-one
  **Title:** Last one
  **Description:** At the end of the file.
MD
MDN_NOW="2026-10-12 08:00" "$log" event "$b" created keep-me
MDN_NOW="2026-10-12 08:15" "$log" archive "$b" "$b/project.md" last-one; rc=$?
check "archive: last task in file" "$rc"
grep -qxF "## 2026-10-12 08:15${SEP}archived${SEP}last-one" "$b/logs/2026-10.md" && [ "$(sed -n '3p' "$b/logs/2026-10.md")" = "- 2026-10-12 08:00${SEP}created${SEP}keep-me" ] && [ -z "$(sed -n '4p' "$b/logs/2026-10.md")" ]; check "archive: blank line between events and section" "$?"
out="$($lint "$b/project.md" 2>&1)"; [ -z "$out" ]; check "archive: lint OK when last task removed" "$?"
grep -q 'keep-me' "$b/project.md"; check "archive: neighbour kept" "$?"

s="$tmp/with space/my project"; mkdir -p "$s"; cp "$fx/valid.md" "$s/project.md"
MDN_NOW="2026-10-12 08:15" "$log" event "$s" init - ; rc=$?
check "spaces: event" "$rc"
MDN_NOW="2026-10-12 08:15" "$log" archive "$s" "$s/project.md" compare-parsers; rc=$?
check "spaces: archive" "$rc"
grep -q 'archived' "$s/logs/2026-10.md" && ! grep -q compare-parsers "$s/project.md"; check "spaces: results correct" "$?"
ls "$s" | grep -qv -e '^logs$' -e '^project.md$' && bad "spaces: stray temp files left" || pass "spaces: no stray temp files"

ev_text() {
  local d; d="$(mktemp -d "$tmp/ts.XXXXXX")"
  MDN_NOW="2026-10-13 10:00" "$log" event "$d" created x "$2"
  same "$d/logs/2026-10.md" "# Log 2026-10

- 2026-10-13 10:00${SEP}created${SEP}x${SEP}$3
"; check "text safety: $1" "$?"
}
ev_text "wraps <branch-name>" 'worktree at <branch-name> ready' 'worktree at `<branch-name>` ready'
ev_text "wraps a closing tag" 'close </x> here' 'close `</x>` here'
ev_text "wraps a tag with attributes" 'use <a href="x"> link' 'use `<a href="x">` link'
ev_text "wraps a self-closing tag" 'a <br/> b' 'a `<br/>` b'
ev_text "leaves backticked text untouched" 'keep `<name>` as is' 'keep `<name>` as is'
ev_text "mixed: one inside backticks, one outside" 'in `<a>` and <b> done' 'in `<a>` and `<b>` done'
ev_text "odd backticks leave the tail untouched" 'x <a> `y <b>' 'x `<a>` `y <b>'
ev_text "leaves a < b untouched" 'if a < b then' 'if a < b then'
ev_text "leaves x <3 untouched" 'I <3 this' 'I <3 this'
ev_text "leaves an autolink untouched" 'see <https://example.com> now' 'see <https://example.com> now'
ev_text "leaves an email autolink untouched" 'mail <user@example.com> now' 'mail <user@example.com> now'
ev_text "leaves Templater syntax untouched" 'tpl <% x %> end' 'tpl <% x %> end'
d="$(mktemp -d "$tmp/ts.XXXXXX")"
MDN_NOW="2026-10-13 10:00" "$log" event "$d" created x 'worktree at <branch-name>'
first="$(sed -n '3p' "$d/logs/2026-10.md" | sed "s/^.*x${SEP}//")"
MDN_NOW="2026-10-13 10:01" "$log" event "$d" created x "$first"
[ "$(sed -n '4p' "$d/logs/2026-10.md" | sed "s/^.*x${SEP}//")" = "$first" ]; check "text safety: idempotent on sanitized text" "$?"

refused() {
  local d before rc err
  d="$(mktemp -d "$tmp/ref.XXXXXX")"
  MDN_NOW="2026-10-14 10:00" "$log" event "$d" created x "Created by me"
  before="$(cksum < "$d/logs/2026-10.md")"
  MDN_NOW="2026-10-14 10:05" "$log" event "$d" run-started x "$2" >/dev/null 2>"$d/.err"; rc=$?
  err="$(cat "$d/.err")"
  [ "$rc" = 0 ] || { printf '     refused %s: exit %s\n' "$1" "$rc" >&2; return 1; }
  [ "$before" = "$(cksum < "$d/logs/2026-10.md")" ] || { printf '     refused %s: log changed\n' "$1" >&2; return 1; }
  case "$err" in *$'\n'*) printf '     refused %s: more than one warning line\n' "$1" >&2; return 1 ;; esac
  case "$err" in *"warning: not logged"*"$3"*"nothing appended"*) ;; *)
    printf '     refused %s: warning was %s\n' "$1" "$err" >&2; return 1 ;; esac
  [ -z "$(ls -A "$d" | grep -v -e '^logs$' -e '^project.md$' -e '^\.err$')" ] || {
    printf '     refused %s: stray file left\n' "$1" >&2; return 1; }
  return 0
}

w="$tmp/secrets"; mkdir -p "$w"
MDN_NOW="2026-10-14 09:00" "$log" event "$w" blocked fix-login "deploy key 4f9aQ2wE7rT1yU6iO3pA8sD5 rejected" 2>"$w/.err1"
rc=$?
grep -qxF -- "- 2026-10-14 09:00${SEP}blocked${SEP}fix-login${SEP}deploy key [redacted] rejected" "$w/logs/2026-10.md"
check "secrets: long opaque token redacted" "$?"
grep -q 'warning: redacted' "$w/.err1"; check "secrets: redaction is reported on stderr" "$?"

MDN_NOW="2026-10-14 09:01" "$log" event "$w" review fix-login "api_key=7f3Kq9Pp stored" 2>/dev/null
grep -qxF -- "- 2026-10-14 09:01${SEP}review${SEP}fix-login${SEP}api_key=[redacted] stored" "$w/logs/2026-10.md"
check "secrets: X=value keeps the key, drops the value" "$?"

MDN_NOW="2026-10-14 09:02" "$log" event "$w" done fix-login "merged as 3f2a9b1 after CI" 2>"$w/.err3"
err="$(cat "$w/.err3")"
[ -z "$err" ] && grep -qxF -- "- 2026-10-14 09:02${SEP}done${SEP}fix-login${SEP}merged as 3f2a9b1 after CI" "$w/logs/2026-10.md"
check "secrets: a normal line is recorded untouched and silently" "$?"

refused "a .env reference" "read the .env before deploying" ".env"
check "secrets: .env refused, one warning, nothing appended" "$?"
refused "an id_rsa path" "copied ~/.ssh/id_rsa to the box" "id_rsa"
check "secrets: id_rsa refused" "$?"
refused "a credentials.json path" "loaded credentials.json at boot" "credentials.json"
check "secrets: credentials.json refused" "$?"
refused "a *.pem path" "cert /etc/ssl/site.pem expired" "site.pem"
check "secrets: *.pem refused" "$?"
refused "a HASS_TOKEN assignment" "exported HASS_TOKEN=abc123def" "HASS_TOKEN="
check "secrets: HASS_TOKEN= refused" "$?"

z="$(mktemp -d "$tmp/refnew.XXXXXX")"
MDN_NOW="2026-10-14 11:00" "$log" event "$z" created x "see .env" >/dev/null 2>"$tmp/refnew.err"; rc=$?
[ "$rc" = 0 ] && [ ! -e "$z/logs" ] && [ -s "$tmp/refnew.err" ]
check "secrets: refusal creates no logs/ and no file" "$?"

v="$tmp/secretslint"; mkdir -p "$v/notes"; printf -- '- 2026-12-01 · a receipt that says failed and nobody re-reads the diff\n- 2026-12-01 · a board of tasks nobody dares to delete\n- 2026-12-01 · a release note for a feature nobody uses\n' > "$v/notes/anti-vision.md"; cp "$fx/with-notes/notes/taste.md" "$v/notes/taste.md"; cp "$fx/valid.md" "$v/project.md"
MDN_NOW="2026-10-14 12:00" "$log" event "$v" init -
MDN_NOW="2026-10-14 12:01" "$log" event "$v" blocked fix-login "token 4f9aQ2wE7rT1yU6iO3pA8sD5 expired" 2>/dev/null
MDN_NOW="2026-10-14 12:02" "$log" event "$v" review fix-login "read the .env" 2>/dev/null
out="$(MDN_NOW="2026-10-10 15:00" $lint "$v/project.md" 2>&1)"; rc=$?
[ "$rc" = 0 ] && [ -z "$out" ]; check "secrets: medha-lint.sh still passes after redaction and refusal" "$?"
! grep -vE '^(# Log [0-9]{4}-[0-9]{2}$|$|- [0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2} · (init|created|run-started|run-finished|blocked|review|done|reopened|released|archived|migrated) · )' "$v/logs/2026-10.md" >/dev/null
check "secrets: log lines keep the documented shape" "$?"
! grep -q '4f9aQ2wE' "$v/logs/2026-10.md"; check "secrets: no fragment of the token survives" "$?"

ar="$tmp/archsecret"; mkdir -p "$ar"
cat > "$ar/project.md" <<'MD'
---
title: S
project: s
status: active
---
# S

## Tasks

- [x] #task owner::agent status::done priority::low type::chore slug::leaky
  **Title:** Leaky
  **Trace:** token 4f9aQ2wE7rT1yU6iO3pA8sD5 in the run
MD
MDN_NOW="2026-10-14 13:00" "$log" archive "$ar" "$ar/project.md" leaky 2>"$tmp/archsecret.err"; rc=$?
[ "$rc" = 0 ] && grep -qxF '  **Trace:** token [redacted] in the run' "$ar/logs/2026-10.md" \
  && grep -qxF '  **Title:** Leaky' "$ar/logs/2026-10.md" \
  && grep -q 'warning: redacted a secret in the archived block' "$tmp/archsecret.err"
check "secrets: archive block redacted, other lines verbatim" "$?"

kn="$tmp/archknown"; mkdir -p "$kn/notes"; : > "$kn/notes/run-engine-design-2026-12-18.md"
cat > "$kn/project.md" <<'MD'
---
title: K
project: k
status: active
---
# K

## Tasks

- [x] #task owner::agent status::done priority::low type::chore slug::e2e-pr-squash-accept
  **Title:** Known
  **Trace:** branch task/e2e-pr-squash-accept · [[notes/run-engine-design-2026-12-18]]
  **Note:** id 4f9aQ2wE7rT1yU6iO3pA8sD5
MD
MDN_NOW="2026-10-14 14:00" "$log" archive "$kn" "$kn/project.md" e2e-pr-squash-accept 2>"$tmp/archknown.err"; rc=$?
[ "$rc" = 0 ] && grep -qF 'slug::e2e-pr-squash-accept' "$kn/logs/2026-10.md" \
  && grep -qxF "  **Trace:** branch task/e2e-pr-squash-accept${SEP}[[notes/run-engine-design-2026-12-18]]" "$kn/logs/2026-10.md" \
  && grep -qxF '  **Note:** id [redacted]' "$kn/logs/2026-10.md" \
  && grep -q 'warning: redacted a secret in the archived block' "$tmp/archknown.err"
check "secrets: log archive keeps published names and redacts the rest" "$?"

if [ "$fail" -eq 0 ]; then echo "all tests passed"; else echo "$fail test(s) failed"; exit 1; fi
