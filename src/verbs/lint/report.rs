use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Error,
    Warning,
    Note,
}

impl Kind {
    pub(super) fn label(self) -> &'static str {
        match self {
            Kind::Error => "error: ",
            Kind::Warning => "warning: ",
            Kind::Note => "",
        }
    }
}

pub(super) type Finding = (usize, String, Kind);

pub(super) struct Diag {
    pub(super) file: String,
    pub(super) finding: Finding,
}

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
            let listed = |kind: Kind| -> Vec<Value> {
                diags
                    .iter()
                    .filter(|d| d.file == name && d.finding.2 == kind)
                    .map(|d| json!({"line": d.finding.0, "message": d.finding.1}))
                    .collect()
            };
            json!({
                "errors": listed(Kind::Error),
                "notes": listed(Kind::Note),
                "path": name,
                "warnings": listed(Kind::Warning),
            })
        })
        .collect()
}
