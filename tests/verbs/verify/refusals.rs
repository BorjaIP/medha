use std::fs;

use serde_json::Value;

use crate::common::{Scratch, TestResult, note, read, task};

use super::{board, running, verify};

#[test]
fn refusals_have_their_own_exit_codes() -> TestResult {
    let scratch = Scratch::new("verify-refusals")?;
    let tasks = [
        task(
            "owner::agent status::backlog priority::low type::chore slug::later",
            &["**Title:** Later"],
        ),
        task(
            "owner::agent status::done priority::low type::chore slug::old",
            &["**Title:** Old"],
        ),
        task(
            "owner::agent priority::low type::chore slug::nostatus",
            &["**Title:** No status"],
        ),
        task(
            "owner::agent status::review priority::low type::chore slug::quoted",
            &[
                "**Title:** Quoted",
                "**Trace:** [m1](pkm/private/sessions/hermes/m1.md) says it passed",
            ],
        ),
    ]
    .concat();
    let file = board(&scratch, "true", &tasks)?;
    let before = fs::read(&file)?;
    for (slug, code, needle) in [
        ("later", 6, "later is in backlog; start it first"),
        ("old", 3, "old is already done; refusing to re-verify"),
        ("nostatus", 4, "nostatus has no status:: field"),
        ("quoted", 7, "testimony, not evidence"),
        ("missing", 1, "task missing not found"),
        ("Not_Kebab", 2, "kebab-case"),
    ] {
        let out = scratch.run(&["verify", slug, "--project", "atlas"])?;
        assert_eq!(out.code, code, "{slug}: {}", out.stderr);
        assert!(out.stderr.contains(needle), "{slug}: {}", out.stderr);
    }
    let positional =
        scratch.run(&["verify", &file.display().to_string(), "later", "--", "true"])?;
    assert_eq!(positional.code, 2);
    assert_eq!(fs::read(&file)?, before);
    assert!(!scratch.project_dir("atlas").join(".verify").exists());
    Ok(())
}

#[test]
fn an_agent_command_is_refused_and_a_persons_is_not() -> TestResult {
    let scratch = Scratch::new("verify-author")?;
    let file = board(&scratch, "echo ran", &running(&["**Title:** Wire it"]))?;
    let verify_md = scratch.project_dir("atlas").join("verify.md");

    fs::write(&verify_md, "written-by: agent\ncommand: echo ran\n")?;
    let out = verify(&scratch, &["--json"])?;
    assert_eq!(out.code, 18, "{}", out.stderr);
    let json: Value = serde_json::from_str(&out.stderr)?;
    assert_eq!(
        (json["code"].clone(), json["error"].clone()),
        (18.into(), "untrusted".into())
    );
    assert!(out.stderr.contains("written-by: agent"), "{}", out.stderr);
    assert!(
        out.stderr
            .contains("A person writes the acceptance command"),
        "{}",
        out.stderr
    );
    assert!(!scratch.project_dir("atlas").join(".verify").exists());
    let text = read(&file)?;
    assert!(!text.contains("outcome"), "{text}");

    fs::write(
        &verify_md,
        "written-by: agent\ntrusted: true\ncommand: echo ran\n",
    )?;
    assert_eq!(verify(&scratch, &[])?.code, 0);

    fs::write(&verify_md, "command: echo ran\n")?;
    let out = verify(&scratch, &[])?;
    assert_eq!(out.code, 18, "{}", out.stderr);
    assert!(out.stderr.contains("no 'written-by:'"), "{}", out.stderr);
    assert!(
        out.stderr
            .trim_end()
            .ends_with("medha acceptance atlas --approve"),
        "{}",
        out.stderr
    );

    fs::write(&verify_md, "written-by: me\ncommand: echo ran\n")?;
    assert_eq!(verify(&scratch, &[])?.code, 0);
    Ok(())
}

#[test]
fn the_command_must_come_from_a_person() -> TestResult {
    let scratch = Scratch::new("verify-command")?;
    let file = board(&scratch, "true", &running(&["**Title:** Wire it"]))?;
    let verify_md = scratch.project_dir("atlas").join("verify.md");
    fs::write(&verify_md, "# command: bash tests/run.sh\n")?;
    let out = verify(&scratch, &[])?;
    assert_eq!(out.code, 2);
    assert!(
        out.stderr.contains("has no 'command:' line"),
        "{}",
        out.stderr
    );
    fs::remove_file(&verify_md)?;
    let out = verify(&scratch, &[])?;
    assert_eq!(out.code, 2);
    assert!(
        out.stderr
            .contains("the acceptance command is written by a person"),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("medha acceptance atlas --propose"),
        "{}",
        out.stderr
    );
    fs::write(&verify_md, "written-by: me\ncommand: true\n")?;
    fs::write(
        &file,
        note(
            "atlas",
            "repo: /nowhere/at/all\n",
            &running(&["**Title:** x"]),
        ),
    )?;
    let out = verify(&scratch, &[])?;
    assert_eq!(out.code, 2);
    assert!(
        out.stderr
            .contains("run directory does not exist: /nowhere/at/all"),
        "{}",
        out.stderr
    );
    Ok(())
}
