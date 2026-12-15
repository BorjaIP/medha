use std::path::PathBuf;

pub(super) struct Project {
    pub(super) slug: String,
    pub(super) status: String,
    pub(super) counts: [usize; 5],
}

pub(super) struct StaleLog {
    pub(super) path: String,
    pub(super) last_entry: Option<String>,
    pub(super) age_days: Option<i64>,
}

pub(super) struct Waiting {
    pub(super) project: String,
    pub(super) slug: String,
    pub(super) status: String,
    pub(super) blockers: Vec<String>,
}

pub(super) enum Plugin {
    NotInstalled,
    Installed(Option<String>),
    Broken,
}

pub(super) struct Report {
    pub(super) vault: Option<PathBuf>,
    pub(super) config: PathBuf,
    pub(super) projects: Vec<Project>,
    pub(super) stale_logs: Vec<StaleLog>,
    pub(super) without_notes: Vec<String>,
    pub(super) plugin: Plugin,
    pub(super) not_a_project: Vec<String>,
    pub(super) waiting: Vec<Waiting>,
    pub(super) problems: Vec<String>,
    pub(super) warnings: Vec<String>,
}

impl Report {
    pub(super) fn new(config: PathBuf) -> Self {
        Self {
            vault: None,
            config,
            projects: Vec::new(),
            stale_logs: Vec::new(),
            without_notes: Vec::new(),
            plugin: Plugin::NotInstalled,
            not_a_project: Vec::new(),
            waiting: Vec::new(),
            problems: Vec::new(),
            warnings: Vec::new(),
        }
    }

    pub(super) fn totals(&self) -> [usize; 5] {
        let mut sum = [0; 5];
        for project in &self.projects {
            for (slot, n) in sum.iter_mut().zip(project.counts) {
                *slot += n;
            }
        }
        sum
    }
}
