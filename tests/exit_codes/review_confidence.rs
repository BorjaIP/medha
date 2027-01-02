use std::fs;
use std::path::Path;
use std::process::Command;

use crate::support::{TestResult, medha, run, text};

fn git(dir: &Path, args: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()?;
    assert!(out.status.success(), "git {args:?}: {out:?}");
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}

#[test]
fn review_stamps_the_confidence_with_the_trace_it_wrote() -> TestResult {
    let root = std::env::temp_dir().join(format!("medha-review-confidence-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let repo = root.join("repo");
    let project = root.join("vault/medha/atlas");
    fs::create_dir_all(&repo)?;
    fs::create_dir_all(&project)?;
    git(&repo, &["init", "-q"])?;
    fs::write(repo.join("a.txt"), "one\n")?;
    git(&repo, &["add", "-A"])?;
    git(&repo, &["commit", "-q", "-m", "one"])?;
    let base = git(&repo, &["rev-parse", "--short", "HEAD"])?;
    fs::write(repo.join("b.txt"), "two\n")?;
    git(&repo, &["add", "-A"])?;
    git(&repo, &["commit", "-q", "-m", "two"])?;
    let sha = git(&repo, &["rev-parse", "--short", "HEAD"])?;

    let note = project.join("project.md");
    fs::write(
        &note,
        format!(
            "---\ntitle: Atlas\nproject: atlas\nstatus: active\nrepo: {}\n---\n\n\
             - [ ] #task owner::agent status::in-progress priority::high type::fix slug::one\n  \
             **Title:** one\n  \
             **Run:** started 2026-12-08 11:00 · outcome passed · sha:{sha} · diff:+1/-0,1f · confidence 65\n  \
             **Baseline:** red · exit 1 · {base} · 2026-12-08 11:00 · `false`\n",
            repo.display()
        ),
    )?;
    let state = repo.join(".medha");
    fs::create_dir_all(&state)?;
    fs::write(
        state.join("review.json"),
        format!(r#"{{"sha":"{sha}","verdict":"pass","solves":"s","findings":[],"risk":"none"}}"#),
    )?;
    let config = root.join("config.md");
    fs::write(
        &config,
        format!("---\nvault: {}\n---\n", root.join("vault").display()),
    )?;

    let mut cmd = medha(&[
        "review",
        project
            .join("project.md")
            .to_str()
            .ok_or("the scratch path is not utf-8")?,
        "one",
        "--trace",
        &format!("commit {sha}"),
    ]);
    cmd.env("MEDHA_CONFIG", &config)
        .env("MEDHA_LOCK_DIR", root.join("locks"))
        .env("MDN_NOW", "2026-12-08 11:30");
    let (out, code) = run(&mut cmd)?;
    let stderr = text(&out.stderr)?.to_owned();
    let written = fs::read_to_string(&note)?;
    let _ = fs::remove_dir_all(&root);

    assert_eq!(code, 0, "{stderr}");
    assert!(
        written.contains("confidence 100"),
        "review must restamp the number with its own trace: {written}"
    );
    Ok(())
}
