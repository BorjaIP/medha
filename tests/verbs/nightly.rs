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

/// A loopback listener stands in for the executor: awake without the real peer.
fn listening() -> Result<(std::net::TcpListener, String), Box<dyn std::error::Error>> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?.to_string();
    Ok((listener, addr))
}

#[test]
fn an_unreachable_peer_exits_non_zero_and_writes_nothing() -> TestResult {
    let scratch = Scratch::new("nightly-guard-peer")?;
    let before: Vec<_> = fs::read_dir(&scratch.vault)?.collect();
    for args in [
        vec!["nightly", "guard", "--peer", "127.0.0.1:1"],
        vec!["nightly", "guard"],
    ] {
        let mut cmd = scratch.cmd(&args);
        if args.len() == 2 {
            cmd.env("MEDHA_PEER", "127.0.0.1:1");
        }
        let out = collect(&mut cmd)?;
        assert_eq!(out.code, 1, "{args:?}: {}", out.stderr);
        assert!(
            out.stderr.contains("executor peer 127.0.0.1:1"),
            "{}",
            out.stderr
        );
        assert!(out.stdout.is_empty(), "{args:?}: {}", out.stdout);
    }
    let after: Vec<_> = fs::read_dir(&scratch.vault)?.collect();
    assert_eq!(before.len(), after.len(), "{after:?}");
    assert!(!scratch.vault.join(".obsidian").exists());
    assert!(!scratch.vault.join(".medha").exists());
    Ok(())
}

#[test]
fn too_little_window_refuses_before_the_night_starts() -> TestResult {
    let scratch = Scratch::new("nightly-guard-window")?;
    let (_bound, peer) = listening()?;
    let out = scratch.run(&["nightly", "guard", "--peer", &peer, "--until", "10:20"])?;
    assert_eq!(out.code, 6, "{}", out.stderr);
    assert!(
        out.stderr.contains("20m left before 10:20"),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("at least 30m"), "{}", out.stderr);
    assert!(!scratch.vault.join(".medha").exists());

    let out = scratch.run(&["nightly", "guard", "--peer", &peer, "--until", "06:00"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout.contains("window 20h 00m until 06:00"),
        "{}",
        out.stdout
    );
    Ok(())
}

#[test]
fn an_unknown_command_on_a_vault_is_usage() -> TestResult {
    let scratch = Scratch::new("nightly-bogus")?;
    let dir = vault(&scratch)?;
    assert_eq!(scratch.run(&["nightly", "bogus", &dir])?.code, 2);
    Ok(())
}
