use std::collections::HashMap;
use std::ffi::OsString;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use serde_json::Value;

use crate::cli::{Cli, QueueArgs};
use crate::clock::{self, Clock};
use crate::config::{self, Transport};
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document, TaskBlock};
use crate::lock::{self, LockOptions};
use crate::score;
use crate::text_safety::safe_text;
use crate::verbs::done::{
    append_lessons, has_origin_main, hexes_of, normalize_words, on_main, sha_of, verdict_is_stale,
};
use crate::verbs::log::append_event_locked;
use crate::verbs::{
    VerbOutput, block_of, commit, dir_of, find_project_in_vault, frontmatter_value, git_output,
    one_line, outcome_in, project_entries, read_snapshot, record_gate_refusal, resolve_repo_dir,
    run_dir, stamp,
};

mod weekly;

const AGING_SECS: i64 = 172_800;
const STALE_SECS: i64 = 604_800;
const DIGEST_LIMIT: usize = 10;

struct Ctx<'a> {
    cli: &'a Cli,
    vault: PathBuf,
    env: &'a dyn Fn(&str) -> Option<OsString>,
    clock: &'a dyn Clock,
    /// Seconds `--land` waits for a pull request's checks.
    wait: u64,
}

struct Project {
    name: String,
    file: PathBuf,
    doc: Document,
    repo: Option<PathBuf>,
}

#[derive(Default)]
struct Row {
    slug: String,
    outcome: Option<&'static str>,
    sha: String,
    trace: String,
    has_trace: bool,
    prs: Vec<u64>,
    when: String,
    diff: String,
    stamp: String,
    title: String,
    baseline: String,
}

#[derive(Default)]
struct Class {
    name: Option<&'static str>,
    stale: bool,
    proof: String,
    tried: String,
    cited: String,
    refuted: bool,
}

#[derive(Default)]
struct Say {
    out: String,
    err: String,
    worst: u8,
    gate: Option<(PathBuf, String)>,
}

impl Say {
    fn refuse(&mut self, code: u8, slug: &str, message: &str) {
        self.err.push_str(&format!("medha: {message}\n"));
        if let (5 | 6, Some((dir, now))) = (code, &self.gate)
            && let Some(warning) = record_gate_refusal(dir, i32::from(code), slug, now)
        {
            self.err.push_str(&warning);
        }
        self.worst = self.worst.max(code);
    }

    fn finish(self) -> VerbOutput {
        VerbOutput {
            stdout: self.out,
            stderr: self.err,
            exit_code: self.worst,
        }
    }
}

fn silent(exit_code: u8) -> VerbOutput {
    VerbOutput {
        exit_code,
        ..VerbOutput::default()
    }
}

fn load(
    vault: &Path,
    only: Option<&str>,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Vec<Project>, MedhaError> {
    let mut projects = Vec::new();
    for (name, file) in project_entries(vault)? {
        if only.is_some_and(|only| only != name) {
            continue;
        }
        let doc = Document::from_bytes(&read_snapshot(&file)?)?;
        let repo = repo_of(&file, &doc, env);
        projects.push(Project {
            name,
            file,
            doc,
            repo,
        });
    }
    Ok(projects)
}

fn repo_of(file: &Path, doc: &Document, env: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    frontmatter_value(doc, "repo").and_then(|raw| resolve_repo_dir(file, raw, env))
}

fn verified_stamp(run: &str) -> Option<String> {
    run.match_indices("verified").find_map(|(at, word)| {
        let rest = &run[at + word.len()..];
        if !rest.starts_with([' ', '\t']) {
            return None;
        }
        let mut tokens = rest.split_whitespace();
        let date = tokens
            .next()
            .filter(|t| t.bytes().all(|b| b.is_ascii_digit() || b == b'-'))?;
        let time: String = tokens
            .next()?
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == ':')
            .collect();
        (!time.is_empty()).then(|| format!("{date} {time}"))
    })
}

fn date_prefix(text: &str, need_time: bool) -> Option<String> {
    let date = text
        .get(..10)
        .filter(|date| NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok())?;
    let rest = &text[10..];
    let after = rest.trim_start_matches([' ', '\t']);
    let time = after
        .get(..5)
        .filter(|time| NaiveTime::parse_from_str(time, "%H:%M").is_ok());
    match time {
        Some(time) if after.len() < rest.len() => Some(format!("{date} {time}")),
        _ if need_time => None,
        _ => Some(date.to_owned()),
    }
}

fn when_of(run: &str) -> Option<String> {
    run.match_indices("ended")
        .find_map(|(at, word)| {
            let rest = &run[at + word.len()..];
            let trimmed = rest.trim_start_matches([' ', '\t']);
            (trimmed.len() < rest.len())
                .then(|| date_prefix(trimmed, true))
                .flatten()
        })
        .or_else(|| {
            (0..run.len())
                .filter(|at| run.is_char_boundary(*at))
                .find_map(|at| date_prefix(&run[at..], false))
        })
}

fn row_of(task: &crate::ledger::TaskBlock) -> Option<Row> {
    let mut row = Row {
        slug: task.slug()?.to_owned(),
        title: block_of(task, &BlockKind::Title).to_owned(),
        baseline: block_of(task, &BlockKind::Baseline).to_owned(),
        ..Row::default()
    };
    for run in task.blocks_of(&BlockKind::Run) {
        let run = run.value.as_str();
        row.outcome = outcome_in(run).or(row.outcome);
        for number in prs_of(run) {
            push_pr(&mut row.prs, number);
        }
        if let Some(found) = verified_stamp(run) {
            row.stamp = found;
        }
        if let Some(sha) = sha_of(run) {
            row.sha = sha.to_owned();
        }
        if let Some(diff) = run
            .split([' ', '\t'])
            .find_map(|token| token.strip_prefix("diff:"))
            .filter(|diff| !diff.is_empty())
        {
            row.diff = diff.to_owned();
        }
        if let Some(when) = when_of(run) {
            row.when = when;
        }
    }
    let trace = task.last_block(&BlockKind::Trace);
    row.has_trace = trace.is_some();
    row.trace = trace.map(|block| block.value.clone()).unwrap_or_default();
    for number in prs_of(&row.trace) {
        push_pr(&mut row.prs, number);
    }
    Some(row)
}

fn review_rows(doc: &Document) -> Vec<Row> {
    doc.tasks()
        .iter()
        .filter(|task| task.status() == Some("review"))
        .filter_map(row_of)
        .collect()
}

fn in_progress_rows(doc: &Document) -> Vec<Row> {
    doc.tasks()
        .iter()
        .filter(|task| task.status() == Some("in-progress"))
        .filter_map(row_of)
        .collect()
}

fn open_rows(doc: &Document) -> Vec<Row> {
    review_rows(doc)
        .into_iter()
        .chain(in_progress_rows(doc))
        .collect()
}

/// The closed tasks of an agent: a task a person closed is their own record, not work
/// the ledger has to place.
fn done_rows(doc: &Document) -> Vec<Row> {
    doc.tasks()
        .iter()
        .filter(|task| task.status() == Some("done"))
        .filter(|task| task.field("owner").is_none_or(|field| field.value != "me"))
        .filter_map(row_of)
        .collect()
}

/// The pull requests a Run or a Trace line cites: `PR #12`, `PR#12`, or `(#12)`.
fn prs_of(text: &str) -> Vec<u64> {
    let mut prs = Vec::new();
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'#' {
            at += 1;
            continue;
        }
        let mut end = at + 1;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        if end == at + 1 {
            at += 1;
            continue;
        }
        let before = text[..at].trim_end().to_ascii_lowercase();
        if (before.ends_with("pr") || before.ends_with('('))
            && let Ok(number) = text[at + 1..end].parse::<u64>()
        {
            push_pr(&mut prs, number);
        }
        at = end;
    }
    prs
}

fn push_pr(prs: &mut Vec<u64>, number: u64) {
    if !prs.contains(&number) {
        prs.push(number);
    }
}

/// What `gh pr view` answered about a number, once per run.
#[derive(Clone)]
enum PrState {
    /// Merged, with the squash commit when the forge reported one.
    Merged(Option<String>),
    /// The forge answered with a state that is not `MERGED`.
    Open(String),
    /// The call itself failed: nothing was learned about the pull request.
    Unasked(String),
}

#[derive(Default)]
struct Prs {
    seen: HashMap<(PathBuf, u64), PrState>,
}

fn pr_state(repo: &Path, number: u64, cache: &mut Prs) -> PrState {
    let key = (repo.to_path_buf(), number);
    if let Some(state) = cache.seen.get(&key) {
        return state.clone();
    }
    let state = gh_pr(repo, number);
    cache.seen.insert(key, state.clone());
    state
}

/// `gh pr view <N> --json state,mergeCommit`, run inside the project's repository.
fn gh_pr(repo: &Path, number: u64) -> PrState {
    let out = Command::new("gh")
        .args([
            "pr",
            "view",
            &number.to_string(),
            "--json",
            "state,mergeCommit",
        ])
        .current_dir(repo)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output();
    let out = match out {
        Ok(out) => out,
        Err(err) => return PrState::Unasked(format!("cannot run gh: {err}")),
    };
    if !out.status.success() {
        let why = one_line(&String::from_utf8_lossy(&out.stderr), true);
        return PrState::Unasked(if why.is_empty() {
            format!("gh pr view {number} failed")
        } else {
            why
        });
    }
    let Ok(view) = serde_json::from_slice::<Value>(&out.stdout) else {
        return PrState::Unasked(format!("gh pr view {number} answered nothing usable"));
    };
    let state = view.get("state").and_then(Value::as_str).unwrap_or("");
    if state != "MERGED" {
        return PrState::Open(if state.is_empty() {
            "no state".to_owned()
        } else {
            state.to_owned()
        });
    }
    let commit = view
        .get("mergeCommit")
        .and_then(|commit| commit.get("oid"))
        .and_then(Value::as_str)
        .filter(|oid| !oid.is_empty())
        .map(str::to_owned);
    PrState::Merged(commit)
}

/// What the row's own evidence proves: a sha on `origin/main`, or a merged pull request.
#[derive(Default)]
struct Evidence {
    /// `sha <hex>` or `PR #<n>` when something proved it landed.
    proof: String,
    /// Every candidate that did not, worded for a refusal.
    tried: String,
    /// The candidates as the row cites them, worded for a refusal.
    cited: String,
    /// A cited sha is no object in this repository: the citation cannot be placed at all.
    unknown_sha: bool,
    /// A cited pull request could not be asked, so nothing was learned about it.
    unasked_pr: bool,
}

fn evidence(repo: &Path, row: &Row, prs: &mut Prs) -> Evidence {
    let mut out = Evidence::default();
    let mut shas: Vec<&str> = Vec::new();
    if !row.sha.is_empty() {
        shas.push(&row.sha);
    }
    for hex in hexes_of(&row.trace) {
        if !shas.contains(&hex) {
            shas.push(hex);
        }
    }
    let mut cited: Vec<String> = shas.iter().map(|sha| format!("sha {sha}")).collect();
    cited.extend(row.prs.iter().map(|number| format!("PR #{number}")));
    out.cited = cited.join(" and ");
    let mut tried: Vec<String> = Vec::new();
    for sha in &shas {
        if out.proof.is_empty() && on_main(repo, sha) {
            out.proof = format!("sha {sha}");
        } else if out.proof.is_empty() {
            if at_hand(repo, sha) {
                tried.push(format!("sha {sha}: not an ancestor of origin/main"));
            } else {
                out.unknown_sha = true;
                tried.push(format!("sha {sha}: not in this repository"));
            }
        }
    }
    for number in &row.prs {
        if !out.proof.is_empty() {
            break;
        }
        match pr_state(repo, *number, prs) {
            PrState::Merged(commit) => match commit {
                Some(oid) if at_hand(repo, &oid) && !on_main(repo, &oid) => tried.push(format!(
                    "PR #{number}: MERGED, but {oid} is not an ancestor of origin/main"
                )),
                _ => out.proof = format!("PR #{number}"),
            },
            PrState::Open(why) => tried.push(format!("PR #{number}: {why}")),
            PrState::Unasked(why) => {
                out.unasked_pr = true;
                tried.push(format!("PR #{number}: {why}"));
            }
        }
    }
    out.tried = tried.join(" · ");
    out
}

/// True when the commit object is here, so asking whether it is an ancestor means something.
fn at_hand(repo: &Path, commit: &str) -> bool {
    git_output(repo, &["cat-file", "-e", &format!("{commit}^{{commit}}")]).is_some()
}

/// Where the check for a commit can run: the project's repository, if it is on this
/// machine and it has an `origin/main` to compare against.
#[derive(Clone, Copy)]
enum Remote<'a> {
    Main(&'a Path),
    NoRepo,
    NoMain,
}

#[derive(Clone, Copy)]
enum Place {
    Landed,
    Pending,
    Unknown,
}

impl Place {
    fn word(self) -> &'static str {
        match self {
            Self::Landed => "landed",
            Self::Pending => "pending",
            Self::Unknown => "unknown",
        }
    }
}

struct Closed {
    project: String,
    slug: String,
    place: Place,
    detail: String,
}

fn closed_of(project: &str, remote: Remote<'_>, row: Row, prs: &mut Prs) -> Closed {
    let (place, detail) = match remote {
        _ if row.sha.is_empty() && row.prs.is_empty() && hexes_of(&row.trace).is_empty() => {
            (Place::Pending, "no sha".to_owned())
        }
        Remote::NoRepo => (Place::Unknown, "no repo".to_owned()),
        Remote::NoMain => (Place::Unknown, "no origin/main".to_owned()),
        Remote::Main(repo) => {
            let proof = evidence(repo, &row, prs);
            if !proof.proof.is_empty() {
                (Place::Landed, proof.proof)
            } else if !row.sha.is_empty() {
                (Place::Pending, format!("sha {}", row.sha))
            } else if !proof.tried.is_empty() {
                (Place::Pending, proof.tried)
            } else {
                (Place::Pending, "no sha".to_owned())
            }
        }
    };
    Closed {
        project: project.to_owned(),
        slug: row.slug,
        place,
        detail,
    }
}

fn closed_section(out: &mut String, closed: &[Closed]) {
    if closed.is_empty() {
        return;
    }
    out.push_str("\nclosed\n");
    for entry in closed {
        out.push_str(&format!(
            "  {} · {} · {} · {}\n",
            entry.project,
            entry.slug,
            entry.place.word(),
            entry.detail
        ));
    }
}

impl Row {
    fn evidence(&self) -> String {
        let mut evidence = match (self.trace.is_empty(), self.stamp.is_empty()) {
            (false, false) => format!("{} · verified {}", self.trace, self.stamp),
            (false, true) => self.trace.clone(),
            (true, false) => format!("verified {}", self.stamp),
            (true, true) => String::new(),
        };
        if !self.sha.is_empty() {
            if !evidence.is_empty() {
                evidence.push_str(" · ");
            }
            evidence.push_str(&format!("sha {}", self.sha));
        }
        if evidence.is_empty() {
            "no evidence yet".to_owned()
        } else {
            evidence
        }
    }
}

fn cheap_path(path: &str) -> bool {
    path.starts_with("docs/")
        || path.ends_with(".md")
        || path.starts_with("tests/")
        || path.starts_with("CHANGELOG")
}

fn classify(repo: Option<&Path>, row: &Row, prs: &mut Prs) -> Class {
    let mut class = Class::default();
    let Some(repo) = repo else {
        return class;
    };
    class.name = Some("inspect");
    let proof = evidence(repo, row, prs);
    class.cited = proof.cited;
    class.tried = proof.tried;
    class.proof = proof.proof;
    class.refuted = proof.unknown_sha || proof.unasked_pr;
    if matches!(row.outcome, Some("failed" | "budget-stop" | "aborted")) {
        return class;
    }
    if !class.proof.is_empty() {
        class.name = Some("merged");
        return class;
    }
    if row.outcome != Some("passed") {
        return class;
    }
    if verdict_is_stale(repo, &row.sha, &row.trace) {
        class.stale = true;
        return class;
    }
    if row.sha.is_empty() {
        return class;
    }
    if let Some(paths) = git_output(repo, &["diff", "--name-only", "origin/main...HEAD"])
        && !paths.is_empty()
        && paths.lines().all(cheap_path)
    {
        class.name = Some("reversible");
    }
    class
}

fn age_secs(now: NaiveDateTime, when: &str) -> Option<i64> {
    let then = NaiveDateTime::parse_from_str(when, clock::FORMAT)
        .ok()
        .or_else(|| {
            NaiveDate::parse_from_str(when, "%Y-%m-%d")
                .ok()?
                .and_hms_opt(0, 0, 0)
        })?;
    Some((now - then).num_seconds().max(0))
}

fn age_text(secs: Option<i64>) -> String {
    secs.map_or_else(
        || "unknown".to_owned(),
        |secs| match secs / 3600 {
            hours if hours >= 24 => format!("{}d", hours / 24),
            hours => format!("{hours}h"),
        },
    )
}

fn color_wanted(ctx: &Ctx) -> bool {
    !ctx.cli.no_color
        && (ctx.env)("NO_COLOR").is_none_or(|value| value.is_empty())
        && std::io::stdout().is_terminal()
}

struct Entry {
    rank: u8,
    order: u8,
    project: String,
    slug: String,
    verdict: String,
    class: Option<&'static str>,
    tags: String,
    evidence: String,
}

fn list(ctx: &Ctx, only: Option<&str>) -> Result<VerbOutput, MedhaError> {
    let now = ctx.clock.now();
    let mut entries = Vec::new();
    let mut closed = Vec::new();
    let mut prs = Prs::default();
    for project in load(&ctx.vault, only, ctx.env)? {
        for row in review_rows(&project.doc) {
            let class = classify(project.repo.as_deref(), &row, &mut prs);
            let verdict = if class.stale {
                "stale"
            } else {
                row.outcome.unwrap_or("")
            };
            let age = age_secs(now, &row.when);
            let mut tags = String::new();
            if age.is_some_and(|secs| secs > AGING_SECS) {
                tags.push_str(" [aging]");
                if age.is_some_and(|secs| secs > STALE_SECS) && verdict != "stale" {
                    tags.push_str(" [stale]");
                }
            }
            entries.push(Entry {
                rank: match verdict {
                    "failed" | "budget-stop" | "aborted" | "stale" => 0,
                    "" => 1,
                    _ => 2,
                },
                order: match class.name {
                    Some("merged") => 0,
                    Some("reversible") => 1,
                    Some(_) => 2,
                    None => 3,
                },
                project: project.name.clone(),
                evidence: row.evidence(),
                slug: row.slug,
                verdict: verdict.to_owned(),
                class: class.name,
                tags,
            });
        }
        let done = done_rows(&project.doc);
        if !done.is_empty() {
            let remote = match project.repo.as_deref() {
                Some(repo) if has_origin_main(repo) => Remote::Main(repo),
                Some(_) => Remote::NoMain,
                None => Remote::NoRepo,
            };
            closed.extend(
                done.into_iter()
                    .map(|row| closed_of(&project.name, remote, row, &mut prs)),
            );
        }
    }
    let exit_code = if entries.is_empty() { 1 } else { 0 };
    let mut out = String::new();
    if entries.is_empty() {
        out.push_str("nothing to review\n");
    } else {
        entries.sort_by(|a, b| {
            (a.rank, a.order, &a.project, &a.slug).cmp(&(b.rank, b.order, &b.project, &b.slug))
        });
        let (green, red, yellow, off) = if color_wanted(ctx) {
            ("\x1b[32m", "\x1b[31m", "\x1b[33m", "\x1b[0m")
        } else {
            ("", "", "", "")
        };
        for entry in &entries {
            let label = match entry.verdict.as_str() {
                "passed" => format!("{green}passed{off}"),
                "stale" => format!("{red}[stale]{off}"),
                "" => format!("{yellow}no verdict{off}"),
                other => format!("{red}{other}{off}"),
            };
            let class = entry
                .class
                .map_or(String::new(), |class| format!("{class} · "));
            out.push_str(&format!(
                "{class}{:<10} {:<28} {label}{}\n           {}\n",
                entry.project, entry.slug, entry.tags, entry.evidence
            ));
        }
        out.push_str(&format!("\n{} waiting\n", entries.len()));
    }
    closed_section(&mut out, &closed);
    Ok(VerbOutput {
        stdout: out,
        exit_code,
        ..VerbOutput::default()
    })
}

fn loop_stop(dir: &Path) -> Option<(String, String)> {
    let rounds = std::fs::read_to_string(crate::paths::state_file(dir, "loop-log.md")).ok()?;
    let ledger = std::fs::read_to_string(dir.join("loop.md")).ok()?;
    let started = rounds
        .lines()
        .filter(|line| line.starts_with("**Round:** "))
        .filter_map(|line| {
            line.trim_end_matches('\r')
                .split(" · ")
                .nth(1)?
                .strip_prefix("started ")
        })
        .next_back()
        .filter(|date| !date.is_empty())?;
    let last = ledger
        .lines()
        .map(|line| line.trim_end_matches('\r'))
        .rfind(|line| line.starts_with("**Stop:** "))?;
    let mut fields = last.split(" · ");
    let condition = fields.next()?.get(10..).filter(|c| !c.is_empty())?;
    let date = fields.next().unwrap_or("");
    let detail = fields.next().unwrap_or("");
    (date >= started).then(|| (condition.to_owned(), detail.to_owned()))
}

struct DigestRow {
    group: u8,
    age: Option<i64>,
    project: String,
    slug: String,
    text: String,
}

fn digest_row(project: &Project, row: &Row, now: NaiveDateTime, prs: &mut Prs) -> DigestRow {
    let class = classify(project.repo.as_deref(), row, prs);
    let age = age_secs(now, &row.when);
    let (group, label) = match row.outcome {
        Some(outcome @ ("failed" | "budget-stop" | "aborted")) => (1, outcome.to_owned()),
        _ if class.name == Some("merged") => (2, "merged".to_owned()),
        _ if class.stale || age.is_some_and(|secs| secs > STALE_SECS) => (1, "[stale]".to_owned()),
        _ => (
            3,
            class
                .name
                .or(row.outcome)
                .unwrap_or("no verdict")
                .to_owned(),
        ),
    };
    let reference = if !class.proof.is_empty() {
        class.proof.clone()
    } else if !row.sha.is_empty() {
        format!("sha {}", row.sha)
    } else {
        hexes_of(&row.trace)
            .first()
            .map(|hex| format!("sha {hex}"))
            .unwrap_or_default()
    };
    let mut detail = if group == 3 && !row.diff.is_empty() {
        format!("diff {}", row.diff)
    } else {
        reference
    };
    if let Some(reason) = row.baseline.strip_prefix("waived · ") {
        let reason = reason.rsplit_once(" · ").map_or(reason, |(head, _)| head);
        if !detail.is_empty() {
            detail.push_str(" · ");
        }
        detail.push_str(&format!("waived: {reason}"));
    }
    let mut text = format!("{} · {label}", age_text(age));
    if !detail.is_empty() {
        text.push_str(&format!(" · {detail}"));
    }
    DigestRow {
        group,
        age,
        project: project.name.clone(),
        slug: row.slug.clone(),
        text,
    }
}

fn digest(ctx: &Ctx, only: Option<&str>) -> Result<VerbOutput, MedhaError> {
    let now = ctx.clock.now();
    let mut rows = Vec::new();
    let mut counts: Vec<(usize, String)> = Vec::new();
    let mut stops = Vec::new();
    let mut prs = Prs::default();
    for project in load(&ctx.vault, only, ctx.env)? {
        if let Some((condition, detail)) = loop_stop(&dir_of(&project.file)) {
            let rank = match condition.as_str() {
                "stall" => 1,
                c if c.starts_with("budget-") => 2,
                _ => 3,
            };
            stops.push((rank, project.name.clone(), condition, detail));
        }
        let waiting = review_rows(&project.doc);
        if !waiting.is_empty() {
            counts.push((waiting.len(), project.name.clone()));
        }
        rows.extend(
            waiting
                .iter()
                .map(|row| digest_row(&project, row, now, &mut prs)),
        );
    }
    if rows.is_empty() && stops.is_empty() {
        return Ok(silent(1));
    }
    let mut out = String::new();
    if !counts.is_empty() {
        counts.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let line: Vec<String> = counts
            .iter()
            .map(|(n, name)| format!("{name}: {n}"))
            .collect();
        out.push_str(&format!("{}\n", line.join(" · ")));
    }
    rows.sort_by(|a, b| {
        a.group
            .cmp(&b.group)
            .then_with(|| b.age.unwrap_or(-1).cmp(&a.age.unwrap_or(-1)))
            .then_with(|| a.project.cmp(&b.project))
            .then_with(|| a.slug.cmp(&b.slug))
    });
    let mut last = 0;
    for row in rows.iter().take(DIGEST_LIMIT) {
        if row.group != last {
            out.push_str(match row.group {
                1 => "1) failed/stale\n",
                2 => "2) already on main\n",
                _ => "3) needs eyes\n",
            });
            last = row.group;
        }
        out.push_str(&format!("   - {} · {}\n", row.slug, row.text));
    }
    if rows.len() > DIGEST_LIMIT {
        out.push_str(&format!("+{} more\n", rows.len() - DIGEST_LIMIT));
    }
    stops.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let mut last = 0;
    for (rank, project, condition, detail) in &stops {
        if *rank != last {
            out.push_str(match rank {
                1 => "stalled rounds\n",
                2 => "rounds out of budget\n",
                _ => "rounds stopped\n",
            });
            last = *rank;
        }
        let detail = if condition == "stall" {
            format!("{detail} · 2 rounds without shrinking")
        } else {
            detail.clone()
        };
        out.push_str(&format!("   - {project} · stop {condition} · {detail}\n"));
    }
    Ok(VerbOutput::new(out, String::new()))
}

fn accept(
    ctx: &Ctx,
    project: &str,
    force: bool,
    only_merged: bool,
    slugs: &[String],
    lesson: &str,
) -> Result<VerbOutput, MedhaError> {
    let file = find_project_in_vault(&ctx.vault, project)?;
    let dir = dir_of(&file);
    let options = LockOptions::from_env(ctx.env, ctx.cli.wait.as_deref())?;
    let _guard = lock::acquire_with(&dir, &options, ctx.env)?;
    let before = read_snapshot(&file)?;
    let mut doc = Document::from_bytes(&before)?;
    let repo = repo_of(&file, &doc, ctx.env);
    let now = stamp(ctx.clock);
    let mut say = Say {
        gate: Some((dir.clone(), now.clone())),
        ..Say::default()
    };
    let mut closing: Vec<(&str, String)> = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    let mut prs = Prs::default();
    for slug in slugs.iter().map(String::as_str) {
        if seen.contains(&slug) {
            continue;
        }
        seen.push(slug);
        let Some(task) = doc.find_task(slug)? else {
            say.refuse(3, slug, &format!("{slug} not found in {project}"));
            continue;
        };
        match task.status() {
            Some("done") => {
                say.out.push_str(&format!("{slug}: already done\n"));
                continue;
            }
            Some("review") => {}
            Some("in-progress") if only_merged => {}
            _ => {
                say.refuse(4, slug, &format!("{slug} is not in review"));
                continue;
            }
        }
        let Some(row) = row_of(task) else {
            continue;
        };
        if !row.has_trace {
            say.refuse(
                5,
                slug,
                &format!("{slug} has no **Trace:**, so there is nothing to close on"),
            );
            continue;
        }
        let class = classify(repo.as_deref(), &row, &mut prs);
        if only_merged && class.name != Some("merged") {
            let why = if class.tried.is_empty() {
                "cannot be proven an ancestor of origin/main".to_owned()
            } else {
                class.tried.clone()
            };
            say.refuse(6, slug, &format!("refusing: {slug} did not land: {why}"));
            continue;
        }
        if !force {
            if let Some(word @ ("failed" | "budget-stop" | "aborted")) = row.outcome {
                say.refuse(
                    6,
                    slug,
                    &format!(
                        "refusing: the verdict does not match the head ({slug} is [{word}]; --force closes it anyway)"
                    ),
                );
                continue;
            }
            if class.stale {
                say.refuse(
                    6,
                    slug,
                    &format!(
                        "refusing: the verdict does not match the head ({slug} is [stale]: verified at {}; verify again, or --force)",
                        row.sha
                    ),
                );
                continue;
            }
        }
        if !lesson.is_empty() && normalize_words(lesson) == normalize_words(&row.title) {
            say.refuse(
                9,
                slug,
                &format!(
                    "the lesson restates the title of {slug}: say what you would want to know next time"
                ),
            );
            continue;
        }
        // A merge the trace proves needs no one to write the lesson: the evidence is the lesson.
        let text = if normalize_words(lesson).is_empty() && class.name == Some("merged") {
            row.trace
                .lines()
                .next()
                .unwrap_or_default()
                .trim()
                .chars()
                .take(200)
                .collect()
        } else {
            lesson.to_owned()
        };
        closing.push((slug, text));
    }
    if closing
        .iter()
        .any(|(_, text)| normalize_words(text).is_empty())
    {
        say.refuse(
            9,
            "",
            "closing a task needs a lesson: --lesson \"<what you would want to know next time>\"",
        );
        closing.clear();
    }
    if closing.is_empty() {
        return Ok(say.finish());
    }

    let day = ctx.clock.now().format("%Y-%m-%d");
    let entries: String = closing
        .iter()
        .map(|(slug, text)| format!("- {day} · `{slug}` · {}\n", safe_text(text)))
        .collect();
    append_lessons(&dir, &entries)?;
    let closing: Vec<&str> = closing.into_iter().map(|(slug, _)| slug).collect();
    for slug in &closing {
        doc.set_status(slug, "done")?;
        let link = format!("[[notes/lessons#{slug}]]");
        let current = block_of(doc.require_task(slug)?, &BlockKind::Trace).to_owned();
        if !current.contains(&link) {
            doc.upsert_block(
                slug,
                BlockKind::Trace,
                &format!("{current} · lesson: {link}"),
            )?;
        }
    }
    commit(&file, doc.render_bytes(), Some(&before))?;
    let month = now.get(..7).unwrap_or(&now);
    for slug in &closing {
        say.out.push_str(&format!("{slug}: done\n"));
        if append_event_locked(&dir, month, &format!("- {now} · done · {slug}")).is_err() {
            say.err.push_str(&format!(
                "medha: warning: {slug} is done but was not logged\n"
            ));
        }
    }
    Ok(say.finish())
}

/// `git fetch -q origin`, once, before any verdict about what `origin/main` holds. A
/// repository with no `origin` remote has no remote refs to be stale.
fn fetch_origin(repo: &Path) -> Result<String, String> {
    if git_output(repo, &["remote", "get-url", "origin"]).is_none() {
        return Ok("origin names no remote, so nothing was fetched".to_owned());
    }
    git_here(repo, &["fetch", "-q", "origin"])?;
    Ok("after git fetch -q origin".to_owned())
}

fn accept_merged(
    ctx: &Ctx,
    project: &str,
    yes: bool,
    lesson: &str,
) -> Result<VerbOutput, MedhaError> {
    let file = find_project_in_vault(&ctx.vault, project)?;
    let doc = Document::from_bytes(&read_snapshot(&file)?)?;
    let Some(repo) = repo_of(&file, &doc, ctx.env) else {
        return Ok(VerbOutput {
            stderr: format!(
                "medha: the repository of {project} is not on this machine, so nothing can be proven merged\n"
            ),
            exit_code: 1,
            ..VerbOutput::default()
        });
    };
    let fetched = match fetch_origin(&repo) {
        Ok(note) => note,
        Err(why) => {
            return Ok(VerbOutput {
                stderr: format!(
                    "medha: cannot fetch origin of {}: {why}; a verdict on stale refs is worse than none\n",
                    repo.display()
                ),
                exit_code: 3,
                ..VerbOutput::default()
            });
        }
    };
    let mut prs = Prs::default();
    let mut say = Say::default();
    let mut merged: Vec<(String, String)> = Vec::new();
    for row in open_rows(&doc) {
        let class = classify(Some(&repo), &row, &mut prs);
        if class.name == Some("merged") {
            merged.push((row.slug, class.proof));
        } else if class.proof.is_empty() && class.refuted {
            say.refuse(
                9,
                &row.slug,
                &format!(
                    "refusing: {} cites {}, and nothing proves it landed: {} · {fetched}",
                    row.slug, class.cited, class.tried
                ),
            );
        }
    }
    if merged.is_empty() {
        say.out
            .push_str(&format!("nothing open in {project} is on origin/main\n"));
        let mut out = say.finish();
        if out.exit_code == 0 {
            out.exit_code = 1;
        }
        return Ok(out);
    }
    if !yes {
        let mut out = format!(
            "{project}: {} task(s) in review are already on origin/main\n",
            merged.len()
        );
        for (slug, proof) in &merged {
            out.push_str(&format!("  {slug} · {proof}\n"));
        }
        out.push_str("nothing written; run again with --yes to close them\n");
        say.out = out;
        return Ok(say.finish());
    }
    let slugs: Vec<String> = merged.into_iter().map(|(slug, _)| slug).collect();
    let closed = accept(ctx, project, false, true, &slugs, lesson)?;
    say.out.push_str(&closed.stdout);
    say.err.push_str(&closed.stderr);
    say.worst = say.worst.max(closed.exit_code);
    Ok(say.finish())
}

/// `git -C <dir> <args>`: stdout when it succeeds, its stderr when it does not.
fn git_here(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
        .map_err(|err| format!("cannot run git: {err}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout)
            .trim_end_matches(['\r', '\n'])
            .to_owned())
    } else {
        let err = one_line(&String::from_utf8_lossy(&out.stderr), true);
        Err(if err.is_empty() {
            format!("git {} failed", args.join(" "))
        } else {
            err
        })
    }
}

/// The pull request of the branch checked out in `dir`, as `gh` sees it.
fn gh_view(dir: &Path) -> Result<Value, (u8, String)> {
    let out = Command::new("gh")
        .args([
            "pr",
            "view",
            "--json",
            "number,baseRefName,headRefOid,mergeable,statusCheckRollup",
        ])
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| (6, format!("cannot run gh: {err}")))?;
    if !out.status.success() {
        return Err((6, one_line(&String::from_utf8_lossy(&out.stderr), true)));
    }
    serde_json::from_slice(&out.stdout)
        .map_err(|err| (6, format!("gh pr view answered nothing usable: {err}")))
}

/// What a single entry of `statusCheckRollup` says.
#[derive(PartialEq, Eq, Debug)]
enum Check {
    Green,
    Red,
    /// Queued, in progress or expected: not green, so not landable.
    Pending,
}

/// A check run carries `conclusion`; a legacy commit status carries `state`. An entry with
/// neither, or with a conclusion GitHub has not filled in yet, is still running.
fn check_state(check: &Value) -> (String, Check) {
    let verdict = check
        .get("conclusion")
        .and_then(Value::as_str)
        .or_else(|| check.get("state").and_then(Value::as_str))
        .unwrap_or("");
    let name = check
        .get("name")
        .or_else(|| check.get("context"))
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .unwrap_or(verdict)
        .to_owned();
    let state = match verdict {
        "SUCCESS" | "NEUTRAL" | "SKIPPED" => Check::Green,
        "FAILURE" | "ERROR" | "CANCELLED" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE" => {
            Check::Red
        }
        _ => Check::Pending,
    };
    (name, state)
}

/// What a land attempt decided, written every time so a reader can say why a task in review is
/// still there, and in what order the attempts happened.
fn record_land(dir: &Path, row: &Row, verdict: &str, blocker: &str, clock: &dyn Clock) {
    let path = crate::paths::state_file(dir, "land.json");
    let sequence = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| value.get("sequence").and_then(Value::as_u64))
        .unwrap_or(0)
        + 1;
    let body = serde_json::json!({
        "schemaVersion": 1,
        "sequence": sequence,
        "observedAt": clock.now().format("%Y-%m-%d %H:%M:%S").to_string(),
        "task": row.slug,
        "sha": row.sha,
        "verdict": verdict,
        "blocker": blocker,
    });
    if let Ok(text) = serde_json::to_string_pretty(&body) {
        let _ = std::fs::create_dir_all(crate::paths::state_dir(dir));
        let _ = crate::atomic::write_atomic(&path, text.as_bytes());
    }
}

/// The checks of a pull request, split into the ones that are red and the ones still running.
fn split_checks(view: &Value) -> (Vec<String>, Vec<String>) {
    view.get("statusCheckRollup")
        .and_then(Value::as_array)
        .map(|checks| {
            checks
                .iter()
                .fold((Vec::new(), Vec::new()), |mut acc, check| {
                    let (name, state) = check_state(check);
                    match state {
                        Check::Red => acc.0.push(name),
                        Check::Pending => acc.1.push(name),
                        Check::Green => {}
                    }
                    acc
                })
        })
        .unwrap_or_default()
}

/// The whole id of the judged commit: the receipt holds the short one.
fn judged_sha(dir: &Path, row: &Row) -> Result<String, String> {
    git_here(
        dir,
        &[
            "rev-parse",
            "--verify",
            "-q",
            &format!("{}^{{commit}}", row.sha),
        ],
    )
    .map_err(|_| format!("the judged sha {} is not a commit here", row.sha))
}

/// `pr`: merge the pull request of this branch, and only when it targets `main`, judges this
/// commit, every check has finished, and none of them is red.
fn merge_pr(
    dir: &Path,
    row: &Row,
    wait: u64,
    clock: &dyn Clock,
    state: &Path,
) -> Result<(), (u8, String)> {
    let judged = judged_sha(dir, row).map_err(|err| (6, err))?;
    let started = std::time::Instant::now();
    let mut pause = 5u64;
    let number = loop {
        let view = gh_view(dir)?;
        let head = view
            .get("headRefOid")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        if head != judged {
            record_land(state, row, "stale", "the head is not the judged sha", clock);
            return Err((
                6,
                format!(
                    "the pull request head is not the judged sha ({} vs {})",
                    head.get(..7).unwrap_or(&head),
                    row.sha
                ),
            ));
        }
        let base = view
            .get("baseRefName")
            .and_then(Value::as_str)
            .unwrap_or("");
        if base != "main" {
            let why = format!("the pull request targets '{base}', not main");
            record_land(state, row, "failed", &why, clock);
            return Err((6, why));
        }
        if view.get("mergeable").and_then(Value::as_str) == Some("CONFLICTING") {
            record_land(
                state,
                row,
                "conflict",
                "the pull request conflicts with main",
                clock,
            );
            return Err((6, "the pull request conflicts with main".to_owned()));
        }
        let (red, pending) = split_checks(&view);
        if !red.is_empty() {
            record_land(state, row, "red", &red.join(", "), clock);
            return Err((
                6,
                format!("the pull request checks are red ({})", red.join(", ")),
            ));
        }
        if pending.is_empty() {
            break view
                .get("number")
                .and_then(Value::as_u64)
                .ok_or((6, "gh pr view answered no number".to_owned()))?;
        }
        record_land(state, row, "waiting", &pending.join(", "), clock);
        let left = wait.saturating_sub(started.elapsed().as_secs());
        if left == 0 {
            return Err((
                6,
                format!(
                    "the pull request checks are still running ({})",
                    pending.join(", ")
                ),
            ));
        }
        std::thread::sleep(std::time::Duration::from_secs(pause.min(left)));
        pause = (pause * 2).min(30);
    };
    let out = Command::new("gh")
        .args(["pr", "merge", &number.to_string()])
        .args(["--squash", "--delete-branch", "--match-head-commit"])
        .arg(&judged)
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| (6, format!("cannot run gh: {err}")))?;
    if !out.status.success() {
        let why = one_line(&String::from_utf8_lossy(&out.stderr), true);
        record_land(state, row, "failed", &why, clock);
        return Err((6, why));
    }
    record_land(state, row, "landed", "", clock);
    Ok(())
}

fn push_main(dir: &Path, row: &Row) -> Result<(), (u8, String)> {
    let head = git_here(dir, &["rev-parse", "HEAD"]).map_err(|err| (1, err))?;
    let judged = judged_sha(dir, row).map_err(|err| (1, err))?;
    if head != judged {
        return Err((
            1,
            format!(
                "HEAD is not the judged sha {}, so nothing was pushed",
                row.sha
            ),
        ));
    }
    // Untracked files never travel with a push, so only a tracked change can make the
    // tree differ from the commit being landed.
    if !git_here(dir, &["status", "--porcelain", "--untracked-files=no"])
        .map_err(|err| (1, err))?
        .is_empty()
    {
        return Err((
            1,
            "the tree has uncommitted changes, so nothing was pushed".to_owned(),
        ));
    }
    git_here(dir, &["push", "origin", "HEAD:main"]).map_err(|err| (1, err))?;
    let _ = git_here(dir, &["fetch", "-q", "origin", "main"]);
    Ok(())
}

/// The tasks in review that git alone already proves on `origin/main`.
fn already_on_main(
    doc: &Document,
    repo: Option<&Path>,
    slugs: &[String],
    prs: &mut Prs,
) -> Vec<String> {
    review_rows(doc)
        .into_iter()
        .filter(|row| slugs.is_empty() || slugs.contains(&row.slug))
        .filter(|row| classify(repo, row, prs).name == Some("merged"))
        .map(|row| row.slug)
        .collect()
}

/// `medha queue --land`: spend the confidence instead of a person where the merge is mechanical.
fn land(
    ctx: &Ctx,
    project: &str,
    slugs: &[String],
    lesson: &str,
) -> Result<VerbOutput, MedhaError> {
    let policy = config::read_land(ctx.env)?;
    let file = find_project_in_vault(&ctx.vault, project)?;
    let dir = dir_of(&file);
    let doc = Document::from_bytes(&read_snapshot(&file)?)?;
    let work = run_dir(&dir, &doc);
    let repo = repo_of(&file, &doc, ctx.env);
    let mut say = Say::default();

    let mut candidates: Vec<&TaskBlock> = Vec::new();
    for slug in slugs {
        let Some(task) = doc.find_task(slug)? else {
            say.refuse(3, slug, &format!("{slug} not found in {project}"));
            continue;
        };
        match task.status() {
            Some("done") => say.out.push_str(&format!("{slug}: already done\n")),
            Some("review") => candidates.push(task),
            _ => say.refuse(4, slug, &format!("{slug} is not in review")),
        }
    }
    if slugs.is_empty() {
        candidates = doc
            .tasks()
            .iter()
            .filter(|task| task.status() == Some("review"))
            .collect();
    }
    if candidates.is_empty() {
        return Ok(VerbOutput {
            stdout: format!("nothing in review in {project}\n"),
            exit_code: 1,
            ..VerbOutput::default()
        });
    }

    let mut ready: Vec<(&TaskBlock, u8)> = Vec::new();
    for task in candidates {
        let slug = task.slug().unwrap_or_default();
        let run = task
            .last_block(&BlockKind::Run)
            .map_or("", |block| block.value.as_str());
        let (score, notes) = score::assess(&work, run, task);
        if score.value < policy.threshold {
            let why = if notes.is_empty() {
                String::new()
            } else {
                format!(" ({})", notes.join(" · "))
            };
            say.refuse(
                6,
                slug,
                &format!(
                    "refusing: {slug} scores {} below land.threshold {}{why}",
                    score.value, policy.threshold
                ),
            );
            continue;
        }
        ready.push((task, score.value));
    }

    // Landing without a lesson would merge the work and then fail to close it.
    if policy.transport != Transport::None
        && !ready.is_empty()
        && normalize_words(lesson).is_empty()
    {
        return Ok(VerbOutput {
            stderr: "medha: closing a task needs a lesson: --lesson \"<what you would want to know next time>\"\n"
                .to_owned(),
            exit_code: 9,
            ..VerbOutput::default()
        });
    }

    let mut landed: Vec<String> = Vec::new();
    for (task, value) in ready {
        let slug = task.slug().unwrap_or_default().to_owned();
        let Some(row) = row_of(task) else {
            continue;
        };
        let moved = match policy.transport {
            Transport::None => Ok(false),
            Transport::Pr => merge_pr(&work, &row, ctx.wait, ctx.clock, &dir).map(|()| true),
            Transport::Push => push_main(&work, &row).map(|()| true),
        };
        match moved {
            Ok(true) => {
                say.out.push_str(&format!(
                    "{slug}: landed through {} · confidence {value}\n",
                    policy.transport.as_str()
                ));
                landed.push(slug);
            }
            Ok(false) => say.out.push_str(&format!(
                "{slug}: confidence {value} · transport {} left it in review\n",
                policy.transport.as_str()
            )),
            Err((code, why)) => say.refuse(
                code,
                &slug,
                &format!("refusing: {slug} did not land: {why}"),
            ),
        }
    }

    // A squash merge leaves no commit behind to be an ancestor of main, so a transport
    // that reported success is its own proof; only the `none` transport asks git again.
    let (closing, only_merged) = if landed.is_empty() {
        (
            already_on_main(&doc, repo.as_deref(), slugs, &mut Prs::default()),
            true,
        )
    } else {
        (landed, false)
    };
    if closing.is_empty() {
        return Ok(say.finish());
    }
    let closed = accept(ctx, project, false, only_merged, &closing, lesson)?;
    say.out.push_str(&closed.stdout);
    say.err.push_str(&closed.stderr);
    say.worst = say.worst.max(closed.exit_code);
    Ok(say.finish())
}

fn back(ctx: &Ctx, project: &str, slug: &str, reason: &str) -> Result<VerbOutput, MedhaError> {
    let file = find_project_in_vault(&ctx.vault, project)?;
    let options = LockOptions::from_env(ctx.env, ctx.cli.wait.as_deref())?;
    let _guard = lock::acquire_with(&dir_of(&file), &options, ctx.env)?;
    let before = read_snapshot(&file)?;
    let mut doc = Document::from_bytes(&before)?;
    let task = doc
        .find_task(slug)?
        .filter(|task| task.status() == Some("review"))
        .ok_or_else(|| MedhaError::Contract(format!("{slug} is not in review")))?;
    let attempt = task.blocks_of(&BlockKind::Run).count().max(1);
    let proposed = block_of(task, &BlockKind::Trace)
        .split(" · ")
        .next()
        .filter(|first| !first.is_empty() && !first.contains('!'))
        .unwrap_or("no trace yet");
    let entry = safe_text(&format!("{attempt} · {proposed} · {reason}"));
    let known = task
        .blocks_of(&BlockKind::Rejected)
        .any(|block| block.value == entry);
    let run = task
        .block(&BlockKind::Run)
        .map(|block| format!("{} · back: {reason}", block.value));
    doc.set_status(slug, "in-progress")?;
    let mut human = format!("{slug}: back to in-progress ({reason})");
    if known {
        human.push_str(" · already in the rejected list");
    } else {
        doc.append_block(slug, BlockKind::Rejected, &entry)?;
        if let Some(run) = run {
            doc.upsert_block(slug, BlockKind::Run, &safe_text(&run))?;
        }
    }
    commit(&file, doc.render_bytes(), Some(&before))?;
    Ok(VerbOutput::new(format!("{human}\n"), String::new()))
}

fn usage(text: &str) -> MedhaError {
    MedhaError::Usage(format!("usage: medha queue {text}"))
}

pub fn run(
    cli: &Cli,
    args: &QueueArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let closing = args.accept || args.accept_merged || args.land;
    if (args.force && !args.accept)
        || ((args.yes || args.dry_run) && !args.accept_merged)
        || (args.lesson.is_some() && !closing)
    {
        return Err(usage(
            "[--accept [--force] | --accept-merged [--yes] [--dry-run] | --land] [--lesson TEXT] ...",
        ));
    }
    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    let ctx = Ctx {
        cli,
        vault,
        env,
        clock,
        wait: args.poll_seconds,
    };
    let lesson = args
        .lesson
        .as_deref()
        .map(|text| one_line(text, true))
        .unwrap_or_default();
    let rest = args.args.as_slice();
    let first = rest.first().map(String::as_str);
    if args.accept {
        match rest {
            [project, slugs @ ..] if !slugs.is_empty() => {
                accept(&ctx, project, args.force, false, slugs, &lesson)
            }
            _ => Err(usage(
                "--accept <project> <slug>... --lesson TEXT [--force]",
            )),
        }
    } else if args.accept_merged {
        match rest {
            [project] => accept_merged(&ctx, project, args.yes && !args.dry_run, &lesson),
            _ => Err(usage("--accept-merged <project> [--yes] [--dry-run]")),
        }
    } else if args.land {
        match rest {
            [project, slugs @ ..] => land(&ctx, project, slugs, &lesson),
            _ => Err(usage("--land <project> [<slug>...] --lesson TEXT")),
        }
    } else if args.back {
        match rest {
            [project, slug, reason] => {
                let reason = one_line(reason, true);
                if reason.is_empty() {
                    return Err(usage(
                        "--back <project> <slug> <reason>: the reason is blank",
                    ));
                }
                back(&ctx, project, slug, &reason)
            }
            _ => Err(usage("--back <project> <slug> <reason>")),
        }
    } else if rest.len() > 1 {
        Err(usage(
            "[<project>] | --digest [<project>] | --weekly [<project>]",
        ))
    } else if args.digest {
        digest(&ctx, first)
    } else if args.weekly {
        weekly::run(&ctx, first)
    } else {
        list(&ctx, first)
    }
}
