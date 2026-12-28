use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use medha::error::MedhaError;
use medha::worktree::{create, remove, status};

type TestResult = Result<(), Box<dyn Error>>;

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new(tag: &str) -> Result<Self, Box<dyn Error>> {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let raw = std::env::temp_dir().join(format!(
            "medha-worktree-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&raw)?;
        Ok(Self {
            root: fs::canonicalize(raw)?,
        })
    }

    fn repo(&self) -> Result<PathBuf, Box<dyn Error>> {
        let repo = self.root.join("repo");
        fs::create_dir_all(&repo)?;
        git(&repo, &["init", "-q", "-b", "main"])?;
        fs::write(repo.join("a.txt"), "a\n")?;
        commit(&repo, "init")?;
        Ok(repo)
    }

    fn trees(&self) -> PathBuf {
        self.root.join("trees")
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn git(dir: &Path, args: &[&str]) -> Result<String, Box<dyn Error>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()?;
    if !output.status.success() {
        return Err(format!("git {args:?}: {}", String::from_utf8_lossy(&output.stderr)).into());
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_owned())
}

fn commit(dir: &Path, message: &str) -> Result<String, Box<dyn Error>> {
    git(dir, &["add", "-A"])?;
    git(
        dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-qm",
            message,
        ],
    )?;
    git(dir, &["rev-parse", "HEAD"])
}

#[test]
fn create_makes_the_task_branch_at_the_base_ref() -> TestResult {
    let sandbox = Sandbox::new("create")?;
    let repo = sandbox.repo()?;
    let tree = create(&repo, &sandbox.trees(), "demo-task", "main")?;
    assert!(tree.created);
    assert_eq!(tree.branch, "task/demo-task");
    assert_eq!(tree.path, sandbox.trees().canonicalize()?.join("demo-task"));
    assert_eq!(
        git(&repo, &["rev-parse", "refs/heads/task/demo-task"])?,
        git(&repo, &["rev-parse", "main"])?
    );
    assert_eq!(
        git(&tree.path, &["symbolic-ref", "--short", "HEAD"])?,
        "task/demo-task"
    );
    Ok(())
}

#[test]
fn second_create_is_a_no_op() -> TestResult {
    let sandbox = Sandbox::new("again")?;
    let repo = sandbox.repo()?;
    let first = create(&repo, &sandbox.trees(), "demo-task", "main")?;
    fs::write(first.path.join("wip.txt"), "keep\n")?;
    let second = create(&repo, &sandbox.trees(), "demo-task", "main")?;
    assert!(!second.created);
    assert_eq!(second.path, first.path);
    assert_eq!(second.branch, first.branch);
    assert!(first.path.join("wip.txt").exists());
    Ok(())
}

#[test]
fn create_refuses_bad_slugs() -> TestResult {
    let sandbox = Sandbox::new("slugs")?;
    let repo = sandbox.repo()?;
    for slug in [
        "",
        "..",
        "../escape",
        "a/b",
        "has space",
        "Upper",
        "-lead",
        "trail-",
        "double--hyphen",
    ] {
        let result = create(&repo, &sandbox.trees(), slug, "main");
        assert!(
            matches!(result, Err(MedhaError::Usage(_))),
            "slug {slug:?} was not refused"
        );
    }
    assert!(!sandbox.root.join("escape").exists());
    Ok(())
}

#[test]
fn create_refuses_to_reset_a_branch_holding_unmerged_commits() -> TestResult {
    let sandbox = Sandbox::new("reset")?;
    let repo = sandbox.repo()?;
    git(&repo, &["checkout", "-q", "-b", "task/demo-task"])?;
    fs::write(repo.join("b.txt"), "b\n")?;
    commit(&repo, "work")?;
    git(&repo, &["checkout", "-q", "main"])?;
    let result = create(&repo, &sandbox.trees(), "demo-task", "main");
    assert!(matches!(result, Err(MedhaError::Conflict(_))));
    Ok(())
}

#[test]
fn status_reports_dirty_and_ahead() -> TestResult {
    let sandbox = Sandbox::new("status")?;
    let repo = sandbox.repo()?;
    let tree = create(&repo, &sandbox.trees(), "demo-task", "main")?;
    let state = status(&tree.path)?;
    assert!(state.clean);
    assert_eq!(state.ahead_commits, 0);
    fs::write(tree.path.join("new.txt"), "x\n")?;
    assert!(!status(&tree.path)?.clean);
    commit(&tree.path, "work")?;
    let state = status(&tree.path)?;
    assert!(state.clean);
    assert_eq!(state.ahead_commits, 1);
    Ok(())
}

#[test]
fn remove_refuses_a_dirty_tree() -> TestResult {
    let sandbox = Sandbox::new("dirty")?;
    let repo = sandbox.repo()?;
    let tree = create(&repo, &sandbox.trees(), "demo-task", "main")?;
    fs::write(tree.path.join("untracked.txt"), "x\n")?;
    assert!(matches!(
        remove(&repo, &tree.path),
        Err(MedhaError::Refusal(_))
    ));
    fs::remove_file(tree.path.join("untracked.txt"))?;
    fs::write(tree.path.join("a.txt"), "changed\n")?;
    assert!(matches!(
        remove(&repo, &tree.path),
        Err(MedhaError::Refusal(_))
    ));
    assert!(tree.path.exists());
    Ok(())
}

#[test]
fn remove_refuses_unmerged_commits() -> TestResult {
    let sandbox = Sandbox::new("unmerged")?;
    let repo = sandbox.repo()?;
    let tree = create(&repo, &sandbox.trees(), "demo-task", "main")?;
    fs::write(tree.path.join("b.txt"), "b\n")?;
    commit(&tree.path, "work")?;
    assert!(matches!(
        remove(&repo, &tree.path),
        Err(MedhaError::Refusal(_))
    ));
    assert!(tree.path.exists());
    Ok(())
}

#[test]
fn remove_succeeds_on_a_clean_tree_and_keeps_the_branch() -> TestResult {
    let sandbox = Sandbox::new("clean")?;
    let repo = sandbox.repo()?;
    let tree = create(&repo, &sandbox.trees(), "demo-task", "main")?;
    remove(&repo, &tree.path)?;
    assert!(!tree.path.exists());
    git(
        &repo,
        &["rev-parse", "--verify", "refs/heads/task/demo-task"],
    )?;
    Ok(())
}

#[test]
fn remove_succeeds_once_the_work_is_merged_elsewhere() -> TestResult {
    let sandbox = Sandbox::new("merged")?;
    let repo = sandbox.repo()?;
    let tree = create(&repo, &sandbox.trees(), "demo-task", "main")?;
    fs::write(tree.path.join("b.txt"), "b\n")?;
    commit(&tree.path, "work")?;
    git(&repo, &["merge", "-q", "--ff-only", "task/demo-task"])?;
    remove(&repo, &tree.path)?;
    assert!(!tree.path.exists());
    Ok(())
}
