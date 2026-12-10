//! The one version: `Cargo.toml` declares it and seven files repeat it. The release
//! workflow tags a commit only when all of them agree, so a stale manifest is a
//! release that installs something other than the binary it was built from.

use std::path::Path;

/// Every file besides `Cargo.toml` that declares the version.
pub const DECLARED: [&str; 7] = [
    "manifest.json",
    "plugin/manifest.json",
    "plugin.json",
    ".claude-plugin/plugin.json",
    "hermes/plugin.json",
    "pyproject.toml",
    "src/medha/__init__.py",
];

fn declared_version(rel: &str, text: &str) -> Option<String> {
    if rel.ends_with(".json") {
        let value: serde_json::Value = serde_json::from_str(text).ok()?;
        return value.get("version")?.as_str().map(str::to_owned);
    }
    text.lines().find_map(|line| {
        let line = line.trim();
        let rest = line
            .strip_prefix("version = ")
            .or_else(|| line.strip_prefix("__version__ = "))?;
        Some(rest.trim_matches('"').to_owned())
    })
}

/// The files whose version is not `expected`, one `<file>: <what it says>` per file.
/// `versions.json` has to list the version as a key or Obsidian cannot install it.
pub fn drifted(root: &Path, expected: &str) -> Vec<String> {
    let mut out = Vec::new();
    for rel in DECLARED {
        let text = match std::fs::read_to_string(root.join(rel)) {
            Ok(text) => text,
            Err(_) => {
                out.push(format!("{rel}: missing"));
                continue;
            }
        };
        match declared_version(rel, &text) {
            Some(version) if version == expected => {}
            Some(version) => out.push(format!("{rel}: {version}")),
            None => out.push(format!("{rel}: no version")),
        }
    }
    let index = std::fs::read_to_string(root.join("versions.json")).unwrap_or_default();
    if !index.contains(&format!("\"{expected}\"")) {
        out.push(format!("versions.json: no \"{expected}\" key"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR"))
    }

    #[test]
    fn each_format_yields_its_version() {
        assert_eq!(
            declared_version("plugin.json", r#"{"version": "1.2.3"}"#).as_deref(),
            Some("1.2.3")
        );
        assert_eq!(
            declared_version("pyproject.toml", "name = \"medha\"\nversion = \"1.2.3\"\n")
                .as_deref(),
            Some("1.2.3")
        );
        assert_eq!(
            declared_version("__init__.py", "__version__ = \"1.2.3\"\n").as_deref(),
            Some("1.2.3")
        );
        assert_eq!(declared_version("plugin.json", "{}"), None);
    }

    #[test]
    fn this_repository_declares_one_version() {
        assert_eq!(
            drifted(root(), env!("CARGO_PKG_VERSION")),
            Vec::<String>::new()
        );
    }

    /// A different `Cargo.toml` version names every file that still says the old one,
    /// which is what makes the command fail instead of warning.
    #[test]
    fn another_version_names_every_file_that_declares_it() {
        let drift = drifted(root(), "0.0.1");
        assert_eq!(drift.len(), DECLARED.len() + 1);
        assert!(drift.iter().any(|line| line.starts_with("manifest.json: ")));
        assert!(
            drift
                .iter()
                .any(|line| line.starts_with("pyproject.toml: "))
        );
    }
}
