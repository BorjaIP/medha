use std::process::ExitCode;

use clap::Parser;
use medha::cli::Cli;
use medha::error::MedhaError;
use medha::{exit, run};

fn main() -> ExitCode {
    // clap prints its own message and exits 2 on a bad argument; `--help` and
    // `--version` exit 0 from here too.
    let cli = Cli::parse();
    let json = cli.json;

    match run(&cli, &|name| std::env::var_os(name)) {
        Ok(stdout) => {
            print!("{stdout}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            report(&err, json);
            exit_code(&err)
        }
    }
}

/// On failure stdout stays empty; the diagnostic goes to stderr.
fn report(err: &MedhaError, json: bool) {
    if json {
        eprintln!("{}", exit::json_envelope(err));
    } else {
        eprintln!("medha: {err}");
    }
}

fn exit_code(err: &MedhaError) -> ExitCode {
    // Every code in the table fits in a u8; the fallback is the generic failure.
    ExitCode::from(u8::try_from(err.code()).unwrap_or(1))
}
