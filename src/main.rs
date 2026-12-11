use std::process::ExitCode;

use clap::Parser;
use medha::cli::Cli;
use medha::error::MedhaError;
use medha::{RunOutcome, exit, run};

fn main() -> ExitCode {
    let cli = Cli::parse();
    let json = cli.json;

    let _ = medha::lock::install_signal_handler();

    match run(&cli, &|name| std::env::var_os(name)) {
        Ok(RunOutcome::Output(stdout)) => {
            print!("{stdout}");
            ExitCode::SUCCESS
        }
        Ok(RunOutcome::Exit(code)) => ExitCode::from(code),
        Ok(RunOutcome::Completed {
            stdout,
            stderr,
            code,
        }) => {
            print!("{stdout}");
            eprint!("{stderr}");
            ExitCode::from(code)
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
    ExitCode::from(u8::try_from(err.code()).unwrap_or(1))
}
