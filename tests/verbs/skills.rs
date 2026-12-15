use crate::common::{Scratch, TestResult};

const NINE: [&str; 9] = [
    "medha-add",
    "medha-archive",
    "medha-daily",
    "medha-done",
    "medha-init",
    "medha-note",
    "medha-run",
    "medha-status",
    "medha-track",
];

#[test]
fn skills_writes_nine_non_empty_skill_files() -> TestResult {
    let scratch = Scratch::new("skills-nine")?;
    let dir = scratch.root.join("skills");
    std::fs::create_dir_all(&dir)?;
    let out = scratch.run(&["init", "--skills", &dir.display().to_string()])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout.lines().count(), 9, "{}", out.stdout);
    for name in NINE {
        let file = dir.join(name).join("SKILL.md");
        let text = std::fs::read_to_string(&file)?;
        assert!(!text.is_empty(), "{}", file.display());
        assert!(text.starts_with("---\n"), "{}", file.display());
        assert!(
            out.stdout.contains(&format!("{}\n", file.display())),
            "{}",
            out.stdout
        );
    }
    let second = scratch.run(&["init", "--skills", &dir.display().to_string()])?;
    assert_eq!(second.code, 0, "{}", second.stderr);
    assert_eq!(second.stdout, out.stdout);
    Ok(())
}

#[test]
fn a_missing_skills_directory_is_refused() -> TestResult {
    let scratch = Scratch::new("skills-missing")?;
    let missing = scratch.root.join("nope");
    let out = scratch.run(&["init", "--skills", &missing.display().to_string()])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(out.stderr.contains("does not exist"), "{}", out.stderr);
    assert!(!missing.exists());
    Ok(())
}

#[test]
fn a_file_named_as_the_skills_directory_is_refused() -> TestResult {
    let scratch = Scratch::new("skills-file")?;
    let file = scratch.root.join("skills.md");
    std::fs::write(&file, "not a folder")?;
    let out = scratch.run(&["init", "--skills", &file.display().to_string()])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(out.stderr.contains("is not a directory"), "{}", out.stderr);
    Ok(())
}
