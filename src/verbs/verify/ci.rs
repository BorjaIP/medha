use std::ffi::OsString;

use crate::cli::{Cli, VerifyArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::Document;
use crate::verbs::{VerbOutput, field_of, io_failure, resolve_target, run_dir};

use super::checkout::checkout_of;
use super::command::{run_command, timeout_secs};

pub(crate) fn for_run(
    ci: bool,
    cli: &Cli,
    args: &VerifyArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    if !ci {
        return super::run(cli, args, clock, env);
    }
    let target = resolve_target(
        cli.vault.as_deref(),
        args.project.as_deref(),
        [args.first.as_deref(), None],
        env,
    )?;
    let doc = Document::read_file(&target.file)?;
    let task = doc.require_task(&target.slug)?;
    let script = field_of(task, "verify");
    if !script.is_empty() {
        if !script
            .chars()
            .all(|c| c.is_alphanumeric() || "_./-".contains(c))
        {
            return Err(MedhaError::Usage(
                "verify:: must be one word naming a script".to_owned(),
            ));
        }
        let dir = checkout_of(task, run_dir(&target.project_dir, &doc), env)?;
        let log = target.project_dir.join(".verify");
        std::fs::create_dir_all(&log).map_err(|err| io_failure(&log, &err))?;
        let path = log.join(format!("{}.log", target.slug));
        let file = std::fs::File::create(&path).map_err(|err| io_failure(&path, &err))?;
        let code = run_command(script, &dir, file, timeout_secs(env))?;
        if code != 0 {
            return Err(MedhaError::Verification(format!(
                "verify::{script} exited {code}"
            )));
        }
    }
    Ok(VerbOutput::default())
}
