use std::path::Path;

use super::super::recipe;
use super::Journal;

impl Journal {
    pub(super) fn parse(dir: &Path, text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let mut run: Self = serde_json::from_str(lines.next()?.strip_prefix("**Run:** ")?).ok()?;
        if !recipe::safe_id(&run.id)
            || run.pid == 0
            || run.tasks == 0
            || run.parallel.is_some_and(|n| !(1..=8).contains(&n))
        {
            return None;
        }
        run.dir = dir.into();
        for line in lines {
            if run.finished {
                return None;
            }
            if let Some(row) = line.strip_prefix("**Iteration:** ") {
                run.goal.as_mut()?.restore(row)?;
            } else if let Some(row) = line.strip_prefix("**Usage:** ") {
                run.spend.push(serde_json::from_str(row).ok()?);
            } else if let Some(next) = line.strip_prefix("**Runner:** ") {
                run.pid = next.split_once(" · ")?.0.parse().ok()?;
            } else if let Some(stop) = line.strip_prefix("**Stop:** ") {
                run.stopped = stop.to_owned();
                run.finished = true;
            } else {
                let mut fields = line.strip_prefix("**Worker:** ")?.split(" · ");
                let slug = fields.next()?;
                let phase = fields.next()?;
                run.failures.record(phase);
                let pgid = fields.next()?.strip_prefix("pgid ")?.parse().ok()?;
                let _time = fields.next()?;
                if !crate::worktree::is_task_slug(slug) {
                    return None;
                }
                if phase == "driver" && pgid > 0 {
                    run.drivers.push((
                        slug.into(),
                        pgid,
                        fields.next()?.strip_prefix("identity ")?.into(),
                    ));
                    if let Some(label) = fields
                        .next()
                        .and_then(|value| value.strip_prefix("driver "))
                    {
                        run.labels.insert(slug.into(), label.into());
                    }
                }
                if let Some(worker) = run.workers.iter_mut().find(|w| w.0 == slug) {
                    if matches!(phase, "paused" | "fallback") && worker.1 == "driver" {
                        let i = run.drivers.iter().rposition(|d| d.0 == slug)?;
                        run.drivers.remove(i);
                    }
                    worker.1 = phase.into();
                } else if phase == "blocked" && pgid == 0 {
                    run.workers.push((slug.into(), phase.into(), String::new()));
                } else {
                    let sha = fields.next()?.strip_prefix("base ")?;
                    if !matches!(sha.len(), 40 | 64) || !sha.bytes().all(|b| b.is_ascii_hexdigit())
                    {
                        return None;
                    }
                    run.workers.push((slug.into(), phase.into(), sha.into()));
                }
            }
        }
        Some(run)
    }
}
