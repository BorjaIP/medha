#!/usr/bin/env bash
# Tests scripts/medha-pr.sh (the renderer) and scripts/check-pr-body.sh (the CI check)
# against throwaway input files. No network: `gh` is a shim that fails when it is called
# where it must not be, and records its arguments where it must.
# Usage: bash tests/pr-template-test.sh
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MEDHA_SCRIPTS="${MEDHA_SCRIPTS:-$root/tests/shims}"
pr="$MEDHA_SCRIPTS/medha-pr.sh"
chk="$root/scripts/check-pr-body.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
fail=0

pass() { printf 'ok   %s\n' "$1"; }
bad()  { printf 'FAIL %s\n' "$1"; fail=$((fail + 1)); }
check() { if [ "$2" = 0 ]; then pass "$1"; else bad "$1"; fi; }

printf 'scripts/medha-pr.sh renders the template and opens the pull request.\n' > "$tmp/what.md"
printf 'gh pr create --body never loads the template.\n' > "$tmp/why.md"
printf '$ bash tests/run.sh\nok   pr-template-test.sh passes\nall tests passed\n' > "$tmp/verified.txt"
printf 'it works\n' > "$tmp/promise.txt"
printf '  \n\n' > "$tmp/blank.md"

# A `gh` that must never run: it leaves a marker and fails.
mkdir -p "$tmp/nogh" "$tmp/scratch"
cat > "$tmp/nogh/gh" <<SH
#!/usr/bin/env bash
echo called >> "$tmp/gh-called"
exit 1
SH
chmod +x "$tmp/nogh/gh"

render() { PATH="$tmp/nogh:$PATH" TMPDIR="$tmp/scratch" bash "$pr" --dry-run "$@"; }
ok_args=(--title "feat(pr): render the template" --what-file "$tmp/what.md"
         --why-file "$tmp/why.md" --verified-file "$tmp/verified.txt")

# 1. --dry-run prints the body, writes nothing and never reaches the network.
before="$(cd "$root" && git status --porcelain 2>/dev/null | cksum)"
render "${ok_args[@]}" > "$tmp/body.md" 2> "$tmp/dry.err"; rc=$?
check "dry-run: exit 0" "$rc"
[ ! -e "$tmp/gh-called" ]; check "dry-run: gh is never called" "$?"
[ -z "$(ls -A "$tmp/scratch")" ]; check "dry-run: no temp file is written" "$?"
[ "$(cd "$root" && git status --porcelain 2>/dev/null | cksum)" = "$before" ]
check "dry-run: the working tree is unchanged" "$?"

# 2. The rendered body is the template with the comments replaced and nothing else moved.
for h in '## What changed' '## Why' '## How it was verified' '## Checklist' \
         '## The vault is not touched from a PR'; do
  grep -qxF "$h" "$tmp/body.md"; check "render: keeps the heading $h" "$?"
done
! grep -q '<!--' "$tmp/body.md"; check "render: no HTML comment survives" "$?"
! grep -qF '# last lines of the actual output' "$tmp/body.md"
check "render: the placeholder output is gone" "$?"
grep -qxF 'scripts/medha-pr.sh renders the template and opens the pull request.' "$tmp/body.md" \
  && grep -qxF 'gh pr create --body never loads the template.' "$tmp/body.md" \
  && grep -qxF 'all tests passed' "$tmp/body.md"
check "render: carries the three files" "$?"
[ "$(grep -c '^- \[x\] ' "$tmp/body.md")" = 3 ] && ! grep -q '^- \[ \]' "$tmp/body.md"
check "render: ticks the three checklist items" "$?"
# The closing section is the template's, byte for byte.
closing() { sed -n '/^## The vault is not touched from a PR$/,$p' "$1"; }
[ "$(closing "$tmp/body.md")" = "$(closing "$root/.github/pull_request_template.md")" ]
check "render: the closing vault section is untouched" "$?"

render "${ok_args[@]}" --closes 12 > "$tmp/body-closes.md" 2>/dev/null; rc=$?
[ "$rc" = 0 ] && awk '/^## Why$/{w=1;next} /^## /{w=0} w&&/^Closes #12$/{f=1} END{exit !f}' "$tmp/body-closes.md"
check "render: --closes N lands in the Why section" "$?"

# 3. A fully filled body passes the check, from stdin and from \$BODY.
bash "$chk" < "$tmp/body.md" > "$tmp/chk.out" 2>&1; rc=$?
check "check: a rendered body passes on stdin" "$rc"
BODY="$(cat "$tmp/body.md")" bash "$chk" < /dev/null > "$tmp/chk.out" 2>&1; rc=$?
check "check: a rendered body passes from \$BODY" "$rc"
# GitHub stores a body edited in the web UI with CRLF line endings.
BODY="$(sed 's/$/\r/' "$tmp/body.md")" bash "$chk" < /dev/null > "$tmp/chk.out" 2>&1; rc=$?
check "check: a CRLF body passes" "$rc"

# 4. A body with no `## Why` fails and says so.
awk '/^## Why$/{skip=1;next} /^## /{skip=0} !skip' "$tmp/body.md" > "$tmp/no-why.md"
out="$(bash "$chk" < "$tmp/no-why.md" 2>&1)"; rc=$?
[ "$rc" = 1 ] && printf '%s\n' "$out" | grep -qF '## Why'
check "check: a body without ## Why fails and names it" "$?"
[ "$(printf '%s\n' "$out" | wc -l)" = 1 ]; check "check: one line per missing thing" "$?"

# 5. An unticked checklist fails and names the checklist.
sed '0,/^- \[x\]/s//- [ ]/' "$tmp/body.md" > "$tmp/unticked.md"
out="$(bash "$chk" < "$tmp/unticked.md" 2>&1)"; rc=$?
[ "$rc" = 1 ] && printf '%s\n' "$out" | grep -qF '## Checklist'
check "check: an unticked item fails and names the checklist" "$?"

# 6. The untouched template fails on every section and is never echoed back.
out="$(BODY="$(cat "$root/.github/pull_request_template.md")" bash "$chk" < /dev/null 2>&1)"; rc=$?
[ "$rc" = 1 ] && printf '%s\n' "$out" | grep -qF '## What changed' \
  && printf '%s\n' "$out" | grep -qF '## Why' && printf '%s\n' "$out" | grep -qF '## Checklist'
check "check: the untouched template fails" "$?"
printf 'SECRET-MARKER-9f3 in a body that has no headings\n' > "$tmp/private.md"
out="$(bash "$chk" < "$tmp/private.md" 2>&1)"; rc=$?
[ "$rc" = 1 ] && ! printf '%s\n' "$out" | grep -q 'SECRET-MARKER-9f3'
check "check: a failing body is never echoed" "$?"
out="$(BODY="" bash "$chk" < /dev/null 2>&1)"; rc=$?
[ "$rc" = 1 ] && [ "$(printf '%s\n' "$out" | grep -c '^missing heading')" = 4 ]
check "check: an empty body names the four headings" "$?"

# 7. The renderer refuses, with exit 2 and a named reason, before anything is rendered.
refuses() { # refuses <label> <reason fragment> <args...>
  local label="$1" want="$2"; shift 2
  local out rc
  out="$(render "$@" 2>&1)"; rc=$?
  [ "$rc" = 2 ] && printf '%s\n' "$out" | grep -qF -- "$want" && ! printf '%s\n' "$out" | grep -q '^## '
  check "refuse: $label" "$?"
}
refuses "a title that is not Conventional Commits" "Conventional Commit" \
  --title "Add the PR template script" --what-file "$tmp/what.md" \
  --why-file "$tmp/why.md" --verified-file "$tmp/verified.txt"
refuses "a verified file that says \"it works\"" "evidence" \
  --title "feat(pr): render the template" --what-file "$tmp/what.md" \
  --why-file "$tmp/why.md" --verified-file "$tmp/promise.txt"
refuses "a missing file" "--why-file" \
  --title "feat(pr): render the template" --what-file "$tmp/what.md" \
  --why-file "$tmp/absent.md" --verified-file "$tmp/verified.txt"
refuses "a file that is empty after stripping" "--what-file" \
  --title "feat(pr): render the template" --what-file "$tmp/blank.md" \
  --why-file "$tmp/why.md" --verified-file "$tmp/verified.txt"
[ ! -e "$tmp/gh-called" ]; check "refuse: gh is never called" "$?"

# An Actions run URL is evidence too; a bare link to the repository is not.
printf 'https://github.com/acme/demo/actions/runs/123456789\n' > "$tmp/run-url.txt"
render --title "fix(pr): x" --what-file "$tmp/what.md" --why-file "$tmp/why.md" \
  --verified-file "$tmp/run-url.txt" > /dev/null 2>&1
check "evidence: an actions run URL is accepted" "$?"
printf 'see https://github.com/acme/demo/actions\n' > "$tmp/no-run.txt"
refuses "an actions URL with no run id" "evidence" \
  --title "fix(pr): x" --what-file "$tmp/what.md" --why-file "$tmp/why.md" \
  --verified-file "$tmp/no-run.txt"

# 8. Without --dry-run the body goes to gh as a file, and the file is gone afterwards.
# The head is the branch of the repository the script is called from, so the case runs in
# a throwaway one: CI checks a pull request out detached, with no branch to name.
mkdir -p "$tmp/gh" "$tmp/scratch2"
git init -q "$tmp/repo" && git -C "$tmp/repo" checkout -q -b topic/pr
cat > "$tmp/gh/gh" <<SH
#!/usr/bin/env bash
printf '%s\n' "\$@" > "$tmp/gh-args"
while [ \$# -gt 0 ]; do
  if [ "\$1" = --body-file ]; then printf '%s\n' "\$2" > "$tmp/gh-body-path"; cp "\$2" "$tmp/gh-body"; fi
  shift
done
echo "https://github.com/acme/demo/pull/7"
SH
chmod +x "$tmp/gh/gh"
out="$(cd "$tmp/repo" && PATH="$tmp/gh:$PATH" TMPDIR="$tmp/scratch2" bash "$pr" "${ok_args[@]}" \
  --base trunk --draft 2>"$tmp/create.err")"; rc=$?
check "create: exit 0" "$rc"
[ "$out" = "https://github.com/acme/demo/pull/7" ]; check "create: prints the PR URL" "$?"
cmp -s "$tmp/gh-body" "$tmp/body.md"; check "create: gh receives the rendered body" "$?"
[ -s "$tmp/gh-body-path" ] && [ ! -e "$(cat "$tmp/gh-body-path")" ] && [ -z "$(ls -A "$tmp/scratch2")" ]
check "create: the temp file is removed" "$?"
args="$(tr '\n' ' ' < "$tmp/gh-args" 2>/dev/null)"
case "$args" in
  "pr create "*"--title feat(pr): render the template "*) a=0 ;; *) a=1 ;; esac
case "$args" in *"--base trunk "*) b=0 ;; *) b=1 ;; esac
case "$args" in *"--head topic/pr "*) c=0 ;; *) c=1 ;; esac
case "$args" in *"--draft "*) d=0 ;; *) d=1 ;; esac
[ "$a$b$c$d" = 0000 ]; check "create: title, base, head and draft reach gh" "$?"

# 9. A detached HEAD has no branch to open a pull request from: refuse before gh runs.
git -C "$tmp/repo" -c user.name=t -c user.email=t@example.invalid commit -q --allow-empty -m init \
  && git -C "$tmp/repo" checkout -q --detach
rm -f "$tmp/gh-args"
out="$(cd "$tmp/repo" && PATH="$tmp/gh:$PATH" TMPDIR="$tmp/scratch2" bash "$pr" "${ok_args[@]}" 2>&1)"; rc=$?
[ "$rc" = 2 ] && printf '%s\n' "$out" | grep -qF 'not on a branch' && [ ! -e "$tmp/gh-args" ]
check "create: a detached HEAD is refused before gh runs" "$?"

if [ "$fail" -eq 0 ]; then echo "all tests passed"; else echo "$fail test(s) failed"; exit 1; fi
