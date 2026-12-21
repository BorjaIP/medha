use std::path::Path;

use super::super::{Document, RunLease, goal, recipe, recovery, resolve_base};
use super::{Env, Journal, MedhaError, RunArgs, VerbOutput};

impl Journal {
    pub(in crate::verbs::run) fn manage(
        dir: &Path,
        abandon: Option<&str>,
        now: &str,
        env: Env<'_>,
    ) -> Result<VerbOutput, MedhaError> {
        let Some(id) = abandon else {
            return Self::list(dir);
        };
        let _lease = RunLease::take(dir, now)?;
        let run = Self::all(dir)?
            .into_iter()
            .find(|r| r.id == id && r.state() == "dead")
            .ok_or_else(|| {
                MedhaError::Refusal(format!("{id}: there is no interrupted run with that id"))
            })?;
        run.append(&format!("**Stop:** {now} · abandoned\n"), env, false)?;
        Ok(VerbOutput::new(format!("{id}: abandoned\n"), String::new()))
    }

    fn compatible(
        &self,
        repo: &Path,
        args: &RunArgs,
        doc: &Document,
        env: Env<'_>,
    ) -> Result<(), MedhaError> {
        goal::validate_resume(args, self.goal.as_ref())?;
        if repo != self.repo {
            return Err(MedhaError::Refusal(
                "interrupted run belongs to another checkout".into(),
            ));
        }
        let mut args = args.clone();
        recipe::restore(&mut args, self)?;
        recipe::resolve(&mut args, env)?;
        resolve_base(repo, Some(&self.base))?;
        for worker in &self.workers {
            recovery::resume(doc, repo, worker, &mut String::new())?;
        }
        Ok(())
    }

    pub(super) fn candidate(
        dir: &Path,
        repo: &Path,
        args: &RunArgs,
        env: Env<'_>,
    ) -> Result<Self, MedhaError> {
        let doc = Document::read_file(&dir.join("project.md"))?;
        let mut first = None;
        let mut report = String::new();
        for mut run in Self::all(dir)?.into_iter().filter(|r| r.state() == "dead") {
            match run.compatible(repo, args, &doc, env) {
                Ok(()) => {
                    run.report = report;
                    return Ok(run);
                }
                Err(err) => {
                    report.push_str(&format!("{}: omitida ({err})\n", run.id));
                    first.get_or_insert(err);
                }
            }
        }
        Err(first.unwrap_or_else(|| MedhaError::Refusal("no interrupted run to resume".into())))
    }
}
