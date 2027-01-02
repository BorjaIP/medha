use chrono::{Duration, NaiveDateTime};

use crate::clock;
use crate::verbs::status::STALE_AFTER_HOURS;

use crate::verbs::is_kebab_slug;

use super::super::text::{acceptance_items, names_command, one_of};
use super::{Scan, Task};

impl Scan {
    pub(super) fn finish(&mut self, task: Task) {
        let at = task.line;
        if let Some((line, len)) = task.description
            && len > 600
        {
            self.warn(line, format!("description is {len} chars (over 600); move the detail to notes/ and keep a short summary"));
        }
        for (key, allowed) in [
            ("owner", &["me", "agent"][..]),
            ("priority", &["high", "medium", "low"]),
            ("type", &["feature", "fix", "research", "review", "chore"]),
        ] {
            match task.field(key) {
                None => self.err(at, format!("missing field \"{key}\"")),
                Some(value) if !one_of(value, allowed) => {
                    self.err(
                        at,
                        format!("invalid {key} \"{value}\" ({})", allowed.join("|")),
                    );
                }
                Some(_) => {}
            }
        }
        if let Some(mode) = task.field("mode")
            && mode != "goal"
        {
            self.err(at, format!("Invalid mode: mode::{mode}; use mode::goal"));
        }
        match task.field("slug") {
            None => self.err(at, "missing field \"slug\""),
            Some(slug) => {
                if !is_kebab_slug(slug) {
                    self.err(at, format!("slug \"{slug}\" is not kebab-case"));
                }
                if let Some(first) = self.seen.get(slug) {
                    let first = *first;
                    self.err(
                        at,
                        format!("duplicate slug \"{slug}\" (first used on line {first})"),
                    );
                } else {
                    self.seen.insert(slug.to_owned(), at);
                }
            }
        }
        let owner_me = task.field("owner") == Some("me");
        match task.field("status") {
            None => self.err(at, "missing field \"status\""),
            Some(status @ ("planning" | "approved")) => self.err(
                at,
                format!("retired state \"{status}\" (use backlog|in-progress|review|done|blocked)"),
            ),
            Some(status)
                if !one_of(
                    status,
                    &["backlog", "in-progress", "review", "done", "blocked"],
                ) =>
            {
                self.err(
                    at,
                    format!(
                        "invalid status \"{status}\" (backlog|in-progress|review|done|blocked)"
                    ),
                );
            }
            Some(status) => {
                if status == "done" && !task.checked {
                    self.err(at, "checkbox must be [x] when status is done");
                }
                if status != "done" && task.checked {
                    self.err(at, format!("checkbox must be [ ] when status is {status}"));
                }
                if status == "in-progress" && task.runs == 0 {
                    self.err(at, "status in-progress requires **Run:**");
                }
                if (status == "review" || status == "done") && !task.has_trace && !owner_me {
                    self.err(at, format!("status {status} requires **Trace:**"));
                }
                if status == "review" {
                    self.reviews += 1;
                    if !task.has_baseline {
                        self.err(at, "status review requires **Baseline:**");
                    }
                }
                if status == "done" && !task.has_baseline {
                    self.warn(at, "status done has no **Baseline:** (closed before the rule, or never started with medha start)");
                }
                if self.checkable
                    && status == "review"
                    && task.has_trace
                    && !task.trace_ok
                    && !owner_me
                {
                    self.warn(at, "status review has a **Trace:** with no verifiable identifier (a commit sha, #<number>, an https:// URL or a .verify/ path)");
                }
            }
        }
        let slug = task.field("slug").unwrap_or("");
        if task.field("status") == Some("review") && task.acceptance.is_some() && !task.has_check {
            self.warn(
                at,
                format!(
                    "review task {slug} has an **Acceptance:** and no **Check:** line; nobody can run the intent: medha acceptance <project> {slug} --check \"<line>\""
                ),
            );
        }
        if task.field("status") == Some("review")
            && let Some((line, text)) = &task.acceptance
        {
            for (index, item) in acceptance_items(text).into_iter().enumerate() {
                if !names_command(item) {
                    self.warn(*line, format!("{slug} acceptance item {} names no command; write the one that decides it, in backticks", index + 1));
                }
            }
        }
        if task.runs > 1 && !task.has_rejected {
            self.warn(at, format!("{slug} has {} runs and no **Rejected:** line; the next attempt cannot know what was already refused", task.runs));
        }
        if task.runs > 1 && !task.has_optimizing {
            self.warn(at, format!("{slug} has {} runs and no **Optimizing:** line; the next attempt cannot know what the last one was pursuing", task.runs));
        }
        if task.field("status") == Some("in-progress")
            && let Some((line, started)) = &task.run_started
            && !task.run_ended
            && let Ok(stamp) = NaiveDateTime::parse_from_str(started, clock::FORMAT)
            && self.now.signed_duration_since(stamp) > Duration::hours(i64::from(STALE_AFTER_HOURS))
        {
            self.warn(*line, format!("stale since {started} with no outcome"));
        }
    }
}
