use std::collections::HashMap;

use chrono::NaiveDateTime;

use crate::budget::{budget_of_line, model_of_line, turn_caps_of_line};
use crate::text_safety::has_bare_tag;

use super::report::{Finding, Kind};
use super::text::{WS, block_value, cites_session, indented, one_of, task_prefix, verifiable};

mod rules;

struct Task {
    line: usize,
    checked: bool,
    fields: HashMap<String, String>,
    description: Option<(usize, usize)>,
    in_description: bool,
    acceptance: Option<(usize, String)>,
    runs: usize,
    run_started: Option<(usize, String)>,
    run_ended: bool,
    has_trace: bool,
    in_trace: bool,
    trace_ok: bool,
    has_baseline: bool,
    has_rejected: bool,
    has_optimizing: bool,
}

fn fields_of<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.split(' ')
        .find_map(|token| token.strip_prefix(key)?.strip_prefix("::"))
}

impl Task {
    fn field(&self, key: &str) -> Option<&str> {
        self.fields.get(key).map(String::as_str)
    }
}

struct Scan {
    found: Vec<Finding>,
    seen: HashMap<String, usize>,
    reviews: usize,
    checkable: bool,
    now: NaiveDateTime,
}

impl Scan {
    fn err(&mut self, line: usize, message: impl Into<String>) {
        self.found.push((line, message.into(), Kind::Error));
    }

    fn warn(&mut self, line: usize, message: impl Into<String>) {
        self.found.push((line, message.into(), Kind::Warning));
    }
}

pub(super) fn scan_board(
    lines: &[&str],
    checkable: bool,
    wants_verify: bool,
    now: NaiveDateTime,
) -> Vec<Finding> {
    let mut scan = Scan {
        found: Vec::new(),
        seen: HashMap::new(),
        reviews: 0,
        checkable,
        now,
    };
    let (mut in_frontmatter, mut has_project, mut has_status, mut fence) =
        (false, false, false, false);
    let mut task: Option<Task> = None;
    for (index, line) in lines.iter().enumerate() {
        let number = index + 1;
        if number == 1 {
            if *line == "---" {
                in_frontmatter = true;
            } else {
                scan.err(1, "missing frontmatter (file must start with ---)");
            }
            continue;
        }
        if in_frontmatter {
            if *line == "---" {
                in_frontmatter = false;
                if !has_project {
                    scan.err(number, "frontmatter missing \"project\"");
                }
                if !has_status {
                    scan.err(number, "frontmatter missing \"status\"");
                }
            } else if let Some(rest) = line.strip_prefix("project:") {
                has_project |= !rest.trim_start_matches(' ').is_empty();
            } else if let Some(rest) = line.strip_prefix("status:") {
                has_status = true;
                let value = rest.trim_start_matches(' ');
                if !one_of(value, &["active", "paused", "done", "archived"]) {
                    scan.err(
                        number,
                        format!("invalid project status \"{value}\" (active|paused|done|archived)"),
                    );
                }
            }
            continue;
        }
        if line.starts_with("```") {
            fence = !fence;
            continue;
        }
        if fence {
            continue;
        }
        if has_bare_tag(line) {
            scan.err(number, "bare <tag> outside backticks (Obsidian reads it as an unclosed HTML tag and stops rendering below it); wrap it in backticks");
        }
        if let Some((checked, rest)) = task_prefix(line)
            && (rest.is_empty() || rest.starts_with(' '))
        {
            if let Some(done) = task.take() {
                scan.finish(done);
            }
            let fields = line
                .split(' ')
                .filter_map(|token| token.split_once("::"))
                .map(|(key, value)| (key.to_owned(), value.to_owned()))
                .collect();
            if let Err(message) = budget_of_line(line) {
                scan.err(number, message);
            }
            if let Err(message) = turn_caps_of_line(line) {
                scan.err(number, message);
            }
            if let Err(message) = model_of_line(line) {
                scan.err(number, message);
            }
            for key in ["review_model", "review_of"] {
                if let Some(value) = fields_of(line, key)
                    && !(key == "review_of" && value == "unknown")
                    && crate::harness::spec(value).is_none()
                {
                    scan.err(
                        number,
                        format!(
                            "{key}::{value} is outside the harness vocabulary (<type>[:<model>], type one of: {})",
                            crate::harness::NAMES.join(" ")
                        ),
                    );
                }
            }
            task = Some(Task {
                line: number,
                checked,
                fields,
                description: None,
                in_description: false,
                acceptance: None,
                runs: 0,
                run_started: None,
                run_ended: false,
                has_trace: false,
                in_trace: false,
                trace_ok: false,
                has_baseline: false,
                has_rejected: false,
                has_optimizing: false,
            });
            continue;
        }
        let Some(current) = task.as_mut() else {
            continue;
        };
        if let Some(text) = block_value(line, "Description") {
            current.description = Some((number, text.chars().count()));
            current.in_description = true;
            current.in_trace = false;
        } else if let Some(text) = indented(line) {
            if text.starts_with("**") {
                current.in_description = false;
                current.in_trace = false;
            }
            if current.in_description && !text.is_empty() {
                if let Some((_, len)) = current.description.as_mut() {
                    *len += 1 + text.chars().count();
                }
            } else if let Some(text) = block_value(line, "Acceptance") {
                current.acceptance = Some((number, text.to_owned()));
            } else if block_value(line, "Rejected").is_some() {
                current.has_rejected = true;
            } else if block_value(line, "Optimizing").is_some() {
                current.has_optimizing = true;
            } else if block_value(line, "Baseline")
                .is_some_and(|text| !text.trim_start_matches(WS).is_empty())
            {
                current.has_baseline = true;
            } else if let Some(text) = block_value(line, "Run") {
                current.runs += 1;
                current.run_started = text
                    .strip_prefix("started ")
                    .map(|rest| (number, rest.chars().take(16).collect::<String>()));
                current.run_ended = !crate::verbs::verify::run_is_open(text);
                if let Some(named) = crate::harness::type_in(text)
                    && !crate::harness::known(named)
                {
                    scan.err(
                        number,
                        format!(
                            "unknown harness \"{}\" (one of: {})",
                            named,
                            crate::harness::NAMES.join(" ")
                        ),
                    );
                }
            } else if block_value(line, "Trace").is_some() {
                if cites_session(line) {
                    let slug = current.field("slug").unwrap_or("").to_owned();
                    scan.warn(number, format!("{slug} traces to a session transcript; that is quoted material, not evidence of an outcome"));
                }
                current.has_trace = true;
                current.in_trace = true;
                current.trace_ok |= verifiable(line);
            } else if current.in_trace && !text.is_empty() {
                current.trace_ok |= verifiable(line);
            }
        } else if !line.trim_matches(WS).is_empty()
            && let Some(done) = task.take()
        {
            scan.finish(done);
        }
    }
    if in_frontmatter {
        scan.err(lines.len(), "frontmatter is not closed");
    }
    if let Some(done) = task.take() {
        scan.finish(done);
    }
    if wants_verify && scan.reviews > 0 {
        let reviews = scan.reviews;
        scan.warn(0, format!("project has {reviews} task(s) in review and no verify.md beside project.md (the acceptance command a person writes; medha verify refuses to run without it)"));
    }
    scan.found
}
