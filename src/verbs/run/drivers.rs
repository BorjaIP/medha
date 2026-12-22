use std::path::Path;

use super::super::fault::{Fail, broke};
use super::super::text::substitute;
use super::{Ctx, ExecArgs, Gate, Launch, Pick, RunArgs, Spend, VerbOutput, retry};
use crate::verbs::exec::run_with;

pub(in crate::verbs::run) fn first(args: &RunArgs) -> Option<&str> {
    args.harness.as_deref()?.split(',').next()
}

pub(in crate::verbs::run) fn expand(
    ctx: &Ctx,
    command: &[String],
    slug: &str,
    tree: &Path,
    brief: &Path,
) -> Result<Vec<String>, Fail> {
    let model = ctx.args.model.as_deref().unwrap_or_default();
    command
        .iter()
        .map(|arg| {
            if ctx.args.harness.is_some() {
                crate::config::expand_argument(arg, slug, tree, brief, model)
                    .ok_or_else(|| Fail::Task("unknown placeholder".to_owned()))
            } else {
                Ok(substitute(arg, slug, tree, brief))
            }
        })
        .collect()
}

impl Gate<'_> {
    pub(in crate::verbs::run) fn labels(&self, ctx: &Ctx) -> String {
        let mut labels = ctx.journal.labels.clone();
        labels.extend(self.state().labels.clone());
        labels
            .into_iter()
            .map(|(slug, label)| format!("{slug}: driver {label}\n"))
            .collect()
    }

    pub(super) fn try_drivers(
        &self,
        ctx: &Ctx,
        pick: &Pick,
        args: &ExecArgs,
        launch: &Launch,
        brief: &Path,
    ) -> Result<(VerbOutput, i32, Option<Spend>), Fail> {
        let mut choices = std::iter::once(None)
            .chain(self.alternatives.iter().map(Some))
            .peekable();
        while let Some(driver) = choices.next() {
            let mut current = launch.clone();
            let mut label = first(ctx.args).unwrap_or_default();
            let alternative;
            let exec = if let Some(driver) = driver {
                label = &driver.name;
                current.quota = &driver.quota;
                let tree = launch
                    .dir
                    .as_deref()
                    .ok_or_else(|| Fail::Task("The worktree is missing".into()))?;
                alternative = ExecArgs {
                    first: args.first.clone(),
                    second: None,
                    project: args.project.clone(),
                    optimizing: None,
                    command: expand(ctx, &driver.argv, &pick.slug, tree, brief)?,
                };
                &alternative
            } else {
                args
            };
            let record = |pid| {
                ctx.phase(pick, "driver", pid, label)?;
                if !label.is_empty() {
                    self.state()
                        .labels
                        .insert(pick.slug.clone(), label.to_owned());
                }
                Ok(())
            };
            current.on_spawn = Some(&record);
            let result =
                run_with(ctx.cli, exec, ctx.clock, ctx.env, &current).map_err(broke("driver"))?;
            if !result.2.as_ref().is_some_and(|s| s.quota) || choices.peek().is_none() {
                return Ok(result);
            }
            retry::step(ctx.args.parallel.unwrap_or(1) > 1, || {
                ctx.phase(pick, "fallback", 0, "")
            })
            .map_err(broke("journal"))?;
        }
        Err(Fail::Task("No driver declared".into()))
    }
}
