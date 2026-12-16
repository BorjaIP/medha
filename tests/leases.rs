use std::collections::HashMap;
use std::error::Error;
use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::Duration;

use medha::error::MedhaError;
use medha::lease::{Request, check, claim, lease_path, renew};
use medha::lock::LockOptions;

type TestResult = Result<(), Box<dyn Error>>;

fn scratch(tag: &str) -> Result<PathBuf, Box<dyn Error>> {
    let dir = std::env::temp_dir().join(format!("medha-lease-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("vault"))?;
    fs::create_dir_all(dir.join("locks"))?;
    Ok(fs::canonicalize(dir)?)
}

fn env_of(dir: &std::path::Path) -> impl Fn(&str) -> Option<OsString> + Clone + use<> {
    let lock_dir = dir.join("locks");
    move |name: &str| (name == "MEDHA_LOCK_DIR").then(|| lock_dir.clone().into_os_string())
}

fn options() -> LockOptions {
    LockOptions {
        timeout: Duration::from_secs(20),
        grace_secs: 2,
        debug: false,
    }
}

#[test]
fn eight_claims_over_four_tasks_assign_each_exactly_once() -> TestResult {
    let dir = scratch("eight")?;
    let vault = dir.join("vault");
    let env = env_of(&dir);
    let barrier = Arc::new(Barrier::new(8));
    let handles: Vec<_> = (0..8)
        .map(|worker| {
            let (vault, env, barrier) = (vault.clone(), env.clone(), barrier.clone());
            thread::spawn(move || {
                barrier.wait();
                let slug = format!("task-{}", worker % 4);
                let holder = format!("w{worker}");
                let req = Request {
                    project_dir: &vault,
                    slug: &slug,
                    holder: &holder,
                    pid: std::process::id(),
                    ttl_secs: 600,
                    now: 1000,
                    options: &options(),
                };
                let ok = claim(&req, &env).is_ok();
                (slug.clone(), ok)
            })
        })
        .collect();
    let mut won: HashMap<String, usize> = HashMap::new();
    for handle in handles {
        let (slug, ok) = handle.join().map_err(|_| "worker panicked")?;
        *won.entry(slug).or_default() += usize::from(ok);
    }
    assert_eq!(won.len(), 4);
    assert!(won.values().all(|&count| count == 1), "{won:?}");
    Ok(())
}

#[test]
fn an_expired_lease_is_reclaimed_with_a_higher_token_and_the_old_token_is_refused() -> TestResult {
    let dir = scratch("expiry")?;
    let vault = dir.join("vault");
    let env = env_of(&dir);
    let opts = options();
    let req = |holder: &'static str, now| Request {
        project_dir: &vault,
        slug: "t",
        holder,
        pid: std::process::id(),
        ttl_secs: 60,
        now,
        options: &opts,
    };
    let first = claim(&req("dead", 1000), &env)?;
    assert!(matches!(
        claim(&req("other", 1030), &env),
        Err(MedhaError::Conflict(_))
    ));
    let second = claim(&req("live", 1060), &env)?;
    assert!(second.token > first.token);
    assert!(lease_path(&vault, "t").is_file());
    assert!(matches!(
        check(&vault, "t", first.token, 1061),
        Err(MedhaError::Refusal(_))
    ));
    assert!(matches!(
        renew(&req("dead", 1061), first.token, &env),
        Err(MedhaError::Refusal(_))
    ));
    check(&vault, "t", second.token, 1061)?;
    let renewed = renew(&req("live", 1100), second.token, &env)?;
    assert_eq!(renewed.expires, 1160);
    Ok(())
}

#[test]
fn a_dead_holder_is_reclaimed_before_the_expiry() -> TestResult {
    let dir = scratch("pid")?;
    let vault = dir.join("vault");
    let env = env_of(&dir);
    let opts = options();
    let mut child = std::process::Command::new("true").spawn()?;
    let pid = child.id();
    child.wait()?;
    let req = |holder: &'static str, pid| Request {
        project_dir: &vault,
        slug: "t",
        holder,
        pid,
        ttl_secs: 600,
        now: 1000,
        options: &opts,
    };
    let first = claim(&req("killed", pid), &env)?;
    let second = claim(&req("next", std::process::id()), &env)?;
    assert_eq!(second.token, first.token + 1);
    Ok(())
}
