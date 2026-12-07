//! Command-line flag handling, tested against the built `orx` binary. These never touch a
//! device: each run stops at argument parsing or at the backup gate (a missing directory).

use std::process::{Command, Output};

fn orx(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_orx"))
        .args(args)
        .output()
        .expect("run orx")
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// A directory that does not exist, so the backup gate fails before any device access.
fn missing_backup_dir() -> String {
    std::env::temp_dir()
        .join(format!("orx-cli-flags-missing-{}", std::process::id()))
        .display()
        .to_string()
}

#[test]
fn install_accepts_allow_unverified_hook_and_reaches_the_backup_gate() {
    let dir = missing_backup_dir();
    let out = orx(&["install", "--dir", &dir, "--allow-unverified-hook"]);
    // Exit 1 is a safety-gate refusal (here: no backup); a usage error would be 2.
    assert_eq!(out.status.code(), Some(1), "stderr: {}", stderr(&out));
    assert!(
        stderr(&out).contains("backup gate"),
        "stderr: {}",
        stderr(&out)
    );
}

#[test]
fn uninstall_rejects_allow_unverified_hook_as_a_usage_error() {
    let dir = missing_backup_dir();
    let out = orx(&["uninstall", "--dir", &dir, "--allow-unverified-hook"]);
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
}

#[test]
fn usage_lists_allow_unverified_hook() {
    let out = orx(&["--help"]);
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(text.contains("--allow-unverified-hook"), "{text}");
}
