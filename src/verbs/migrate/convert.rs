//! The legacy `project.md` reader: `#task` lines become slugged blocks.

use std::collections::HashSet;
use std::path::Path;

use super::slug::{slugify, task_head};

const PLACEHOLDER: &str = "> TODO: add a one-line description of this project.";

#[derive(Default)]
pub(super) struct Report {
    pub(super) slugs: Vec<(String, String)>,
    pub(super) statuses: Vec<String>,
    pub(super) warnings: Vec<String>,
}

#[derive(Default)]
struct Task {
    owner: String,
    status: String,
    priority: String,
    kind: String,
    extra: String,
    title: String,
    artifact: String,
    task_note: String,
    body: String,
}

impl Task {
    fn start(rest: &str) -> Self {
        let mut task = Task::default();
        for token in rest.split([' ', '\t']).filter(|token| !token.is_empty()) {
            let Some((key, value)) = token.split_once("::") else {
                task.extra.push_str(&format!(" {token}"));
                continue;
            };
            match key {
                "owner" => task.owner = value.to_owned(),
                "status" => task.status = value.to_owned(),
                "priority" => task.priority = value.to_owned(),
                "type" => task.kind = value.to_owned(),
                "slug" => {}
                _ => task.extra.push_str(&format!(" {token}")),
            }
        }
        task
    }

    fn absorb(&mut self, line: &str) {
        let text = line.trim_start_matches([' ', '\t']);
        let value = |prefix: &str| {
            text.strip_prefix(prefix)
                .map(|value| value.trim_start_matches(' ').to_owned())
        };
        if let Some(title) = value("**Title:**") {
            self.title = title;
            self.body.push_str(&format!("{line}\n"));
        } else if let Some(artifact) = value("**Artifact:**") {
            self.artifact = artifact;
        } else if let Some(note) = value("**Task note:**") {
            self.task_note = note;
        } else {
            self.body.push_str(&format!("{line}\n"));
        }
    }
}

#[derive(Default)]
struct Converter {
    used: HashSet<String>,
    count: usize,
    blocks: Vec<String>,
    report: Report,
}

impl Converter {
    fn finish(&mut self, task: Task, now: &str) {
        self.count += 1;
        let base = slugify(&task.title);
        let mut slug = base.clone();
        let mut n = 2;
        while !self.used.insert(slug.clone()) {
            slug = format!("{base}-{n}");
            n += 1;
        }
        if task.title.is_empty() {
            self.warn(format!(
                "task #{} has no Title; slug set to {slug}",
                self.count
            ));
        }
        self.report.slugs.push((task.title.clone(), slug.clone()));
        let mut status = task.status.as_str();
        if matches!(status, "planning" | "approved") {
            self.report
                .statuses
                .push(format!("{slug}: {status} -> backlog"));
            status = "backlog";
        } else if status.is_empty() {
            self.warn(format!("task {slug} has no status"));
        }
        let mut priority = task.priority.as_str();
        if priority.is_empty() {
            priority = "medium";
            self.warn(format!("task {slug} had no priority; set to medium"));
        }
        let mark = if status == "done" { 'x' } else { ' ' };
        let mut line = format!("- [{mark}] #task");
        for (key, value) in [("owner", task.owner.as_str()), ("status", status)] {
            if !value.is_empty() {
                line.push_str(&format!(" {key}::{value}"));
            }
        }
        line.push_str(&format!(" priority::{priority}"));
        if !task.kind.is_empty() {
            line.push_str(&format!(" type::{}", task.kind));
        }
        line.push_str(&format!(" slug::{slug}{}", task.extra));
        let mut block = format!("{line}\n{}", task.body);
        if status == "review" {
            block.push_str(&format!(
                "  **Baseline:** skipped · migrated from the old format · {now}\n"
            ));
        }
        let mut links = Vec::new();
        if !task.artifact.is_empty() {
            links.push(format!("artifact {}", task.artifact));
        }
        if !task.task_note.is_empty() {
            links.push(format!("task note {}", task.task_note));
        }
        let mut note = if links.is_empty() {
            String::new()
        } else {
            format!("Legacy links: {}", links.join("; "))
        };
        if task.status == "planning" {
            if !note.is_empty() {
                note.push_str("; ");
            }
            note.push_str("was in planning before migration");
        }
        if !note.is_empty() {
            block.push_str(&format!("  **Note:** {note}\n"));
        }
        self.blocks.push(block);
    }

    fn warn(&mut self, message: String) {
        self.report.warnings.push(message);
    }
}

pub(super) fn convert(text: &str, repo: &str, now: &str) -> (String, Report) {
    let mut converter = Converter::default();
    let (mut front, mut has_repo, mut fm) = (Vec::new(), false, 0u8);
    let (mut fence, mut seen_h2) = (false, false);
    let (mut h1, mut desc) = (String::new(), String::new());
    let mut current: Option<Task> = None;
    for (n, line) in text.split_terminator('\n').enumerate() {
        if n == 0 && line == "---" {
            fm = 1;
            continue;
        }
        if fm == 1 {
            if line == "---" {
                fm = 2;
            } else if !line.starts_with("created:") {
                has_repo |= line.starts_with("repo:");
                front.push(line);
            }
            continue;
        }
        if line.starts_with("```") {
            fence = !fence;
        }
        if fence {
            continue;
        }
        if let Some(rest) = task_head(line).filter(|r| r.is_empty() || r.starts_with([' ', '\t'])) {
            if let Some(done) = current.replace(Task::start(rest)) {
                converter.finish(done, now);
            }
            continue;
        }
        if let Some(task) = current.as_mut()
            && line.starts_with([' ', '\t'])
        {
            task.absorb(line);
            continue;
        }
        if line.trim_matches([' ', '\t']).is_empty() {
            continue;
        }
        if let Some(done) = current.take() {
            converter.finish(done, now);
        }
        if line.starts_with("## ") {
            seen_h2 = true;
        } else if let Some(title) = line.strip_prefix("# ")
            && h1.is_empty()
            && !seen_h2
        {
            h1 = title.to_owned();
        } else if line.starts_with("> ") && !seen_h2 && desc.is_empty() {
            desc = line.to_owned();
        }
    }
    if let Some(done) = current.take() {
        converter.finish(done, now);
    }
    if desc.is_empty() {
        converter.warn("no description found; added a TODO placeholder".to_owned());
    } else if desc.starts_with("> TODO") {
        converter.warn("description is still a TODO placeholder; fill it in".to_owned());
    }
    if desc.is_empty() || desc.starts_with("> TODO") {
        desc = PLACEHOLDER.to_owned();
    }
    let mut out = String::from("---\n");
    for line in front {
        out.push_str(&format!("{line}\n"));
        if line.starts_with("status:") && !repo.is_empty() && !has_repo {
            out.push_str(&format!("repo: {repo}\n"));
        }
    }
    out.push_str(&format!(
        "---\n# {h1}\n\n{desc}\n\n---\n\n## Tasks\n\n{}",
        converter.blocks.join("\n")
    ));
    (out, converter.report)
}

pub(super) fn already_migrated(src: &Path, text: &str) -> bool {
    src.join("archive-legacy").is_dir()
        && text
            .lines()
            .filter(|line| task_head(line).is_some())
            .all(|line| line.contains("slug::"))
}
