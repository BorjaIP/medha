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

const CARGO: &str = "## Checks\n- id: fmt · kind: command · run: cargo fmt --all --check\n- id: clippy · kind: command · run: cargo clippy --all-targets -- -D warnings\n- id: test · kind: command · run: cargo test --locked\n";

const WORKFLOW: &str = "name: t\non: push\njobs:\n  lint:\n    steps:\n      - run: cargo fmt --check\n  suite:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n      - run: bash tests/run.sh\n      - run: |\n          cargo test\n          cargo doc\n";

#[test]
fn a_proposal_writes_a_whole_section_and_never_approves_or_runs_it() -> TestResult {
    let scratch = Scratch::new("propose-cargo")?;
    let dir = project(&scratch)?;
    fs::write(dir.join("Cargo.toml"), "[package]\nname = \"x\"\n")?;
    let out = scratch.run(&["acceptance", "atlas", "--propose"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&dir.join("verify.md"))?;
    assert_eq!(
        text,
        format!("proposed-by: agent · 2026-12-09 10:00\n\n{CARGO}")
    );
    assert!(!text.contains("command:"), "{text}");
    assert!(!text.contains("approved-"), "{text}");
    assert!(
        out.stdout.contains("proposed 3 checks from Cargo.toml"),
        "{}",
        out.stdout
    );
    let out = scratch.run(&["verify", "wire-it", "--project", "atlas"])?;
    assert_eq!(out.code, 18, "{}", out.stderr);
    assert!(
        out.stderr
            .contains("proposed by a machine and no person approved it"),
        "{}",
        out.stderr
    );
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
    let text = read(&dir.join("verify.md"))?;
    assert!(
        text.starts_with("written-by: me\n# command: later\n"),
        "{text}"
    );
    assert!(text.contains("## Checks\n"), "{text}");
    let out = scratch.run(&["verify", "wire-it", "--project", "atlas"])?;
    assert_eq!(out.code, 18, "{}", out.stderr);
    Ok(())
}

#[test]
fn ci_gives_one_check_per_step_and_beats_every_manifest() -> TestResult {
    let scratch = Scratch::new("propose-ci")?;
    let dir = project(&scratch)?;
    fs::create_dir_all(dir.join(".github/workflows"))?;
    fs::write(dir.join(".github/workflows/tests.yml"), WORKFLOW)?;
    fs::write(dir.join("Makefile"), "test:\n\ttrue\n")?;
    fs::write(dir.join("Cargo.toml"), "[package]\n")?;
    let out = scratch.run(&["acceptance", "atlas", "--propose"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&dir.join("verify.md"))?;
    for line in [
        "- id: lint · kind: command · run: cargo fmt --check",
        "- id: suite-1 · kind: command · run: bash tests/run.sh",
        "- id: suite-2 · kind: command · run: cargo test && cargo doc",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    assert!(!text.contains("make test"), "{text}");
    assert_eq!(text.matches("- id: ").count(), 3, "{text}");
    assert!(
        out.stdout.contains("from ci .github/workflows/tests.yml"),
        "{}",
        out.stdout
    );
    Ok(())
}

#[test]
fn each_manifest_proposes_its_own_checks() -> TestResult {
    for (tag, file, body, want) in [
        (
            "make",
            "Makefile",
            "check:\n\ttrue\n",
            "- id: check · kind: command · run: make check",
        ),
        (
            "npm",
            "package.json",
            "{\"scripts\":{\"test\":\"x\"}}",
            "- id: test · kind: command · run: npm test",
        ),
        (
            "py",
            "pyproject.toml",
            "[tool.pytest]\n",
            "- id: test · kind: command · run: python3 -m pytest",
        ),
        (
            "go",
            "go.mod",
            "module x\n",
            "- id: vet · kind: command · run: go vet ./...",
        ),
    ] {
        let scratch = Scratch::new(&format!("propose-{tag}"))?;
        let dir = project(&scratch)?;
        fs::create_dir_all(dir.join("tests"))?;
        fs::write(dir.join(file), body)?;
        let out = scratch.run(&["acceptance", "atlas", "--propose"])?;
        assert_eq!(out.code, 0, "{tag}: {}", out.stderr);
        let text = read(&dir.join("verify.md"))?;
        assert!(text.contains(want), "{tag}: {text}");
    }
    Ok(())
}

#[test]
fn nothing_to_propose_an_existing_command_and_a_persons_section_are_refused() -> TestResult {
    let scratch = Scratch::new("propose-refused")?;
    let dir = project(&scratch)?;
    let out = scratch.run(&["acceptance", "atlas", "--propose"])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(!dir.join("verify.md").exists());

    fs::write(dir.join("docker-compose.yml"), "services: {}\n")?;
    let out = scratch.run(&["acceptance", "atlas", "--propose"])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(out.stderr.contains("docker-compose.yml"), "{}", out.stderr);
    assert!(
        out.stderr.contains("services stay out of v1"),
        "{}",
        out.stderr
    );

    fs::write(dir.join("Cargo.toml"), "[package]\n")?;
    fs::write(dir.join("verify.md"), "written-by: me\ncommand: true\n")?;
    let out = scratch.run(&["acceptance", "atlas", "--propose"])?;
    assert_eq!(out.code, 3, "{}", out.stderr);
    assert_eq!(
        read(&dir.join("verify.md"))?,
        "written-by: me\ncommand: true\n"
    );

    fs::write(
        dir.join("verify.md"),
        "## Checks\n- id: mine · kind: command · run: true\n",
    )?;
    let out = scratch.run(&["acceptance", "atlas", "--propose"])?;
    assert_eq!(out.code, 3, "{}", out.stderr);
    assert_eq!(
        read(&dir.join("verify.md"))?,
        "## Checks\n- id: mine · kind: command · run: true\n"
    );
    Ok(())
}

#[test]
fn a_second_proposal_replaces_the_first_one() -> TestResult {
    let scratch = Scratch::new("propose-again")?;
    let dir = project(&scratch)?;
    fs::write(dir.join("Cargo.toml"), "[package]\n")?;
    scratch.run(&["acceptance", "atlas", "--propose"])?;
    fs::remove_file(dir.join("Cargo.toml"))?;
    fs::write(dir.join("go.mod"), "module x\n")?;
    let out = scratch.run(&["acceptance", "atlas", "--propose"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&dir.join("verify.md"))?;
    assert!(
        text.contains("- id: vet · kind: command · run: go vet ./..."),
        "{text}"
    );
    assert!(!text.contains("cargo clippy"), "{text}");
    assert_eq!(text.matches("## Checks").count(), 1, "{text}");
    Ok(())
}
