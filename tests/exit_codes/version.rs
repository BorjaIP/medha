use crate::support::{TestResult, medha, run, text};

#[test]
fn version_prints_name_and_semver() -> TestResult {
    for flag in ["--version", "-V"] {
        let (out, code) = run(&mut medha(&[flag]))?;
        assert_eq!(code, 0);
        let line = text(&out.stdout)?;
        assert_eq!(line, format!("medha {}\n", env!("CARGO_PKG_VERSION")));
        let semver = line.trim_end().strip_prefix("medha ").ok_or("no prefix")?;
        let core: Vec<&str> = semver
            .split(['-', '+'])
            .next()
            .ok_or("empty")?
            .split('.')
            .collect();
        assert_eq!(core.len(), 3, "{semver}");
        for part in core {
            part.parse::<u64>()?;
        }
    }
    Ok(())
}
