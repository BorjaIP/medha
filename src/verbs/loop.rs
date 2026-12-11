use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use chrono::NaiveDateTime;

use crate::budget;
use crate::cli::{Cli, LoopArgs};
use crate::clock::{self, Clock};
use crate::config;
use crate::error::{LoopStop, MedhaError};
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, LockOptions};
use crate::verbs::{
    self, VerbOutput, block_of, commit, dir_of, git_output, io_failure, read_snapshot, run_dir,
    shell, stamp,
};

const SUITE: &str = "tests/run.sh";
const STALL_NOTE: &str = " · 2 rounds without shrinking";

fn usage() -> MedhaError {
    MedhaError::Usage(
        "usage: medha loop <kpi|round-start|round-end|status|check> [--project P]\n       \
         medha loop round-end --kpi <NUMBER> [--failing <COUNT>]\n       \
         medha loop <stop|plan-stamp|plan-verify> <SLUG> [--project P]"
            .to_owned(),
    )
}

fn problem(path: &Path, line: Option<usize>, message: &str) -> MedhaError {
    MedhaError::Contract(match line {
        Some(line) => format!("{}:{line}: {message}", path.display()),
        None => format!("{}: {message}", path.display()),
    })
}

fn refused(path: &Path, message: String) -> MedhaError {
    MedhaError::Refusal(format!("{}: {message}", path.display()))
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn is_number(text: &str) -> bool {
    let rest = text
        .strip_prefix('+')
        .or_else(|| text.strip_prefix('-'))
        .unwrap_or(text);
    let (mantissa, exponent) = match rest.split_once(['e', 'E']) {
        Some(pair) => pair,
        None => (rest, ""),
    };
    if mantissa.len() != rest.len() {
        let exponent = exponent
            .strip_prefix('+')
            .or_else(|| exponent.strip_prefix('-'))
            .unwrap_or(exponent);
        if !digits(exponent) {
            return false;
        }
    }
    match mantissa.split_once('.') {
        Some((whole, fraction)) => {
            (whole.is_empty() || digits(whole))
                && digits(fraction)
                && !(whole.is_empty() && fraction.is_empty())
        }
        None => digits(mantissa),
    }
}

fn number(text: &str) -> f64 {
    text.parse::<f64>().unwrap_or(0.0)
}

fn whole(value: f64) -> String {
    format!("{value:.0}")
}

fn g10(value: f64) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    let exponent = value.abs().log10().floor() as i32;
    if !(-4..10).contains(&exponent) {
        let text = format!("{value:.9e}");
        let (mantissa, power) = text.split_once('e').unwrap_or((text.as_str(), "0"));
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        let power = power.parse::<i32>().unwrap_or(0);
        return format!(
            "{mantissa}e{}{:02}",
            if power < 0 { "-" } else { "+" },
            power.abs()
        );
    }
    let decimals = usize::try_from(9 - exponent).unwrap_or(0);
    let text = format!("{value:.decimals$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text
    }
}

fn delta_of(value: &str, previous: &str) -> String {
    if previous.is_empty() {
        return "unknown".to_owned();
    }
    let delta = number(value) - number(previous);
    let rendered = g10(delta);
    if delta > 0.0 {
        format!("+{rendered}")
    } else {
        rendered
    }
}

fn comment_start(text: &str) -> Option<usize> {
    let mut previous = '\0';
    for (at, c) in text.char_indices() {
        if c == '#' && (at == 0 || previous == ' ' || previous == '\t') {
            return Some(at);
        }
        previous = c;
    }
    None
}

fn scalar(raw: &str) -> Result<String, String> {
    let text = raw.trim_start_matches([' ', '\t']);
    let quote = text.chars().next().filter(|c| matches!(c, '"' | '\''));
    let Some(quote) = quote else {
        let value = comment_start(text).map_or(text, |at| &text[..at]);
        return Ok(value.trim_end_matches([' ', '\t']).to_owned());
    };
    let mut out = String::new();
    let mut rest = String::new();
    let mut iter = text.char_indices().skip(1);
    while let Some((at, c)) = iter.next() {
        if quote == '"' {
            if c == '\\' {
                match iter.next() {
                    Some((_, next)) => match next {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        other => {
                            out.push('\\');
                            out.push(other);
                        }
                    },
                    None => return Err("unterminated quote".to_owned()),
                }
                continue;
            }
            if c == '"' {
                rest = text[at + 1..].to_owned();
                break;
            }
            out.push(c);
        } else {
            if c == '\'' {
                if text[at..].chars().nth(1) == Some('\'') {
                    out.push('\'');
                    iter.next();
                    continue;
                }
                rest = text[at + 1..].to_owned();
                break;
            }
            out.push(c);
        }
    }
    if rest.is_empty() && !text.ends_with(quote) {
        return Err("unterminated quote".to_owned());
    }
    let after = rest.trim_start_matches([' ', '\t']);
    if !after.is_empty() && !after.starts_with('#') {
        return Err("text after the closing quote".to_owned());
    }
    Ok(out)
}

fn split_kpi(value: &str) -> Result<(String, String), String> {
    let tail = "kpi: must end in --direction up|down|none";
    let Some(at) = value.rfind("--direction") else {
        return Err(tail.to_owned());
    };
    let before = &value[..at];
    let command = before.trim_end_matches([' ', '\t']);
    if command.len() == before.len() || command.is_empty() {
        if before.is_empty() || command.is_empty() {
            return Err("kpi: no command before --direction".to_owned());
        }
        return Err(tail.to_owned());
    }
    let after = &value[at + "--direction".len()..];
    let word = after.trim_start_matches([' ', '\t']);
    if word.len() == after.len() || word.is_empty() || word.contains([' ', '\t']) {
        return Err(tail.to_owned());
    }
    if !matches!(word, "up" | "down" | "none") {
        return Err(format!("kpi: --direction {word} is not up|down|none"));
    }
    Ok((command.to_owned(), word.to_owned()))
}

fn check_gates(value: &str) -> Result<(), String> {
    if !(value.starts_with('[') && value.ends_with(']')) {
        return Err("gates: expected a list like [plan, review]".to_owned());
    }
    for item in value[1..value.len() - 1].split(',') {
        let gate = item.trim_matches([' ', '\t']);
        if !matches!(gate, "plan" | "review") {
            return Err(format!("gates: unknown gate \"{gate}\""));
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dim {
    Tokens,
    Wall,
    Calls,
    Attempts,
}

fn cap(
    path: &Path,
    line: usize,
    key: &str,
    dim: Dim,
    value: &str,
    suffix: &str,
) -> Result<u64, MedhaError> {
    let unreadable = || problem(path, Some(line), &format!("{key}: cannot read \"{value}\""));
    if value.contains(',') {
        return Err(unreadable());
    }
    if !suffix.is_empty() && !digits(value) {
        return Err(unreadable());
    }
    let parsed = budget::parse_budget(&format!("{value}{suffix}")).map_err(|_| unreadable())?;
    let amount = match dim {
        Dim::Tokens => parsed.tokens,
        Dim::Wall => parsed.wall,
        Dim::Calls => parsed.calls,
        Dim::Attempts => parsed.attempts,
    };
    amount.ok_or_else(unreadable)
}

fn stage(
    path: &Path,
    line: usize,
    name: &str,
    value: &str,
    seen: &mut HashSet<(String, String)>,
) -> Result<(), MedhaError> {
    let fail = |message: String| problem(path, Some(line), &message);
    let Some(inner) = value
        .strip_prefix('{')
        .and_then(|text| text.strip_suffix('}'))
    else {
        return Err(fail(format!(
            "stages.{name}: expected {{model: <name>, tokens: <cap>}}"
        )));
    };
    let mut model = String::new();
    for item in inner.split(',') {
        let Some((key, rest)) = item_key(item) else {
            return Err(fail(format!("stages.{name}: cannot read \"{item}\"")));
        };
        if !seen.insert((name.to_owned(), key.to_owned())) {
            return Err(fail(format!("stages.{name}.{key} is declared twice")));
        }
        let value = scalar(rest).map_err(|why| fail(format!("stages.{name}.{key}: {why}")))?;
        if key == "model" {
            model = value;
        } else if key == "tokens" {
            cap(
                path,
                line,
                &format!("stages.{name}.tokens"),
                Dim::Tokens,
                &value,
                "",
            )?;
        } else {
            return Err(fail(format!("unknown key stages.{name}.{key}")));
        }
    }
    if model.is_empty() {
        return Err(fail(format!("stages.{name}: a stage needs a model")));
    }
    Ok(())
}

fn item_key(item: &str) -> Option<(&str, &str)> {
    let trimmed = item.trim_start_matches([' ', '\t']);
    let mut end = 0;
    for c in trimmed.chars() {
        if c.is_ascii_lowercase() || c == '_' {
            end += 1;
        } else {
            break;
        }
    }
    if end == 0 {
        return None;
    }
    let rest = trimmed[end..].trim_start_matches([' ', '\t']);
    let rest = rest.strip_prefix(':')?;
    Some((&trimmed[..end], rest))
}

fn key_at(line: &str, indented: bool) -> Option<(&str, &str)> {
    let mut rest = line;
    if indented {
        rest = rest.strip_prefix([' ', '\t'])?;
        rest = rest.trim_start_matches([' ', '\t']);
    } else if rest.starts_with([' ', '\t']) {
        return None;
    }
    let first = rest.chars().next()?;
    if !(first.is_ascii_alphabetic() || first == '_') {
        return None;
    }
    let mut end = first.len_utf8();
    for (at, c) in rest.char_indices().skip(1) {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            end = at + c.len_utf8();
        } else {
            break;
        }
    }
    let mut at = end;
    if indented {
        while matches!(rest.as_bytes().get(at), Some(b' ' | b'\t')) {
            at += 1;
        }
    }
    if rest.as_bytes().get(at) != Some(&b':') {
        return None;
    }
    Some((&rest[..end], &rest[at + 1..]))
}

struct Contract {
    round: u64,
    kpi: String,
    direction: String,
    /// The objective the loop runs to: a shell line that exits 0 when it is met.
    stop: Option<String>,
    tokens: u64,
    wall: u64,
    calls: u64,
    attempts: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Body,
    Budget,
    Stages,
}

#[allow(clippy::too_many_lines)]
fn contract(path: &Path, text: &str) -> Result<Contract, MedhaError> {
    let fail = |line: usize, message: &str| problem(path, Some(line), message);
    let mut closed = false;
    let mut section = Section::Body;
    let mut seen: HashSet<String> = HashSet::new();
    let mut staged: HashSet<(String, String)> = HashSet::new();
    let mut stages = 0usize;
    let mut round = None;
    let mut kpi = None;
    let mut direction = None;
    let mut stop = None;
    let mut tokens = None;
    let mut wall = None;
    let mut calls = None;
    let mut attempts = None;

    for (index, raw) in text.split('\n').enumerate() {
        let line = index + 1;
        if index == 0 {
            if raw != "---" {
                return Err(fail(1, "no frontmatter: loop.md must start with ---"));
            }
            continue;
        }
        let body = raw.strip_suffix('\r').unwrap_or(raw);
        if body.trim_end_matches([' ', '\t']) == "---" {
            closed = true;
            break;
        }
        let trimmed = body.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((key, rest)) = key_at(body, false) {
            if !matches!(
                key,
                "project" | "milestone" | "round" | "kpi" | "gates" | "budget" | "stages" | "stop"
            ) {
                return Err(fail(line, &format!("unknown key {key}")));
            }
            if !seen.insert(key.to_owned()) {
                return Err(fail(line, &format!("{key} is declared twice")));
            }
            let value = scalar(rest).map_err(|why| fail(line, &why))?;
            section = Section::Body;
            if matches!(key, "budget" | "stages") {
                if !value.is_empty() {
                    return Err(fail(
                        line,
                        &format!("{key}: its entries go on the indented lines below"),
                    ));
                }
                section = if key == "budget" {
                    Section::Budget
                } else {
                    Section::Stages
                };
                continue;
            }
            if value.is_empty() {
                return Err(fail(line, &format!("{key} is empty")));
            }
            match key {
                "round" => {
                    if !digits(&value) || value.len() > 9 {
                        return Err(fail(line, &format!("round: \"{value}\" is not a number")));
                    }
                    round = value.parse::<u64>().ok();
                }
                "kpi" => {
                    let (command, dir) = split_kpi(&value).map_err(|why| fail(line, &why))?;
                    kpi = Some(command);
                    direction = Some(dir);
                }
                "gates" => check_gates(&value).map_err(|why| fail(line, &why))?,
                "stop" => stop = Some(value),
                _ => {}
            }
        } else if section != Section::Body {
            let Some((key, rest)) = key_at(body, true) else {
                return Err(fail(line, &format!("cannot read \"{body}\"")));
            };
            let slot = format!(
                "{}.{key}",
                if section == Section::Budget {
                    "budget"
                } else {
                    "stages"
                }
            );
            if !seen.insert(slot.clone()) {
                return Err(fail(line, &format!("{slot} is declared twice")));
            }
            let value = scalar(rest).map_err(|why| fail(line, &why))?;
            if section == Section::Budget {
                match key {
                    "tokens" => {
                        tokens = Some(cap(path, line, "budget.tokens", Dim::Tokens, &value, "")?)
                    }
                    "wall" => wall = Some(cap(path, line, "budget.wall", Dim::Wall, &value, "")?),
                    "calls" => {
                        calls = Some(cap(path, line, "budget.calls", Dim::Calls, &value, "c")?)
                    }
                    "attempts" => {
                        attempts = Some(cap(
                            path,
                            line,
                            "budget.attempts",
                            Dim::Attempts,
                            &value,
                            "a",
                        )?)
                    }
                    other => return Err(fail(line, &format!("unknown key budget.{other}"))),
                }
            } else {
                if !matches!(key, "plan" | "apply" | "verify") {
                    return Err(fail(line, &format!("unknown key stages.{key}")));
                }
                stage(path, line, key, &value, &mut staged)?;
                stages += 1;
            }
        } else {
            return Err(fail(line, &format!("cannot read \"{body}\"")));
        }
    }

    if !closed {
        return Err(problem(path, None, "the frontmatter is not closed"));
    }
    for key in [
        "project",
        "milestone",
        "round",
        "kpi",
        "gates",
        "budget",
        "stages",
    ] {
        if !seen.contains(key) {
            return Err(problem(path, None, &format!("missing key {key}")));
        }
    }
    for (dim, value) in [
        ("tokens", tokens),
        ("wall", wall),
        ("calls", calls),
        ("attempts", attempts),
    ] {
        if value.is_none() {
            return Err(problem(path, None, &format!("missing key budget.{dim}")));
        }
    }
    if stages == 0 {
        return Err(problem(path, None, "stages is empty"));
    }
    Ok(Contract {
        round: round.unwrap_or(0),
        kpi: kpi.unwrap_or_default(),
        direction: direction.unwrap_or_default(),
        stop,
        tokens: tokens.unwrap_or(0),
        wall: wall.unwrap_or(0),
        calls: calls.unwrap_or(0),
        attempts: attempts.unwrap_or(0),
    })
}

struct World {
    dir: PathBuf,
    note: PathBuf,
    loop_md: PathBuf,
    log: PathBuf,
    doc: Document,
    contract: Contract,
}

impl World {
    fn run_dir(&self) -> PathBuf {
        run_dir(&self.dir, &self.doc)
    }

    fn options(
        &self,
        cli: &Cli,
        env: &dyn Fn(&str) -> Option<OsString>,
    ) -> Result<LockOptions, MedhaError> {
        Ok(LockOptions::from_env(env, cli.wait.as_deref())?)
    }
}

fn last_segment(text: &str) -> String {
    let trimmed = text.trim_end_matches('/');
    let trimmed = trimmed.strip_suffix(".git").unwrap_or(trimmed);
    let base = trimmed.rsplit('/').next().unwrap_or(trimmed);
    base.rsplit(':').next().unwrap_or(base).to_owned()
}

fn find_project(
    cli: &Cli,
    selected: Option<&str>,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<PathBuf, MedhaError> {
    if let Some(selected) = selected {
        let direct = Path::new(selected);
        if direct.join("project.md").is_file() {
            return Ok(direct.to_path_buf());
        }
        let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
        let joined = vault.join("medha").join(selected);
        if joined.join("project.md").is_file() {
            return Ok(joined);
        }
        return verbs::find_project_in_vault(&vault, selected).map(|file| dir_of(&file));
    }
    let cwd = std::env::current_dir().map_err(|err| io_failure(Path::new("."), &err))?;
    if cwd.join("project.md").is_file() && cwd.join("loop.md").is_file() {
        return Ok(cwd);
    }
    let Some(top) = git_output(&cwd, &["rev-parse", "--show-toplevel"]) else {
        return Err(MedhaError::Usage(
            "not in a repository: pass --project <name|dir>".to_owned(),
        ));
    };
    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    let mut found: Option<PathBuf> = None;
    for (_, note) in verbs::project_entries(&vault)? {
        let Ok(doc) = Document::read_file(&note) else {
            continue;
        };
        let project = dir_of(&note);
        let dir = run_dir(&project, &doc);
        let matched = if dir.is_dir() {
            git_output(&dir, &["rev-parse", "--show-toplevel"]).as_deref() == Some(top.as_str())
        } else {
            last_segment(&dir.to_string_lossy()) == last_segment(&top)
        };
        if !matched {
            continue;
        }
        if found.is_some() {
            return Err(MedhaError::Usage(format!(
                "several projects claim {top}: pass --project"
            )));
        }
        found = Some(project);
    }
    Ok(found.unwrap_or_else(|| vault.join("medha").join(last_segment(&top))))
}

#[derive(Default)]
struct Logged {
    start: String,
    start_kpi: String,
    baseline: String,
    gates: i64,
    tokens: f64,
    calls: f64,
    attempts: i64,
    end: String,
    end_kpi: String,
    previous: String,
    counts: Vec<String>,
}

fn after(text: &str, word: &str) -> String {
    text.strip_prefix(word)
        .and_then(|rest| rest.strip_prefix(' '))
        .unwrap_or("")
        .to_owned()
}

fn calls_in(first: &str) -> f64 {
    first
        .split(", ")
        .skip(1)
        .find_map(|part| {
            let digits = part.strip_suffix(" calls")?;
            digits
                .bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| digits.parse::<f64>().unwrap_or(0.0))
        })
        .unwrap_or(0.0)
}

#[allow(clippy::too_many_lines)]
fn read_log(path: &Path, want: u64) -> Option<Logged> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut started: HashMap<u64, String> = HashMap::new();
    let mut values: HashMap<u64, String> = HashMap::new();
    let mut baseline: HashMap<u64, String> = HashMap::new();
    let mut gates: HashMap<u64, i64> = HashMap::new();
    let mut ended: HashMap<u64, String> = HashMap::new();
    let mut closing: HashMap<u64, String> = HashMap::new();
    let mut spent: HashMap<u64, f64> = HashMap::new();
    let mut calls: HashMap<u64, f64> = HashMap::new();
    let mut attempts: HashMap<u64, i64> = HashMap::new();
    let mut failing: HashMap<u64, String> = HashMap::new();
    let mut current = 0u64;

    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let mut fields = line.split(" · ");
        let Some(first) = fields.next() else {
            continue;
        };
        let rest: Vec<&str> = fields.collect();
        let head: Vec<&str> = first.split_whitespace().collect();
        let Some(marker) = head.first() else {
            continue;
        };
        let round_of = head
            .get(1)
            .and_then(|text| text.parse::<u64>().ok())
            .filter(|_| digits(head.get(1).copied().unwrap_or("")));
        match *marker {
            "**Round:**" => {
                let second = rest.first().copied().unwrap_or("");
                if second.starts_with("failing ") {
                    if let Some(round) = round_of {
                        failing.insert(round, after(second, "failing"));
                    }
                    continue;
                }
                let Some(round) = round_of else {
                    continue;
                };
                current = round;
                failing.remove(&round);
                started.insert(round, after(second, "started"));
                values.insert(round, after(rest.get(1).copied().unwrap_or(""), "kpi"));
                baseline.remove(&round);
                gates.remove(&round);
                ended.remove(&round);
                closing.remove(&round);
                spent.remove(&round);
                calls.remove(&round);
                attempts.remove(&round);
            }
            "**Round-baseline:**" => {
                if let Some(round) = round_of {
                    baseline.insert(round, after(rest.first().copied().unwrap_or(""), "exit"));
                }
            }
            "**Gate:**" => {
                *gates.entry(current).or_insert(0) += 1;
            }
            "**Attempt:**" => {
                if ended.get(&current).is_none_or(String::is_empty) {
                    *attempts.entry(current).or_insert(0) += 1;
                }
            }
            "**Budget:**" => {
                let open = ended.get(&current).is_none_or(String::is_empty);
                if head.get(1).copied() == Some("spent") && open {
                    let tokens = head
                        .get(2)
                        .and_then(|text| text.parse::<f64>().ok())
                        .unwrap_or(0.0);
                    *spent.entry(current).or_insert(0.0) += tokens;
                    *calls.entry(current).or_insert(0.0) += calls_in(first);
                }
            }
            "**Round-end:**" => {
                if let Some(round) = round_of {
                    ended.insert(round, after(rest.first().copied().unwrap_or(""), "ended"));
                    closing.insert(round, after(rest.get(1).copied().unwrap_or(""), "kpi"));
                }
            }
            _ => {}
        }
    }

    let start = started.get(&want)?.clone();
    let mut previous = String::new();
    if let Some(before) = want.checked_sub(1)
        && started.contains_key(&before)
    {
        let closing_before = closing.get(&before).cloned().unwrap_or_default();
        previous = if closing_before.is_empty() {
            values.get(&before).cloned().unwrap_or_default()
        } else {
            closing_before
        };
    }
    let mut counts: Vec<String> = Vec::new();
    let mut round = want;
    while round >= 1 && counts.len() < 3 {
        if let Some(count) = failing.get(&round) {
            counts.insert(0, count.clone());
        }
        round -= 1;
    }
    Some(Logged {
        start,
        start_kpi: values.get(&want).cloned().unwrap_or_default(),
        baseline: baseline.get(&want).cloned().unwrap_or_default(),
        gates: gates.get(&want).copied().unwrap_or(0),
        tokens: spent.get(&want).copied().unwrap_or(0.0),
        calls: calls.get(&want).copied().unwrap_or(0.0),
        attempts: attempts.get(&want).copied().unwrap_or(0),
        end: ended.get(&want).cloned().unwrap_or_default(),
        end_kpi: closing.get(&want).cloned().unwrap_or_default(),
        previous,
        counts,
    })
}

fn current_round(world: &World) -> Result<Logged, MedhaError> {
    if world.contract.round < 1 {
        return Err(MedhaError::Usage("no round has been started".to_owned()));
    }
    read_log(&world.log, world.contract.round).ok_or_else(|| {
        MedhaError::Usage(format!(
            "{} has no **Round:** line for round {}",
            world.log.display(),
            world.contract.round
        ))
    })
}

fn parse_stamp(text: &str) -> Result<NaiveDateTime, MedhaError> {
    NaiveDateTime::parse_from_str(text, clock::FORMAT)
        .map_err(|_| MedhaError::Contract(format!("cannot read the time {text:?}")))
}

fn round_wall(logged: &Logged, now: &str) -> Result<i64, MedhaError> {
    let end = if logged.end.is_empty() {
        now
    } else {
        &logged.end
    };
    let start = parse_stamp(&logged.start)?;
    let end = parse_stamp(end)?;
    Ok(end.signed_duration_since(start).num_seconds())
}

fn measure(reason: LoopStop, logged: &Logged, wall: i64, contract: &Contract) -> (String, bool) {
    match reason {
        LoopStop::BudgetTokens => {
            let detail = format!("{}/{}", whole(logged.tokens), contract.tokens);
            let stop = logged.tokens >= contract.tokens as f64;
            (detail, stop)
        }
        LoopStop::BudgetWall => {
            let detail = format!("{wall}s/{}s", contract.wall);
            let stop = wall >= i64::try_from(contract.wall).unwrap_or(i64::MAX);
            (detail, stop)
        }
        LoopStop::BudgetCalls => {
            let detail = format!("{}/{}", whole(logged.calls), contract.calls);
            let stop = logged.calls >= contract.calls as f64;
            (detail, stop)
        }
        LoopStop::BudgetAttempts => {
            let detail = format!("{}/{}", logged.attempts, contract.attempts);
            let stop = logged.attempts >= i64::try_from(contract.attempts).unwrap_or(i64::MAX);
            (detail, stop)
        }
        LoopStop::Stall => {
            let detail = if logged.counts.is_empty() {
                "unknown".to_owned()
            } else {
                logged.counts.join(",")
            };
            let stop = logged.counts.len() == 3
                && logged
                    .counts
                    .iter()
                    .all(|count| digits(count) && count.len() <= 9)
                && number(logged.counts.last().map_or("0", String::as_str)) > 0.0
                && number(logged.counts.last().map_or("0", String::as_str))
                    >= number(logged.counts.first().map_or("0", String::as_str));
            (detail, stop)
        }
        LoopStop::Regression => {
            let ended = if logged.end_kpi.is_empty() {
                &logged.start_kpi
            } else {
                &logged.end_kpi
            };
            let previous = if logged.previous.is_empty() {
                &logged.start_kpi
            } else {
                &logged.previous
            };
            let detail = format!("{ended}/{previous}");
            let stop = match contract.direction.as_str() {
                "up" => number(ended) < number(previous),
                "down" => number(ended) > number(previous),
                _ => false,
            };
            (detail, stop)
        }
        LoopStop::RedBaseline => {
            let baseline = if logged.baseline.is_empty() {
                "unknown"
            } else {
                &logged.baseline
            };
            (format!("{baseline}/0"), logged.baseline != "0")
        }
        LoopStop::Goal => {
            let Some(line) = contract.stop.as_deref() else {
                return (String::new(), false);
            };
            let met = shell(line).output().is_ok_and(|out| out.status.success());
            (line.to_owned(), met)
        }
        LoopStop::Gate => (format!("{}/0", logged.gates), logged.gates > 0),
    }
}

fn run_kpi(world: &World, stderr: &mut String) -> Result<String, MedhaError> {
    let dir = world.run_dir();
    if !dir.is_dir() {
        return Err(MedhaError::Contract(format!(
            "the KPI would run in {}, which does not exist",
            dir.display()
        )));
    }
    let output = Command::new("bash")
        .arg("-c")
        .arg(&world.contract.kpi)
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| io_failure(&dir, &err))?;
    stderr.push_str(&String::from_utf8_lossy(&output.stderr));
    let command = world.contract.kpi.trim();
    if !output.status.success() {
        let code = output.status.code().unwrap_or(1);
        return Err(MedhaError::Contract(format!(
            "the KPI command exited {code}: {command}"
        )));
    }
    let value = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if !is_number(&value) {
        return Err(MedhaError::Contract(format!(
            "the KPI command did not print one number: {command}"
        )));
    }
    Ok(value)
}

fn run_suite(dir: &Path, log: Option<&Path>) -> Result<i32, MedhaError> {
    let mut command = Command::new("bash");
    command
        .arg(SUITE)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(path) = log {
        let file = std::fs::File::create(path).map_err(|err| io_failure(path, &err))?;
        let copy = file.try_clone().map_err(|err| io_failure(path, &err))?;
        command.stdout(file).stderr(copy);
    }
    let status = command.status().map_err(|err| io_failure(dir, &err))?;
    Ok(status.code().unwrap_or(1))
}

fn failing_line(line: &str) -> bool {
    ["FAIL", "FAILED", "not ok"].iter().any(|prefix| {
        line.strip_prefix(prefix)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t', ':']))
    })
}

fn failing_count(log: &Path, code: i32) -> Result<u64, MedhaError> {
    let text = std::fs::read(log).map_err(|err| io_failure(log, &err))?;
    let text = String::from_utf8_lossy(&text);
    let mut count = text.split('\n').filter(|line| failing_line(line)).count();
    if code != 0 && count == 0 {
        count = 1;
    }
    Ok(u64::try_from(count).unwrap_or(u64::MAX))
}

fn append_log(log: &Path, text: &str) -> Result<(), MedhaError> {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .map_err(|err| MedhaError::Usage(format!("cannot write {}: {err}", log.display())))?;
    file.write_all(text.as_bytes())
        .map_err(|err| MedhaError::Usage(format!("cannot write {}: {err}", log.display())))
}

fn head_sha(dir: &Path) -> String {
    git_output(dir, &["rev-parse", "--short=7", "HEAD"]).unwrap_or_else(|| "no-git".to_owned())
}

fn bump_round(text: &str, round: u64) -> String {
    let mut out = String::with_capacity(text.len() + 4);
    let mut closed = false;
    for (index, part) in text.split_inclusive('\n').enumerate() {
        let line = part.strip_suffix('\n').unwrap_or(part);
        let body = line.strip_suffix('\r').unwrap_or(line);
        if index > 0 && body.trim_end_matches([' ', '\t']) == "---" {
            closed = true;
        }
        if !closed
            && body.starts_with("round:")
            && let Some(at) = body.find(|c: char| c.is_ascii_digit())
        {
            let end = body[at..]
                .find(|c: char| !c.is_ascii_digit())
                .map_or(body.len(), |offset| at + offset);
            out.push_str(&line[..at]);
            out.push_str(&round.to_string());
            out.push_str(&line[end..]);
            if part.ends_with('\n') {
                out.push('\n');
            }
            continue;
        }
        out.push_str(part);
    }
    out
}

#[allow(clippy::too_many_lines)]
fn dispatch(
    world: &World,
    command: &str,
    operand: Option<&str>,
    args: &LoopArgs,
    cli: &Cli,
    now: &str,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let mut stderr = String::new();
    let stdout = match command {
        "kpi" => {
            let value = run_kpi(world, &mut stderr)?;
            let mut previous = String::new();
            if world.contract.round >= 1
                && let Some(logged) = read_log(&world.log, world.contract.round)
            {
                previous = if !logged.end_kpi.is_empty() {
                    logged.end_kpi.clone()
                } else if !logged.previous.is_empty() {
                    logged.previous.clone()
                } else {
                    logged.start_kpi.clone()
                };
            }
            format!(
                "{value} {} {}\n",
                world.contract.direction,
                delta_of(&value, &previous)
            )
        }
        "round-start" => {
            let value = run_kpi(world, &mut stderr)?;
            let dir = world.run_dir();
            stderr.push_str(&format!(
                "medha: running the baseline in {}: bash {SUITE}\n",
                dir.display()
            ));
            let baseline = run_suite(&dir, None)?;
            let options = world.options(cli, env)?;
            let guard = lock::acquire_with(&world.dir, &options, env)?;
            let before = read_snapshot(&world.loop_md)?;
            let text = String::from_utf8_lossy(&before);
            let round = contract(&world.loop_md, &text)?.round + 1;
            let after = bump_round(&text, round);
            commit(&world.loop_md, after.as_bytes(), Some(&before))?;
            if let Some(dir) = world.log.parent() {
                std::fs::create_dir_all(dir).map_err(|err| {
                    MedhaError::Usage(format!("cannot create {}: {err}", dir.display()))
                })?;
            }
            append_log(
                &world.log,
                &format!(
                    "**Round:** {round} · started {now} · kpi {value}\n\
                     **Round-baseline:** {round} · exit {baseline}\n"
                ),
            )?;
            drop(guard);
            format!("round {round} started · kpi {value} · baseline exit {baseline}\n")
        }
        "round-end" => {
            let given = args.kpi.as_deref().ok_or_else(usage)?;
            if !is_number(given) {
                return Err(MedhaError::Usage(format!(
                    "--kpi takes one number, got \"{given}\""
                )));
            }
            let failing = match args.failing.as_deref() {
                None => None,
                Some(text) => {
                    if text.is_empty() || text.len() > 9 || !digits(text) {
                        return Err(MedhaError::Usage(format!(
                            "--failing takes a count, got \"{text}\""
                        )));
                    }
                    Some(text.parse::<u64>().map_err(|_| usage())?)
                }
            };
            let logged = current_round(world)?;
            if !logged.end.is_empty() {
                return Err(MedhaError::Usage(format!(
                    "round {} already ended",
                    world.contract.round
                )));
            }
            let count = match failing {
                Some(count) => count,
                None => {
                    let dir = world.run_dir();
                    if !dir.is_dir() {
                        return Err(MedhaError::Contract(format!(
                            "the suite would run in {}, which does not exist",
                            dir.display()
                        )));
                    }
                    if let Some(parent) = world.log.parent() {
                        std::fs::create_dir_all(parent).map_err(|err| {
                            MedhaError::Usage(format!("cannot create {}: {err}", parent.display()))
                        })?;
                    }
                    let log = world
                        .log
                        .parent()
                        .unwrap_or_else(|| Path::new("."))
                        .join(format!("loop-suite-{}.log", world.contract.round));
                    stderr.push_str(&format!(
                        "medha: running the suite in {}: bash {SUITE}\n",
                        dir.display()
                    ));
                    let code = run_suite(&dir, Some(&log))?;
                    failing_count(&log, code)?
                }
            };
            let options = world.options(cli, env)?;
            let guard = lock::acquire_with(&world.dir, &options, env)?;
            let logged = current_round(world)?;
            if !logged.end.is_empty() {
                return Err(MedhaError::Usage(format!(
                    "round {} already ended",
                    world.contract.round
                )));
            }
            let previous = if logged.previous.is_empty() {
                logged.start_kpi.clone()
            } else {
                logged.previous.clone()
            };
            let delta = delta_of(given, &previous);
            let sha = head_sha(&world.run_dir());
            append_log(
                &world.log,
                &format!(
                    "**Round:** {} · failing {count} · sha {sha}\n\
                     **Round-end:** {} · ended {now} · kpi {given} · delta {delta}\n",
                    world.contract.round, world.contract.round
                ),
            )?;
            drop(guard);
            format!(
                "round {} ended · kpi {given} · delta {delta}\n",
                world.contract.round
            )
        }
        "status" => {
            if !world.log.is_file() {
                "no round has been started\n".to_owned()
            } else {
                status(&world.log)
            }
        }
        "check" => {
            let logged = current_round(world)?;
            let wall = round_wall(&logged, now)?;
            let out = "go\n".to_owned();
            for reason in LoopStop::ALL {
                let (detail, stop) = measure(reason, &logged, wall, &world.contract);
                if stop {
                    let note = if reason == LoopStop::Stall {
                        STALL_NOTE
                    } else {
                        ""
                    };
                    return Ok(VerbOutput {
                        stdout: format!("stop {} · {detail}{note}\n", reason.as_str()),
                        stderr,
                        exit_code: u8::try_from(reason.code()).unwrap_or(1),
                    });
                }
            }
            out
        }
        "stop" => {
            let condition = operand.unwrap_or_default();
            let Some(reason) = LoopStop::ALL
                .iter()
                .find(|reason| reason.as_str() == condition)
                .copied()
            else {
                return Err(MedhaError::Usage(format!(
                    "unknown condition \"{condition}\" (one of: {})",
                    LoopStop::ALL
                        .iter()
                        .map(|reason| reason.as_str())
                        .collect::<Vec<_>>()
                        .join(" ")
                )));
            };
            let options = world.options(cli, env)?;
            let guard = lock::acquire_with(&world.dir, &options, env)?;
            let logged = current_round(world)?;
            let wall = round_wall(&logged, now)?;
            let (detail, _) = measure(reason, &logged, wall, &world.contract);
            let before = read_snapshot(&world.loop_md)?;
            let mut after = before.clone();
            if !after.ends_with(b"\n") {
                after.push(b'\n');
            }
            after.extend_from_slice(
                format!("\n**Stop:** {} · {now} · {detail}\n", reason.as_str()).as_bytes(),
            );
            commit(&world.loop_md, &after, Some(&before))?;
            drop(guard);
            format!("stopped: {} · {detail}\n", reason.as_str())
        }
        "plan-stamp" => {
            let slug = operand.unwrap_or_default();
            check_slug(&world.note, slug)?;
            let plan = plan_path(&world.dir, slug);
            if !plan.is_file() {
                return Err(refused(
                    &world.note,
                    format!("no plan to stamp: {}", plan.display()),
                ));
            }
            let options = world.options(cli, env)?;
            let guard = lock::acquire_with(&world.dir, &options, env)?;
            let text = std::fs::read_to_string(&plan).map_err(|err| io_failure(&plan, &err))?;
            let (from, to) = proposal_range(&text).ok_or_else(|| {
                refused(&plan, "needs exactly one '## Proposal' heading".to_owned())
            })?;
            let proposal = &text.as_bytes()[from..to];
            if !proposal.iter().any(|b| !b.is_ascii_whitespace()) {
                return Err(refused(
                    &plan,
                    "has nothing under '## Proposal' (use ### for its parts)".to_owned(),
                ));
            }
            let hash = lock::sha256_hex(proposal);
            let before = read_snapshot(&world.note)?;
            let mut doc = Document::from_bytes(&before)?;
            let entry = format!("sha256:{hash} · {now}");
            if doc.upsert_block(slug, BlockKind::Plan, &entry)? {
                commit(&world.note, doc.render_bytes(), Some(&before))?;
            }
            drop(guard);
            format!("{hash}\n")
        }
        "plan-verify" => {
            let slug = operand.unwrap_or_default();
            check_slug(&world.note, slug)?;
            let plan = plan_path(&world.dir, slug);
            let doc = Document::read_file(&world.note)?;
            let stamped = stamp_of(&doc, slug);
            if stamped.len() != 64 {
                return Err(refused(
                    &world.note,
                    format!("{slug} has no plan stamp: nothing was approved"),
                ));
            }
            let short = &stamped[..7];
            if !plan.is_file() {
                return Err(refused(
                    &world.note,
                    format!(
                        "plan changed after the stamp: {short} -> missing ({})",
                        plan.display()
                    ),
                ));
            }
            let text = std::fs::read_to_string(&plan).map_err(|err| io_failure(&plan, &err))?;
            let (from, to) = proposal_range(&text).ok_or_else(|| {
                refused(
                    &world.note,
                    format!(
                        "plan changed after the stamp: {short} -> unreadable (not exactly one '## Proposal')"
                    ),
                )
            })?;
            let hash = lock::sha256_hex(&text.as_bytes()[from..to]);
            if hash != stamped {
                return Err(refused(
                    &world.note,
                    format!("plan changed after the stamp: {short} -> {}", &hash[..7]),
                ));
            }
            format!("{hash}\n")
        }
        _ => return Err(usage()),
    };
    Ok(VerbOutput {
        stdout,
        stderr,
        exit_code: 0,
    })
}

fn status(log: &Path) -> String {
    let Ok(text) = std::fs::read_to_string(log) else {
        return String::new();
    };
    let mut order: Vec<u64> = Vec::new();
    let mut lines: HashMap<u64, String> = HashMap::new();
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let fields: Vec<&str> = line.split(" · ").collect();
        let head: Vec<&str> = fields
            .first()
            .copied()
            .unwrap_or("")
            .split_whitespace()
            .collect();
        let Some(marker) = head.first() else {
            continue;
        };
        let Some(round) = head.get(1).and_then(|text| text.parse::<u64>().ok()) else {
            continue;
        };
        match *marker {
            "**Round:**" => {
                if !fields
                    .get(1)
                    .is_some_and(|text| text.starts_with("started "))
                {
                    continue;
                }
                if !lines.contains_key(&round) {
                    order.push(round);
                }
                lines.insert(
                    round,
                    format!("incomplete · {}", fields.get(2).copied().unwrap_or("")),
                );
            }
            "**Round-end:**" => {
                lines.insert(
                    round,
                    format!(
                        "{} · {} · {}",
                        fields.get(1).copied().unwrap_or(""),
                        fields.get(2).copied().unwrap_or(""),
                        fields.get(3).copied().unwrap_or("")
                    ),
                );
            }
            _ => {}
        }
    }
    let mut out = String::new();
    for round in order {
        out.push_str(&format!(
            "round {round} · {}\n",
            lines.get(&round).map_or("", String::as_str)
        ));
    }
    out
}

fn check_slug(note: &Path, slug: &str) -> Result<(), MedhaError> {
    if !verbs::is_kebab_slug(slug) {
        return Err(MedhaError::Usage(format!(
            "slug must be kebab-case: {slug}"
        )));
    }
    let doc = Document::read_file(note)?;
    if doc.find_task(slug)?.is_none() {
        return Err(MedhaError::Failure(format!(
            "task {slug} not found in {}",
            note.display()
        )));
    }
    Ok(())
}

fn plan_path(dir: &Path, slug: &str) -> PathBuf {
    crate::paths::state_dir(dir)
        .join("plans")
        .join(format!("{slug}.md"))
}

fn stamp_of(doc: &Document, slug: &str) -> String {
    let Ok(task) = doc.require_task(slug) else {
        return String::new();
    };
    let Some(rest) = block_of(task, &BlockKind::Plan).strip_prefix("sha256:") else {
        return String::new();
    };
    rest.chars().take_while(|c| c.is_ascii_hexdigit()).collect()
}

fn proposal_range(text: &str) -> Option<(usize, usize)> {
    let mut offset = 0usize;
    let mut fence: Option<(char, usize)> = None;
    let mut from: Option<usize> = None;
    let mut to: Option<usize> = None;
    let mut count = 0usize;
    let mut inside = false;
    for part in text.split_inclusive('\n') {
        let line = part.strip_suffix('\n').unwrap_or(part);
        let body = line.strip_suffix('\r').unwrap_or(line);
        let mut probe = body;
        let mut stripped = 0;
        while stripped < 3 && probe.starts_with(' ') {
            probe = &probe[1..];
            stripped += 1;
        }
        let mark = probe.chars().next();
        let run = match mark {
            Some(mark @ ('`' | '~')) => probe.chars().take_while(|c| *c == mark).count(),
            _ => 0,
        };
        let rest = &probe[run.min(probe.len())..];
        if let Some((open, size)) = fence {
            if run >= size && mark == Some(open) && rest.trim().is_empty() {
                fence = None;
            }
        } else if run > 0 && !(mark == Some('`') && rest.contains('`')) {
            fence = mark.map(|mark| (mark, run));
        } else if body == "## Proposal" || body.trim_end_matches([' ', '\t']) == "## Proposal" {
            count += 1;
            from = Some(offset + line.len() + 1);
            inside = true;
        } else if inside
            && (body == "#" || body.starts_with("# ") || body == "##" || body.starts_with("## "))
        {
            to = Some(offset);
            inside = false;
        }
        offset += line.len() + 1;
    }
    if count != 1 {
        return None;
    }
    Some((from?, to.unwrap_or(text.len())))
}

fn project_setting(args: &LoopArgs, env: &dyn Fn(&str) -> Option<OsString>) -> Option<String> {
    match args.project.clone() {
        Some(value) => Some(value),
        None => env("MEDHA_PROJECT")
            .map(|value| value.to_string_lossy().into_owned())
            .filter(|value| !value.is_empty()),
    }
}

pub fn run(
    cli: &Cli,
    args: &LoopArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let Some(command) = args.command.as_deref() else {
        return Err(usage());
    };
    if !matches!(
        command,
        "kpi"
            | "round-start"
            | "round-end"
            | "status"
            | "check"
            | "stop"
            | "plan-stamp"
            | "plan-verify"
    ) {
        return Err(usage());
    }
    let operand = args.operand.as_deref();
    let needs_operand = matches!(command, "stop" | "plan-stamp" | "plan-verify");
    if needs_operand != operand.is_some() {
        return Err(usage());
    }
    if (args.kpi.is_some() || args.failing.is_some()) && command != "round-end" {
        return Err(usage());
    }
    let now = stamp(clock);
    let selected = project_setting(args, env);
    let found = find_project(cli, selected.as_deref(), env)?;
    let dir = std::fs::canonicalize(&found).unwrap_or(found);
    let note = dir.join("project.md");
    if !note.is_file() {
        return Err(MedhaError::Usage(format!(
            "no project.md in {}",
            dir.display()
        )));
    }
    let loop_md = dir.join("loop.md");
    let bytes = std::fs::read(&loop_md).map_err(|_| {
        MedhaError::Contract(format!(
            "no {} (medha init scaffolds one)",
            loop_md.display()
        ))
    })?;
    let text = String::from_utf8_lossy(&bytes);
    let contract = contract(&loop_md, &text)?;
    let doc = Document::read_file(&note)?;
    let world = World {
        log: crate::paths::state_file(&dir, "loop-log.md"),
        dir,
        note,
        loop_md,
        doc,
        contract,
    };
    dispatch(&world, command, operand, args, cli, &now, env)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contract(stop: Option<&str>) -> Contract {
        Contract {
            round: 1,
            kpi: String::new(),
            direction: String::new(),
            stop: stop.map(str::to_owned),
            tokens: 0,
            wall: 0,
            calls: 0,
            attempts: 0,
        }
    }

    fn logged() -> Logged {
        Logged {
            start: "2026-12-10 10:00".to_owned(),
            start_kpi: String::new(),
            baseline: String::new(),
            gates: 0,
            tokens: 0.0,
            calls: 0.0,
            attempts: 0,
            end: String::new(),
            end_kpi: String::new(),
            previous: String::new(),
            counts: Vec::new(),
        }
    }

    #[test]
    fn the_stop_line_decides_when_the_loop_is_done() {
        assert!(measure(LoopStop::Goal, &logged(), 0, &contract(Some("true"))).1);
        assert!(!measure(LoopStop::Goal, &logged(), 0, &contract(Some("false"))).1);
        assert!(!measure(LoopStop::Goal, &logged(), 0, &contract(None)).1);
    }
}
