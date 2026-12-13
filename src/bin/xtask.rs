//! The repository's own commands, none of them shipped in the binary.
//!
//! - `cargo xtask check-versions`: fail when a file repeats another version than `Cargo.toml`'s.
//! - `cargo xtask check-repo [--root DIR] [--max-lines N] [--write]`: the size and comment
//!   ratchet. `--write` freezes the tree as it is; it is the only way to accept growth.
//! - `cargo xtask plugin bundle [--check] [--root DIR]`: concatenate `plugin/src/*.js` into the
//!   one file Obsidian loads; `--check` fails when the file on disk is stale.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use medha::plugin_bundle;
use medha::repo_standards::{self, MAX_LINES};

const USAGE: &str = "usage: cargo xtask check-versions\n       \
                     cargo xtask check-repo [--root DIR] [--max-lines N] [--write]\n       \
                     cargo xtask plugin bundle [--check] [--root DIR]";

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("check-versions") => check_versions(),
        Some("check-repo") => check_repo(args.collect()),
        Some("plugin") => plugin(args.collect()),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn check_versions() -> ExitCode {
    let expected = env!("CARGO_PKG_VERSION");
    let drift = medha::versions::drifted(Path::new(env!("CARGO_MANIFEST_DIR")), expected);
    if drift.is_empty() {
        println!("every manifest declares {expected}");
        return ExitCode::SUCCESS;
    }
    for line in &drift {
        eprintln!("drift: {line}");
    }
    eprintln!(
        "{} file(s) disagree with Cargo.toml ({expected})",
        drift.len()
    );
    ExitCode::FAILURE
}

struct Options {
    root: PathBuf,
    max_lines: usize,
    write: bool,
}

fn parse(args: Vec<String>) -> Result<Options, String> {
    let mut options = Options {
        root: PathBuf::from(env!("CARGO_MANIFEST_DIR")),
        max_lines: MAX_LINES,
        write: false,
    };
    let mut rest = args.into_iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--write" => options.write = true,
            "--root" => {
                let dir = rest
                    .next()
                    .ok_or_else(|| "--root needs a directory".to_owned())?;
                options.root = PathBuf::from(dir);
            }
            "--max-lines" => {
                let value = rest
                    .next()
                    .ok_or_else(|| "--max-lines needs a number".to_owned())?;
                options.max_lines = value
                    .parse()
                    .map_err(|_| format!("--max-lines: {value} is not a number"))?;
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(options)
}

fn check_repo(args: Vec<String>) -> ExitCode {
    let options = match parse(args) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if options.write {
        return match repo_standards::freeze(&options.root, options.max_lines) {
            Ok(count) => {
                let noun = if count == 1 { "entry" } else { "entries" };
                println!(
                    "froze {count} {noun} in {}",
                    repo_standards::baseline_path(&options.root).display()
                );
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        };
    }
    match repo_standards::check(&options.root, options.max_lines) {
        Ok(report) if report.problems.is_empty() => {
            println!("{}", report.summary());
            ExitCode::SUCCESS
        }
        Ok(report) => {
            for problem in &report.problems {
                eprintln!("FAIL {problem}");
            }
            eprintln!(
                "{} finding(s); split the file or drop the comment. `--write` freezes the \
                 tree as it is and is only for after a split.",
                report.problems.len()
            );
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn plugin(args: Vec<String>) -> ExitCode {
    let mut root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut check = false;
    let mut rest = args.into_iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "bundle" => {}
            "--check" => check = true,
            "--root" => match rest.next() {
                Some(dir) => root = PathBuf::from(dir),
                None => {
                    eprintln!("--root needs a directory\n{USAGE}");
                    return ExitCode::from(2);
                }
            },
            other => {
                eprintln!("unknown argument: {other}\n{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    if check {
        return match plugin_bundle::current(&root) {
            Ok(true) => {
                println!(
                    "{} is what {} renders to",
                    plugin_bundle::OUTPUT,
                    plugin_bundle::SOURCE_DIR
                );
                ExitCode::SUCCESS
            }
            Ok(false) => {
                eprintln!(
                    "{} is stale: run `cargo xtask plugin bundle`",
                    plugin_bundle::OUTPUT
                );
                ExitCode::FAILURE
            }
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        };
    }
    match plugin_bundle::write(&root) {
        Ok(true) => {
            println!("wrote {}", plugin_bundle::OUTPUT);
            ExitCode::SUCCESS
        }
        Ok(false) => {
            println!("{} was already current", plugin_bundle::OUTPUT);
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
