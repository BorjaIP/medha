use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::cli::{Cli, LintArgs, MigrateArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::lock::{self, LockOptions};
use crate::verbs::{VerbOutput, commit, git_output, io_failure, lint, read_snapshot, stamp};

const PLACEHOLDER: &str = "> TODO: add a one-line description of this project.";

#[derive(Default)]
struct Report {
    slugs: Vec<(String, String)>,
    statuses: Vec<String>,
    warnings: Vec<String>,
}

#[derive(Default)]
struct Task {
    owner: String,
    status: String,
    priority: String,
    kind: String,
    extra: String,
    title: String,
    artifact: String,
    task_note: String,
    body: String,
}

impl Task {
    fn start(rest: &str) -> Self {
        let mut task = Task::default();
        for token in rest.split([' ', '\t']).filter(|token| !token.is_empty()) {
            let Some((key, value)) = token.split_once("::") else {
                task.extra.push_str(&format!(" {token}"));
                continue;
            };
            match key {
                "owner" => task.owner = value.to_owned(),
                "status" => task.status = value.to_owned(),
                "priority" => task.priority = value.to_owned(),
                "type" => task.kind = value.to_owned(),
                "slug" => {}
                _ => task.extra.push_str(&format!(" {token}")),
            }
        }
        task
    }

    fn absorb(&mut self, line: &str) {
        let text = line.trim_start_matches([' ', '\t']);
        let value = |prefix: &str| {
            text.strip_prefix(prefix)
                .map(|value| value.trim_start_matches(' ').to_owned())
        };
        if let Some(title) = value("**Title:**") {
            self.title = title;
            self.body.push_str(&format!("{line}\n"));
        } else if let Some(artifact) = value("**Artifact:**") {
            self.artifact = artifact;
        } else if let Some(note) = value("**Task note:**") {
            self.task_note = note;
        } else {
            self.body.push_str(&format!("{line}\n"));
        }
    }
}

#[derive(Default)]
struct Converter {
    used: HashSet<String>,
    count: usize,
    blocks: Vec<String>,
    report: Report,
}

impl Converter {
    fn finish(&mut self, task: Task, now: &str) {
        self.count += 1;
        let base = slugify(&task.title);
        let mut slug = base.clone();
        let mut n = 2;
        while !self.used.insert(slug.clone()) {
            slug = format!("{base}-{n}");
            n += 1;
        }
        if task.title.is_empty() {
            self.warn(format!(
                "task #{} has no Title; slug set to {slug}",
                self.count
            ));
        }
        self.report.slugs.push((task.title.clone(), slug.clone()));
        let mut status = task.status.as_str();
        if matches!(status, "planning" | "approved") {
            self.report
                .statuses
                .push(format!("{slug}: {status} -> backlog"));
            status = "backlog";
        } else if status.is_empty() {
            self.warn(format!("task {slug} has no status"));
        }
        let mut priority = task.priority.as_str();
        if priority.is_empty() {
            priority = "medium";
            self.warn(format!("task {slug} had no priority; set to medium"));
        }
        let mark = if status == "done" { 'x' } else { ' ' };
        let mut line = format!("- [{mark}] #task");
        for (key, value) in [("owner", task.owner.as_str()), ("status", status)] {
            if !value.is_empty() {
                line.push_str(&format!(" {key}::{value}"));
            }
        }
        line.push_str(&format!(" priority::{priority}"));
        if !task.kind.is_empty() {
            line.push_str(&format!(" type::{}", task.kind));
        }
        line.push_str(&format!(" slug::{slug}{}", task.extra));
        let mut block = format!("{line}\n{}", task.body);
        if status == "review" {
            block.push_str(&format!(
                "  **Baseline:** skipped · migrated from the old format · {now}\n"
            ));
        }
        let mut links = Vec::new();
        if !task.artifact.is_empty() {
            links.push(format!("artifact {}", task.artifact));
        }
        if !task.task_note.is_empty() {
            links.push(format!("task note {}", task.task_note));
        }
        let mut note = if links.is_empty() {
            String::new()
        } else {
            format!("Legacy links: {}", links.join("; "))
        };
        if task.status == "planning" {
            if !note.is_empty() {
                note.push_str("; ");
            }
            note.push_str("was in planning before migration");
        }
        if !note.is_empty() {
            block.push_str(&format!("  **Note:** {note}\n"));
        }
        self.blocks.push(block);
    }

    fn warn(&mut self, message: String) {
        self.report.warnings.push(message);
    }
}

fn slugify(title: &str) -> String {
    let rest = ["Verify:", "Review:"]
        .iter()
        .find_map(|prefix| title.strip_prefix(prefix))
        .unwrap_or(title)
        .trim_start_matches(' ');
    let mut slug = String::new();
    for c in rest.to_ascii_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let mut slug = slug.trim_matches('-').to_owned();
    if slug.len() > 50 {
        let mut cut = slug[..50].to_owned();
        if slug.as_bytes()[50] != b'-'
            && let Some(at) = cut.rfind('-').filter(|at| at + 1 >= 20)
        {
            cut.truncate(at);
        }
        slug = cut.trim_end_matches('-').to_owned();
    }
    if slug.is_empty() {
        "task".to_owned()
    } else {
        slug
    }
}

fn task_head(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("- [")?;
    let mut chars = rest.chars();
    matches!(chars.next()?, ' ' | 'x' | 'X').then_some(())?;
    chars.as_str().strip_prefix("] #task")
}

fn convert(text: &str, repo: &str, now: &str) -> (String, Report) {
    let mut converter = Converter::default();
    let (mut front, mut has_repo, mut fm) = (Vec::new(), false, 0u8);
    let (mut fence, mut seen_h2) = (false, false);
    let (mut h1, mut desc) = (String::new(), String::new());
    let mut current: Option<Task> = None;
    for (n, line) in text.split_terminator('\n').enumerate() {
        if n == 0 && line == "---" {
            fm = 1;
            continue;
        }
        if fm == 1 {
            if line == "---" {
                fm = 2;
            } else if !line.starts_with("created:") {
                has_repo |= line.starts_with("repo:");
                front.push(line);
            }
            continue;
        }
        if line.starts_with("```") {
            fence = !fence;
        }
        if fence {
            continue;
        }
        if let Some(rest) = task_head(line).filter(|r| r.is_empty() || r.starts_with([' ', '\t'])) {
            if let Some(done) = current.replace(Task::start(rest)) {
                converter.finish(done, now);
            }
            continue;
        }
        if let Some(task) = current.as_mut()
            && line.starts_with([' ', '\t'])
        {
            task.absorb(line);
            continue;
        }
        if line.trim_matches([' ', '\t']).is_empty() {
            continue;
        }
        if let Some(done) = current.take() {
            converter.finish(done, now);
        }
        if line.starts_with("## ") {
            seen_h2 = true;
        } else if let Some(title) = line.strip_prefix("# ")
            && h1.is_empty()
            && !seen_h2
        {
            h1 = title.to_owned();
        } else if line.starts_with("> ") && !seen_h2 && desc.is_empty() {
            desc = line.to_owned();
        }
    }
    if let Some(done) = current.take() {
        converter.finish(done, now);
    }
    if desc.is_empty() {
        converter.warn("no description found; added a TODO placeholder".to_owned());
    } else if desc.starts_with("> TODO") {
        converter.warn("description is still a TODO placeholder; fill it in".to_owned());
    }
    if desc.is_empty() || desc.starts_with("> TODO") {
        desc = PLACEHOLDER.to_owned();
    }
    let mut out = String::from("---\n");
    for line in front {
        out.push_str(&format!("{line}\n"));
        if line.starts_with("status:") && !repo.is_empty() && !has_repo {
            out.push_str(&format!("repo: {repo}\n"));
        }
    }
    out.push_str(&format!(
        "---\n# {h1}\n\n{desc}\n\n---\n\n## Tasks\n\n{}",
        converter.blocks.join("\n")
    ));
    (out, converter.report)
}

fn already_migrated(src: &Path, text: &str) -> bool {
    src.join("archive-legacy").is_dir()
        && text
            .lines()
            .filter(|line| task_head(line).is_some())
            .all(|line| line.contains("slug::"))
}

fn names_in(dir: &Path) -> Vec<OsString> {
    let Ok(listing) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<OsString> = listing.flatten().map(|entry| entry.file_name()).collect();
    names.sort();
    names
}

fn move_plan(work: &Path) -> Vec<(PathBuf, PathBuf)> {
    let mut plan = Vec::new();
    for name in names_in(&work.join("plans")) {
        let path = Path::new("plans").join(name);
        plan.push((path.clone(), path));
    }
    for name in names_in(&work.join("tasks")) {
        let to = if name == "history.md" {
            PathBuf::from("tasks-history.md")
        } else {
            Path::new("tasks").join(&name)
        };
        plan.push((Path::new("tasks").join(&name), to));
    }
    for name in ["REVIEW.md", "GOAL.md", "PROGRESS.md", "checkpoints"] {
        if work.join(name).exists() {
            plan.push((PathBuf::from(name), PathBuf::from(name)));
        }
    }
    plan
}

fn inside(src: &Path, dest: &Path) -> bool {
    let Ok(mut probe) = std::path::absolute(dest) else {
        return false;
    };
    loop {
        if let Ok(real) = fs::canonicalize(&probe) {
            return real.starts_with(src);
        }
        if !probe.pop() {
            return false;
        }
    }
}

#[cfg(unix)]
fn copy_link(from: &Path, to: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(fs::read_link(from)?, to)
}

#[cfg(not(unix))]
fn copy_link(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::copy(from, to).map(drop)
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), MedhaError> {
    let listing = fs::read_dir(from).map_err(|err| io_failure(from, &err))?;
    for entry in listing {
        let entry = entry.map_err(|err| io_failure(from, &err))?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type().map_err(|err| io_failure(&source, &err))?;
        if kind.is_dir() {
            fs::create_dir(&target).map_err(|err| io_failure(&target, &err))?;
            copy_tree(&source, &target)?;
        } else if kind.is_symlink() {
            copy_link(&source, &target).map_err(|err| io_failure(&target, &err))?;
        } else {
            fs::copy(&source, &target).map_err(|err| io_failure(&target, &err))?;
        }
    }
    Ok(())
}

fn refuse_unsafe_apply(src: &Path, force_ignored: bool) -> Result<(), MedhaError> {
    if git_output(src, &["rev-parse", "--is-inside-work-tree"]).is_none() {
        return Ok(());
    }
    let project = src.join("project.md").to_string_lossy().into_owned();
    if !force_ignored && git_output(src, &["check-ignore", "-q", "--", &project]).is_some() {
        let name = src.file_name().unwrap_or_default().to_string_lossy();
        let parent = src.parent().unwrap_or(src).display();
        return Err(MedhaError::Failure(format!(
            "{} is git-ignored: git cannot show or undo this change and the clean-tree check is vacuous.\n\
             Back it up first with a tarball (e.g. tar czf backup.tar.gz -C \"{parent}\" \"{name}\"), then re-run with --force-ignored.",
            src.display()
        )));
    }
    if git_output(src, &["status", "--porcelain", "--", "."])
        .is_none_or(|status| !status.is_empty())
    {
        return Err(MedhaError::Failure(format!(
            "uncommitted changes in {}; commit or stash them before --apply",
            src.display()
        )));
    }
    Ok(())
}

fn utf8(bytes: &[u8], path: &Path) -> Result<String, MedhaError> {
    String::from_utf8(bytes.to_vec())
        .map_err(|_| MedhaError::Contract(format!("{} is not valid UTF-8", path.display())))
}

/// # Errors
/// The [`MedhaError`] of whichever contract the call broke.
pub fn run(
    cli: &Cli,
    args: &MigrateArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    if !args.project_dir.is_dir() {
        return Err(MedhaError::Failure(format!(
            "not a directory: {}",
            args.project_dir.display()
        )));
    }
    let src =
        fs::canonicalize(&args.project_dir).map_err(|err| io_failure(&args.project_dir, &err))?;
    let source_md = src.join("project.md");
    if !source_md.is_file() {
        return Err(MedhaError::Failure(format!(
            "no project.md in {}",
            src.display()
        )));
    }
    if already_migrated(&src, &utf8(&read_snapshot(&source_md)?, &source_md)?) {
        return Ok(VerbOutput::new(
            format!(
                "nothing to migrate: {} is already in the new layout\n",
                src.display()
            ),
            String::new(),
        ));
    }

    let mut stdout = String::new();
    let work = match &args.dest {
        Some(dest) if !args.apply => {
            if dest.exists() {
                if !dest.is_dir() {
                    return Err(MedhaError::Failure(format!(
                        "--dest exists and is not a directory: {}",
                        dest.display()
                    )));
                }
                if !names_in(dest).is_empty() {
                    return Err(MedhaError::Failure(format!(
                        "--dest is not empty: {}",
                        dest.display()
                    )));
                }
            }
            if inside(&src, dest) {
                return Err(MedhaError::Failure(
                    "--dest must not be inside the source".to_owned(),
                ));
            }
            fs::create_dir_all(dest).map_err(|err| io_failure(dest, &err))?;
            let dest = fs::canonicalize(dest).map_err(|err| io_failure(dest, &err))?;
            copy_tree(&src, &dest)?;
            stdout.push_str(&format!(
                "Dry run: migrated copy at {} (source untouched)\n",
                dest.display()
            ));
            dest
        }
        _ => {
            refuse_unsafe_apply(&src, args.force_ignored)?;
            stdout.push_str(&format!(
                "Applying in place: {}\n  will rewrite project.md and move legacy files into archive-legacy/\n",
                src.display()
            ));
            src.clone()
        }
    };

    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let _guard = args
        .apply
        .then(|| lock::acquire_with(&src, &options, env))
        .transpose()?;

    let project_md = work.join("project.md");
    let before = read_snapshot(&project_md)?;
    let (markdown, report) = convert(
        &utf8(&before, &project_md)?,
        args.repo.as_deref().unwrap_or(""),
        &stamp(clock),
    );
    let legacy = work.join("archive-legacy");
    let plan = move_plan(&work);
    let targets = std::iter::once(&PathBuf::from("project.legacy.md"))
        .chain(plan.iter().map(|(_, to)| to))
        .map(|to| legacy.join(to))
        .collect::<Vec<_>>();
    if let Some(taken) = targets.iter().find(|target| target.exists()) {
        return Err(MedhaError::Failure(format!(
            "{} already exists; refusing to overwrite",
            taken.display()
        )));
    }

    fs::create_dir_all(&legacy).map_err(|err| io_failure(&legacy, &err))?;
    commit(&legacy.join("project.legacy.md"), &before, None)?;
    commit(&project_md, markdown.as_bytes(), Some(&before))?;
    for (from, to) in &plan {
        let target = legacy.join(to);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|err| io_failure(parent, &err))?;
        }
        fs::rename(work.join(from), &target).map_err(|err| io_failure(&work.join(from), &err))?;
    }

    stdout.push_str(&format!(
        "\n== Migration report ==\nTasks converted: {}\nSlugs assigned (old title -> slug):\n",
        report.slugs.len()
    ));
    for (title, slug) in &report.slugs {
        stdout.push_str(&format!("  {title} -> {slug}\n"));
    }
    stdout.push_str("Status changes:\n");
    if report.statuses.is_empty() {
        stdout.push_str("  (none)\n");
    }
    for change in &report.statuses {
        stdout.push_str(&format!("  {change}\n"));
    }
    stdout.push_str(&format!("Files moved to archive-legacy/: {}\n", plan.len()));
    for (from, to) in &plan {
        stdout.push_str(&format!(
            "  {} -> archive-legacy/{}\n",
            from.display(),
            to.display()
        ));
    }
    stdout.push_str("  project.md -> archive-legacy/project.legacy.md (copy; new project.md written)\nWarnings:\n");
    if report.warnings.is_empty() {
        stdout.push_str("  (none)\n");
    }
    for warning in &report.warnings {
        stdout.push_str(&format!("  warning: {warning}\n"));
    }

    stdout.push('\n');
    let linted = lint::run(
        cli,
        &LintArgs {
            files: vec![project_md.clone()],
            all: false,
        },
        clock,
        env,
    )?;
    stdout.push_str(&linted.stdout);
    if linted.exit_code == 0 {
        stdout.push_str(&format!("Lint: ok ({})\n", project_md.display()));
        return Ok(VerbOutput::new(stdout, String::new()));
    }
    Ok(VerbOutput {
        stdout,
        stderr: format!("Lint: FAILED for {}\n", project_md.display()),
        exit_code: 5,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_cut_at_a_word_and_prefixes_dropped() {
        assert_eq!(
            slugify("Verify: Research: token cost"),
            "research-token-cost"
        );
        assert_eq!(slugify("***"), "task");
        assert_eq!(
            slugify("Review: simplify the template for agent and human readability today"),
            "simplify-the-template-for-agent-and-human"
        );
        assert_eq!(slugify(&"x".repeat(60)), "x".repeat(50));
    }

    #[test]
    fn task_heads_need_the_marker() {
        assert_eq!(task_head("- [x] #task a::b"), Some(" a::b"));
        assert_eq!(task_head("- [ ] task"), None);
    }
}
