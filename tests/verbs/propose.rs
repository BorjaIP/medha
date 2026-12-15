use std::fs;

use crate::common::{Scratch, TestResult, note, read, task};

const RUNNING: &str = "owner::agent status::in-progress priority::high type::feature slug::wire-it";

fn project(scratch: &Scratch) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    scratch.project(
        "atlas",
        &note("atlas", "", &task(RUNNING, &["**Title:** Wire it"])),
    )?;
    Ok(scratch.project_dir("atlas"))
}

const WORKFLOW: &str = "name: t\non: push\njobs:\n  lint:\n    steps:\n      - run: cargo fmt --check\n  suite:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n      - run: bash tests/run.sh\n      - run: |\n          cargo test\n          cargo doc\n";

#[test]
fn a_proposal_is_written_and_never_approved_and_never_run() -> TestResult {
    let scratch = Scratch::new("propose-cargo")?;
    let dir = project(&scratch)?;
    fs::write(dir.join("Cargo.toml"), "[package]\nname = \"x\"\n")?;
    let out = scratch.run(&["acceptance", "atlas", "--propose"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&dir.join("verify.md"))?;
    assert!(text.contains("command: cargo test --locked\n"), "{text}");
    assert!(text.contains("source: cargo\n"), "{text}");
    assert!(
        text.contains("proposed-by: agent · 2026-12-09 10:00\n"),
        "{text}"
    );
    assert!(!text.contains("approved-"), "{text}");
    let out = scratch.run(&["verify", "wire-it", "--project", "atlas"])?;
    assert_eq!(out.code, 18, "{}", out.stderr);
    assert!(out.stderr.contains("proposed"), "{}", out.stderr);
    assert!(!dir.join(".verify").exists());
    Ok(())
}

#[test]
fn a_proposal_beside_a_persons_declaration_is_still_only_a_proposal() -> TestResult {
    let scratch = Scratch::new("propose-declared")?;
    let dir = project(&scratch)?;
    fs::write(dir.join("Cargo.toml"), "[package]\n")?;
    fs::write(dir.join("verify.md"), "written-by: me\n# command: later\n")?;
    let out = scratch.run(&["acceptance", "atlas", "--propose"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let out = scratch.run(&["verify", "wire-it", "--project", "atlas"])?;
    assert_eq!(out.code, 18, "{}", out.stderr);
    Ok(())
}

#[test]
fn the_first_hit_wins_in_the_documented_order_and_all_are_printed() -> TestResult {
    let scratch = Scratch::new("propose-order")?;
    let dir = project(&scratch)?;
    fs::create_dir_all(dir.join(".github/workflows"))?;
    fs::write(dir.join(".github/workflows/tests.yml"), WORKFLOW)?;
    fs::write(dir.join("Makefile"), "test:\n\ttrue\n")?;
    fs::write(dir.join("Cargo.toml"), "[package]\n")?;
    fs::write(
        dir.join("package.json"),
        "{\"scripts\":{\"test\":\"jest\"}}",
    )?;
    fs::create_dir_all(dir.join("tests"))?;
    fs::write(dir.join("pytest.ini"), "[pytest]\n")?;
    let out = scratch.run(&["acceptance", "atlas", "--propose"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&dir.join("verify.md"))?;
    assert!(
        text.contains("command: bash tests/run.sh && cargo test && cargo doc\n"),
        "{text}"
    );
    assert!(
        text.contains("source: ci .github/workflows/tests.yml job suite\n"),
        "{text}"
    );
    for other in [
        "make test",
        "cargo test --locked",
        "npm test",
        "python3 -m pytest",
    ] {
        assert!(out.stdout.contains(other), "{other}: {}", out.stdout);
    }
    Ok(())
}

#[test]
fn each_marker_proposes_its_own_command() -> TestResult {
    for (tag, file, body, command, source) in [
        (
            "make",
            "Makefile",
            "check:\n\ttrue\n",
            "make check",
            "make check",
        ),
        (
            "npm",
            "package.json",
            "{\"scripts\":{\"test\":\"x\"}}",
            "npm test",
            "npm test",
        ),
        (
            "py",
            "pyproject.toml",
            "[tool.pytest]\n",
            "python3 -m pytest",
            "pytest",
        ),
    ] {
        let scratch = Scratch::new(&format!("propose-{tag}"))?;
        let dir = project(&scratch)?;
        fs::create_dir_all(dir.join("tests"))?;
        fs::write(dir.join(file), body)?;
        let out = scratch.run(&["acceptance", "atlas", "--propose"])?;
        assert_eq!(out.code, 0, "{tag}: {}", out.stderr);
        let text = read(&dir.join("verify.md"))?;
        assert!(
            text.contains(&format!("command: {command}\n")),
            "{tag}: {text}"
        );
        assert!(
            text.contains(&format!("source: {source}\n")),
            "{tag}: {text}"
        );
    }
    Ok(())
}

#[test]
fn nothing_to_propose_and_an_existing_command_are_refused() -> TestResult {
    let scratch = Scratch::new("propose-refused")?;
    let dir = project(&scratch)?;
    let out = scratch.run(&["acceptance", "atlas", "--propose"])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(!dir.join("verify.md").exists());
    fs::write(dir.join("Cargo.toml"), "[package]\n")?;
    fs::write(dir.join("verify.md"), "written-by: me\ncommand: true\n")?;
    let out = scratch.run(&["acceptance", "atlas", "--propose"])?;
    assert_eq!(out.code, 3, "{}", out.stderr);
    assert_eq!(
        read(&dir.join("verify.md"))?,
        "written-by: me\ncommand: true\n"
    );
    Ok(())
}
