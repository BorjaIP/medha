use std::ffi::OsString;
use std::path::PathBuf;

use medha::error::MedhaError;
use medha::paths;

use crate::support::TestResult;

fn lookup(pairs: &[(&'static str, &'static str)]) -> impl Fn(&str) -> Option<OsString> {
    let pairs = pairs.to_vec();
    move |name| {
        pairs
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| OsString::from(*value))
    }
}

#[test]
fn config_path_resolution_unix() -> TestResult {
    let xdg = lookup(&[("XDG_CONFIG_HOME", "/xdg"), ("HOME", "/home/u")]);
    assert_eq!(
        paths::config_path(&xdg, false)?,
        PathBuf::from("/xdg/medha/config.md")
    );

    let home = lookup(&[("HOME", "/home/u")]);
    assert_eq!(
        paths::config_path(&home, false)?,
        PathBuf::from("/home/u/.config/medha/config.md")
    );

    let empty_xdg = lookup(&[("XDG_CONFIG_HOME", ""), ("HOME", "/home/u")]);
    assert_eq!(
        paths::config_path(&empty_xdg, false)?,
        PathBuf::from("/home/u/.config/medha/config.md")
    );

    let over = lookup(&[("MEDHA_CONFIG", "/etc/m.md"), ("HOME", "/home/u")]);
    assert_eq!(
        paths::config_path(&over, false)?,
        PathBuf::from("/etc/m.md")
    );

    assert!(matches!(
        paths::config_path(&lookup(&[]), false),
        Err(MedhaError::Usage(_))
    ));
    Ok(())
}

#[test]
fn config_path_resolution_windows_and_lock_dir() -> TestResult {
    let win = lookup(&[("APPDATA", "C:/Roaming"), ("LOCALAPPDATA", "C:/Local")]);
    assert_eq!(
        paths::config_path(&win, true)?,
        PathBuf::from("C:/Roaming").join("medha").join("config.md")
    );
    assert_eq!(
        paths::lock_dir(&win, true)?,
        PathBuf::from("C:/Local").join("medha").join("locks")
    );

    let unix = lookup(&[("HOME", "/home/u")]);
    assert_eq!(
        paths::lock_dir(&unix, false)?,
        PathBuf::from("/home/u/.local/state/medha/locks")
    );
    let state = lookup(&[("XDG_STATE_HOME", "/st"), ("HOME", "/home/u")]);
    assert_eq!(
        paths::lock_dir(&state, false)?,
        PathBuf::from("/st/medha/locks")
    );
    let over = lookup(&[("MEDHA_LOCK_DIR", "/run/locks")]);
    assert_eq!(paths::lock_dir(&over, false)?, PathBuf::from("/run/locks"));
    Ok(())
}
