# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this
project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]
- **A task whose driver opened a pull request is recorded as `pull-request`, not `red`.** `run.sh` asked
  `gh pr view --head <branch>`, a flag `gh` does not have, so the lookup came back empty every time and
  three green nights were logged red. Worktrees under `$OUT/wt` turn `core.fileMode` off now: on a vault
  on a Windows filesystem the driver's commit flipped the mode of every file and dragged
  `docs/review-contract.md` into a diff that had nothing to do with it.
- **The night loop hands `start` a body it accepts, and closes its round.** The run body carries
  `repo <path> · branch <name> · base <sha>` before the loop's own words, because `medha start` refuses
  a body that names neither, and `round-end` is given the KPI value it requires.
- **The night loop opens its own round and hands `start` arguments it accepts.** `run.sh` calls
  `medha loop round-start` before the first task and `round-end` after the last, so `loop check` no
  longer stops the night at a round that was never started. `medha start` is given its body through
  `--run` and a value for `--no-baseline` instead of a trailing positional, which clap had been
  reading as `--worktree` and refusing with exit 2.
- **The night loop runs when the project says, under the conditions it sets.** `loop.md` accepts
  `night: HH:MM-HH:MM`, `night-days`, `night-tasks` and `night-harness`, and an unreadable value is a
  contract error naming the line. `medha nightly due` exits 0 inside the window and 7 outside it or with
  none declared, `medha nightly status` prints the window, the next opening, the last digest and the lease,
  and `medha nightly timer` writes a systemd user timer that asks `due` before it runs `run.sh`. The
  conditions the loop cannot check yet are listed in `docs/nightly.md`.
- **The night loop obeys a refusal, holds a lease and keeps a night's work.** `integrations/night/run.sh`
  no longer runs `medha start ... || true`: a refusal (the review cap at exit 7, a blocked row, spent
  attempts) is written as `verdict: refused-<exit>`, the row is skipped and no driver starts. The run
  holds `<out>/night.lease` (pid, host, expiry) under the vault lock, and a second run exits 0 with
  `lease held by <pid>`. The brief names the task's worktree instead of the project checkout. A driver
  that exits non-zero leaves its dirty tree committed as `wip(<slug>): driver exited <rc>` and pushed,
  and no worktree with commits missing from the remote is removed.
- **The owner gate starts on a public repository.** GitHub blocks `pull_request_target` on public
  repositories unless an Actions event policy allows it, so `owner-merge.yml` ended `startup_failure`
  with no jobs and `owner_merge` never reported. It now runs on `pull_request`, still judging the diff
  with the base branch's script, and `merge_scope` stays green when it cannot read the diff: it holds
  the merge for the owner instead of turning red, so the hold never reads as work to fix.
- **A sensitive path or an oversized diff waits for the owner.** PR-Agent's fixed checks only capped
  the verdict at `needs_review`, which passes as `neutral`, so a workflow change merged unattended
  (#263). `.github/workflows/owner-merge.yml` runs `.github/scripts/owner-merge.sh` from the base
  branch and, when the diff touches PR-Agent's sensitive paths, the gate's script or the review
  contract, or exceeds the 2500-line cap, holds the required `owner_merge` check in the `owner-merge`
  environment until the owner approves it. A model-only `needs_review` still passes. `medha queue
  --land` refuses a check waiting on a person at once (`waits for its owner`, `owner` in
  `land.json`) instead of polling it, and the reviewer's wait step no longer waits on it.
- **An old `verify.md` is named when migration leaves it unverifiable.** `medha migrate` copies
  `verify.md` verbatim, so a project that predates `written-by:` could migrate, work all day and then
  fail every task in review with exit **18**, with nothing saying why. The migration report now
  prints one warning naming the copied file and `medha acceptance <project> --approve` when the file
  has a `command:` and neither a `written-by:` nor an `approved-sha256:` line; `medha verify` ends
  the same refusal with that command, and `medha lint` warns `unapproved-command`, without failing,
  on a command that is untrusted or only proposed. The migration writes no approval line and the
  copied bytes are the source's; no exit code is added.
- **Every boundary is a wall or a wish.** `loop.md` accepts repeated
  `boundary: <text> enforcement: <check|wish>` frontmatter lines. A check is one of the six the
  runner has (`touch`, `denied`, `receipt`, `baseline`, `verify`, `lock`) and means the runner holds
  the line; `wish` says nothing does, so it is a preference and not a rule. `medha loop` reads the
  lines, `medha loop contract` and `medha round --dry-run` print them, and `medha lint` prints
  `N enforced, M wish` per project with boundaries and fails a line whose enforcement is missing or
  outside the six, naming the line and the unknown check. No exit code is added.
- **The Budget line carries the equation a run already meters.** `medha exec` writes
  `spent <tokens> tokens, <calls> calls, <turns> turns, peak <tokens>, <seconds>s`, so the turns and
  the largest context one turn loaded, which `turns::` and `maxturn::` already meter, reach the
  receipt instead of being dropped. A stream that reports no usage leaves tokens, calls and peak
  `unknown`, never zero, and a round whose `**Budget:**` line says `unknown` is reported by
  `medha loop check` as `unknown/<cap>` and stops rather than summing a zero; no exit code is added.
- **A failed run says what it was actually optimizing for.** `medha exec --optimizing "<one line>"`
  records `**Optimizing:**` next to the failure when the command it launched exits non-zero or a
  budget stops it, verbatim and with no stamp, and the next run on that task prints the latest one as
  `optimizing: <line>` before it launches anything. A run without the flag writes no block, and
  `medha lint` warns, without failing, on a task with more than one run and no **Optimizing:** line;
  no exit code is added.
- **A project writes the taste its review is measured against.** `medha init` scaffolds
  `notes/taste.md` with five `want:` lines, five `never:` lines and one `bar:` sentence, the written
  shape beside `notes/anti-vision.md`; `medha lint` warns, without failing, when a list holds fewer
  than five lines or the bar is absent or shorter than a sentence, and `medha review` prints the bar
  before the verdict (`taste: none` when the project has no file). The reviewer reads the file as
  findings and never as a block, and the reading is a new crate module, `src/taste.rs`.
- **One declaration and one validator per contract.** `medha preflight` and `medha round` read the KPI
  from a body `- kpi::` line while `medha lint`, `medha loop` and `medha queue --weekly` read the
  frontmatter `kpi:`, so `preflight` could pass without the command ever running and a round could
  stamp a value the rest of the tooling did not see. Both now read `loop_contract::declare`, the body
  parser is gone, and the suites fail when the declared command exits non-zero or when a body-only
  `kpi::` line pretends to declare one.
- **The night loop names the base it cuts from and the driver that runs.** `integrations/night/run.sh`
  now reads the `base::<sha>` token from the task block: the worktree is added at that commit instead
  of `origin/main`, and the commit count behind the `no-commit` verdict is measured from it, while a
  task without the token still cuts from `origin/main` and a token that names no commit in the
  checkout is written down as `bad-base` and skipped. The first driver in `ORDER` is handed to
  `medha start` as `--harness` (`claude` written as `claude-code`), so the **Run:** line names the
  driver the loop launched rather than whatever the checkout detected; a driver that fails leaves a
  log line naming it, and `driver:` in the receipt names the fallback that actually ran.
- **The loop's `stop:` line runs under a cap.** `medha loop check` ran the `stop:` line of `loop.md`
  through `shell(line).output()`, which has no deadline, so a line that hung blocked the check — and
  `integrations/night/run.sh` calls it between tasks — for ever. The goal now goes through
  `run_with_timeout` like every other command `medha` starts, capped by `MEDHA_LOOP_TIMEOUT`
  seconds (300 by default; empty, `0` and unreadable values fall back to it) and read in a new
  `src/verbs/loop/stop_line.rs`. A line still running at the cap is killed and counts as the goal
  not being met, never as a refusal: `check` prints the stop the round has reached — `go` when no
  other condition holds — plus one stderr line naming the cap, and neither an exit code nor a row
  in `docs/guardrails.md` is added for it.
- **`medha review` refuses a receipt whose sha belongs to another pull request.** A row whose
  `**Trace:**` names `PR #N` had its `sha:` measured only against the branch, the base and the head,
  so the merge commit of a different pull request read as evidence for this task and the receipt
  stopped proving this one landed. The gate now asks `gh` for the named pull request's `state`,
  `mergeCommit` and `headRefOid` through the same call `medha queue` makes, accepts a sha that is its
  merge commit, its head or a commit the head still contains, and exits 6 naming the sha and the
  number otherwise; a row that names no pull request, and a `gh` that is absent or unauthenticated,
  leave the branch, base and stale-head rules deciding exactly as before.
- **A task says which tier may run it.** `model::haiku|sonnet|opus|top` on the task line is the
  most expensive model the task may be routed to, `model:` in the frontmatter of `loop.md` is the
  project default for the tasks that declare none, and a project that declares neither leaves every
  tier allowed. `medha start` compares the ceiling with `--tier` when it is passed and otherwise with
  the model of `--harness <type>:<model>`, refuses a run above it with exit 6 before writing
  anything, and lets `--escalate "<reason>"` overrule it only once the task carries two
  `**Rejected:**` lines: a tier is earned by two failed fixes on the one below. The **Run:** line
  records the pair as `· tier:sonnet>opus` (and `· escalate <reason>` when it was overruled), so the
  receipt says what the task allowed against what the run actually was, and `medha lint` rejects a
  tier it cannot read like any other cap.
- **Every project writes the bad outcome it is trying to avoid.** `medha init` scaffolds
  `notes/anti-vision.md`, three dated sentences in the shape `- YYYY-MM-DD · <the bad Tuesday>`
  naming the failure the project exists to avoid; `medha lint` warns, without failing, when a project
  folder has none and when the file is a slogan (fewer than three lines, one under six words, no
  date), and a project without the file stays valid. `medha review` prints the three sentences before
  the verdict and, when it refuses a task for a reason the file names, quotes that sentence on stderr;
  `medha queue --weekly` lists the projects whose anti-vision carries a sentence dated in the last
  seven days. The reading of the file is a new crate module, `src/anti_vision.rs`.
- **`medha review` judges a pass in the tree it ran in.** A receipt whose `sha:` belonged to the
  `checkout:` named on its **Run:** line was compared against the project's `repo:`, so a run made in
  a worktree read as stale and exited 6, and no agent could close its own row; the verdict now
  resolves the checkout with the same reader `medha verify` uses (`src/verbs/verify/checkout.rs`)
  and measures the pass against that path, while a task with no `checkout:` still falls back to
  `repo:`. A checkout that is missing, relative or not a work tree is refused by name instead of
  being judged somewhere else.
- **A receipt records the end of the run and survives the rebase.** `medha verify` writes `ended <ts>`
  into the **Run:** line right after the start and replaces it on every later verify, so a trial that
  was never marked done still has a duration and `medha bench report` prints hours for it instead of
  `-`. `medha queue --accept-merged` also reads a pull request cited on the **Trace:** line as a
  Markdown link or a `/pull/<n>` URL, not only as `PR #N`, so a receipt whose sha the rebase killed is
  proven through the pull request that landed it instead of being refused with exit 9.
- **The plugin suite parses a real vault, not only fixtures.** `tests/plugin-vault-test.js` sends
  every `<project>/project.md` under `$MEDHA_VAULT/medha/` through the plugin's parser and its view
  loader, prints the task count per project, and fails with the file's path when a project carries no
  frontmatter, is empty, or holds a task line the board would drop; an unset `MEDHA_VAULT` skips the
  vault half instead of failing, and the view pipeline is smoke-checked on every run. `tests/run.sh`
  runs the suite beside the other two.
- **The done command reads in five files.** `src/verbs/done.rs` had grown past the cap as one
  module; the `**Run:**` and `**Trace:**` token readers (`normalize_words`, `outcome_of`, `sha_of`,
  `hexes_of`) now live in `src/verbs/done/runline.rs`, the repository and staleness checks
  (`note_repo`, `on_main`, `has_origin_main`, `verdict_is_stale`) in `done/git.rs`, and the three
  actions in `done/close.rs`, `done/reopen.rs` and `done/release.rs`, while `run`, the ledger
  snapshot and the report stay in the root. The guardrail map reads a verb's module files alongside
  its root, so a signal that moves into a submodule is still counted. Behaviour is unchanged.
- **The migrate command reads in four files.** `src/verbs/migrate.rs` had grown past the cap as one
  module; the legacy `project.md` reader (`Task`, `Converter`, `convert` and `already_migrated`) now
  lives in `src/verbs/migrate/convert.rs`, the slug and the `#task` head in `migrate/slug.rs`, the
  `archive-legacy/` moves, the tree copy and the unsafe-apply refusals in `migrate/tree.rs`, while
  `run` and its report stay in the root. Behaviour is unchanged.
- **The review tests read in two files.** `tests/review-test.sh` had grown past the cap as one
  script; the merged-proof classes, `--accept-merged` and the digest groups now live in
  `tests/review-digest-test.sh`, while the board ordering, accept, back and the attempt history stay
  in the root. `tests/run.sh` runs the two suites in the same order. Every assertion unchanged.
- **The verify command reads in four files.** `src/verbs/verify.rs` had grown past the cap as one
  module; the tree it judges now lives in `src/verbs/verify/checkout.rs`, the changed files and the
  diff token in `verify/diff.rs`, the receipt appended to the **Run:** line in `verify/receipt.rs`,
  and the acceptance command's deadline and log in `verify/command.rs`, while `run` and its contract
  checks stay in the root. Behaviour is unchanged.
- **The exec command reads in three files.** `src/verbs/exec.rs` had grown past the cap as one
  module; the process watchdog (`Execution`, the log pump and the cap-killing loop) now lives in
  `src/verbs/exec/watch.rs`, the vault writes (`write_budget` and the re-locking close) in
  `src/verbs/exec/vault.rs`, and `run` with its budget-line parser stays in the root. Behaviour
  is unchanged.
- **The loop tests split by what they drive.** `tests/verbs/loop.rs` had grown past the cap as one
  flat suite; the contract validator now lives in `tests/verbs/loop/validation.rs`, the budget,
  stall and regression stops in `loop/stops.rs`, and the failing count a round-end derives from the
  suite in `loop/failing.rs`, while the fixtures and the round, kpi, plan and repository cases stay
  in the root. All eleven tests unchanged.
- **`medha start` reads in two files.** `src/verbs/start.rs` kept the transition and the
  acceptance baseline beside the command's own arguments; the command — targets, `--resume`,
  the questions and the receipt — now lives in `src/verbs/start/run.rs`, the baseline and its
  helpers in `src/verbs/start/baseline.rs`, and `verbs::start::run` re-exports both.
- **The plugin test suite reads in two files.** `tests/plugin-test.js` had grown past the cap as one flat list; the board-side cases (notes, cards, sorting, fact lines) now live in `tests/plugin-board-test.js`, both files draw the runner and fixtures from `tests/plugin-harness.js`, and `tests/run.sh` runs the two suites in the same order.
- **A finding nobody answered now blocks the close.** The gate read the verdict and nothing read the
  findings, and `neutral` passes branch protection, so a pull request could merge with findings no
  one had answered. `medha findings <project.md> <slug> --pr <N>` reads the review from the one
  persistent issue comment whose body carries the marker `review:` in `config.md` names
  (`pr-agent:review:full` by default) — or from `--body-file`, so a human's review or another
  agent's report takes the same path — and writes `.medha/findings-<N>.md`, one stable id per
  finding derived from its text. The agent answers each one in that file with `- [x] fixed by <sha>`
  or `- [x] refused: <one line>`; `medha done` exits **20**, naming the id and the text, while a
  finding is undecided or its answer is malformed.
- **The binary ships with the release the tag cuts.** `.github/workflows/release-cli.yml` triggers on
  the bare version tag (`0.5.6`), the one `release.yml` cuts and `install.sh` downloads from, instead
  of on `v*` — no release since 0.3.0 carried a `v`, so the workflow never ran,
  `releases/latest/download/SHA256SUMS` and `medha-x86_64-unknown-linux-gnu.tar.gz` answered 404 and
  `install.sh` could not install anything. The publish job now attaches its four assets to the
  release `release.yml` created (`--clobber`) and only creates one itself when it is missing, and a
  step runs the real `install.sh` against the freshly built archive from a `file://` base before
  publishing, and the windows job runs the real `install.ps1` the same way against its zip, so an
  asset either installer cannot consume never ships. `workflow_dispatch` takes a `tag`
  input to prove the pipeline against an existing tag without cutting a release.
- **A review task keeps its worktree while its pull request is open, even beside a done task.** A path
  named by both a `done` and a `review` task now runs the `gh` check instead of letting the done task
  erase it, and the three outcomes that decide a review tree — no open pull request, one open, a
  detached `HEAD` — are covered through a `gh` shim on the isolated `PATH`. A main checkout a run line
  names stays skipped even when an open task also names it, so the ordinary flow — one finished and one
  active task that both ran in the main checkout — exits 0 instead of refusing it.
- **Up to five questions before the first write.** A task carrying `**Before you start:**` is not
  claimed until `medha start --ask "<question>" --answer "<answer>"` has written at least one
  `**Question:**` line and every one has an answer. An unanswered question is still recorded and the
  start refuses with exit 3 and the count, before the status or the `**Run:**` line change; asking it
  again with an answer rewrites the line. `medha review` prints the Acceptance and each answer. A task
  without the block starts exactly as before.
- **One closed task becomes trials, and the trials are compared.** `medha bench clone <slug>
  --configs a,b --runs N --tag <tag>` copies a done task into backlog tasks tagged `bench::<tag>`,
  `variant::<config>` and `base::<sha>`, keeping its Title, Description and Acceptance byte for byte,
  so `start`, `verify`, `done` and `lint` keep working on a trial untouched; a source that is not
  done, has no acceptance, no `**Run:**` receipt or no `base` sha is refused with exit 4.
  `medha bench report [--tag <tag>]` groups the trials by the harness their `**Run:**` line names
  and prints one row per variant: median hours, share passed, median confidence, median diff size and
  how many needed more than one pull request, plus the spread and the tasks skipped for having no
  receipt. `lint` now reads the `harness <type>:<model>` spec `start --harness` writes and rejects a
  type outside the closed list, which `harness::unknown_in` answers for both forms. `docs/bench.md`
  states the definition, the pinned base, the report and the three limits: it is a correlation, `n`
  is small, and the model is the confounder.
- **The config file says what the binary reads.** `docs/configuration.md` lists the seven keys
  `src/config/` parses, and a unit test fails when the table and the parser disagree or a `land.*`
  default drifts. `repo:` (read by `medha preflight`, through a second frontmatter parser that needed
  the `---` fences) is now parsed with the rest and documented; `delivery:`, read by no code, is gone
  from the docs and the skills. The skills lose their `model: low|medium` hints, which named effort
  levels rather than models. The project `repo:` is documented as the absolute path the protocol and
  the skills match on.
- **No checksums, no install.** When a release has no `SHA256SUMS` yet (the plugin release published
  after the CLI one), `install.sh` stops with one sentence naming the tag it resolved and pointing at
  the releases page, instead of a bare `curl: (22)`. It already refused to install; now it says why.
  `tests/install-bin-test.sh` covers a release directory holding the archive and no checksums.
- **Every job a pull request runs is on one page, and the page is checked.** `docs/ci.md` maps each
  workflow to its trigger, its jobs, what each one refuses, how long it took on #175 and how to run
  the same thing locally, then lists the six required contexts and the settings no file in this
  repository holds. A job in `.github/workflows/` that the page does not name fails `suite`:
  `tests/docs-truth-test.sh` now reads both. `lint` joins the required contexts on `main`, so clippy
  and rustfmt block a merge instead of only reporting.
- **A run stops on turns, and on the turn that loads too much.** Two new fields on the task
  line: `turns::12` caps the model turns, counted from the harness stream one assistant message
  per turn and deduped by `message.id`, and `maxturn::120k` caps the tokens a single turn loads
  (`input_tokens` plus the cached prefix), so the turn is measured instead of the total. A turn
  past `turns::` stops the run with `stop turns · 13/12 · range 1-12`; a turn over `maxturn::`
  stops it with `stop turn-size · 2400/1000 · loaded by Read /repo/src/lib.rs`, naming the tool
  of the peak turn and dropping the suffix when that turn has none. Both are exit 8, both leave the task
  **blocked**, never `review`, and an unreadable cap is exit 4 with nothing launched. `medha lint`
  reports a `turns::` or `maxturn::` it cannot read. No new dependency: the caps come from the
  JSON the crate already parses.
- **A file may not grow past the cap, and a file without comments may not gain one.**
  `cargo xtask check-repo` walks every `.rs`, `.js`, `.py` and `.sh` in the tree and runs inside
  `suite`: 300 lines per code file, zero comment lines in a file that carried none, and
  `tests/repo-standards-baseline.tsv` pins what was already over either line, so the check can only
  move down and a `--write` that accepts growth is a diff somebody has to read. It is the same
  binary as `check-versions`, not a second toolchain: the string stripping, the documentation
  distinction (`///`, `//!`, `/**` and `/*!` are documentation and stay) and the walk are
  `src/repo_standards/`, with the fixtures in its own unit tests. The 120 non-documentation comment
  lines that `src/` carried are gone, so the baseline starts lower than the audit found. The `lint`
  job adds `cargo fmt --all --check` and
  `cargo clippy --all-targets --all-features -- -D warnings`, which nothing ran before, although
  `Cargo.toml` already denied `unwrap_used`, `expect_used` and `panic`.
- **A `Trace` proves itself, by sha or by PR number.** A `**Trace:**` line, or the `**Run:**` row,
  may cite `PR #N`, and `medha queue` resolves it with `gh pr view <N> --json state,mergeCommit`:
  every pull request here is squash-merged, so the branch's own commit is never an ancestor of
  `origin/main` and the number is the proof that survives the squash. `--accept-merged` closes a
  task whose PR is `MERGED` — its squash commit is an ancestor, or the commit is not in this clone at
  all — and the `closed` section of the queue reads `landed · PR #12` for a done task the same way.
  A row whose evidence disproves itself — a sha this clone has never seen, or a `gh` call that fails —
  is refused with exit 9, naming the sha, the PR and the fetch, instead of being closed on trust;
  work that is merely unmerged stays pending, as before. Before it classifies anything,
  `--accept-merged` runs `git fetch -q origin` once and exits 3 naming the repository when the fetch
  fails, because a verdict on stale refs is worse than no verdict.
- **A claim can be released without closing the task.** `medha done --release "<reason>"` moves a task in
  `status::in-progress` back to `status::backlog`, leaves a `**Note:** Released: <reason>`, logs a
  `released` event and leaves the `**Run:**` line alone, so a run that died no longer holds its task
  forever; the next `medha start` overwrites it. Any other status exits 4: from `review` the way back
  is `--reopen`.
- **The night loop asks the binary instead of reimplementing it.** `integrations/night/run.sh` keeps
  the loop and the receipts; the preflight, the driver order (`medha harness`), the worktree reaping
  (`medha cleanup`) and the pull request (`medha pr`, so the body is the repository template) are
  calls to the binary. The task records its tree with `medha start --worktree`, so `medha cleanup`
  can give it back, and the verified section carries the suite's own last lines because `medha pr`
  refuses a promise.
- **A run can say where it worked, and `medha cleanup` reaps it.** `medha start --worktree <path>`
  writes a `**Worktree:**` line under the run; a relative path or one with a newline is
  refused with exit 2, and without the flag nothing changes. `medha cleanup [--project <slug>] [--dry-run]` walks the done
  and review tasks of the vault, refuses any worktree whose `git status --porcelain` fails or is not empty,
  removes the clean linked ones with `git worktree remove --force`, never a checkout, and prunes
  the registration once at the end; one `removed <path>` or `refused <path>: <why>` line per path,
  exit 1 when something was refused, and `--dry-run` prints only the refusals. Every note is read
  before the first removal, so an unreadable one stops the run with nothing removed. `medha cleanup`
  reads `archived.md` beside `project.md`, so a task archived before the reaping still gives its
  worktree back. `medha lint` also warns `stale since <ts> with no
  outcome` for a run that started more than `STALE_AFTER_HOURS` ago (12, the threshold `medha
  status --check` uses) and never ended.
- **The harness order is one config line.** `medha harness` prints `name<TAB>order<TAB>installed`
  for `claude-code`, `hermes` and `codex`, in the order the `harnesses:` line of `config.md` sets
  (default `claude-code, hermes, codex`), with "installed" read from `PATH`. `medha harness set
  <names>` rewrites that one line, drops a duplicate of it and keeps every other byte of the file, and an
  unknown name exits 4 with the names the table knows.
- **A field below a blank line is still its task's.** A blank line used to close the task, so the
  `**Trace:**` under it vanished from the model and the board said `no PR in trace` of a row whose PR
  was open. A field with no task above it is now an error of `medha lint` instead of being dropped.
- **The board reads the ledger and nothing else.** An in-progress row whose `**Run:**` says
  `started YYYY-MM-DD HH:MM` shows `claimed 3.2h`, with a `stale` badge past 8 hours (the plugin's
  own constant), and a row whose Trace names `PR #169` shows `#169`. No CI state, draft flag or
  failing count: the markdown cannot know them. The board no longer reads `medha/.board.json`.
- **`medha status --check` writes the facts the board cannot read.** It regenerates
  `medha/.board.json`: the hours each open Run has been claimed (`stale` past 12, or
  `--stale-after HOURS`) and, for a task in review whose Trace names `#N`, the PR's state, draft flag
  and failing checks, from one `gh pr list` per project. A missing or failing `gh` is recorded as a
  reason, never fatal. A plain `medha status` still writes nothing. A child process whose output
  passes 64 KB no longer hangs until its timeout.
- **The board loop is a script with a test, because a loop outlives an agent turn.**
  `integrations/night/run.sh` takes the next task the board allows, preflights the drivers without
  spending a token, absorbs a pull request somebody else merged (`queue --accept-merged`), gives each
  task one worktree and one receipt carrying both exit codes, opens a pull request only after it
  re-runs both suites itself, and stops on an empty board, a cap, `MAX_FAILS` red tasks in a row or
  an `<out>/stop` file. A failed `medha ready` ends the night instead of reading as an empty board,
  and so does a slug outside `[a-z0-9-]+`. It never merges. `tests/night-loop-test.sh` drives it
  with stubs and proves the stop, the receipt and the missing merge; `docs/loop.md` says which half
  of the loop is Medha's (`ready`, `loop check`) and which is the harness's.
- **A done task moves aside instead of leaving the board.** `medha archive` copied the block into
  `logs/YYYY-MM.md` and deleted the task, so the board kept no sign that it had ever been done. The
  block now lands verbatim in the project's `archived.md` under `## <slug>`, `project.md` keeps a
  stub with its title, its run date and a `[[archived#<slug>]]` trace link — `medha lint` still sees
  a `done` task that carries a trace — and the month log keeps one `archived` bullet.
  `archived.md` and the bullet are written before `project.md`, so a crash duplicates and never
  loses; a slug already archived is skipped and said so.
- **A blocked or over-budget task is not claimed.** `medha start` refuses a task whose `blocked_by::`
  is not settled (exit 3) and one whose `budget::` attempts are spent (exit 8), the two refusals only
  the Python CLI had. `medha track` starts through the same code, so it refuses them too.
- **The binary is the only implementation.** The Python CLI and the 19 bash scripts are gone, and
  with them `harvest`, `probe`, `brief`, `layout` and `formats`, which only Python had.
- **A task in review offers the command that closes it.** The board's Command field printed
  `/medha-run task:<slug> project:<project>` for `backlog` and `in-progress` tasks and nothing for
  the rest, so the one moment a person copies something out of a card — a run waiting on their
  verdict — had no command at all. `runCommand` now answers `/medha-done <slug> project:<project>`
  for `review`, keeping the slug positional because `/medha-done` takes no `task:` prefix, and
  `blocked` and `done` still print nothing.
- **`medha nightly guard` is the launch check an overnight run was missing.** A night died because
  the executor peer was suspended while every check that read a file passed. The guard opens a TCP
  connection to the peer (`--peer`, else `MEDHA_PEER`, else `192.168.1.105:9990`, three seconds per
  address) and exits 1 with the OS reason when nothing answers; `--until HH:MM` prints the window,
  counted forward across midnight, and refuses with exit 6 under 30 minutes; `--retry SECONDS`
  waits for first contact instead of dying on an early launch. It creates nothing before it passes,
  so there is no half-made state for a retry. `docs/overnight.md` is the runbook: the three
  commands, the guard's failure modes, what the morning report must contain, and that the first
  night is fired by the owner.
- **A loop can be declared for a goal, and ends when the goal is met.** `stop:` is one shell line in
  `loop.md`'s frontmatter; `medha loop check` runs it at every check and exits **19** `goal` when it
  exits 0, so a round ends because the work it was declared for is done instead of because a clock
  or a budget ran out. The line is a condition, not a scheduler: whatever drives the rounds — a
  person, a harness, `/goal` — still decides how the work inside one happens, and Medha's part is
  that the condition is written down, checked every round and named in the receipt when it fires.
  `README.md` and `docs/concepts.md` also stop promising that an autonomous loop cannot sign itself
  off, which `confidence` and `land.threshold` made untrue; who signs is the project's policy, and
  the receipt is required either way.
- **One declaration and one validator per contract.** The loop's KPI is declared once, in the
  frontmatter of `loop.md` (`kpi: "<command> --direction <up|down|none>"`), and the only line a verb
  reads in the body is `- blind:: <sentence>`. `src/loop_contract.rs` owns both reads, the word count
  and the `kpi <value>` a round writes to `.medha/loop-log.md`, so `medha lint`, `medha preflight`,
  `medha queue --weekly` and `medha loop` no longer parse the file their own way: the `- kpi::`,
  `direction::` and `value::` fields leave the body, lint reports a missing `kpi:` in the frontmatter
  instead of "a KPI with no blind::", and `medha init` scaffolds the blind spot.
- **A start is a claim.** A second `medha start` on a task that is already `in-progress` exits 3 and
  writes nothing, where it used to succeed in silence and let two agents work the same task.
  `--resume` takes it over on purpose; a `done` task is still refused first.
- **The last pages stop naming scripts.** `docs/configuration.md`, `docs/harnesses.md`,
  `docs/protocol.md`, `docs/guardrails.md` and the `medha-run` skill describe every step as a verb of
  the `medha` binary on `PATH`, and say what a skill does when the binary lacks one: it names the verb
  and carries on. The script lookup order (`~/.config/medha/scripts/`, then the repository) is gone
  from the documents, and a log entry is timestamped by `medha log` rather than by "the script".
- **A closed task says whether it landed.** `medha queue` ends with a `closed` section where every
  closed agent task reads `landed`, `pending` or `unknown` beside the sha it names, decided by
  `on_main` — the check `done` already compares against. A task marked done with a sha nobody
  merged reads `pending` instead of looking like one that shipped, and a project with no
  `origin/main` reads `unknown` rather than guessing.
- **The task list scrolls inside its card.** `.medha-list` was already a dedicated div below
  `.medha-card-head`, but nothing bounded it, so a long board grew the card and a person scrolled the
  whole page to reach the next one. It now carries `max-height: min(60vh, 720px)`,
  `overflow-y: auto`, `overscroll-behavior: contain` and the theme's thin scrollbar, so the rows
  scroll and the tabs and the sort selector stay put. CSS only: no element, no JavaScript.
- **The skills install without `install.sh`.** That script was the only thing that copied the nine
  `SKILL.md` files into `~/.claude`, `~/.codex` and `~/.hermes`, so installing the skills required a
  checkout and a shell script that could drift from the binary. `medha init --skills <DIR>` writes
  `<DIR>/<skill>/SKILL.md` for the nine skills straight from `include_str!`, prints every path it
  wrote and refuses a directory that does not exist with exit 2. `install.sh` and its two suites
  (`install-test.sh`, `install-e2e.sh`) are gone, and the docs name the verb instead. What the
  script copied besides the skills — `scripts/*.sh`, `templates/Project.md` and the stable Obsidian
  plugin — has no replacement installer.
- **The required suite builds the binary and runs the harness against it.** `.github/workflows/tests.yml`
  gains a `rust` job: it installs Rust 1.90 with a minimal profile, `cargo build --release`, then runs
  `bash tests/run.sh` with `MEDHA_IMPL=rust` and `MEDHA_BIN` at `target/release/medha`, so the same
  harness that drives `scripts/` in the `suite` job also drives the binary. The job sits beside
  `suite`; which of the two `main` requires is still a branch protection setting, not a line here.
- **The Hermes plugin is nine skills and a manifest, with no Python in the way.** `hermes/` carried a
  second implementation of the ledger — seven MCP-ish tools in `__init__.py` and `board.py` — and a
  `plugin.yaml` that had to be kept in step with them. It now ships `hermes/plugin.json` (the nine
  skill paths under `skills/`, `tools: []`) and nothing else, so the binary is the only writer.
  Every action the tools offered is a `medha` command the skills already run: `medha list`,
  `medha ready`, `medha add`, `medha start`, `medha done`, `medha status`, and `medha queue` for
  the review queue's list, `--accept`, `--accept-merged` and `--back`. `install.sh` gains
  `--tool hermes`, which writes the nine `SKILL.md` files to `${HERMES_HOME:-~/.hermes}/skills`,
  joins `all` and is swept by `--uninstall`; it copies no Python. The tool-name assertions of the
  deleted `hermes/tests/test_tools.py` move to `tests/plugin-manifest-test.sh`: it parses the
  manifest, checks every declared skill path and its frontmatter, and fails if a tool is declared
  again. The suites that imported `hermes/board.py` now import the one Python copy that remains,
  `src/medha`.
- **`medha loop` is the round's contract, in the binary.** It reads the frontmatter of `loop.md`
  (an unknown or missing key is exit 4), counts rounds in `.medha/loop-log.md`, stamps and verifies
  a task's `## Proposal` (`**Plan:**`, exit 6) and `check` stops on the nine named conditions:
  `budget-tokens` 10, `budget-wall` 11, `budget-calls` 12, `budget-attempts` 13, `stall` 14,
  `regression` 15, `red-baseline` 16, `gate` 17, `goal` 19. It never writes `done`; `medha init`
  scaffolds the file and no run names `medha-loop.sh`.
- **`medha acceptance` prints the two halves a receipt has to agree on.** It reports the command
  `verify.md` declares, where it runs and the `**Baseline:**` the task recorded before the work, and
  exits 5 when the command written now is not the one the baseline ran. `start` and `verify` read
  the file through the same code, so a pass and a baseline cannot be about two different commands.
- **`medha migrate` turns an old project layout into one note.** `--dest <dir>` migrates a copy and
  never touches the source; `--apply` rewrites in place under the vault lock after the clean-tree
  check, refuses a git-ignored folder unless `--force-ignored`, moves legacy files to
  `archive-legacy/` and lints the result (exit 5 when lint fails).
- **`medha exec` enforces the budget outside the model.** `budget::` on the task line caps wall,
  tokens, calls and attempts; the runner kills the process group on a wall stop, reads tokens and
  calls from the command's JSON, sets `status::blocked`, exits 8 and never writes `review`. The
  attempts cap is refused before launch.
- **`medha pr` renders the repository template and checks its own body.** A non-conventional title,
  an empty section, an unticked box or a "verified" block with no evidence is exit 2; `--dry-run`
  prints the body without calling `gh`.
- **`budget::` is parsed once and shared by the verbs.** `src/budget.rs` owns the grammar, so
  `medha lint` rejects a malformed cap and `medha exec` enforces the same numbers; the port tests
  the wall, token, call and attempt stops rather than trusting a prompt.
- **Review demands the receipt the script demanded.** `medha review` refuses a task with no passing
  `outcome passed` in its last `**Run:**` (exit 6), a `review` without a `**Baseline:**` (exit 5),
  a pass that no longer matches the head of the project's `repo:` (exit 6) and a task outside
  `in-progress` (exit 4), while a waived baseline still passes. `medha lint` returns 1 when a
  `review`'s last receipt says `outcome failed`.
- **`medha-run` names the verbs, not the scripts.** The last two script names in the skill
  (`medha-exec.sh` and `medha-loop.sh`) are now `medha exec <slug> --project <project> --
  <command>` and `medha loop check`; the skill names no file, and `tests/skills-test.sh` asserts
  the commands it names.
- **A warning is not a failure.** `medha lint` exited 1 whenever it printed a warning, so a vault
  with 141 warnings and no error failed every gate that read the exit code; the three cases that
  tripped it were a skill with no frontmatter, one with frontmatter never closed, and one whose
  frontmatter carries no `description`. The exit code now says one thing — is there an error — and
  the JSON `ok` field follows the same rule. The human output gains a closing summary line when
  there is anything to report, `ok: 141 warning(s), 0 error(s)`; a clean board still prints nothing.
- **The `**Run:**` line carries the time the run started.** `medha start` with a body wrote that
  body verbatim, so the line read `agent lilith` and the age of the run could not be read
  anywhere. The line now leads with `started <YYYY-MM-DD HH:MM>` and the caller text follows
  after ` · `; a body that already begins with `started ` is left alone.
- **The tasks card can be ordered by priority, age or last activity.** The tab row gains a select
  — default, priority, newest, oldest, last activity, title — and the choice is kept in the view's
  settings beside the tab. No new field and no index: the line number is the creation order the
  vault already keeps, and the `Run:` block is the last activity.
- **The active-projects card counts the projects the table lists.** With a project selected it
  read `1 active, 4 paused` beside a table of five active rows: the count came from the filtered
  set and the paused half from every project. Both numbers now come from the full list.
- **The nine skills call the binary, not the scripts.** `medha-add`, `medha-archive`, `medha-daily`,
  `medha-done`, `medha-init`, `medha-note`, `medha-status`, `medha-track` and the trace/log/start/lint
  steps of `medha-run` no longer tell an agent to shell out to `scripts/medha-*.sh`: each step names
  one `medha` command — `init`, `add`, `list`, `ready`, `start`, `done`, `trace`, `log`, `status`,
  `index`, `lint`, `verify`, `note`, `archive`, `track`, `daily`. `medha-run` keeps the exec and loop
  scripts, because those verbs are not ported yet, and the six places where the binary is thinner
  than the prose carry a `<!-- binary: not yet -->` marker instead of a silent gap. `tests/skills-test.sh`
  follows the flip: it asserts the command each skill names and the rules that survived, not the
  retired script names. Because those commands now carry titles, note bodies and review comments, the
  five skills that interpolate free text state the quoting rule (one shell argument, single-quoted)
  and `tests/skills-test.sh` pins it.
- **An open `Run:` is in progress, whatever the status token says.** The board trusted the
  `status::` token alone, so a task whose writer had started a run but not yet flipped the token
  stayed `backlog` and sat in the wrong tab, and a token outside `review / in-progress / backlog /
  blocked / done` dropped the task out of every tab. A `Run:` with a start and no end now reads as
  `in-progress` when the token is `backlog` or not a status at all, and any other unknown token
  falls back to `backlog`.
- **`medha-run` stops teaching the flow.** 252 lines became 114: the three things Medha asks
  of any harness, the guard, the start/finish calls with their exit codes, the trace format and
  the traps. The four-harness matrix is one row per harness here and the wider table lives in
  `docs/harnesses.md`; the loop section, the batch table and the step-by-step narration are gone.
  TDD, ODD and the harness's own plan are the harness's business — Medha records what happened,
  it does not decide how.
- **The install commands are the ones that were run, in both harnesses.** Claude Code:
  `/plugin install medha --marketplace BorjaIP/medha`, verified — installed at user scope, nine
  skills in the cache. Codex 0.174 reads the same `.claude-plugin/marketplace.json`:
  `codex plugin marketplace add BorjaIP/medha` then `codex plugin add medha@medha`, verified —
  `codex plugin list` reports `medha@medha  installed, enabled  0.6.3`.
- **Medha installs into Claude Code and Codex as a plugin, with one command and nothing running.**
  `.claude-plugin/plugin.json` plus a marketplace entry for Claude Code, a root `plugin.json` (the
  agent-plugins schema) for Codex, and the nine `medha-*` skills shared by both. No MCP server, no
  background process: the skills find the plugin's own `scripts/` through `$CLAUDE_PLUGIN_ROOT` /
  `$PLUGIN_ROOT` and fall back to the old search path outside a plugin. `tests/plugin-manifest-test.sh`
  parses the three manifests, checks they agree, and fails a skill that never looks at the plugin root.

- **The loop has a contract, and the contract decides when it stops.** `scripts/medha-loop.sh`
  reads the frontmatter of `loop.md` (an unknown or missing key is exit **4**), counts rounds in
  `.medha/loop-log.md`, stamps and verifies a task's `## Proposal` (`**Plan:**`, exit **6**) and
  `check` stops on eight named conditions: `budget-tokens` 10, `budget-wall` 11, `budget-calls`
  12, `budget-attempts` 13, `stall` 14, `regression` 15, `red-baseline` 16, `gate` 17. It never
  writes `done`. `medha-init.sh` scaffolds `loop.md`; once a round exists, `medha-exec.sh`
  records every run's spend in the loop log and `medha-review.sh` and `medha-start.sh` record
  their refusals there.
  **Upgrading:** an existing `loop.md` with only `kpi::` lines keeps working for lint, preflight
  and `--weekly`; add the frontmatter before using `medha-loop.sh`.
- **The ledger needs no hook.** `scripts/medha-hook.sh` and the `install.sh --hooks` option are
  gone: an installer that writes to `.git/hooks` is code the user never agreed to run, and a
  commit refused because no task is in progress is a trap for anyone who commits outside the
  loop. A commit is claimed by the sha in a task's `**Trace:**`, which `medha-trace.sh finish`
  already writes. `medha-audit.sh` keeps reporting commits nobody claims, and the release
  checklist reads that report instead of gating on it.
- **The checks are recorded before the work starts.** On `backlog -> in-progress`,
  `medha-start.sh` runs the `command:` of `verify.md` and writes `**Baseline:** red|green` with
  exit code and sha (`skipped` when there is nothing to run or it passes 300s, `waived` with
  `--no-baseline "<reason>"`). `medha-review.sh --review` now exits **5** for a task with no
  baseline and **6** for a red one whose pass is on the same commit; `medha-lint` fails a
  `review` without it and warns for a `done` one.
  **Upgrading:** boards with tasks already in `review` now fail lint. Close them with
  `--accept`, or run `medha-start.sh <project.md> <slug> --no-baseline "<reason>"` (which
  returns the task to `in-progress`) and then `--review`, which still needs a passing receipt. `medha_start` and `medha start` do
  not write a baseline yet.
- **A task declares its budget and the runner enforces it.** `budget::80k,25m,3a,120c` on the
  task line (tokens, wall, attempts, tool calls) is validated by `medha-lint` and enforced by
  `scripts/medha-exec.sh <project.md> <slug> -- <command>`, which kills the command's process
  group, sets `status::blocked`, never `review`, and exits 8. Attempts are refused before
  launch, by the runner and by the board's `start_task()`.
- **A KPI must say what it makes invisible.** `loop.md` accepts
  `kpi:: <command> direction:: <up|down> blind:: <sentence>`, and `medha-lint` fails a KPI with no
  `blind::` or one under six words. `--weekly` prints every KPI beside its blind spot, with the
  recorded `value::` or `unknown`, and never runs the command itself.
- **Closing a task costs one lesson.** `medha-review.sh --accept` and `--accept-merged --yes` now
  require `--lesson "<what you would want to know next time>"` (exit 9 without it), append it dated
  and slugged to `notes/lessons.md` without ever rewriting an older block, and link it from the
  task's `**Trace:**`. `--weekly` prints the week's lessons and then `candidates for a rule:` with
  every older lesson no rule mentions.
- **A nightly round refuses to start on a broken environment.** `scripts/medha-preflight.sh` checks
  a clean tree, a green baseline, a readable config, a free lock, the executor host and the KPI
  command, stops at the first failure with exit 8 and writes the reason to
  `~/.local/state/medha/preflight.log`. A missing `host::` is a warning: turning it into an error
  would make every older project unrunnable.
- **The trust surface is measurable**: OpenSSF Scorecard runs weekly and on `.github/**` PRs,
  `SECURITY.md` names the private reporting path, and 16 actions are pinned by full SHA with a
  version comment. `docs/trust.md` records `score:: unknown (not read)` until someone reads it, and
  `tests/pins-test.sh` fails the suite if a pin loses its SHA.
- **A run that decides something leaves a note.** `skills/medha-run` step 6 replaces the old
  one-line "if you decided something, run /medha-note" with a rule: append a dated block to
  `notes/<topic>.md` (create if new, append if it exists), link it once, and write nothing when
  the run decided nothing. It also names what a durable note is not: a run log, a diff summary, a
  lesson.
- **A harvested transcript says what it is**: `untrusted: true`, a "Quoted material" blockquote
  above the content, and a `wrote <path>` line per file in the receipt. `medha-lint` warns when a
  task's `**Trace:**` points into `private/sessions/`, and `medha-verify.sh` exits 7 rather than
  stamp a verdict onto one, because a transcript is the accused, not the witness. `docs/protocol.md`
  §14 says it once, where the rules live.
- **`docs/protocol.md` §13 carries D9-D15** next to the mechanism that enforces each, and the
  README limits now state the single-host rule, that the worker can read the acceptance command,
  and that budgets live outside the model. A promise without a mechanism is what the section is
  there to prevent.
- **The review queue pushes back.** `scripts/medha-review.sh` derives how long each task has
  waited from its `**Run:**` line and marks it `[aging]` past 48 hours and `[aging] [stale]`
  past 7 days, without writing the age anywhere. `--digest [<project>]` prints a grouped
  summary (`1) failed/stale`, `2) already on main`, `3) needs eyes`, ten tasks at most, then
  `+N more`) and nothing at all, with exit 1, when the queue is empty. `scripts/medha-start.sh`,
  `medha start` and `board.start_task()` refuse to start an `owner::agent` task while the
  project has `review_wip_cap` tasks in review (frontmatter, default 5) with the new exit code
  7; `--override-wip "<reason>"` starts it and logs `override-wip: <slug> · <reason> · <date>`
  in the month log. A person's task is never capped.
- **Closing a batch costs seconds, and what is already on `main` closes itself when told to.**
  `scripts/medha-review.sh` classes every task in review at read time: `merged` (its sha is an
  ancestor of `origin/main`), `reversible` (a pass on the head that only touched docs and
  tests) or `inspect`. `--accept` takes several slugs under one lock and one rewrite, logs one
  `done` line per close and is idempotent: a closed slug prints `already done` and exits 0
  (it used to exit 4). `--accept-merged <project>` prints the merged tasks and closes them only
  with `--yes`. In `board.py`, `review_tasks()` returns the queue with `class` and `stale`,
  `accept()` takes a list, and `list_tasks(waiting_on="me")` returns every task in review
  whoever owns it. The Hermes plugin gains `medha_review`.
- **A verdict names the commit it judged.** `scripts/medha-verify.sh` stamps `sha:<short>` and
  `diff:+A/-D,Nf` (against `origin/main`, `+dirty` for uncommitted changes) beside the outcome,
  replacing them on every run; outside git it writes `sha:none` and exits as before.
  `scripts/medha-review.sh` compares that sha with the head of the project's `repo:` and prints
  `[stale]` instead of `passed` once the branch has moved; `--accept` refuses a stale or failed
  verdict with the new exit code 6 unless `--force` is given. A repository that is not on this
  machine is never called stale. `scripts/medha-init.sh` writes `verify.md` with the command
  commented out, and `scripts/medha-lint.sh` warns about a project in review without a
  `verify.md` and about a review `**Trace:**` that names nothing checkable, in both cases only
  when the project's `repo:` is a git repository on this machine.
- **`docs/integrations.md` has four rows that each name their commands**, including the generic
  one: OpenClaw (or any harness) gets the clone, the skill path and the three runtime scripts
  instead of "not verified" three times. The Hermes row lists all six tools, `medha_ready`
  included.
- **`medha-review.sh --review` is the gate**: in-progress to review only with `outcome passed` in
  the last `**Run:**`, exit 6 with the receipt quoted otherwise. And `medha-lint` returns 1 when a
  receipt says `outcome failed` and the task is in review: that is a contradiction, not a queue.
- **`medha-lint` reads `SKILL.md` too**: a skill's `description` is the trigger an agent loads it
  from, so a description with neither `Use when ...` nor a quoted phrase a person would say is
  warned per file. Warnings only, exit 0, and the project rules and the skill rules never leak
  into each other's files.
- **The README leads with the principle, not the board.** The hero now says what the product is
  for — a task does not close on the agent's word, the same way nobody is hired on one — and the
  why section names the three mechanisms that enforce it, each linking the script that does:
  `Medha-Task` with `medha-audit.sh`, the verdict from `medha-verify.sh` and `touch::` checked
  against the real diff. `hermes/plugin.yaml` opens with the same sentence.
- **`skills/medha-run`: one place that says what each harness brings and what Medha asks.** The
  table now has a row per harness with its parallelism, its worktrees, the flow it brings and its
  board access, then the same three requirements in every row. Cells that are the harness's
  decision say `your call` instead of describing something this repository never ran.
- **The receipt keeps a `**Rejected:**` line per refused round.** A review that sends work back
  now records `<attempt> · <what was proposed> · <why>`, `medha-start.sh` prints the list before
  the next attempt starts and `medha-lint` warns when a task has more than one `**Run:**` and
  nothing rejected: without it the third attempt is the first one again.
- **`medha brief <slug>`**: writes `<repo>/odd/tasks/<slug>.md` with what done means, the
  command that decides it, the context and where the board is, so a worker starts from one file
  instead of the vault. Regenerating is a no-op (no timestamps) and the grading command is quoted
  but never inlined. It refuses to invent `odd/` rather than creating a folder the layout does not
  own.
- **`harvest detect --root <dir>` no longer reads this machine's real stores.** A path template
  that names `%HERMES_HOME%`, `%CODEX_HOME%`, `%PI_HOME%` and friends was resolved from the
  ambient environment even when the caller had named a home, so `harvest-test.py` passed on a box
  with those variables unset and failed on one where `HERMES_HOME` pointed at a real database with
  227 sessions. With an explicit home the environment is no longer an answer.
- **An acceptance item has to name the command that decides it.** `medha-lint` now warns per
  item of a `review` task when the item names no command, with the slug and the item number:
  "the board shows the tasks" cannot fail, so it cannot pass either and a receipt that stamps
  `outcome passed` on it has verified nothing. The rule is a warning on purpose: a board written
  before it must not go red the day it lands. `docs/protocol.md` states it next to the field.
- **`blocked_by` accepts `external:<name>`**: a blocker that is a fact about the world rather
  than another task (a credential, a decision, a third party). Such a task never becomes `ready`,
  `medha start` refuses it with the reason, `medha status` prints
  `waiting on the world: «redacted:pypi-…» holds medha/«redacted:pypi-…» at backlog`,
  and lint no longer calls the name an unknown slug. Before this the only honest option was
  `status::blocked`, which said nothing about *why* and left the reason in prose.
- **`medha status` no longer fails a healthy vault.** `medha harvest` writes
  `medha/sessions/<harness>/` and `status` treated every folder under `medha/` as a project, so
  it reported `sessions: project folder without project.md` on a vault with nothing wrong. A
  folder is a project only when it holds a `project.md`; anything else is listed once under
  `not a project:` and a folder with `notes/` or `logs/` but no board is still an error. The
  report also carries `ok`, so the exit status finally follows the problems instead of always
  being 0.
- **The lock can no longer be taken twice or lost on the way in.** `mkdir` then four writes
  meant the lock directory existed before it named an owner: on a slow runner a second writer
  judged it abandoned, reclaimed it and the first read "lost the lock immediately after taking
  it". The lock is now a symlink to a directory that is already complete, created in one atomic
  step and the reclaim path no longer acts on a plain directory by accident: `ln -s` into an
  existing directory puts the link *inside* it, which made a stale lock look held forever. This
  is the red nightly of 2026-12-07 (`FAIL parallel: both writers exit 0 (got 0, 3)`), not a slow
  machine. Thirty-two concurrent copies of the lock suite, zero failures.
### Added

- **`scripts/medha-nightly.sh install <vault>`**: the vault runs the tip of `main` on purpose.
  It copies the three files of the `nightly` prerelease into `.obsidian/plugins/medha`, records the
  commit it came from and refuses a folder that is not a vault. `check` says what the vault has
  against what the nightly is. A bug is cheap to find on Tuesday, not in a release.
- **`docs/versions.md`**: the three rings — your vault on the nightly, CI on every push and pull
  request, a release only when someone decides the accumulated thing is a version.
- **`docs/guardrails.md`**: one table of every guardrail with its scope, enforcer, signal, override and blind spot, held to the code by `tests/guardrail-map-test.sh`.
- **`docs/delegation.md`**: who may read and write what, for the person, a delegated coding agent, the vault agent and Medha at runtime, with `.github/CODEOWNERS` routing review for every root path.

### Fixed

- **A failing suite now says why.** `tests/run.sh` printed the last twenty lines of a failing
  suite: on `lock-test.sh` those were the surviving `ok` lines and the count, with the four `FAIL`
  lines above the cut. The nightly went red on 2026-12-07 and the log named no failing assertion.
  Short suites print whole, long ones print head and tail with the elided count.
- **`lock-test.sh` no longer depends on the speed of the machine.** The parallel writers inherited
  the default ten second lock timeout, so a two-core runner turned a slow writer into "lost the
  lock". Sixty seconds by default, overridable.
- **`stall` counts failures instead of comparing slugs.** `round-end` records the failing count (`--failing <n>`, else the suite log), exit **14** fires when it is not below the count two rounds ago (above 0), and `medha-review.sh --digest` lists stopped rounds, stalls apart from spent budgets.


- **The reviewer's size cap was doing nothing, and it was in the wrong file.** PR-Agent classifies
  `pr_reviewer.max_changed_lines` as host-only and drops it from a repository settings file
  (`is_repo_host_only_key`), so the 2500 in `.pr_agent.toml` never applied and the cap stayed at the
  built-in 100: every pull request over 100 changed lines failed a deterministic check, which floors
  the verdict at `needs_review`. It is now `PR_REVIEWER__MAX_CHANGED_LINES: "2500"` in the workflow
  step, the file says why the key is absent, and `tests/docs-truth-test.sh` fails if it comes back
  there or leaves the workflow.
- **A `needs_review` verdict does not block; a required context that has not reported yet does.**
  `PR Agent - Review` publishes `neutral` for `needs_review`, and branch protection counts `neutral`
  as satisfied: #177 sat `blocked` with five green because the `pr_agent` job itself was still
  running, and merged unattended the moment it finished. The three pages that said otherwise were
  corrected the same day.
- **The reviewer now waits for the head's other checks**, because its `_ci_check` fails when it
  cannot be evaluated: reviewing a pending head capped the verdict at `needs_review` no matter what
  the diff looked like, so `no_concerns_found` was unreachable and the required check could never be
  satisfied by a clean pull request.
- **The tests carry no comments; the 53 the ratchet still counts are fixture text.** Every
  non-documentation comment line outside `src/` is gone from the 38 files the baseline named —
  608 to 53 — and 25 of those files leave the baseline entirely. Usage headers, section dividers,
  `# writer <slug> <title> <sleep>` helper signatures and the English blocks inside a `python3 -`
  heredoc went with them. What stays is what the ratchet cannot tell from a comment: a ledger task
  title, a `**Trace:**` line, a `## Tasks` heading, or a YAML key written into a temporary vault.
  `plugin/main.js` keeps none: the one assertion that grepped a comment now checks the `catch` that
  skips a broken note.
- **A `#` inside a shell heredoc is fixture text, not a comment.** `cargo xtask check-repo` read every
  heredoc body line by line and counted the markdown headings and ledger task lines the suites write
  into a temporary vault, so the ratchet froze counts those files did not owe. The shell reader now
  opens on `<<EOF`, `<<'EOF'`, `<<"EOF"` and `<<-EOF`, closes on the delimiter line, and skips the body
  (the opening line still counts when it carries a real `#`); `tests/repo-standards-baseline.tsv` goes
  49 to 42 entries and no frozen file is left reading higher.
- **`track` resolves its project in a module of its own.** `infer_project` and `default_run` — the
  `repo:` toplevel match and the `started · repo · branch` Run line — move to
  `src/verbs/track/project.rs`, so `src/verbs/track.rs` reads 254 lines and leaves the baseline's
  42 entries.
- **`round` keeps its git plumbing in a module of its own.** `git`, `ref_exists`, `merge` and
  `checkout` — the last line a failed git command reports, the ref lookup, and the round branch the
  verb cuts from `origin/main` and merges into — move to `src/verbs/round/git.rs`, so
  `src/verbs/round.rs` reads 264 lines and leaves the baseline's 41 entries.
- **The `track` tests split by what they decide.** The three cases that pick the task a run lands
  on — slug or title match, already running, and the blocked and done slugs — move to
  `tests/verbs/track/resolve.rs`, so `tests/verbs/track.rs` reads 228 lines and leaves the
  baseline's 40 entries.
- **The `preflight` refusals live in a module of their own.** The six cases where a check stops the
  verb — a dirty tree, a red baseline, a wrong host, a held lock, a repository no project claims, a
  config without a vault — move to `tests/verbs/preflight/refusals.rs`, so `tests/verbs/preflight.rs`
  reads 178 lines and leaves the baseline's 39 entries; the passing cases drop the two comments
  they carried.
- **The log nodes leave the span table's file.** `LogEventLine`, `ArchivedLogSection` and `LogEntry`
  move to `src/ledger/model/log.rs` and stay re-exported from `crate::ledger::model`, so
  `src/ledger/model.rs` reads 295 lines and leaves the baseline's 38 entries.
- **The nightly release readers leave the verb.** `curl`, `release_name`, `nightly_name`,
  `short_sha`, `manifest_version` and `check_asset` move to `src/verbs/nightly/release.rs`, with
  `medha nightly check` beside them; `src/verbs/nightly.rs` reads 269 lines and leaves the
  baseline of 37 entries.
- **The atomic writer keeps its failure cases in their own test module.**
  `permission_denied_on_readonly_dir_leaves_original_intact`, `invalid_paths_map_to_exit_2` and
  `windows_sharing_violation_retry_backoff_helper` move to `tests/atomic/errors.rs`, declared by
  `tests/atomic/main.rs`; the seven comments the file carried are gone and `tests/atomic.rs` reads
  214 lines, leaving the baseline at 35 entries.
- **The kill-mid-write test leaves the failpoint suite.**
  `kill_process_mid_write_leaves_original_intact_and_next_write_sweeps_orphan`, its child helper
  and the `ChildGuard` and `temp_name_pid` helpers move to
  `tests/atomic_failpoints/kill_mid_write.rs`, declared by `tests/atomic_failpoints/main.rs`; the ten
  comments the file carried are gone and `tests/atomic_failpoints.rs` reads 234 lines as a module
  root, leaving the baseline at 34 entries.

- **SHA-256 leaves the lock file name.** The fixed-point tables, `sha256`, `sha256_hex` and
  `sha256_hex_32`, with their two unit tests, move to `src/lock/hash/sha256.rs`, re-exported from
  `src/lock/hash.rs` so `lock::sha256_hex` and `lock::sha256_hex_32` keep resolving; vault root
  resolution, the Windows spelling and the `cksum` lock name stay, and the module root reads 195
  lines, leaving the baseline at 33 entries.

- **The `log event` action leaves the verb file.** `EVENTS`, `Prepared`, `clean_text`,
  `prepare_event`, `append_event_locked` and the action that drives them move to
  `src/verbs/log/event.rs`, re-exported from `src/verbs/log.rs` so `verbs::log::prepare_event` and
  the rest keep resolving; the archive half, which carries the refusals, stays, and the module root
  reads 184 lines, leaving the baseline at 32 entries.

- **The exit-code contract splits by clause.** The table tests and the constants move to
  `tests/exit_codes/codes.rs`, the failure envelope to `tests/exit_codes/envelope.rs`, the clock
  resolution to `tests/exit_codes/clock_resolution.rs`, `--version` to `tests/exit_codes/version.rs`,
  the config path to `tests/exit_codes/paths.rs` and its binary call to
  `tests/exit_codes/paths_binary.rs`, all declared by `tests/exit_codes/main.rs` with the binary
  helpers in `tests/exit_codes/support.rs`; the eight comments the file carried are gone and the
  baseline drops to 31 entries.

- **The verify suite splits by fixture.** The receipt half — the `sha:`/`diff:` line the Run stanza
  carries, its `+dirty` marker, the `HEAD~1` fallback, the non-git case, the `init` template and the
  lint warnings around `verify.md` — moves to `tests/verify-receipt-test.sh`, called from
  `tests/run.sh` right after `tests/verify-test.sh`; all 50 checks stay, the expected `init` template
  is now built with `printf` so a quoted multi-line string is not read as a comment, and the baseline
  drops to 30 entries.
- **The preflight checks split by what they prove.** `tree_clean`, `baseline`,
  `config_readable`, `lock_free`, `failed_round`, `machine`, `forge_warning` and `run_command` move
  to `src/verbs/preflight/checks.rs`, and the vault lookup (`project_for`, `last_segment`) to
  `src/verbs/preflight/project.rs`, so `src/verbs/preflight.rs` reads 392 → 248 lines; the
  `exit::BUDGET` verdict stays in the module root, where the guardrail map reads it, and the
  baseline drops to 28 entries.

- **The `pr` verb's tests split by scenario.** The dry-run rendering, the refusals and the `gh`
  hand-off are three modules under `tests/verbs/pr/` — `render.rs`, `create.rs` and `check.rs`
  behind `mod.rs` — so `tests/verbs/main.rs` still says `mod pr;`, all 14 tests stay, and the
  baseline drops to 28 entries.

- **The `pr` verb splits by what it judges.** The template shaping (`block`, `is_fence`, `Skip` and
  `render`) moves to `src/verbs/pr/render.rs`, the body parser and `check_body` to
  `src/verbs/pr/check.rs`, the three section files and the temp body to `src/verbs/pr/sections.rs`, and
  the Conventional Commit title to `src/verbs/pr/title.rs`, so `src/verbs/pr.rs` reads 420 -> 145 lines.
  `verbs::pr::check_body` still resolves through a `pub use`, the `Contract` for a drifted template stays
  in the module root where the guardrail map reads it, all 14 tests stay unchanged and the baseline drops
  to 27 entries.

- **The `verify` tests split by scenario.** `tests/verbs/verify.rs` becomes `tests/verbs/verify/`,
  one module per scenario — the receipt of a run (`run.rs`), the refusals and their exit codes
  (`refusals.rs`), the byte-stability case (`bytes.rs`) and the checkout boundary (`checkout.rs`) —
  with `RUNNING`, `board`, `verify` and `running` shared in `mod.rs`, so `tests/verbs/main.rs` still
  says `mod verify;`, all 12 tests stay unchanged and the baseline drops to 25 entries.

- **The `loop` verb's budget, stall and digest tests leave one file.** `tests/loop-test.sh` splits
  by fixture group into `tests/loop-budget-test.sh` — the four budgets, the stall cases, the digest
  and the `--kpi` precedence — while the round, stop, plan and scaffold cases stay, so both files
  read under the cap, every test survives unchanged, `tests/run.sh` calls the new suite and the
  baseline drops to 26 entries.

- **The `lint` tests split by what they check.** The dependency pass had already left, and the rest
  of `tests/verbs/lint.rs` now follows: the board, tag, JSON and usage cases stay with the `lint`
  helper, while the frontmatter of `project.md`, the missing `notes/` warning and the `loop.md` kpi
  and blind-spot rule move to `tests/verbs/lint/frontmatter.rs`, and the trace, outcome, worktree and
  stale-run receipts move to `tests/verbs/lint/receipts.rs`, so `mod lint;` still resolves, all 15
  tests stay unchanged and the baseline drops to 24 entries.

- **The lock tests split by what drives them.** `tests/lock.rs` held both the library cases and the
  long-lived holders: the scratch fixtures and the thread, shape, stale, reclaim and half-acquire
  cases stay, while `reentrancy_in_a_thread_and_in_a_child_process` and the SIGINT case move to
  `tests/lock/process.rs`, and the `lock path` scoping, the `--wait` precedence and the seven exit
  codes move to `tests/lock/cli.rs`, so the nine tests stay unchanged and the baseline drops to 23
  entries.

- **The vault lock splits by what it holds.** `src/lock/acquire.rs` becomes `src/lock/acquire/`: the
  in-process table that makes the lock re-entrant for its owning thread moves to `table.rs`, the
  directory protocol — the `pid` / `started` / `owner` files, the sibling names and the reclaim of a
  stale lock — to `dir.rs`, and the `medha lock run` child that inherits the claim to `child.rs`,
  while `mod.rs` keeps the options, the guard and the acquire loop, so `lock::acquire_with` and
  `lock::run_under_lock` still resolve through the same `pub use`, every test stays unchanged and the
  baseline drops to 22 entries.

## [0.6.3] - 2026-12-07

### Added

- **`scripts/medha-audit.sh`: the ledger checks itself against the commits.** For every commit
  in a range it wants a `Medha-Task: <slug>` trailer or that sha in a task's `**Trace:**` and
  reports the ones that have neither. `--strict` exits 1, so a release checklist can refuse.
  It reports and does not repair: a task written after the fact by the process that forgot it is
  not evidence.
- **`scripts/medha-hook.sh install <repo>`: the commit-msg hook.** It finds the project whose
  `repo:` matches the checkout, appends `Medha-Task: <slug>` for the task in progress and
  refuses the commit when there is none (`MEDHA_HOOK_ALLOW=1` gets through). Six merges went by
  with two of them recorded nowhere, because editing the note by hand was faster than calling the
  tool; a gate that depends on remembering is not a gate.
- The protocol now documents both and the cost fields (`tokens`, `wall`, `calls`) as an
  extension point that nothing writes yet: a field the writer cannot observe is worse than none.
- The audit only credits two places: a `**Trace:**` line and the archived block in `logs/`, where
  a task goes when it is done. Any other hex in a note (a build id in prose) is not a receipt.
  Without the `logs/` half the release checklist would turn red the first time the ledger was
  tidied.
- `MEDHA_HOOK_ALLOW=0` reads as off. Any non-empty value used to open the gate, which is how an
  escape hatch quietly becomes the rule.
- `medha-hook.sh` writes to `git rev-parse --git-path hooks`, so a worktree gets a hook that runs
  instead of a path that silently does not exist.
- `install.sh --hooks <repo>`: the hook is opt-in and never arrives with a plain install, since a
  hook that shows up because you installed some skills is code you did not agree to run. It lives
  in `.git/hooks`, so it is not versioned and not synced; a worktree shares it, a clone does not.
- A `**Trace:**` line may carry wikilinks (`[[pr-29-ledger-audit]]`) and the shape this project
  uses is one note per pull request under `notes/` with the URL, the commit and what changed.
  Obsidian puts task and note in the same graph and the parser needs nothing new: it is text on
  the line where the receipt already lives.
- `tests/audit-test.sh`: thirteen checks, including a sha in a Note that must not count, an
  archived task that must, the flag set to 0 and a worktree.

## [0.6.2] - 2026-12-07

### Added

- **`touch::` on the task line: the files the work may change.** When a task declares it, the
  verification runner lists what actually changed (`git diff --name-only HEAD` plus untracked
  files) and refuses `outcome passed` when a path falls outside the list, naming the paths in the
  receipt: `· boundary: tests/run.sh`. A task without `touch::` behaves as before and `touch::`
  in a project with no repository is an error instead of an unchecked pass.
  It is not a permission system (Markdown has none); it is the difference between a change that
  is visible in the verdict and one hidden in a diff nobody opened.
- Shell globs are matched with pathname expansion switched off: without that, `touch::src/**` is
  silently rewritten to the files in the current directory that match it and the boundary
  widens to whatever happens to be there. Found by the test that puts a `src/` in the working
  directory.
- Three checks in `tests/verify-test.sh`: a change inside the boundary passes, a change outside
  fails and names the file and the refusal quotes the boundary.

## [0.6.1] - 2026-12-07

### Added

- **`scripts/medha-review.sh`, the morning queue.** Every task in `review`, with the verdict and
  the evidence already written on it, ordered by what it costs to ignore: a failed verdict first,
  then the ones with no verdict (they cannot settle anything they block), then the passes. The
  human gate did not disappear with agentic loops, it moved and it grew; this is the half of the
  loop nobody else optimises.
- `--accept <project> <slug>` closes a task (status and checkbox together) and **refuses when the
  task has no `**Trace:**`**, because a box ticked on nothing is how a ledger starts lying.
- `--back <project> <slug> <reason>` returns it to `in-progress` and records the reason on the
  `**Run:**`, so the next session reads why it came back instead of guessing.
- `tests/review-test.sh`: the ordering, the per-project filter, accept, the refusal without a
  trace, back with its reason, a task that is not in review, a short slug that must not close a
  longer one and two accepts racing.

## [0.6.0] - 2026-12-07

### Added

- **Verification that the agent cannot fake.** `scripts/medha-verify.sh <project.md> <slug>` runs
  the acceptance command written in `medha/<project>/verify.md` and stamps
  `outcome passed` or `outcome failed` in the task's `**Run:**`. The command is a file, not an
  argument: an agent can ask for verification and cannot choose what verification means. The
  output is kept in `.verify/<slug>.log` and its sha256 goes in the printed receipt, so a pass
  can be re-checked instead of trusted.
- The verdict is what settles the graph. Until now `outcome passed` was read by the dependency
  rule and written by nothing, so a `blocked_by` chain could never advance past its first
  review and an unattended night stopped after one wave.
- `medha-lint.sh` warns when a `review` task that something is blocked by has no verdict: that
  is the exact shape of the deadlock, said before it happens.
- `tests/verify-test.sh`: pass, fail, backlog, done, unknown slug, missing `verify.md`, a second
  argument refused, the verdict replaced instead of duplicated, two verifications at once and
  the lint warning appearing and then disappearing after a pass.

## [0.5.6] - 2026-12-06

### Added

- **`uvx medha`**: the ledger as a Python package, so one command works on Windows, macOS and
  Linux without curl, without WSL and without cloning. `medha init`, `list`, `ready`, `add`,
  `start`, `done` and `status` call the same `board.py` the Hermes plugin loads.
- Two tests: one fails if `src/medha/board.py` and `hermes/board.py` ever differ by a byte,
  the other drives a whole task round-trip through the installed entry point in a throwaway
  vault. `init` writes `~/.config/medha/config.md` on first run, because that file is what
  allows the vault path in the first place.
- `.github/workflows/pypi.yml` publishes from the same tag that carries the plugin assets, using
  PyPI trusted publishing: no token in the repository and no way for the package and the plugin
  to be built from different commits.

## [0.5.5] - 2026-12-06

### Fixed

- **`medha_ready` is callable.** The tool had a handler, an entry in `provides_tools`, a row in
  `hermes/README.md` and a line in `__all__`, but no schema in the registration table, so
  `register()` never exposed it and an agent could not ask which task to pick up. It shipped
  that way in 0.5.0 and the unit suite could not see it because the test asserted the five tools
  it already knew about. The test now compares `provides_tools` against the registration table
  and against the handlers, so a tool that is named but not registered fails the build.

## [0.5.4] - 2026-12-06

### Fixed

- **The lock no longer steals itself from a writer that is still taking it.** Between `mkdir` and
  the moment the `pid` file lands, a lock looks ownerless to everyone else. Another writer could
  judge it stale and move it aside, both writers lost and the test that runs two writers at once
  went red on slow CI runners with `lost the lock immediately after taking it` followed by
  `lock timed out after 10s`. The reclaim path now waits a **two second grace**
  (`MEDHA_LOCK_GRACE_SECONDS`) before calling an ownerless lock abandoned and a lock whose owner
  pid is gone is reclaimed after that grace instead of after five minutes — a crashed writer no
  longer blocks the next one for the rest of its timeout. The Python writer in `hermes/board.py`
  follows the same rule, so the shell and the plugin cannot disagree.
- Tests: the orphan case now covers a five second old lock (not only a 400 second old one) and a
  new case holds a half-taken lock to prove a second writer waits instead of stealing it. 32
  concurrent runs of the lock suite, zero failures, zero `lost the lock` messages.

## [0.5.3] - 2026-12-05

### Fixed

- **The Copy button no longer sits on top of the command.** The input and the button in a task's
  `Command` field had no layout of their own, so the input's default full width ran underneath the
  button. They are a flex row now: the input shrinks, the button keeps its width and below 460px
  the button drops to its own line. **Open in note** and **Delete task** got the spacing they were
  missing.

## [0.5.2] - 2026-12-05

### Fixed

- **The board reads its notes again.** `vault.read()` takes a `TFile`; handing it a path string makes
  a current build dereference `file.path` and throw `Cannot read properties of undefined (reading
  'startsWith')`, which is the error the 0.5.1 banner finally showed for every project. `walk()` now
  collects the file objects and reads through `cachedRead`, with `read` as the fallback for a build
  that only knows paths.
- A source-level test fails if a path string is handed to the reader again.

## [0.5.1] - 2026-12-05

### Fixed

- **The board no longer fails to an empty pane.** An exception while reading the vault or building the
  view used to leave a blank tab with nothing to look at, which is indistinguishable from a vault with
  no projects. The view now catches it, prints the message and the `main.js` line, offers **Try again**
  and logs the error to the console.
- **One unreadable project does not hide the others.** `loadProjects` reads each `project.md` in its own
  `try`, names the file that failed and keeps the rest of the board.

### Added

- **`/medha-track`**, the ninth skill: at the start of a session the agent asks the board what is open,
  matches the work to an existing task, creates it when it is missing and records the follow-ups it
  finds on the way. The rule is one line: if it is worth doing, it is worth being a line in the ledger.
- `describeError` is exported and tested, so the message the banner shows is covered.

## [0.5.0] - 2026-12-05

### Added

- **`blocked_by::a,b` on the task line.** A task starts only when its blockers are settled and the
  dependency graph survives an unattended night: settled means `done`, or `review` with a passing receipt
  (`outcome passed`). Requiring `done` alone would deadlock the graph, because nothing is closed while no
  human is awake; accepting a bare `review` would let unverified work unblock its children.
- **`medha_ready`**, the sixth Hermes tool: the tasks an agent may start now, in priority order. An agent
  asks what is ready instead of picking a task by eye.
- **`milestone::`** as an optional token, so tasks can be grouped before the loop exists.
- **Lint checks for the graph**: a `blocked_by` that names no task in the project, a task blocked by
  itself and a cycle are errors. `tests/dependencies-test.sh` covers the four cases and the derived state.

### Changed

- `medha_start` refuses a waiting task and names the blockers in the message, the same way it refuses an
  unknown slug.
- `docs/protocol.md` documents the field, the derived states and the settling rule; the README and the
  Hermes README list the sixth tool.

## [0.4.11] - 2026-12-05

### Security

- A symlink **inside** the vault no longer carries a write outside it. The allowlist resolved the vault
  root but trusted everything below: `<vault>/medha` or `<vault>/medha/<project>` pointing elsewhere let
  `medha_add` write into that folder. Each `project.md` is resolved and dropped unless it lands inside the
  resolved vault. Covered by `tests/hardening-test.sh`.
- `medha-log.sh` folded a newline in the event text into a line of its own, so a text argument could forge
  a `- <date> · done · <slug>` entry that the health report reads back. Control characters and newlines are
  stripped now.
- Reclaiming a stale lock no longer follows a symlink and no longer deletes a lock it did not inspect: the
  pid is re-read after the rename and the directory is put back when it is not the one that was checked.
- A NUL byte in a `vault` argument and a hand-written date in a log are plain errors instead of a traceback
  out of the tool handler.

### Fixed

- `medha-start.sh` takes the write lock, as the skill documented and as every other writer does. It used two
  `sed -i` rewrites with nothing protecting them, so a concurrent `medha_add` or `medha_done` was lost.
- An agent write no longer turns `project.md` from `0664` into `0600`: the temporary file takes the mode of
  the note before the rename, so a vault shared with a group keeps working.
- `install.sh --obsidian` validates the vault before writing anything. A bad path used to leave the skills,
  scripts and templates installed and then fail.
- `install.sh --uninstall` with no `--tool` removes both trees; it defaulted to `claude` and left the codex
  skills behind after a `--tool all` install.
- `install.sh` installs `SKILL.md` with `0644` instead of inheriting the umask and reads `vault:` from the
  config with quotes and CRLF stripped.
- `medha_list` and friends report a malformed `repo`/`vault` as an error instead of raising.

### Changed

- The lock claim is now precise: a Hermes tool call and a shell script exclude each other; the Obsidian plugin
  writes through Obsidian's own file API and does not take that lock.
- `tests/run.sh` checks the version on all three manifests and that `versions.json` has an entry for it and it
  runs `hermes/tests/test_tools.py`, which nothing was running.
- The release workflow compares the tag against `manifest.json` and `hermes/plugin.yaml` as well and the tests
  workflow asks for `contents: read`. A `dependabot.yml` keeps the actions current.

## [0.4.10] - 2026-12-03

### Security

- The `vault=<path>` argument is confined to the configured vault and to the paths the owner
  lists under `vaults:` in `~/.config/medha/config.md`. Before, any existing directory was
  accepted, so a tool the model drives could be pointed at a folder that is not the user's
  vault and asked to write `medha/*/project.md` notes there (reported in review by @teknium1).
  Symlinks are resolved before the comparison.
- `medha_list` declared `vault` twice in its parameter schema; the duplicate is gone.

### Fixed

- `tests/lock-cross-test.sh` waited a fixed 0.3 s for the background holder to take the lock. On a
  loaded runner the holder had not taken it yet, the plugin acquired the lock it was supposed to be
  denied and the suite failed for a reason that had nothing to do with the lock. It now polls for
  the lock file and gives up with its own message after 20 s.

No change to `main.js` or to any tool. 0.4.9 was released with that test flaking: same code,
green on the release job and red on the tests job, minutes apart.

## [0.4.9] - 2026-12-03

### Changed

- The README opens with the hero illustration instead of the logo. The catalog image is the same
  artwork without the wordmark, because the marketplace page prints the name and the sentence over
  the left of the picture and type inside type collides.
- One line describes the product everywhere: **A task board any agent can sign.** Obsidian is the
  tool these notes live in, not a requirement: the vault is plain Markdown and any agent or editor
  reads it.
- No comma before "and" anywhere in the prose.

## [0.4.8] - 2026-12-02

### Fixed

- `install.sh --uninstall` no longer does a recursive delete of a glob under `$HOME`. The install
  scanner reads that shape as a critical finding and refuses the plugin, with `--force` unable to
  override it, so installing straight from GitHub was blocked for everyone. Files are removed, then
  the empty directories: same result and the scanner now returns `safe`.

## [0.4.7] - 2026-12-02

### Changed

- The catalog hero is the board itself, at 1200x600, instead of a poster with the name on it:
  the page is a marketplace listing and a listing shows the product.

## [0.4.6] - 2026-12-02

### Added

- `docs/images/banner.png`, the 2:1 hero the Hermes catalog shows on the plugin page and the
  pin the page reads it from.

## [0.4.5] - 2026-12-02

### Changed

- The Hermes plugin manifest (`hermes/plugin.yaml`) caught up with the release: it said
  `0.3.0` and `requires_hermes >=0.21` while the tools had moved on. Its description now names
  the `vault=<path>` argument and states plainly which folder the plugin touches.

## [0.4.4] - 2026-12-02

### Changed

- The board walks its own folder instead of the vault: `loadProjects()` called
  `vault.getMarkdownFiles()`, which hands the plugin every path in the vault and then kept
  the handful under `medha/`. It now reads `medha/` and nothing outside it, which is both
  narrower and faster. A test fails if the plugin ever asks for the whole vault again.
- Releases carry GitHub artifact attestations, so the origin of `main.js` and `styles.css`
  can be verified against the workflow and commit that produced them.

## [0.4.3] - 2026-12-02

### Changed

- The description ends with a full stop, which is the last thing the directory's automated
  review asks for. Same plugin, same behaviour.

## [0.4.2] - 2026-12-02

### Fixed

- The manifest description now says what the plugin does: `A task board for your project
  notes, kept as plain Markdown in your vault and readable from any editor`. The 0.4.1
  sentence leaned on "the app", which asks the reader to guess which app — a guess that is
  never in doubt in the directory the entry is read in. `tests/plugin-test.js` fails if the
  description names the app it lives in, leans on "the app", or passes 250 characters.
  Same plugin, same behaviour.

## [0.4.1] - 2026-12-02

### Fixed

- The manifest description no longer names the app the plugin lives in. The community
  directory's submission check reads that name as redundant and rejects the entry, so the
  sentence is rewritten and `tests/plugin-test.js` now fails if the name ever comes back.
  Same plugin, same behaviour.

## [0.4.0] - 2026-12-02

### Added

- The board shows the project's notes under a *Project notes* card: one row per note in
  `notes/`, the folder shown when the note is nested and a click opens it. `noteRows()` is
  pure, so the rows are tested without a DOM.
- `/medha-note` writes durable knowledge on demand: one note per subject, extended in place
  when the subject already has one, linked from the project.
- `vault=<path>` on every Hermes tool, so one session can read two vaults; the config stays
  the default and the write lock follows the vault the call named.
- A flow diagram in the README that separates what the agent harness produces from what Medha
  records. CI fails if the SVG is missing, invalid or no longer embedded.
- Secret hygiene in `scripts/medha-log.sh`, so the log is not a place where a
  credential can land. An event whose text names a credential is not recorded at
  all — a credential file (`.env`, `id_rsa`, `credentials.json`, `*.pem`, `*.key`,
  `.netrc`, `secrets.yml`) or a secret-bearing value (`Bearer …`, `sk-…`,
  `ghp_…`, `AKIA…`, a PEM header, a JWT, `HASS_TOKEN=…`) — and the refusal exits
  `0` with one warning line on stderr naming what was dropped. A secret inside
  text that is recorded is redacted in place: a long opaque token becomes
  `[redacted]`, an `X=value` pair keeps the key and loses the value. `archive`
  redacts the block it moves and leaves every other line verbatim.
  `docs/protocol.md` section 8, "Secrets in logs".

## [0.3.0] - 2026-12-01

### Added

- `medha_start` (Hermes plugin) and `scripts/medha-start.sh`: a task says
  `in-progress` while it is being worked on and stamps when the work began. Before this,
  work went `backlog -> done` and the board stayed wrong for as long as it lasted, which
  also made a stuck task indistinguishable from an untouched one.
- `docs/protocol.md` section 9: what a note under `notes/` is for, against logs as
  receipts by date.
- `scripts/medha-init.sh`: creates the project folder and its `notes/`.

### Changed

- The plugin takes the vault write lock itself (`vault_lock()` in `hermes/board.py`), with
  the same directory name and protocol as `scripts/medha-lock.sh`. Installing the plugin
  is now enough: two agents writing at once no longer interleave and nobody has to
  install the shell scripts for the lock to hold. `tests/lock-cross-test.sh` proves the
  two implementations exclude each other in both directions.
- The plugin description reads as an action, the way the Obsidian directory asks for.

### Fixed

- `medha-lock.sh`: a lock is only released or reclaimed by the process that owns it and
  the vault is identified by the last two path components (a checkout at
  `.../medha/medha/` was read as the vault).

## [0.2.0] - 2026-12-01

### Added

- The Medha mark as a hand-drawn SVG (`assets/medha.svg`): an M built from three stylus
  strokes, the middle one ending in a dot at the baseline. Legible at 16 px, one ink, no
  gradient.
- CI (`.github/workflows/tests.yml`): runs `bash tests/run.sh` on every push to `main`
  and every pull request, then lints a generated fixture vault.
- A capture of the board (`docs/images/board.png`) in the README.
- Issue forms (bug, feature) and a pull request template under `.github/`, so reports
  carry the version and the reproduction instead of a paragraph of prose.
- `scripts/medha-lock.sh`: one writer per vault, taken with `mkdir` so it works on macOS
  and Linux without `flock`, with the state kept outside the vault so it is not synced
  between machines.
- `scripts/medha-status.sh`: says whether the vault, the skills and the config agree and
  exits non-zero when they do not.
- `install.sh --uninstall` and `--dry-run` and an end-to-end test that installs, uses and
  uninstalls in a throwaway HOME.
- `hermes/`: the system's four operations as a Hermes plugin (`medha_list`, `medha_add`,
  `medha_done`, `medha_status`), declaring the same vault and nothing else.
- `medha_list` can be scoped by repository (`repo: owner/name` in a project's frontmatter)
  or by any path inside the clone, so an agent can ask what to do next without naming the
  project.
- `versions.json` and `.github/workflows/release.yml`: a tag publishes the release and
  attaches `main.js`, `manifest.json` and `styles.css`, which is what an Obsidian install
  and the community catalogue download.

### Changed

- Renamed the project from Meridian to Medha everywhere it was written down: skills
  (`medha-add`, `medha-run`, `medha-done`, `medha-daily`, `medha-init`, `medha-status`,
  `medha-archive`), scripts (`medha-*.sh`), commands (`/medha-*`), documentation,
  installer, templates and the Obsidian plugin id (`meridian` → `medha`).
- Existing installs keep working: `install.sh` and `docs/configuration.md` still read the
  `MERIDIAN_*` environment variables when the new names are unset.
- Rebuilt the README around the product: what the ledger is for, the task and receipt
  format, install, the board and the agent integration table.
- Bumped the plugin manifest (`plugin/manifest.json`) to 0.2.0 so the plugin version
  matches the repository.

### Removed

- The Hermes illustrations and the comparison document, which were not part of the
  product.

[0.2.0]: https://github.com/BorjaIP/medha/releases/tag/v0.2.0
