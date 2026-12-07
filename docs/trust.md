# Trust

[OpenSSF Scorecard](https://github.com/ossf/scorecard) rates a repository from 0 to 10 with
automated checks on how it is built and maintained. `.github/workflows/scorecard.yml` runs it
weekly on `main` and on pull requests that touch `.github/`. Only the weekly run publishes.

score:: unknown (not read)

Last attempt: 2026-12-07. The public API had no result for this repository.

## The five checks we care about

| Check | Why |
|---|---|
| Pinned-Dependencies | A moved tag would run new code in our workflows without a diff. |
| Token-Permissions | A compromised step can only do what its token allows. |
| Dangerous-Workflow | Untrusted pull request input must never reach a privileged run. |
| Branch-Protection | A release tag has to sit on `main`, so `main` needs a gate. |
| Security-Policy | A reporter needs a private path, written in [SECURITY.md](../SECURITY.md). |

## Reproduce the score locally

Use a read-only token: the container receives it.

```bash
docker run -e GITHUB_AUTH_TOKEN=… gcr.io/openssf/scorecard:stable --repo=github.com/BorjaIP/medha
```

## What the score does not prove

It cannot see whether the tests test anything. It does not read the code for flaws, check what
a skill tells an agent to do or confirm that a release behaves in a real vault. A high score
says the usual supply chain habits are in place, nothing more.
