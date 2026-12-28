use std::ffi::OsString;
use std::path::{Component, Path};

use crate::config;
use crate::error::MedhaError;
use crate::verbs::{VerbOutput, git_output, json_pretty};

const LEGACY: &str = "odd/tasks";

#[derive(Default)]
pub(super) struct Documents {
    pub snapshots: Vec<(String, String)>,
    legacy: bool,
}

impl Documents {
    pub fn read(repo: &Path, env: &dyn Fn(&str) -> Option<OsString>) -> Result<Self, MedhaError> {
        let configured = config::config_file(env)
            .ok()
            .filter(|file| file.is_file())
            .map(|file| config::read_config(&file, env))
            .transpose()?
            .and_then(|cfg| cfg.trace_docs);
        let legacy = configured.is_none() && repo.join(LEGACY).is_dir();
        let Some(dir) = configured.as_deref().or(legacy.then_some(LEGACY)) else {
            return Ok(Self::default());
        };
        let mut relative = Vec::new();
        for part in Path::new(dir).components() {
            match part {
                Component::Normal(name) => relative.push(name.to_string_lossy()),
                Component::CurDir => {}
                _ => return Err(invalid_dir(dir)),
            }
        }
        let prefix = relative.join("/");
        let path = repo.join(&prefix);
        if path.exists() && !path.is_dir() {
            return Err(invalid_dir(dir));
        }
        if path.is_dir() {
            let root = repo.canonicalize().map_err(|_| invalid_dir(dir))?;
            if !path.canonicalize().is_ok_and(|p| p.starts_with(root)) {
                return Err(invalid_dir(dir));
            }
        }
        let mut snapshots = Vec::new();
        if let Ok(entries) = path.read_dir() {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.ends_with(".md") || !entry.file_type().is_ok_and(|ty| ty.is_file()) {
                    continue;
                }
                let rel = if prefix.is_empty() {
                    name
                } else {
                    format!("{prefix}/{name}")
                };
                let hash = git_output(repo, &["hash-object", "--", &rel]).unwrap_or_default();
                snapshots.push((rel, hash));
            }
        }
        snapshots.sort_unstable();
        Ok(Self { snapshots, legacy })
    }

    pub fn field(&self, out: &mut String, key: &str, value: &str) {
        out.push_str(&format!("{key}={value}\n"));
        if self.legacy {
            let alias = if key == "doc" {
                "odd_doc"
            } else {
                "odd_snapshot"
            };
            out.push_str(&format!("{alias}={value}\n"));
        }
    }

    pub fn json(&self, mut value: serde_json::Value) -> VerbOutput {
        if self.legacy {
            if let Some(items) = value.get("docs") {
                value["odd_docs"] = items.clone();
            } else {
                value["odd_snapshots"] = value["doc_snapshots"].clone();
            }
        }
        self.output(json_pretty(&value))
    }

    pub fn output(&self, stdout: String) -> VerbOutput {
        let warning = if self.legacy {
            "warning: implicit odd/tasks snapshots are deprecated; add this line to config.md:\ntrace.docs: odd/tasks\n"
        } else {
            ""
        };
        VerbOutput::new(stdout, warning.to_owned())
    }
}

fn invalid_dir(dir: &str) -> MedhaError {
    MedhaError::Usage(format!(
        "trace.docs must be a repository-relative directory: {dir}"
    ))
}
