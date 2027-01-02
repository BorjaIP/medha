use std::path::Path;

mod table;

use table::{STACKS, Spec, Stack, When};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Proposal {
    pub(crate) id: String,
    pub(crate) command: String,
    pub(crate) source: String,
}

fn present(dir: &Path, manifest: &str) -> bool {
    if manifest == "docker-compose.yml" {
        return ["docker-compose.yml", "docker-compose.yaml"]
            .iter()
            .any(|name| dir.join(name).is_file());
    }
    dir.join(manifest).is_file()
}

fn package_manager(dir: &Path) -> &'static str {
    if dir.join("pnpm-lock.yaml").is_file() {
        "pnpm"
    } else if dir.join("yarn.lock").is_file() {
        "yarn"
    } else if dir.join("bun.lockb").is_file() || dir.join("bun.lock").is_file() {
        "bun"
    } else {
        "npm"
    }
}

fn script(dir: &Path, name: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(dir.join("package.json")) else {
        return false;
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    json["scripts"][name].is_string()
}

fn tool(dir: &Path, name: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(dir.join("pyproject.toml")) else {
        return false;
    };
    let heading = format!("[{name}]");
    text.lines().any(|line| line.trim() == heading)
}

fn target(dir: &Path, name: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(dir.join("Makefile")) else {
        return false;
    };
    text.lines().any(|line| {
        line.strip_prefix(name).is_some_and(|rest| {
            rest.trim_start().starts_with(':') && !rest.trim_start().starts_with(":=")
        })
    })
}

fn applies(dir: &Path, when: When) -> bool {
    match when {
        When::Always => true,
        When::Script(name) => script(dir, name),
        When::Tool(name) => tool(dir, name),
        When::TestsDir => dir.join("tests").is_dir(),
        When::Target(name) => target(dir, name),
    }
}

fn command_for(dir: &Path, stack: &Stack, template: &str) -> String {
    let command = if template.contains("{pm}") {
        template.replace("{pm}", package_manager(dir))
    } else {
        template.to_owned()
    };
    if stack.manifest == "pyproject.toml" && dir.join("uv.lock").is_file() {
        format!("uv run {command}")
    } else {
        command
    }
}

#[must_use]
pub(crate) fn default_checks(dir: &Path) -> Vec<Proposal> {
    let hits: Vec<(&Stack, &Spec, String)> = STACKS
        .iter()
        .filter(|stack| present(dir, stack.manifest))
        .flat_map(|stack| {
            stack
                .checks
                .iter()
                .filter(|spec| applies(dir, spec.when))
                .map(move |spec| (stack, spec, command_for(dir, stack, spec.command)))
        })
        .collect();
    hits.iter()
        .map(|(stack, spec, command)| {
            let collides = hits
                .iter()
                .filter(|(_, other, _)| other.id == spec.id)
                .count()
                > 1;
            let id = if collides {
                format!("{}-{}", stack.slug, spec.id)
            } else {
                spec.id.to_owned()
            };
            Proposal {
                id,
                command: command.clone(),
                source: stack.manifest.to_owned(),
            }
        })
        .collect()
}

#[must_use]
pub(crate) fn uncheckable(dir: &Path) -> Vec<&'static str> {
    STACKS
        .iter()
        .filter(|stack| stack.checks.is_empty() && present(dir, stack.manifest))
        .map(|stack| stack.manifest)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("medha-stacks-{tag}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    fn pairs(dir: &Path) -> Vec<(String, String)> {
        default_checks(dir)
            .into_iter()
            .map(|proposal| (proposal.id, proposal.command))
            .collect()
    }

    #[test]
    fn a_cargo_manifest_proposes_the_three_checks_the_repository_enforces()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = scratch("cargo")?;
        std::fs::write(dir.join("Cargo.toml"), "[package]\n")?;
        assert_eq!(
            pairs(&dir),
            [
                ("fmt".to_owned(), "cargo fmt --all --check".to_owned()),
                (
                    "clippy".to_owned(),
                    "cargo clippy --all-targets -- -D warnings".to_owned()
                ),
                ("test".to_owned(), "cargo test --locked".to_owned()),
            ]
        );
        assert_eq!(default_checks(&dir)[0].source, "Cargo.toml");
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn the_lockfile_names_the_package_manager_and_the_scripts_name_the_checks()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = scratch("node")?;
        std::fs::write(
            dir.join("package.json"),
            "{\"scripts\":{\"lint\":\"x\",\"build\":\"y\",\"test\":\"z\"}}",
        )?;
        assert_eq!(
            pairs(&dir),
            [
                ("lint".to_owned(), "npm run lint".to_owned()),
                ("build".to_owned(), "npm run build".to_owned()),
                ("test".to_owned(), "npm test".to_owned()),
            ]
        );
        std::fs::write(dir.join("pnpm-lock.yaml"), "")?;
        assert_eq!(pairs(&dir)[0].1, "pnpm run lint");
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn pyproject_honours_its_tools_its_tests_and_the_uv_lock()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = scratch("python")?;
        std::fs::write(
            dir.join("pyproject.toml"),
            "[tool.ruff]\nline-length = 100\n[tool.mypy]\nstrict = true\n",
        )?;
        std::fs::create_dir_all(dir.join("tests"))?;
        assert_eq!(
            pairs(&dir),
            [
                ("ruff".to_owned(), "ruff check .".to_owned()),
                ("mypy".to_owned(), "mypy .".to_owned()),
                ("test".to_owned(), "python3 -m pytest".to_owned()),
            ]
        );
        std::fs::write(dir.join("uv.lock"), "")?;
        assert_eq!(pairs(&dir)[2].1, "uv run python3 -m pytest");
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn go_and_make_only_propose_what_the_project_has() -> Result<(), Box<dyn std::error::Error>> {
        let dir = scratch("go")?;
        std::fs::write(dir.join("go.mod"), "module x\n")?;
        assert_eq!(
            pairs(&dir),
            [
                ("fmt".to_owned(), "test -z \"$(gofmt -l .)\"".to_owned()),
                ("vet".to_owned(), "go vet ./...".to_owned()),
                ("test".to_owned(), "go test ./...".to_owned()),
            ]
        );
        std::fs::remove_dir_all(dir)?;

        let dir = scratch("make")?;
        std::fs::write(dir.join("Makefile"), "lint:\n\ttrue\ncheck:\n\ttrue\n")?;
        assert_eq!(
            pairs(&dir),
            [
                ("lint".to_owned(), "make lint".to_owned()),
                ("check".to_owned(), "make check".to_owned()),
            ]
        );
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn two_stacks_that_share_an_id_are_told_apart_by_their_manifest()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = scratch("collide")?;
        std::fs::write(dir.join("Cargo.toml"), "[package]\n")?;
        std::fs::write(dir.join("Makefile"), "test:\n\ttrue\n")?;
        let ids: Vec<String> = default_checks(&dir).into_iter().map(|p| p.id).collect();
        assert_eq!(ids, ["fmt", "clippy", "cargo-test", "make-test"]);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn a_compose_file_is_reported_and_never_becomes_a_check()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = scratch("compose")?;
        std::fs::write(dir.join("docker-compose.yaml"), "services: {}\n")?;
        assert!(default_checks(&dir).is_empty());
        assert_eq!(uncheckable(&dir), ["docker-compose.yml"]);
        std::fs::write(dir.join("Cargo.toml"), "[package]\n")?;
        assert_eq!(uncheckable(&dir), ["docker-compose.yml"]);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
