use std::ffi::OsString;

use crate::cli::{Cli, LoopArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::Document;
use crate::verbs::{VerbOutput, stamp};

mod board;
mod contract;
mod dispatch;
mod format;
mod frontmatter;
mod goal;
mod iter;
mod log;
mod measure;
mod plan;
mod stop_line;
pub(crate) mod usd;
mod world;

pub(crate) use board::BoardRound;
pub(crate) use goal::GoalRound;
pub(crate) use world::find_project;
use world::{World, project_setting};

const DEFAULT_MAX_FAILS: usize = 3;

fn verify_mode(value: &str) -> Result<(), &'static str> {
    match value {
        "ci" | "local" => Ok(()),
        _ => Err("verify: expected ci or local"),
    }
}

pub(crate) fn verify_ci(dir: &std::path::Path) -> Result<bool, MedhaError> {
    let path = dir.join("loop.md");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(crate::verbs::io_failure(&path, &err)),
    };
    let mut lines = text.lines();
    if lines.next() != Some("---") {
        return Ok(false);
    }
    let mut ci = None;
    for line in lines {
        if line.trim_end() == "---" {
            return Ok(ci.unwrap_or(false));
        }
        if let Some(("verify", raw)) = frontmatter::key_at(line, false) {
            let fail = |why: &str| frontmatter::problem(&path, None, why);
            if ci.is_some() {
                return Err(fail("verify is declared twice"));
            }
            let value = format::scalar(raw).map_err(|why| fail(&why))?;
            verify_mode(&value).map_err(fail)?;
            ci = Some(value == "ci");
        }
    }
    if ci.is_some() {
        return Err(frontmatter::problem(
            &path,
            None,
            "the frontmatter is not closed",
        ));
    }
    Ok(false)
}

pub(crate) struct RunLimits {
    pub max_fails: usize,
    pub task_wall: Option<u64>,
    pub boundaries: Vec<String>,
}

pub(crate) fn run_limits(dir: &std::path::Path) -> Result<RunLimits, MedhaError> {
    let mut limits = RunLimits {
        max_fails: DEFAULT_MAX_FAILS,
        task_wall: None,
        boundaries: Vec::new(),
    };
    let path = dir.join("loop.md");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(limits),
        Err(err) => return Err(crate::verbs::io_failure(&path, &err)),
    };
    let mut declared = false;
    for (index, line) in text
        .lines()
        .skip(1)
        .take_while(|line| line.trim_end() != "---")
        .enumerate()
    {
        match frontmatter::key_at(line, false) {
            Some(("max-fails" | "task-wall", _)) => declared = true,
            Some(("boundary", value)) => {
                let value = format::scalar(value).map_err(|why| {
                    frontmatter::problem(&path, Some(index + 2), &format!("boundary: {why}"))
                })?;
                limits.boundaries.push(value);
            }
            _ => {}
        }
    }
    if declared {
        let contract = contract::contract(&path, &text)?;
        limits.max_fails = contract.max_fails;
        limits.task_wall = contract.task_wall;
    }
    Ok(limits)
}

pub(super) fn usage() -> MedhaError {
    MedhaError::Usage(
        "usage: medha loop <kpi|round-start|round-end|iter-end|status|check|contract> [--project P]\n       \
         medha loop round-end --kpi <NUMBER> [--failing <COUNT>]\n       \
         medha loop <stop|plan-stamp|plan-verify> <SLUG> [--project P]"
            .to_owned(),
    )
}

pub(crate) fn declared_night(dir: &std::path::Path) -> Result<crate::night::Night, MedhaError> {
    let path = dir.join("loop.md");
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(crate::night::Night::default());
        }
        Err(err) => {
            return Err(MedhaError::Failure(format!("{}: {err}", path.display())));
        }
    };
    Ok(contract::contract(&path, &String::from_utf8_lossy(&bytes))?.night)
}

pub(crate) fn declared_discovered(
    dir: &std::path::Path,
) -> Result<crate::discovered_limits::Limits, MedhaError> {
    let path = dir.join("loop.md");
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(crate::discovered_limits::Limits::default());
        }
        Err(err) => {
            return Err(MedhaError::Failure(format!("{}: {err}", path.display())));
        }
    };
    crate::discovered_limits::Limits::from_frontmatter(&String::from_utf8_lossy(&bytes))
        .map_err(|why| MedhaError::Contract(format!("{}: {why}", path.display())))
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
            | "iter-end"
            | "status"
            | "check"
            | "contract"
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
    let contract = contract::contract(&loop_md, &text)?;
    let doc = Document::read_file(&note)?;
    let world = World {
        tree: None,
        log: crate::paths::state_file(&dir, "loop-log.md"),
        dir,
        note,
        loop_md,
        doc,
        contract,
    };
    dispatch::dispatch(&world, command, operand, args, cli, &now, env)
}

#[cfg(test)]
mod tests {
    use crate::error::LoopStop;

    use super::contract::Contract;
    use super::log::Logged;
    use super::measure::measure;

    #[test]
    fn a_boundary_that_does_not_parse_is_refused_at_its_line()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("medha-limits-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("loop.md"), "---\nboundary: \"no new deps\n---\n")?;
        let Some(err) = super::run_limits(&dir).err() else {
            return Err("a malformed boundary was dropped".into());
        };
        assert!(
            format!("{err}").contains(":2: boundary: unterminated quote"),
            "{err}"
        );
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    fn contract(stop: Option<&str>) -> Contract {
        Contract {
            round: 1,
            kpi: String::new(),
            direction: String::new(),
            stop: stop.map(str::to_owned),
            plateau: None,
            max_fails: super::DEFAULT_MAX_FAILS,
            cents: None,
            tokens: 0,
            wall: 0,
            task_wall: None,
            calls: 0,
            attempts: 0,
            boundaries: Vec::new(),
            night: crate::night::Night::default(),
        }
    }

    fn logged() -> Logged {
        Logged {
            start: "2026-12-10 10:00".to_owned(),
            start_kpi: String::new(),
            baseline: String::new(),
            gates: 0,
            cents: Some(0),
            tokens: Some(0.0),
            calls: Some(0.0),
            attempts: 0,
            end: String::new(),
            end_kpi: String::new(),
            previous: String::new(),
            counts: Vec::new(),
            iters: Vec::new(),
        }
    }

    #[test]
    fn the_stop_line_decides_when_the_loop_is_done() {
        let mut stderr = String::new();
        let cap = 300;
        let measure_goal = |stop, stderr: &mut String| {
            measure(LoopStop::Goal, &logged(), 0, &contract(stop), cap, stderr).1
        };
        assert!(measure_goal(Some("true"), &mut stderr));
        assert!(!measure_goal(Some("false"), &mut stderr));
        assert!(!measure_goal(None, &mut stderr));
        assert!(stderr.is_empty(), "{stderr}");
    }
}
