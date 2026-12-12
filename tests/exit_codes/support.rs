use std::error::Error;
use std::process::{Command, Output};

pub type TestResult = Result<(), Box<dyn Error>>;

/// The binary with the variables the contract reads cleared, so the host's own
/// environment never leaks into an assertion.
pub fn medha(args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_medha"));
    cmd.args(args)
        .env_remove("MDN_NOW")
        .env_remove("MEDHA_CONFIG")
        .env("XDG_CONFIG_HOME", "/xdg/config")
        .env("HOME", "/home/test");
    cmd
}

pub fn run(cmd: &mut Command) -> Result<(Output, i32), Box<dyn Error>> {
    let out = cmd.output()?;
    let code = out.status.code().ok_or("terminated by a signal")?;
    Ok((out, code))
}

pub fn text(bytes: &[u8]) -> Result<&str, Box<dyn Error>> {
    Ok(std::str::from_utf8(bytes)?)
}
