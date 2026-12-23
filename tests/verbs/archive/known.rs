use std::path::PathBuf;

use super::{archived_of, board, done};
use crate::common::{Scratch, TestResult};

const SLUG: &str = "e2e-pr-squash-accept";
const NOTE: &str = "run-engine-design-2026-12-18";

fn with_note(
    name: &str,
    extra: &str,
) -> Result<(Scratch, PathBuf, String), Box<dyn std::error::Error>> {
    let scratch = Scratch::new(name)?;
    let block = done(
        SLUG,
        &[
            &format!("**Run:** finished 2026-12-08 · branch task/{SLUG}"),
            &format!("**Lesson:** as in [[archived#{SLUG}]], then {SLUG}."),
            &format!("**Note:** notes/{NOTE}.md and [[notes/{NOTE}]] · `{SLUG}`"),
            extra,
        ],
    );
    let file = board(&scratch, &block)?;
    let notes = scratch.project_dir("atlas").join("notes");
    std::fs::create_dir_all(&notes)?;
    std::fs::write(notes.join(format!("{NOTE}.md")), "# Design\n")?;
    Ok((scratch, file, block))
}

#[test]
fn published_slugs_and_note_names_are_archived_byte_for_byte() -> TestResult {
    let (scratch, _, block) = with_note("archive-known", "**Trace:** commits abc1234")?;
    let out = scratch.run(&["archive", "atlas", SLUG])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stderr, "");
    let archived = archived_of(&scratch)?;
    assert!(
        archived.ends_with(&format!("## {SLUG}\n\n{}\n", block.trim_end())),
        "{archived}"
    );
    Ok(())
}

#[test]
fn unknown_tokens_and_missing_note_names_are_still_redacted() -> TestResult {
    let unknown = [
        "Zk3JqP9xLm2Vb7TnWc4RdY8sHf5GuA1e",
        "run-engine-design-2099-01-01.md",
        "e2e-pr-squash-accept-9f8e7d6c5b",
    ];
    let extra = format!(
        "**Trace:** id {} notes/{} task/{} api_key={SLUG}",
        unknown[0], unknown[1], unknown[2]
    );
    let (scratch, _, _) = with_note("archive-unknown", &extra)?;
    let out = scratch.run(&["archive", "atlas", SLUG])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stderr.contains("redacted a secret"), "{}", out.stderr);
    let archived = archived_of(&scratch)?;
    for token in unknown {
        assert!(!archived.contains(token), "{token}: {archived}");
    }
    assert!(!archived.contains(&format!("api_key={SLUG}")), "{archived}");
    assert!(archived.contains("[redacted]"), "{archived}");
    assert!(
        archived.contains(&format!("notes/{NOTE}.md and [[notes/{NOTE}]]")),
        "{archived}"
    );
    Ok(())
}
