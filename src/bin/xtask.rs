//! `cargo xtask check-versions`: fail when a file repeats another version than `Cargo.toml`'s.

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() != Some("check-versions") {
        eprintln!("usage: cargo xtask check-versions");
        return ExitCode::from(2);
    }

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
