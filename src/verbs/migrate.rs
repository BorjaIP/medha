use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::cli::{Cli, LintArgs, MigrateArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::lock::{self, LockOptions};
use crate::verbs::{VerbOutput, commit, io_failure, lint, read_snapshot, stamp, verify::contract};

mod convert;
mod slug;
mod tree;

use convert::{already_migrated, convert};
use tree::{copy_tree, inside, move_plan, names_in, refuse_unsafe_apply};

pub(super) fn utf8(bytes: &[u8], path: &Path) -> Result<String, MedhaError> {
    String::from_utf8(bytes.to_vec())
        .map_err(|_| MedhaError::Contract(format!("{} is not valid UTF-8", path.display())))
}

fn old_verify_warning(work: &Path) -> Option<String> {
    let verify_md = work.join("verify.md");
    let text = std::fs::read_to_string(&verify_md).ok()?;
    contract::needs_approval(&text).then(|| {
        format!(
            "{} has a command: and no written-by: or approved-sha256:; {}",
            verify_md.display(),
            contract::approve_command(work)
        )
    })
}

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
    let (markdown, mut report) = convert(
        &utf8(&before, &project_md)?,
        args.repo.as_deref().unwrap_or(""),
        &stamp(clock),
    );
    if let Some(warning) = old_verify_warning(&work) {
        report.warnings.push(warning);
    }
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
            receipts: false,
            annotate: false,
            project: None,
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
