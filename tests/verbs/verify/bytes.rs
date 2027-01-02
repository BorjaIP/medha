use std::fs;

use crate::common::{Scratch, TestResult, note};

use super::{running, verify};

#[test]
fn a_crlf_bom_board_keeps_its_bytes() -> TestResult {
    let scratch = Scratch::new("verify-crlf")?;
    let text = format!(
        "\u{feff}{}",
        note("atlas", "", &running(&["**Title:** Wire it"])).replace('\n', "\r\n")
    );
    let file = scratch.project("atlas", &text)?;
    fs::write(
        scratch.project_dir("atlas").join("verify.md"),
        "written-by: me\ncommand: true\n",
    )?;
    assert_eq!(verify(&scratch, &[])?.code, 0);
    let after = fs::read_to_string(&file)?;
    assert!(after.starts_with("\u{feff}---\r\n"), "{after:?}");
    assert!(after.contains("  **Title:** Wire it\r\n"), "{after:?}");
    assert!(
        after.contains(
            "  **Run:** verified 2026-12-09 10:00 · ended 2026-12-09 10:00 · outcome passed · sha:none · confidence 65 · checks:1/1\r\n"
        ),
        "{after:?}"
    );
    assert!(
        !after.replace("\r\n", "").contains('\n'),
        "a bare LF crept in: {after:?}"
    );
    Ok(())
}
