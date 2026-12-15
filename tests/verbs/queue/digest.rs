use std::fs;

use crate::common::{Scratch, TestResult};
use crate::queue::{board, review};

#[test]
fn the_digest_groups_the_queue_names_a_waiver_and_a_stopped_round() -> TestResult {
    let scratch = Scratch::new("queue-digest")?;
    board(
        &scratch,
        "",
        &[
            review(
                "red",
                &[
                    "**Run:** verified 2026-12-08 10:00 · outcome failed",
                    "**Trace:** t",
                ],
            ),
            review(
                "waived",
                &[
                    "**Baseline:** waived · no acceptance command · 2026-12-09 09:00",
                    "**Trace:** t",
                ],
            ),
        ]
        .concat(),
    )?;
    let dir = scratch.project_dir("atlas");
    fs::create_dir_all(dir.join(".medha"))?;
    fs::write(
        dir.join(".medha").join("loop-log.md"),
        "**Round:** 1 · started 2026-12-09 08:00\n",
    )?;
    fs::write(
        dir.join("loop.md"),
        "**Stop:** budget-tokens · 2026-12-09 09:30 · 1000/1000\n",
    )?;
    let out = scratch.run(&["queue", "--digest"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "atlas: 2\n1) failed/stale\n   - red · 1d · failed\n3) needs eyes\n   - waived · unknown · no verdict · waived: no acceptance command\nrounds out of budget\n   - atlas · stop budget-tokens · 1000/1000\n"
    );
    Ok(())
}

#[test]
fn weekly_lists_this_weeks_lessons_the_unruled_older_ones_and_the_blind_spots() -> TestResult {
    let scratch = Scratch::new("queue-weekly")?;
    board(&scratch, "", "")?;
    let dir = scratch.project_dir("atlas");
    fs::create_dir_all(dir.join("notes"))?;
    fs::create_dir_all(dir.join("docs"))?;
    fs::create_dir_all(dir.join(".medha"))?;
    fs::write(
        dir.join("notes").join("lessons.md"),
        "# Lessons\n\n- 2026-12-08 · `new` · Fresh lesson,\n  wrapped by hand.\n\
         - 2026-11-01 · `ruled` · Always name the exit code in a test.\n\
         - 2026-11-02 · `loose` · Never trust a green suite alone.\n",
    )?;
    fs::write(
        dir.join("docs").join("rules.md"),
        "Rule: always name the exit code in a test, every time.\n",
    )?;
    fs::write(
        dir.join("loop.md"),
        "---\nproject: atlas\nkpi: \"cargo test --direction up\"\n---\n\n# Loop\n\n\
         - blind:: speed hides the tests that were never written\n",
    )?;
    fs::write(
        dir.join(".medha").join("loop-log.md"),
        "**Round:** 1 · started 2026-12-08 09:00 · kpi 5\n\
         **Round-end:** 1 · ended 2026-12-08 10:00 · kpi 7 · delta +2\n",
    )?;
    let out = scratch.run(&["queue", "--weekly"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "2026-12-08 · new · Fresh lesson, wrapped by hand.\ncandidates for a rule:\n2026-11-02 · loose · Never trust a green suite alone.\natlas: kpi cargo test: 7 · blind: speed hides the tests that were never written\n"
    );
    Ok(())
}
