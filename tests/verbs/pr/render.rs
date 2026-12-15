use std::fs;

use medha::verbs::pr::check_body;

use crate::common::{TestResult, collect};

use super::{CLOSING, TEMPLATE, TITLE, closing, world};

#[test]
fn dry_run_fills_the_template_and_touches_nothing() -> TestResult {
    let world = world("pr-dry")?;
    let out = world.dry(&["--closes", "12"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let body = &out.stdout;
    for heading in [
        "## What changed",
        "## Why",
        "## How it was verified",
        "## Checklist",
        CLOSING,
    ] {
        assert!(body.lines().any(|line| line == heading), "{heading}");
    }
    assert!(!body.contains("<!--"), "{body}");
    assert!(
        !body.contains("# last lines of the actual output"),
        "{body}"
    );
    assert!(body.contains("src/verbs/pr.rs renders the template."));
    assert!(body.contains("```console\n$ cargo test\nok   pr\nall tests passed\n```\n"));
    assert!(body.contains("gh pr create never loads the template.\n\nCloses #12\n\n## How"));
    assert_eq!(body.matches("- [x] ").count(), 3, "{body}");
    assert!(!body.contains("- [ ]"), "{body}");
    assert_eq!(closing(body), closing(TEMPLATE));
    assert!(check_body(body).is_empty(), "{:?}", check_body(body));
    assert!(body.ends_with("synthetic.\n") && !body.ends_with("\n\n"));
    assert!(!world.called());
    assert_eq!(fs::read_dir(&world.tmp)?.count(), 0);
    Ok(())
}

#[test]
fn a_verified_file_with_its_own_fence_is_inserted_as_it_is() -> TestResult {
    let world = world("pr-fence")?;
    fs::write(
        &world.verified,
        "\n```text\nok   suite\n```\nhttps://github.com/acme/demo/actions/runs/99\n\n",
    )?;
    let out = world.dry(&[])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains(
        "## How it was verified\n\n```text\nok   suite\n```\nhttps://github.com/acme/demo/actions/runs/99\n\n## Checklist"
    ), "{}", out.stdout);
    assert!(!out.stdout.contains("```console"));
    Ok(())
}

#[test]
fn refusals_exit_2_with_a_named_reason_and_no_body() -> TestResult {
    let world = world("pr-refuse")?;
    let promise = world.scratch.root.join("promise.txt");
    let blank = world.scratch.root.join("blank.md");
    fs::write(&promise, "it works\n")?;
    fs::write(&blank, "  \n<!-- nothing -->\n\n")?;
    let no_run = world.scratch.root.join("no-run.txt");
    fs::write(&no_run, "see https://github.com/acme/demo/actions\n")?;

    let cases = [
        (
            "--title",
            "Add the script".to_owned(),
            "Conventional Commit",
        ),
        ("--closes", "twelve".to_owned(), "--closes"),
        ("--base", String::new(), "--base"),
        ("--verified-file", promise.display().to_string(), "evidence"),
        ("--verified-file", no_run.display().to_string(), "evidence"),
        ("--why-file", "/absent/why.md".to_owned(), "--why-file"),
        ("--what-file", blank.display().to_string(), "--what-file"),
    ];
    for (flag, value, reason) in cases {
        let mut args = vec![
            ("--title", TITLE.to_owned()),
            ("--what-file", world.what.display().to_string()),
            ("--why-file", world.why.display().to_string()),
            ("--verified-file", world.verified.display().to_string()),
        ];
        match args.iter_mut().find(|(name, _)| *name == flag) {
            Some(slot) => slot.1 = value,
            None => args.push((flag, value)),
        }
        let mut cmd = world.scratch.cmd(&["pr", "--dry-run"]);
        for (name, value) in &args {
            cmd.arg(name).arg(value);
        }
        let out = collect(cmd.env("TMPDIR", &world.tmp))?;
        assert_eq!(out.code, 2, "{flag}: {}", out.stderr);
        assert!(out.stderr.contains(reason), "{reason}: {}", out.stderr);
        assert!(!out.stdout.contains("## "), "{}", out.stdout);
    }
    assert!(!world.called());
    Ok(())
}

#[test]
fn an_actions_run_url_is_evidence() -> TestResult {
    let world = world("pr-url")?;
    fs::write(
        &world.verified,
        "https://github.com/acme/demo/actions/runs/123456789\n",
    )?;
    let out = world.dry(&[])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    Ok(())
}
