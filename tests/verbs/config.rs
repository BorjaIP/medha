use std::error::Error;
use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::common::{Out, Scratch, TestResult, collect, note, task};

fn vault_at(path: &Path) -> Result<String, Box<dyn Error>> {
    fs::create_dir_all(path.join("medha"))?;
    Ok(path.to_string_lossy().into_owned())
}

fn with_vaults(s: &Scratch, args: &[&str], vaults: &str) -> Result<Out, Box<dyn Error>> {
    let mut cmd = s.cmd(args);
    cmd.env("MEDHA_VAULTS", vaults);
    collect(&mut cmd)
}

#[test]
fn a_vault_inside_the_configured_vault_is_accepted() -> TestResult {
    let s = Scratch::new("vault-inside")?;
    let nested = vault_at(&s.vault.join("scratch").join("nested"))?;
    let out = s.run(&["list", "--vault", &nested])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "nothing\n");
    Ok(())
}

#[test]
fn a_file_inside_the_vault_is_not_a_vault() -> TestResult {
    let s = Scratch::new("vault-file")?;
    let file = s.vault.join("project.md");
    fs::write(&file, "")?;
    let out = s.run(&["list", "--vault", &file.to_string_lossy()])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(out.stderr.contains("vault not found"), "{}", out.stderr);
    Ok(())
}

#[test]
fn a_sibling_with_the_same_string_prefix_is_refused() -> TestResult {
    let s = Scratch::new("vault-sibling")?;
    let configured = s.vault.to_string_lossy().into_owned();
    let sibling = vault_at(&s.root.join("vault-backup"))?;
    assert!(
        sibling.starts_with(&configured),
        "{sibling} vs {configured}"
    );
    let out = s.run(&["list", "--vault", &sibling])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(out.stderr.contains("vault not allowed"), "{}", out.stderr);
    assert!(out.stdout.is_empty(), "{}", out.stdout);
    Ok(())
}

#[test]
fn a_path_only_in_medha_vaults_is_accepted() -> TestResult {
    let s = Scratch::new("vault-env")?;
    let first = vault_at(&s.root.join("elsewhere"))?;
    let second = vault_at(&s.root.join("second"))?;
    let vaults = format!("{first}:{second}");
    for vault in [&first, &second] {
        let out = with_vaults(&s, &["list", "--vault", vault], &vaults)?;
        assert_eq!(out.code, 0, "{vault}: {}", out.stderr);
        assert_eq!(out.stdout, "nothing\n");
    }
    Ok(())
}

#[test]
fn an_outsider_is_refused_even_with_medha_vaults() -> TestResult {
    let s = Scratch::new("vault-outsider")?;
    let allowed = vault_at(&s.root.join("allowed"))?;
    let outsider = vault_at(&s.root.join("outsider"))?;
    let out = with_vaults(&s, &["list", "--vault", &outsider], &allowed)?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(out.stderr.contains("vault not allowed"), "{}", out.stderr);
    assert!(out.stdout.is_empty(), "{}", out.stdout);
    let inside = with_vaults(&s, &["list", "--vault", &allowed], &allowed)?;
    assert_eq!(inside.code, 0, "{}", inside.stderr);
    Ok(())
}

#[test]
fn medha_vaults_does_not_change_the_default() -> TestResult {
    let s = Scratch::new("vault-env-default")?;
    s.project(
        "atlas",
        &note(
            "atlas",
            "",
            &task(
                "owner::agent status::backlog priority::low type::chore slug::configured",
                &["**Title:** Configured"],
            ),
        ),
    )?;
    let extra = vault_at(&s.root.join("extra"))?;
    let out = with_vaults(&s, &["list", "--json"], &extra)?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let rows: Value = serde_json::from_str(&out.stdout)?;
    assert_eq!(rows.as_array().map(Vec::len), Some(1));
    assert_eq!(rows[0]["slug"], "configured");
    Ok(())
}
