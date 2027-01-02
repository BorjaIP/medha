use super::{Kind, SEP, digest, parse, parse_all, project_lines, segment, task_lines};
use crate::ledger::Document;

fn refuses(line: &str) -> String {
    assert!(parse(line).is_err(), "{line} was accepted");
    parse(line).err().unwrap_or_default()
}

type Test = Result<(), String>;

#[test]
fn every_kind_reads_its_own_keys() -> Test {
    let command = parse("id: fmt · kind: command · run: cargo fmt --all --check · timeout: 120")?;
    assert_eq!(command.kind, Kind::Command);
    assert_eq!(command.run.as_deref(), Some("cargo fmt --all --check"));
    assert_eq!(command.timeout, Some(120));
    assert!(command.required, "a check is required unless it says no");

    let exists = parse("id: guide · kind: file-exists · path: docs/guardrails.md")?;
    assert_eq!(exists.path.as_deref(), Some("docs/guardrails.md"));

    let contains = parse("id: readme · kind: file-contains · path: README.md · text: Chakshu")?;
    assert_eq!(contains.text.as_deref(), Some("Chakshu"));

    let manual = parse("id: changelog · kind: manual · required: no · title: Está en CHANGELOG")?;
    assert!(!manual.required);
    assert_eq!(manual.title.as_deref(), Some("Está en CHANGELOG"));
    Ok(())
}

#[test]
fn the_canonical_line_is_the_keys_in_one_order() -> Test {
    let a = parse("id: fmt · kind: command · run: cargo fmt")?;
    let b = parse("  kind: command · id: fmt · run: cargo fmt  ")?;
    assert_eq!(a.canonical(), "id: fmt · kind: command · run: cargo fmt");
    assert_eq!(a.canonical(), b.canonical());
    let long = parse("id: x · kind: manual · required: no · title: T")?;
    assert_eq!(
        long.canonical(),
        "id: x · kind: manual · title: T · required: no"
    );
    Ok(())
}

#[test]
fn an_unknown_key_is_refused() {
    let why = refuses("id: x · kind: manual · evidence: the log");
    assert!(why.contains("unknown key `evidence`"), "{why}");
    assert!(why.contains("one of: id, kind"), "{why}");
}

#[test]
fn a_missing_required_key_is_refused() {
    for (line, want) in [
        ("kind: manual", "missing `id:`"),
        ("id: x", "missing `kind:`"),
        ("id: x · kind: command", "a command check needs `run:`"),
        (
            "id: x · kind: file-exists",
            "a file-exists check needs `path:`",
        ),
        (
            "id: x · kind: file-contains · path: a",
            "a file-contains check needs `text:`",
        ),
    ] {
        let why = refuses(line);
        assert!(why.contains(want), "{line}: {why}");
    }
}

#[test]
fn a_key_that_belongs_to_another_kind_is_refused() {
    for line in [
        "id: x · kind: manual · run: true",
        "id: x · kind: file-exists · path: a · timeout: 5",
        "id: x · kind: command · run: true · text: no",
    ] {
        let why = refuses(line);
        assert!(why.contains("means nothing on a"), "{line}: {why}");
    }
}

#[test]
fn a_duplicate_key_is_refused() {
    let why = refuses("id: x · id: y · kind: manual");
    assert!(why.contains("`id:` appears twice"), "{why}");
}

#[test]
fn a_duplicate_id_in_one_block_is_refused() {
    let why = parse_all(&["id: x · kind: manual", "id: x · kind: manual"])
        .err()
        .unwrap_or_default();
    assert!(why.contains("duplicate id `x`"), "{why}");
    assert_eq!(parse_all(&[]).map(|checks| checks.len()).unwrap_or(1), 0);
}

#[test]
fn a_value_carrying_the_separator_is_refused() {
    let why = refuses("id: x · kind: manual · title: a · b");
    assert!(why.contains("is not `key: value`"), "{why}");
    assert!(why.contains(SEP.trim()), "{why}");
}

#[test]
fn an_id_that_is_not_kebab_is_refused() -> Test {
    for id in ["Fmt", "a_b", "-a", "a-", "a--b", "a b"] {
        let why = refuses(&format!("id: {id} · kind: manual"));
        assert!(why.contains("not kebab-case"), "{id}: {why}");
    }
    for id in ["fmt", "a1-b2", "0"] {
        parse(&format!("id: {id} · kind: manual"))?;
    }
    Ok(())
}

#[test]
fn an_empty_value_is_refused() {
    let why = refuses("id: x · kind: manual · title:");
    assert!(why.contains("`title:` is empty"), "{why}");
}

#[test]
fn required_is_yes_or_no() -> Test {
    let why = refuses("id: x · kind: manual · required: maybe");
    assert!(why.contains("`required:` is `yes` or `no`"), "{why}");
    assert!(parse("id: x · kind: manual · required: yes")?.required);
    Ok(())
}

#[test]
fn a_timeout_is_a_positive_number_of_seconds() -> Test {
    for value in ["soon", "0", "-1"] {
        let why = refuses(&format!(
            "id: x · kind: command · run: true · timeout: {value}"
        ));
        assert!(why.contains("`timeout:` is a number"), "{value}: {why}");
    }
    assert_eq!(
        parse("id: x · kind: command · run: true · timeout: 1")?.timeout,
        Some(1)
    );
    Ok(())
}

#[test]
fn a_path_stays_inside_the_checkout() -> Test {
    for path in ["/etc/passwd", "../project.md", "docs/../x"] {
        let why = refuses(&format!("id: x · kind: file-exists · path: {path}"));
        assert!(why.contains("not relative and inside"), "{path}: {why}");
    }
    parse("id: x · kind: file-exists · path: docs/a.md")?;
    Ok(())
}

#[test]
fn an_unknown_kind_names_the_four() {
    let why = refuses("id: x · kind: http · run: true");
    assert!(why.contains("unknown kind `http`"), "{why}");
    assert!(why.contains("file-contains"), "{why}");
}

#[test]
fn a_check_is_one_line() {
    assert!(refuses("id: x · kind: manual\nid: y").contains("one line"));
}

#[test]
fn the_checks_section_is_the_list_under_its_heading() {
    let text = "command: true\n\n## Checks\n- id: a · kind: manual\n\n- id: b · kind: manual\n\n## Runs\n- id: no\n";
    assert_eq!(
        project_lines(text),
        vec!["id: a · kind: manual", "id: b · kind: manual"]
    );
    assert!(project_lines("command: true\n").is_empty());
    assert!(project_lines("## Checks\nprose ends the list\n- id: a · kind: manual\n").is_empty());
}

const NOTE: &str = "---\nproject: atlas\nstatus: active\n---\n\n- [ ] #task owner::agent status::backlog priority::high type::feature slug::x\n  **Title:** x\n  **Acceptance:** 1. `cargo test` exits 0.\n  **Check:** id: fmt · kind: command · run: cargo fmt\n  **Check:** id: guide · kind: file-exists · path: docs/a.md\n\n";

#[test]
fn a_task_carries_its_check_lines_verbatim() -> Result<(), crate::ledger::CodecError> {
    let doc = Document::parse(NOTE)?;
    let task = doc.require_task("x")?;
    assert_eq!(
        task_lines(task),
        vec![
            "id: fmt · kind: command · run: cargo fmt",
            "id: guide · kind: file-exists · path: docs/a.md"
        ]
    );
    assert!(
        doc.render()
            .contains("  **Check:** id: fmt · kind: command · run: cargo fmt\n")
    );
    Ok(())
}

#[test]
fn the_digest_is_twelve_hex_and_follows_the_meaning() {
    let task = vec!["id: fmt · kind: command · run: cargo fmt"];
    let hex = digest(&[], &task);
    assert_eq!(hex.len(), 12);
    assert!(hex.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(
        hex,
        digest(&[], &["  id: fmt · kind: command · run: cargo fmt  "])
    );
    assert_eq!(
        hex,
        digest(&[], &["kind: command · id: fmt · run: cargo fmt"]),
        "key order is not a change"
    );
    assert_ne!(
        hex,
        digest(&[], &["id: fmt · kind: command · run: cargo clippy"])
    );
    assert_ne!(hex, digest(&["id: p · kind: manual"], &task));
    assert_eq!(digest(&[], &[]).len(), 12);
}

#[test]
fn the_baseline_segment_is_empty_when_there_is_nothing_to_freeze()
-> Result<(), crate::ledger::CodecError> {
    let dir = std::env::temp_dir().join(format!("medha-checks-{}", std::process::id()));
    assert!(std::fs::create_dir_all(&dir).is_ok());
    let doc = Document::parse(NOTE)?;
    let task = doc.require_task("x")?;
    let freed = segment(&dir, task);
    assert!(freed.starts_with(" · checks:"), "{freed}");
    assert_eq!(freed.len(), " · checks:".len() + 12);
    assert!(std::fs::write(dir.join("verify.md"), "command: true\n").is_ok());
    assert_eq!(
        segment(&dir, task),
        freed,
        "a bare command is not a check yet"
    );
    assert!(
        std::fs::write(
            dir.join("verify.md"),
            "## Checks\n- id: p · kind: manual\n## Runs\n"
        )
        .is_ok()
    );
    assert_ne!(segment(&dir, task), freed);
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}
