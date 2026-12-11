use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use medha::verbs::pr::check_body;

use crate::common::{Out, Scratch, TestResult, collect, read};

const TEMPLATE: &str = include_str!("../../.github/pull_request_template.md");
const TITLE: &str = "feat(pr): render the template";
const CLOSING: &str = "## The vault is not touched from a PR";

struct World {
    scratch: Scratch,
    what: PathBuf,
    why: PathBuf,
    verified: PathBuf,
    gh: PathBuf,
    tmp: PathBuf,
}

fn world(tag: &str) -> Result<World, Box<dyn Error>> {
    let scratch = Scratch::new(tag)?;
    let put = |name: &str, text: &str| -> Result<PathBuf, Box<dyn Error>> {
        let path = scratch.root.join(name);
        fs::write(&path, text)?;
        Ok(path)
    };
    let what = put("what.md", "src/verbs/pr.rs renders the template.\n")?;
    let why = put("why.md", "gh pr create never loads the template.\n")?;
    let verified = put("verified.txt", "$ cargo test\nok   pr\nall tests passed\n")?;
    let gh = scratch.root.join("gh");
    let tmp = scratch.root.join("tmp");
    fs::create_dir_all(&gh)?;
    fs::create_dir_all(&tmp)?;
    let shim = gh.join("gh");
    fs::write(
        &shim,
        format!(
            "#!/usr/bin/env bash\nroot={}\necho called >> \"$root/gh-called\"\nif [ \"$2\" = merge ]; then echo \"$*\" >> \"$root/gh-merge\"; [ -e \"$root/gh-merge-fail\" ] && {{ printf '\\nX auto-merge is not allowed\\nmore\\n' >&2; exit 1; }}; exit 0; fi\nprintf '%s\\n' \"$@\" > \"$root/gh-args\"\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = --body-file ]; then cp \"$2\" \"$root/gh-body\"; printf '%s' \"$2\" > \"$root/gh-body-path\"; fi\n  shift\ndone\n[ -e \"$root/gh-fail\" ] && {{ echo 'gh: not authenticated' >&2; exit 1; }}\necho https://github.com/acme/demo/pull/7\n",
            scratch.root.display()
        ),
    )?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&shim, fs::Permissions::from_mode(0o755))?;
    }
    Ok(World {
        scratch,
        what,
        why,
        verified,
        gh,
        tmp,
    })
}

impl World {
    fn pr(&self, extra: &[&str], dir: Option<&Path>) -> Result<Out, Box<dyn Error>> {
        let mut cmd = self.scratch.cmd(&[
            "pr",
            "--title",
            TITLE,
            "--what-file",
            &self.what.display().to_string(),
            "--why-file",
            &self.why.display().to_string(),
            "--verified-file",
            &self.verified.display().to_string(),
        ]);
        cmd.args(extra).env("TMPDIR", &self.tmp);
        let path = format!(
            "{}:{}",
            self.gh.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        cmd.env("PATH", path);
        if let Some(dir) = dir {
            cmd.current_dir(dir);
        }
        collect(&mut cmd)
    }

    fn dry(&self, extra: &[&str]) -> Result<Out, Box<dyn Error>> {
        let mut args = vec!["--dry-run"];
        args.extend_from_slice(extra);
        self.pr(&args, None)
    }

    fn called(&self) -> bool {
        self.scratch.root.join("gh-called").exists()
    }
}

fn repo(world: &World, branch: &str) -> Result<PathBuf, Box<dyn Error>> {
    let dir = world.scratch.root.join("repo");
    fs::create_dir_all(&dir)?;
    for args in [
        vec!["init", "-q"],
        vec!["checkout", "-q", "-b", branch],
        vec![
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "init",
        ],
    ] {
        let status = Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(&args)
            .status()?;
        assert!(status.success(), "git {args:?}");
    }
    Ok(dir)
}

fn closing(text: &str) -> &str {
    text.split_once(CLOSING).map_or("", |(_, rest)| rest)
}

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

#[test]
fn create_hands_the_rendered_body_to_gh_and_removes_the_file() -> TestResult {
    let world = world("pr-create")?;
    let dir = repo(&world, "topic/pr")?;
    let dry = world.dry(&[])?;
    let out = world.pr(&["--base", "trunk", "--draft"], Some(&dir))?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "https://github.com/acme/demo/pull/7\n");
    assert_eq!(read(&world.scratch.root.join("gh-body"))?, dry.stdout);
    let args = read(&world.scratch.root.join("gh-args"))?;
    let args: Vec<&str> = args.lines().collect();
    assert_eq!(&args[..2], ["pr", "create"]);
    for pair in [
        ["--title", TITLE],
        ["--base", "trunk"],
        ["--head", "topic/pr"],
    ] {
        assert!(args.windows(2).any(|w| w == pair), "{pair:?} in {args:?}");
    }
    assert!(args.contains(&"--draft"));
    let path = read(&world.scratch.root.join("gh-body-path"))?;
    assert!(path.starts_with(&world.tmp.display().to_string()));
    assert!(!Path::new(&path).exists());
    assert_eq!(fs::read_dir(&world.tmp)?.count(), 0);
    Ok(())
}

#[test]
fn a_finished_pull_request_arms_auto_merge_and_a_draft_does_not() -> TestResult {
    let world = world("pr-auto")?;
    let dir = repo(&world, "topic/pr")?;
    let merges = world.scratch.root.join("gh-merge");

    let out = world.pr(&[], Some(&dir))?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "https://github.com/acme/demo/pull/7 · auto-merge armed\n"
    );
    assert_eq!(
        read(&merges)?,
        "pr merge 7 --auto --squash --delete-branch\n"
    );

    fs::remove_file(&merges)?;
    for flag in ["--draft", "--no-auto"] {
        let out = world.pr(&[flag], Some(&dir))?;
        assert_eq!(
            out.stdout, "https://github.com/acme/demo/pull/7\n",
            "{flag}"
        );
    }
    assert!(!merges.exists());

    fs::write(world.scratch.root.join("gh-merge-fail"), "")?;
    let out = world.pr(&[], Some(&dir))?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "https://github.com/acme/demo/pull/7 · auto-merge not armed: X auto-merge is not allowed\n"
    );
    Ok(())
}

#[test]
fn a_detached_head_is_refused_before_gh_runs() -> TestResult {
    let world = world("pr-detached")?;
    let dir = repo(&world, "topic/pr")?;
    let status = Command::new("git")
        .arg("-C")
        .arg(&dir)
        .args(["checkout", "-q", "--detach"])
        .status()?;
    assert!(status.success());
    let out = world.pr(&[], Some(&dir))?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(out.stderr.contains("not on a branch"), "{}", out.stderr);
    assert!(!world.called());
    Ok(())
}

#[test]
fn a_failing_gh_is_exit_1_with_its_message_and_leaves_no_file() -> TestResult {
    let world = world("pr-gh-fails")?;
    let dir = repo(&world, "topic/pr")?;
    fs::write(world.scratch.root.join("gh-fail"), "")?;
    let out = world.pr(&[], Some(&dir))?;
    assert_eq!(out.code, 1, "{}", out.stderr);
    assert!(out.stderr.contains("not authenticated"), "{}", out.stderr);
    assert_eq!(fs::read_dir(&world.tmp)?.count(), 0);
    Ok(())
}

#[test]
fn a_missing_required_flag_is_a_usage_error() -> TestResult {
    let scratch = Scratch::new("pr-usage")?;
    let out = scratch.run(&["pr", "--title", TITLE])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    Ok(())
}

fn filled() -> String {
    TEMPLATE
        .replace(
            "<!-- One paragraph. Name the files or the behaviour that moved, not the intention. -->",
            "It moved.",
        )
        .replace(
            "<!-- The problem this solves. `Closes #123` if there is an issue. -->",
            "Because.",
        )
        .replace("<!-- Paste the command and its real output. A promise is not evidence. -->", "")
        .replace("- [ ] ", "- [x] ")
}

#[test]
fn check_body_accepts_a_filled_template_in_any_line_ending() {
    assert!(
        check_body(&filled()).is_empty(),
        "{:?}",
        check_body(&filled())
    );
    assert!(check_body(&filled().replace('\n', "\r\n")).is_empty());
}

#[test]
fn check_body_fails_the_untouched_template_on_every_section() {
    let problems = check_body(TEMPLATE);
    for needle in ["## What changed", "## Why", "## Checklist"] {
        assert!(
            problems.iter().any(|line| line.contains(needle)),
            "{needle}"
        );
    }
}

#[test]
fn check_body_names_one_line_per_missing_thing() {
    let body = filled().replace("## Why\n\nBecause.\n\n", "");
    assert_eq!(check_body(&body), ["missing heading: ## Why".to_owned()]);
    assert_eq!(check_body("").len(), 4);
    let unticked = filled().replacen("- [x] ", "- [ ] ", 1);
    let problems = check_body(&unticked);
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("## Checklist"));
}

#[test]
fn check_body_never_echoes_the_body() {
    let problems = check_body("SECRET-MARKER-9f3 in a body that has no headings\n");
    assert_eq!(problems.len(), 4);
    assert!(problems.iter().all(|line| !line.contains("SECRET-MARKER")));
}

#[test]
fn check_body_ignores_a_heading_inside_a_fence() {
    let body = filled().replace("It moved.", "```\n## Why\n```");
    assert!(check_body(&body).is_empty());
    let hidden = filled()
        .replace("Because.", "```\n## Why\n```")
        .replace("## Why\n\n```", "## Elsewhere\n\n```");
    assert!(
        check_body(&hidden)
            .iter()
            .any(|line| line.contains("## Why"))
    );
}
