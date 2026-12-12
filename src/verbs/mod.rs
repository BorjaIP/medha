//! The first slice of ledger verbs: `start`, `done`, `trace`, `log`, `status`
//! and `index`, and the helpers they share.
//!
//! Every mutating verb follows one pipeline: validate the arguments, take the vault
//! lock, read the raw bytes, parse, apply byte splices through [`crate::ledger::Document`],
//! and land the result with [`crate::atomic::write_atomic_with_options`], refusing the
//! rename when the file changed underneath (`ExpectedTarget::ExactBytes`).

use std::path::Path;

use crate::atomic::{WriteOptions, write_atomic_with_options};
use crate::error::MedhaError;

pub mod acceptance;
pub mod add;
pub mod archive;
pub mod audit;
pub mod bench;
pub mod block;
pub mod cleanup;
pub mod daily;
pub mod done;
pub mod exec;
pub mod findings;
pub mod harness;
pub mod index;
pub mod init;
pub mod lint;
pub mod list;
pub mod log;
pub mod r#loop;
pub mod migrate;
pub mod nightly;
pub mod note;
pub mod pr;
pub mod preflight;
pub mod queue;
pub mod ready;
pub mod review;
pub mod round;
pub mod score;
pub mod start;
pub mod status;
pub mod trace;
pub mod track;
pub mod verify;

mod command;
mod output;
mod process;
mod tasks;
mod vault;

pub use command::{
    CommandAuthor, acceptance_command, command_author, command_trust, command_trusted, run_dir,
};
pub(crate) use command::{field_value, kpi_command};
pub use output::{VerbOutput, collapse, json_pretty, one_line, stamp, task_table};
pub(crate) use process::{POLL, kill_tree, shell};
pub use process::{Ran, git_output, run_with_timeout};
pub use tasks::{
    block_of, blocker_satisfied, field_of, header_of, next_attempt, outcome_in, outcome_of,
    priority_rank, split_blockers, waiting_on,
};
pub use vault::{
    Target, dir_of, find_project_in_vault, folder_name, frontmatter_value, project_entries,
    project_for_repo, project_name, resolve_repo_dir, resolve_target, slug_in_vault,
};

/// `^[a-z0-9]+(-[a-z0-9]+)*$`
#[must_use]
pub fn is_kebab_slug(text: &str) -> bool {
    !text.is_empty()
        && text.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

/// A readable slug of at most 48 characters, cut at a word.
#[must_use]
pub fn slugify(title: &str) -> String {
    let mut slug = String::new();
    for c in title.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-');
    if slug.len() <= 48 {
        return slug.to_owned();
    }
    let head = &slug[..48];
    let cut = head.rsplit_once('-').map_or(head, |(words, _)| words);
    match cut.trim_matches('-') {
        "" => head.trim_matches('-').to_owned(),
        cut => cut.to_owned(),
    }
}

/// A read or write failure on `path`, as the generic failure (exit 1).
#[must_use]
pub fn io_failure(path: &Path, err: &std::io::Error) -> MedhaError {
    MedhaError::Failure(format!("{}: {err}", path.display()))
}

/// Read a file whose bytes will be the optimistic-concurrency snapshot.
///
/// # Errors
/// [`MedhaError::Failure`] when it cannot be read.
pub fn read_snapshot(path: &Path) -> Result<Vec<u8>, MedhaError> {
    std::fs::read(path).map_err(|err| io_failure(path, &err))
}

/// Land `after` at `path`: refused if the file is no longer `before`, or, for a
/// file that did not exist (`before` is `None`), if somebody created it meanwhile.
///
/// # Errors
/// The atomic writer's failure, as a [`MedhaError`].
pub fn commit(path: &Path, after: &[u8], before: Option<&[u8]>) -> Result<(), MedhaError> {
    let options = match before {
        Some(bytes) => WriteOptions::expect_bytes(bytes),
        None => WriteOptions::must_not_exist(),
    };
    write_atomic_with_options(path, after, &options)?;
    Ok(())
}

/// Append one line to the round log of a project that has one. A project that never
/// started a round has no `.medha/loop-log.md` and nothing is written.
///
/// Returns a warning when the line could not be appended.
#[must_use]
pub fn loop_record(project_dir: &Path, line: &str) -> Option<String> {
    use std::io::Write;
    let log = crate::paths::state_file(project_dir, "loop-log.md");
    if !log.is_file() {
        return None;
    }
    let written = std::fs::OpenOptions::new()
        .append(true)
        .open(&log)
        .and_then(|mut file| file.write_all(format!("{line}\n").as_bytes()));
    written.err().map(|_| {
        format!(
            "medha: warning: not recorded in {}: {line}\n",
            log.display()
        )
    })
}

/// One line for the loop round that counts gate stops.
#[must_use]
pub fn record_gate_refusal(project_dir: &Path, code: i32, slug: &str, now: &str) -> Option<String> {
    loop_record(
        project_dir,
        &format!("**Gate:** exit {code} · {slug} · {now}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kebab_slugs() {
        for ok in ["a", "fix-login", "a1-b2", "0"] {
            assert!(is_kebab_slug(ok), "{ok}");
        }
        for bad in [
            "",
            "-",
            "A",
            "a_b",
            "a--b",
            "-a",
            "a-",
            "a b",
            "../x",
            "Not_A_Slug",
        ] {
            assert!(!is_kebab_slug(bad), "{bad}");
        }
    }

    #[test]
    fn acceptance_command_skips_comments() {
        let text = "# written by a person\n  # command: no\ncommand: cargo test  \n";
        assert_eq!(acceptance_command(text).as_deref(), Some("cargo test"));
        assert_eq!(acceptance_command("# command: nothing yet\n"), None);
        assert_eq!(acceptance_command("command:\ncommand: later\n"), None);
    }

    #[test]
    fn the_author_line_decides_whether_the_command_runs() {
        assert_eq!(
            command_author("written-by: me\ncommand: true\n"),
            Some(CommandAuthor::Me)
        );
        assert_eq!(
            command_author("written-by : agent\ncommand: true\n"),
            Some(CommandAuthor::Agent)
        );
        assert_eq!(
            command_author("# written-by: me\ncommand: true\n"),
            None,
            "a commented line is not a declaration"
        );
        assert_eq!(
            command_author("written-by: nobody\n"),
            Some(CommandAuthor::Other("nobody".to_owned()))
        );
        assert!(command_trust("written-by: me\n").is_ok());
        assert!(command_trust("written-by: agent\ntrusted: true\n").is_ok());
        assert!(
            command_trust("written-by: agent\n")
                .err()
                .unwrap_or_default()
                .contains("written-by: agent")
        );
        assert!(
            command_trust("command: true\n")
                .err()
                .unwrap_or_default()
                .contains("no 'written-by:'")
        );
        assert!(command_trust("written-by: nobody\n").is_err());
        assert!(!command_trusted("# trusted: true\n"));
    }

    #[test]
    fn slugs_are_readable_and_cut_at_a_word() {
        assert_eq!(
            slugify("  Fix: the Login/Logout bug!! "),
            "fix-the-login-logout-bug"
        );
        assert_eq!(slugify("***"), "");
        let long = "alpha ".repeat(12);
        assert_eq!(slugify(&long), "alpha-".repeat(7) + "alpha");
        assert_eq!(slugify(&"x".repeat(60)), "x".repeat(48));
    }

    #[test]
    fn one_line_collapses() {
        assert_eq!(one_line("  a\nb\r\tc ", false), "a b \tc");
        assert_eq!(one_line("  a\nb\r\tc ", true), "a b  c");
    }
}
