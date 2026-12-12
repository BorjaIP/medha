use std::fs;

use crate::common::{Scratch, TestResult, note, task};

use super::{GOOD, lint};

#[test]
fn the_frontmatter_is_checked() -> TestResult {
    let scratch = Scratch::new("lint-frontmatter")?;
    let file = scratch.project("atlas", "---\nproject: atlas\nstatus: sleeping\n---\n")?;
    let out = scratch.run(&["lint", &file.display().to_string()])?;
    assert_eq!(out.code, 1);
    assert!(
        out.stdout.contains(
            ":3: error: invalid project status \"sleeping\" (active|paused|done|archived)"
        ),
        "{}",
        out.stdout
    );
    let file = scratch.project("atlas", "---\nproject: atlas\n")?;
    let out = scratch.run(&["lint", &file.display().to_string()])?;
    assert!(
        out.stdout.contains(":2: error: frontmatter is not closed"),
        "{}",
        out.stdout
    );
    Ok(())
}
#[test]
fn a_project_without_notes_is_warned_about() -> TestResult {
    let scratch = Scratch::new("lint-notes")?;
    let file = scratch.project(
        "atlas",
        &note("atlas", "", &task(GOOD, &["**Title:** One"])),
    )?;
    let out = scratch.run(&["lint", &file.display().to_string()])?;
    assert_eq!(out.code, 0);
    assert!(
        out.stdout
            .contains("project.md:0: warning: project folder has no notes/"),
        "{}",
        out.stdout
    );
    Ok(())
}
#[test]
fn a_kpi_needs_a_blind_spot_of_six_words() -> TestResult {
    let scratch = Scratch::new("lint-loop")?;
    let tasks = task(GOOD, &["**Title:** One"]);
    let loop_md = scratch.project_dir("atlas").join("loop.md");
    for (text, line, want) in [
        (
            "---\nproject: atlas\nkpi: \"bash k.sh --direction up\"\n---\n\n# Loop\n",
            3,
            "kpi bash k.sh has no blind:: line",
        ),
        (
            "---\nproject: atlas\nkpi: \"bash k.sh --direction up\"\n---\n\n- blind:: none\n",
            6,
            "declares a blind:: of 1 words",
        ),
        (
            "---\nproject: atlas\n---\n\n- blind:: it hides how long the suite takes overall\n",
            1,
            "no kpi: in the frontmatter",
        ),
    ] {
        lint(&scratch, &tasks)?;
        fs::write(&loop_md, text)?;
        let (code, out) = lint(&scratch, &tasks)?;
        assert!(
            code == 1 && out.contains(&format!("loop.md:{line}: error: ")) && out.contains(want),
            "{out}"
        );
    }
    fs::write(
        &loop_md,
        "---\nproject: atlas\nkpi: \"bash k.sh --direction up\"\n---\n\n\
         - blind:: it hides how long the suite takes overall\n",
    )?;
    assert_eq!(lint(&scratch, &tasks)?, (0, String::new()));
    Ok(())
}
#[test]
fn a_skill_is_linted_for_its_trigger_only() -> TestResult {
    let scratch = Scratch::new("lint-skill")?;
    let skill = scratch.root.join("SKILL.md");
    for (text, code, want) in [
        (
            "---\nname: a\ndescription: Does things.\n---\n",
            0,
            "3: warning: description has no trigger",
        ),
        (
            "---\nname: a\ndescription: >\n  Use when the user says \"go\".\n---\n",
            0,
            "",
        ),
        ("no frontmatter\n", 0, "1: warning: missing frontmatter"),
        (
            "---\nname: a\n---\n",
            0,
            "warning: frontmatter missing \"description\"",
        ),
        ("---\nname: a\n", 0, "warning: frontmatter is not closed"),
    ] {
        fs::write(&skill, text)?;
        let out = scratch.run(&["lint", &skill.display().to_string()])?;
        assert_eq!(out.code, code, "{text:?}: {}", out.stdout);
        assert!(out.stdout.contains(want), "{text:?}: {}", out.stdout);
    }
    Ok(())
}
