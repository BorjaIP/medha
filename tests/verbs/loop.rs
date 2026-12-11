use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use crate::common::{Out, Scratch, TestResult, collect, note, read, task};

fn contract(round: &str, direction: &str, tokens: &str) -> String {
    let body = "---\nproject: atlas\nmilestone: m2\nround: @ROUND@\n\
                kpi: \"cat kpi.txt --direction @DIRECTION@\"\ngates: [plan, review]\n\
                budget:\n  tokens: @TOKENS@\n  wall: 3h\n  calls: 400\n  attempts: 9\n\
                stages:\n  plan:   {model: opus, tokens: 60k}\n\
                \x20 apply:  {model: sonnet, tokens: 300k}\n\
                \x20 verify: {model: none, tokens: 40k}\n---\n\n# Loop\n\nProse for humans.\n";
    body.replace("@ROUND@", round)
        .replace("@DIRECTION@", direction)
        .replace("@TOKENS@", tokens)
}

fn world(tag: &str) -> Result<(Scratch, PathBuf), Box<dyn Error>> {
    let scratch = Scratch::new(tag)?;
    let repo = scratch.root.join("repo");
    fs::create_dir_all(repo.join("tests"))?;
    fs::write(repo.join("tests").join("run.sh"), "[ ! -f red ]\n")?;
    fs::write(repo.join("kpi.txt"), "5\n")?;
    let text = note(
        "atlas",
        &format!("repo: {}\n", repo.display()),
        &task(
            "owner::agent status::in-progress slug::x",
            &["**Title:** x"],
        ),
    );
    scratch.project("atlas", &text)?;
    fs::write(
        scratch.project_dir("atlas").join("loop.md"),
        contract("0", "up", "400k"),
    )?;
    Ok((scratch, repo))
}

fn looped(scratch: &Scratch, args: &[&str]) -> Result<Out, Box<dyn Error>> {
    let mut full = vec!["loop"];
    full.extend_from_slice(args);
    scratch.run(&full)
}

fn at(scratch: &Scratch, now: &str, args: &[&str]) -> Result<Out, Box<dyn Error>> {
    let mut full = vec!["loop"];
    full.extend_from_slice(args);
    let mut cmd = scratch.cmd(&full);
    cmd.env("MDN_NOW", now);
    collect(&mut cmd)
}

fn log(scratch: &Scratch) -> PathBuf {
    scratch
        .project_dir("atlas")
        .join(".medha")
        .join("loop-log.md")
}

#[test]
fn round_start_counts_the_round_and_records_the_baseline() -> TestResult {
    let (scratch, _) = world("loop-round-start")?;

    let out = looped(&scratch, &["round-start", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout
            .contains("round 1 started · kpi 5 · baseline exit 0"),
        "{}",
        out.stdout
    );
    let ledger = read(&scratch.project_dir("atlas").join("loop.md"))?;
    assert!(ledger.contains("\nround: 1\n"), "{ledger}");
    let rounds = read(&log(&scratch))?;
    assert!(
        rounds.contains("**Round:** 1 · started 2026-12-09 10:00 · kpi 5\n"),
        "{rounds}"
    );
    assert!(
        rounds.contains("**Round-baseline:** 1 · exit 0\n"),
        "{rounds}"
    );

    let status = looped(&scratch, &["status", "--project", "atlas"])?;
    assert_eq!(status.code, 0, "{}", status.stderr);
    assert_eq!(status.stdout, "round 1 · incomplete · kpi 5\n");
    Ok(())
}

#[test]
fn the_one_validator_refuses_every_contract_it_cannot_read() -> TestResult {
    let (scratch, _) = world("loop-contract")?;
    let file = scratch.project_dir("atlas").join("loop.md");
    let base = contract("0", "up", "400k");
    let cases: Vec<(String, &str)> = vec![
        (
            base.trim_start_matches("---\n").to_owned(),
            "no frontmatter: loop.md must start with ---",
        ),
        (
            base.replace("---\n\n# Loop\n\nProse for humans.\n", ""),
            "the frontmatter is not closed",
        ),
        (
            base.replace("milestone:", "milestones:"),
            "unknown key milestones",
        ),
        (
            base.replace("gates: [plan, review]\n", "gates: [plan, review]\ngates: [plan]\n"),
            "gates is declared twice",
        ),
        (
            base.replace("gates: [plan, review]\n", ""),
            "missing key gates",
        ),
        (
            base.replace("  calls: 400\n", ""),
            "missing key budget.calls",
        ),
        (
            base.replace("budget:", "budget: 400k"),
            "budget: its entries go on the indented lines below",
        ),
        (
            contract("0", "up", "80x"),
            "budget.tokens: cannot read \"80x\"",
        ),
        (
            base.replace("  wall: 3h", "  wall: 3x"),
            "budget.wall: cannot read \"3x\"",
        ),
        (
            base.replace("  calls: 400", "  calls: 400c"),
            "budget.calls: cannot read \"400c\"",
        ),
        (
            base.replace("round: 0", "round: one"),
            "round: \"one\" is not a number",
        ),
        (
            base.replace(" --direction up", ""),
            "kpi: must end in --direction up|down|none",
        ),
        (
            base.replace("--direction up", "--direction sideways"),
            "kpi: --direction sideways is not up|down|none",
        ),
        (
            base.replace("\"cat kpi.txt --direction up\"", "\"--direction up\""),
            "kpi: no command before --direction",
        ),
        (
            base.replace("\"cat kpi.txt --direction up\"", "\"\""),
            "kpi is empty",
        ),
        (
            base.replace("[plan, review]", "[plan, ship]"),
            "gates: unknown gate \"ship\"",
        ),
        (
            base.replace("[plan, review]", "plan, review"),
            "gates: expected a list like [plan, review]",
        ),
        (
            base.replace("stages:", "stages: here"),
            "stages: its entries go on the indented lines below",
        ),
        (
            base.replace(
                "  plan:   {model: opus, tokens: 60k}\n  apply:  {model: sonnet, tokens: 300k}\n  verify: {model: none, tokens: 40k}\n",
                "",
            ),
            "stages is empty",
        ),
        (
            base.replace("  plan:", "  deploy:"),
            "unknown key stages.deploy",
        ),
        (
            base.replace("  plan:   {model: opus, tokens: 60k}", "  what is this"),
            "cannot read \"  what is this\"",
        ),
        (
            base.replace("{model: opus, tokens: 60k}", "opus"),
            "stages.plan: expected {model: <name>, tokens: <cap>}",
        ),
        (
            base.replace("{model: opus, tokens: 60k}", "{tokens: 60k}"),
            "stages.plan: a stage needs a model",
        ),
        (
            base.replace("{model: opus, tokens: 60k}", "{model: opus, tokens: 60k, wall: 3h}"),
            "unknown key stages.plan.wall",
        ),
        (
            base.replace(
                "{model: sonnet, tokens: 300k}",
                "{model: sonnet, model: opus, tokens: 300k}",
            ),
            "stages.apply.model is declared twice",
        ),
        (
            base.replace("tokens: 60k", "tokens: 60x"),
            "stages.plan.tokens: cannot read \"60x\"",
        ),
    ];
    for (broken, want) in cases {
        fs::write(&file, &broken)?;
        let out = looped(&scratch, &["kpi", "--project", "atlas"])?;
        assert_eq!(out.code, 4, "{want}: {}", out.stderr);
        assert!(out.stderr.contains(want), "{want}: {}", out.stderr);
        assert_eq!(read(&file)?, broken, "{want}");
        assert!(!log(&scratch).exists(), "{want}");
    }
    Ok(())
}

#[test]
fn kpi_prints_the_value_the_direction_and_the_delta() -> TestResult {
    let (scratch, repo) = world("loop-kpi")?;

    let out = looped(&scratch, &["kpi", "--project", "atlas"])?;
    assert_eq!(out.stdout, "5 up unknown\n");

    looped(&scratch, &["round-start", "--project", "atlas"])?;
    fs::write(repo.join("kpi.txt"), "7\n")?;
    let out = looped(&scratch, &["kpi", "--project", "atlas"])?;
    assert_eq!(out.stdout, "7 up +2\n");

    let end = at(
        &scratch,
        "2026-12-09 11:00",
        &["round-end", "--kpi", "7", "--project", "atlas"],
    )?;
    assert_eq!(end.code, 0, "{}", end.stderr);
    assert!(end.stdout.contains("delta +2"), "{}", end.stdout);
    let rounds = read(&log(&scratch))?;
    assert!(
        rounds.contains("**Round-end:** 1 · ended 2026-12-09 11:00 · kpi 7 · delta +2"),
        "{rounds}"
    );
    Ok(())
}

#[test]
fn the_budget_stops_the_round_with_its_own_code() -> TestResult {
    let (scratch, _) = world("loop-budget")?;
    fs::write(
        scratch.project_dir("atlas").join("loop.md"),
        contract("0", "up", "1000"),
    )?;
    looped(&scratch, &["round-start", "--project", "atlas"])?;
    fs::write(
        log(&scratch),
        format!(
            "{}**Budget:** spent 1000 tokens, 2 calls, 3s · x · 2026-12-09 10:01\n",
            read(&log(&scratch))?
        ),
    )?;

    let out = at(
        &scratch,
        "2026-12-09 10:05",
        &["check", "--project", "atlas"],
    )?;
    assert_eq!(out.code, 10, "{}", out.stderr);
    assert_eq!(out.stdout, "stop budget-tokens · 1000/1000\n");

    let out = at(
        &scratch,
        "2026-12-09 10:06",
        &["stop", "budget-tokens", "--project", "atlas"],
    )?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "stopped: budget-tokens · 1000/1000\n");
    assert!(
        read(&scratch.project_dir("atlas").join("loop.md"))?
            .contains("**Stop:** budget-tokens · 2026-12-09 10:06 · 1000/1000\n")
    );
    Ok(())
}

#[test]
fn three_counts_that_do_not_shrink_are_a_stall() -> TestResult {
    let (scratch, _) = world("loop-stall")?;
    for _ in 0..3 {
        looped(&scratch, &["round-start", "--project", "atlas"])?;
        looped(
            &scratch,
            &[
                "round-end",
                "--kpi",
                "5",
                "--failing",
                "4",
                "--project",
                "atlas",
            ],
        )?;
    }

    let out = at(
        &scratch,
        "2026-12-09 10:05",
        &["check", "--project", "atlas"],
    )?;
    assert_eq!(out.code, 14, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "stop stall · 4,4,4 · 2 rounds without shrinking\n"
    );
    Ok(())
}

#[test]
fn a_kpi_that_moves_against_its_direction_is_a_regression() -> TestResult {
    let (scratch, _) = world("loop-regression")?;
    looped(&scratch, &["round-start", "--project", "atlas"])?;
    looped(
        &scratch,
        &[
            "round-end",
            "--kpi",
            "4",
            "--failing",
            "0",
            "--project",
            "atlas",
        ],
    )?;

    let out = at(
        &scratch,
        "2026-12-09 10:02",
        &["check", "--project", "atlas"],
    )?;
    assert_eq!(out.code, 15, "{}", out.stderr);
    assert_eq!(out.stdout, "stop regression · 4/5\n");
    Ok(())
}

#[test]
fn the_plan_gate_stamps_the_proposal_and_refuses_a_changed_one() -> TestResult {
    let (scratch, _) = world("loop-plan")?;
    let plan = scratch
        .project_dir("atlas")
        .join(".medha")
        .join("plans")
        .join("x.md");
    fs::create_dir_all(plan.parent().unwrap_or(&plan))?;
    fs::write(
        &plan,
        "# x\n\n## Proposal\n\nDo the thing.\n\n```sh\n## not a heading\n```\nlast step\n",
    )?;

    let stamped = looped(&scratch, &["plan-stamp", "x", "--project", "atlas"])?;
    assert_eq!(stamped.code, 0, "{}", stamped.stderr);
    let hash = stamped.stdout.trim().to_owned();
    assert_eq!(hash.len(), 64, "{hash}");
    let ledger = read(&scratch.project_dir("atlas").join("project.md"))?;
    assert!(
        ledger.contains(&format!("  **Plan:** sha256:{hash} · 2026-12-09 10:00\n")),
        "{ledger}"
    );

    let again = looped(&scratch, &["plan-stamp", "x", "--project", "atlas"])?;
    assert_eq!(again.stdout.trim(), hash);
    assert_eq!(
        read(&scratch.project_dir("atlas").join("project.md"))?
            .matches("**Plan:**")
            .count(),
        1
    );

    let verified = looped(&scratch, &["plan-verify", "x", "--project", "atlas"])?;
    assert_eq!(verified.code, 0, "{}", verified.stderr);
    assert_eq!(verified.stdout.trim(), hash);

    fs::write(&plan, format!("{}\nand one more\n", read(&plan)?))?;
    let changed = looped(&scratch, &["plan-verify", "x", "--project", "atlas"])?;
    assert_eq!(changed.code, 6, "{}", changed.stderr);
    assert!(
        changed.stderr.contains("plan changed after the stamp:"),
        "{}",
        changed.stderr
    );
    Ok(())
}

#[test]
fn the_suite_is_counted_when_round_end_is_not_given_a_count() -> TestResult {
    let (scratch, repo) = world("loop-suite")?;
    looped(&scratch, &["round-start", "--project", "atlas"])?;
    fs::write(
        repo.join("tests").join("run.sh"),
        "printf 'ok   a\\nFAIL b\\nnot ok 2 c\\nFAILED d\\n'; exit 1\n",
    )?;

    let out = looped(&scratch, &["round-end", "--kpi", "5", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        read(&log(&scratch))?.contains("**Round:** 1 · failing 3 · sha "),
        "{}",
        read(&log(&scratch))?
    );
    Ok(())
}

#[test]
fn a_flag_that_belongs_to_another_command_is_refused() -> TestResult {
    let (scratch, _) = world("loop-usage")?;

    for (args, name) in [
        (vec!["kpi", "--kpi", "9"], "--kpi on kpi"),
        (vec!["status", "--failing", "9"], "--failing on status"),
        (vec!["round-start", "--kpi", "9"], "--kpi on round-start"),
        (vec!["check"], "no round"),
    ] {
        let mut full = args.clone();
        full.push("--project");
        full.push("atlas");
        let out = looped(&scratch, &full)?;
        assert_eq!(out.code, 2, "{name}: {}", out.stderr);
    }

    let out = looped(&scratch, &["stop", "tired", "--project", "atlas"])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(out.stderr.contains("unknown condition"), "{}", out.stderr);
    Ok(())
}

#[test]
fn a_red_suite_that_names_nothing_still_counts_one() -> TestResult {
    let (scratch, repo) = world("loop-red")?;
    looped(&scratch, &["round-start", "--project", "atlas"])?;
    fs::write(repo.join("tests").join("run.sh"), "echo boom; exit 2\n")?;

    let out = looped(&scratch, &["round-end", "--kpi", "5", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        read(&log(&scratch))?.contains("**Round:** 1 · failing 1 · sha "),
        "{}",
        read(&log(&scratch))?
    );
    Ok(())
}

#[test]
fn a_project_is_found_by_the_repository_when_none_is_named() -> TestResult {
    let (scratch, repo) = world("loop-repo")?;
    for args in [&["init", "-q"][..], &["add", "-A"][..]] {
        assert!(
            Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(args)
                .status()?
                .success()
        );
    }
    assert!(
        Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-qm",
                "one"
            ])
            .status()?
            .success()
    );
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_medha"));
    cmd.args(["loop", "kpi"])
        .env("HOME", &scratch.root)
        .env("XDG_CONFIG_HOME", scratch.root.join("config"))
        .env("APPDATA", scratch.root.join("config"))
        .env("MEDHA_LOCK_DIR", scratch.root.join("locks"))
        .env("MDN_NOW", crate::common::NOW)
        .env_remove("MEDHA_VAULT")
        .env_remove("MEDHA_PROJECT")
        .current_dir(&repo);
    let out = collect(&mut cmd)?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "5 up unknown\n");
    Ok(())
}
