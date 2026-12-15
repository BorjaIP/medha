use std::path::Path;

const JOBS: [&str; 4] = ["test", "tests", "suite", "ci"];

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub(crate) command: String,
    pub(crate) source: String,
}

fn candidate(command: &str, source: &str) -> Candidate {
    Candidate {
        command: command.to_owned(),
        source: source.to_owned(),
    }
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn workflow(file: &str, text: &str) -> Vec<Candidate> {
    let lines: Vec<&str> = text.lines().collect();
    let mut found: Vec<(String, Vec<String>)> = Vec::new();
    let (mut in_jobs, mut active, mut at) = (false, false, 0);
    while at < lines.len() {
        let line = lines[at];
        let (indent, text) = (indent_of(line), line.trim());
        at += 1;
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        if indent == 0 {
            in_jobs = text == "jobs:";
            active = false;
        } else if in_jobs && indent == 2 && text.ends_with(':') && !text.contains(' ') {
            let job = text.trim_end_matches(':');
            active = JOBS.contains(&job);
            if active {
                found.push((job.to_owned(), Vec::new()));
            }
        } else if in_jobs
            && active
            && let Some((_, runs)) = found.last_mut().filter(|_| indent > 2)
            && let Some(rest) = text.trim_start_matches("- ").strip_prefix("run:")
        {
            let rest = rest.trim();
            if rest.starts_with(['|', '>']) {
                while at < lines.len()
                    && (lines[at].trim().is_empty() || indent_of(lines[at]) > indent)
                {
                    runs.push(lines[at].trim().to_owned());
                    at += 1;
                }
            } else {
                runs.push(rest.to_owned());
            }
        }
    }
    found
        .into_iter()
        .filter_map(|(job, runs)| {
            let steps: Vec<String> = runs
                .into_iter()
                .filter(|run| !run.is_empty() && !run.starts_with('#') && !run.contains("${{"))
                .collect();
            (!steps.is_empty())
                .then(|| candidate(&steps.join(" && "), &format!("ci {file} job {job}")))
        })
        .collect()
}

fn ci(dir: &Path) -> Vec<Candidate> {
    let Ok(entries) = std::fs::read_dir(dir.join(".github/workflows")) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.ends_with(".yml") || name.ends_with(".yaml"))
        .collect();
    names.sort();
    names
        .iter()
        .flat_map(|name| {
            let text = std::fs::read_to_string(dir.join(".github/workflows").join(name));
            workflow(
                &format!(".github/workflows/{name}"),
                &text.unwrap_or_default(),
            )
        })
        .collect()
}

fn make(dir: &Path) -> Option<Candidate> {
    let text = std::fs::read_to_string(dir.join("Makefile")).ok()?;
    ["test", "check"].into_iter().find_map(|target| {
        text.lines()
            .any(|line| {
                line.strip_prefix(target).is_some_and(|rest| {
                    rest.trim_start().starts_with(':') && !rest.trim_start().starts_with(":=")
                })
            })
            .then(|| candidate(&format!("make {target}"), &format!("make {target}")))
    })
}

fn npm(dir: &Path) -> Option<Candidate> {
    let text = std::fs::read_to_string(dir.join("package.json")).ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    json["scripts"]["test"]
        .is_string()
        .then(|| candidate("npm test", "npm test"))
}

#[must_use]
pub(crate) fn candidates(dir: &Path) -> Vec<Candidate> {
    let mut found = ci(dir);
    found.extend(make(dir));
    if dir.join("Cargo.toml").is_file() {
        found.push(candidate("cargo test --locked", "cargo"));
    }
    found.extend(npm(dir));
    let python = dir.join("pyproject.toml").is_file() || dir.join("pytest.ini").is_file();
    if python && dir.join("tests").is_dir() {
        found.push(candidate("python3 -m pytest", "pytest"));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_run_lines_of_a_test_job_count() {
        let text = "name: t\njobs:\n  lint:\n    steps:\n      - run: cargo fmt\n  tests:\n    steps:\n      - uses: a@1\n      - run: ${{ matrix.x }}\n      - run: make\n      - run: |\n          a\n\n          b\n  later:\n    steps:\n      - run: no\n";
        let found = workflow("w.yml", text);
        assert_eq!(
            found,
            vec![candidate("make && a && b", "ci w.yml job tests")]
        );
        assert!(workflow("w.yml", "jobs:\n  ci:\n    steps:\n      - uses: x\n").is_empty());
    }
}
