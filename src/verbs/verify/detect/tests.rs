use super::*;

const WORKFLOW: &str = "name: t\non: push\njobs:\n  lint:\n    steps:\n      - uses: actions/checkout@v4\n      - name: Fmt\n        run: cargo fmt --all --check\n  check:\n    steps:\n      - run: corepack enable\n      - run: pnpm install --frozen-lockfile\n      - name: Types\n        run: pnpm typecheck\n  test:\n    steps:\n      - run: |\n          cargo test\n          cargo doc\n      - run: echo ${{ matrix.os }}\n      - run: make\n  docs:\n    steps:\n      - run: never\n";

fn scratch(tag: &str) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("medha-detect-{tag}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

#[test]
fn the_named_test_jobs_give_one_check_per_usable_step() {
    let found = workflow(".github/workflows/t.yml", WORKFLOW);
    let pairs: Vec<(&str, &str)> = found
        .iter()
        .map(|p| (p.id.as_str(), p.command.as_str()))
        .collect();
    assert_eq!(
        pairs,
        [
            ("fmt", "cargo fmt --all --check"),
            ("types", "pnpm typecheck"),
            ("test-1", "cargo test && cargo doc"),
            ("test-2", "make"),
        ]
    );
    assert_eq!(found[0].source, "ci .github/workflows/t.yml job lint");
}

#[test]
fn setup_steps_and_expressions_are_skipped() {
    assert!(step_parts(&["- name: A", "  run: true"]).is_some());
    assert!(is_setup("rustup toolchain install stable"));
    assert!(is_setup("sudo apt-get install -y jq"));
    assert!(is_setup("mkdir -p out"));
    assert!(is_setup("npm ci"));
    assert!(is_setup("cargo install cargo-nextest"));
    assert!(!is_setup("cargo test --locked"));
    assert!(!is_setup("go test ./..."));
    assert!(!is_setup("make check"));
    let text = "jobs:\n  rust:\n    steps:\n      - run: rustup toolchain install stable\n      - run: echo ${{ github.ref }}\n      - name: Suite\n        run: bash tests/run.sh\n";
    let found = workflow("w.yml", text);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, "suite");
}

#[test]
fn a_single_unnamed_step_takes_the_job_as_its_id_and_a_run_name_can_follow() {
    let text = "jobs:\n  tests:\n    steps:\n      - run: make check\n        name: Check\n";
    let found = workflow("w.yml", text);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, "check");
    assert_eq!(found[0].command, "make check");
    let text = "jobs:\n  tests:\n    steps:\n      - run: true\n";
    assert_eq!(workflow("w.yml", text)[0].id, "tests");
}

#[test]
fn duplicate_ids_across_workflows_are_numbered() -> Result<(), Box<dyn std::error::Error>> {
    let dir = scratch("dupes")?;
    std::fs::create_dir_all(dir.join(".github/workflows"))?;
    let text = "jobs:\n  lint:\n    steps:\n      - name: Fmt\n        run: true\n";
    std::fs::write(dir.join(".github/workflows/a.yml"), text)?;
    std::fs::write(dir.join(".github/workflows/b.yml"), text)?;
    let ids: Vec<String> = proposals(&dir).into_iter().map(|p| p.id).collect();
    assert_eq!(ids, ["fmt", "fmt-2"]);
    std::fs::write(dir.join("Cargo.toml"), "[package]\n")?;
    assert_eq!(proposals(&dir).len(), 2);
    std::fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn without_ci_the_manifests_are_the_union() -> Result<(), Box<dyn std::error::Error>> {
    let dir = scratch("stack")?;
    std::fs::write(dir.join("Cargo.toml"), "[package]\n")?;
    std::fs::write(dir.join("Makefile"), "test:\n\ttrue\n")?;
    let ids: Vec<String> = proposals(&dir).into_iter().map(|p| p.id).collect();
    assert_eq!(ids, ["fmt", "clippy", "cargo-test", "make-test"]);
    std::fs::remove_dir_all(dir)?;
    Ok(())
}
