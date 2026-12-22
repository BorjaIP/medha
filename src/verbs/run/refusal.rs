use std::ffi::OsString;

use crate::verbs::collapse;

use super::{Cli, Clock, MedhaError, RunArgs, VerbOutput, digest, execute, recipe, stamp};

pub fn run(
    cli: &Cli,
    args: &RunArgs,
    clock: &(dyn Clock + Sync),
    env: &(dyn Fn(&str) -> Option<OsString> + Sync),
) -> Result<VerbOutput, MedhaError> {
    let mut report_refusal = false;
    let result = execute(cli, args.clone(), clock, env, &mut report_refusal);
    if !report_refusal {
        return result;
    }
    let (code, reason) = match &result {
        Err(err) => (err.code(), err.to_string()),
        Ok(out) if out.exit_code != 0 => (i32::from(out.exit_code), out.stdout.trim().to_owned()),
        Ok(_) => return result,
    };
    let now = stamp(clock);
    let id = collapse(&recipe::run_id(&now, env));
    let body = format!("Run ID: {id}\n\nEnd: {now}\n\nRefused: {reason}\n\nExit code: {code}\n");
    if let Err(err) = digest::save(cli, &args.project, clock, env, &id, body) {
        eprintln!("medha: warning: cannot write run digest: {err}");
    }
    result
}
