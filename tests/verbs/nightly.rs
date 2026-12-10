use std::fs;

use crate::common::{Out, Scratch, TestResult, collect};

fn vault(scratch: &Scratch) -> Result<String, Box<dyn std::error::Error>> {
    fs::create_dir_all(scratch.vault.join(".obsidian"))?;
    Ok(scratch.vault.display().to_string())
}

fn offline(scratch: &Scratch, args: &[&str]) -> Result<Out, Box<dyn std::error::Error>> {
    collect(scratch.cmd(args).env("PATH", ""))
}

#[test]
fn no_operand_is_a_usage_error() -> TestResult {
    let scratch = Scratch::new("nightly-usage")?;
    for args in [
        vec!["nightly"],
        vec!["nightly", "install"],
        vec!["nightly", "check"],
    ] {
        let out = scratch.run(&args)?;
        assert_eq!(out.code, 2, "{args:?}: {}", out.stderr);
    }
    assert_eq!(scratch.run(&["nightly", "install", "a", "b"])?.code, 2);
    Ok(())
}

#[test]
fn a_folder_with_no_obsidian_is_refused_before_the_command() -> TestResult {
    let scratch = Scratch::new("nightly-vault")?;
    let plain = scratch.root.join("plain");
    fs::create_dir_all(&plain)?;
    let dir = plain.display().to_string();
    for verb in ["install", "check", "bogus"] {
        let out = scratch.run(&["nightly", verb, &dir])?;
        assert_eq!(out.code, 1, "{verb}: {}", out.stderr);
        assert!(
            out.stderr.contains("does not look like a vault"),
            "{verb}: {}",
            out.stderr
        );
    }
    Ok(())
}

#[test]
fn check_reports_the_version_in_the_vault() -> TestResult {
    let scratch = Scratch::new("nightly-check")?;
    let dir = vault(&scratch)?;
    let plugin = scratch.vault.join(".obsidian/plugins/medha");
    fs::create_dir_all(&plugin)?;
    fs::write(
        plugin.join("manifest.json"),
        "{\"id\":\"medha\",\"version\":\"0.6.3\"}\n",
    )?;

    let out = offline(&scratch, &["nightly", "check", &dir])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains("vault:  0.6.3"), "{}", out.stdout);
    assert!(
        out.stdout.contains("nightly:  (BorjaIP/medha)"),
        "{}",
        out.stdout
    );

    let out = offline(
        &scratch,
        &["nightly", "check", &dir, "--repo", "owner/name"],
    )?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains("(owner/name)"), "{}", out.stdout);
    Ok(())
}

#[test]
fn an_empty_vault_says_not_installed_and_exits_one() -> TestResult {
    let scratch = Scratch::new("nightly-empty")?;
    let dir = vault(&scratch)?;
    let out = offline(&scratch, &["nightly", "check", &dir])?;
    assert_eq!(out.code, 1, "{}", out.stderr);
    assert!(
        out.stdout.contains("vault:  not installed"),
        "{}",
        out.stdout
    );
    Ok(())
}

#[test]
fn an_undownloadable_asset_lands_nothing() -> TestResult {
    let scratch = Scratch::new("nightly-download")?;
    let dir = vault(&scratch)?;
    let out = offline(&scratch, &["nightly", "install", &dir])?;
    assert_eq!(out.code, 1, "{}", out.stderr);
    assert!(
        out.stderr.contains("could not download main.js"),
        "{}",
        out.stderr
    );
    let plugin = scratch.vault.join(".obsidian/plugins/medha");
    assert!(!plugin.join("manifest.json").exists(), "{plugin:?}");
    assert!(!plugin.join("NIGHTLY.txt").exists(), "{plugin:?}");
    Ok(())
}

#[test]
fn an_unknown_command_on_a_vault_is_usage() -> TestResult {
    let scratch = Scratch::new("nightly-bogus")?;
    let dir = vault(&scratch)?;
    assert_eq!(scratch.run(&["nightly", "bogus", &dir])?.code, 2);
    Ok(())
}
