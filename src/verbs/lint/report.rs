use serde_json::{Value, json};

/// How a finding is printed, and whether it fails the file.
#[derive(Clone, Copy)]
pub(super) enum Kind {
    /// `file:line: error: message`, fails.
    Error,
    /// `file:line: warning: message`, never fails.
    Warning,
}

impl Kind {
    pub(super) fn label(self) -> &'static str {
        match self {
            Kind::Error => "error: ",
            Kind::Warning => "warning: ",
        }
    }

    pub(super) fn fails(self) -> bool {
        !matches!(self, Kind::Warning)
    }
}

pub(super) type Finding = (usize, String, Kind);

pub(super) struct Diag {
    pub(super) file: String,
    pub(super) finding: Finding,
}

/// The entry of the linted file, then one for each other file its findings name.
pub(super) fn file_entries(path: &str, diags: &[Diag]) -> Vec<Value> {
    let mut names = vec![path];
    for diag in diags {
        if !names.contains(&diag.file.as_str()) {
            names.push(&diag.file);
        }
    }
    names
        .into_iter()
        .map(|name| {
            let listed = |fails: bool| -> Vec<Value> {
                diags
                    .iter()
                    .filter(|d| d.file == name && d.finding.2.fails() == fails)
                    .map(|d| json!({"line": d.finding.0, "message": d.finding.1}))
                    .collect()
            };
            json!({"errors": listed(true), "path": name, "warnings": listed(false)})
        })
        .collect()
}
