# Security

## Report a vulnerability in private

Use GitHub, not an issue and not an email: open the repository's **Security** tab and
choose **Report a vulnerability**, or go straight to
<https://github.com/BorjaIP/medha/security/advisories/new>. The report stays visible only to
the maintainer and to you and it gives us a thread to coordinate the fix.

Include: what an attacker gains, the path that gets them there, the version
(`plugin/manifest.json`, or "skills only") and the smallest reproduction you have. A
sketch of a fix is welcome but not required.

If the Security tab is unavailable to you, open a public issue that says only
"I need a private channel for a security report" and nothing about the flaw; a private
thread will be opened from there.

## What is in scope

Medha runs on your machine and writes into your vault. These count:

- `scripts/*.sh`, `install.sh` — command injection, unsafe temp files, path handling that
  escapes the vault, writes outside the configured folders.
- `plugin/` — code that reads or writes beyond the note it is showing, or that sends
  anything off the machine.
- `skills/*/SKILL.md` — instructions that make an agent exfiltrate note contents, run
  unrequested commands, or write outside the vault.
- The note format itself, where a crafted `project.md` makes a reader or linter execute
  or leak something.

## What is out of scope

These are not defects in Medha: a model that ignores a skill step,
wrong content in a ledger you wrote, a compromised third-party agent or CLI and anything
that needs write access to your vault before the attack starts.

## Response window

Medha has one maintainer. Expect a first reply within 7 days and a verdict on whether it is
a vulnerability within 14 days. The fix date depends on severity and is agreed with you.

## Disclosure

Do not publish details before a fix ships. We will confirm the report, tell you whether we
consider it a vulnerability and agree with you on a date — the fix first, then the
advisory, with credit if you want it. If a fix is not possible in a reasonable window, we
will say so and take the report public with you rather than leave it hanging.

## Medha does not need your secrets

The ledger is a folder of Markdown notes, often inside a vault that an agent can read.
Nothing in Medha asks for tokens, passwords, keys or personal data and none of it belongs
in a note, a task description or a `**Trace:**` block. A trace points at evidence —
a commit, a branch, a command — it does not quote credentials. Do not paste secrets into
an issue, a pull request or a fixture either: a redacted shape of the data is always enough
to explain a bug.

If you find a secret already written into a note, treat it as compromised: rotate it, then
report the path that let it in.
