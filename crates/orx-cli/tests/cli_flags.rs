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
fn per_command_help_exits_zero_and_skips_credential_resolution() {
    // `--help` after a daemon command is answered before the password file is
    // read: a broken ORX_API_PASSWORD_FILE must not block it.
    for cmd in ["verify", "install", "purge", "alert", "harden"] {
        let out = Command::new(env!("CARGO_BIN_EXE_orx"))
            .args([cmd, "--help"])
            .env("ORX_API_PASSWORD_FILE", missing_backup_dir())
            .output()
            .expect("run orx");
        assert_eq!(out.status.code(), Some(0), "{cmd}: {}", stderr(&out));
        assert!(String::from_utf8_lossy(&out.stdout).contains("USAGE:"));
    }
}

#[test]
fn a_flag_value_cannot_be_another_option_or_repeated() {
    let dir = missing_backup_dir();
    // `--dir --apply` must not take `--apply` as the backup directory.
    let out = orx(&["install", "--dir", "--apply"]);
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
    let out = orx(&["verify", "--dir", &dir, "--dir", &dir]);
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
    assert!(stderr(&out).contains("more than once"));
    let out = orx(&["alert", "set", "--ntfy-url", "--apply"]);
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
}

#[test]
fn harden_apply_without_backup_dir_is_a_usage_error_before_any_contact() {
    // An unroutable TEST-NET address: if the device were contacted this would
    // hang on the connect timeout instead of returning at once.
    let out = orx(&["harden", "--apply", "--ip", "192.0.2.1"]);
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
    assert!(stderr(&out).contains("--backup-dir"));
}

#[test]
fn install_accepts_config_and_reaches_the_backup_gate() {
    let dir = missing_backup_dir();
    let out = orx(&["install", "--dir", &dir, "--config", "x.toml"]);
    assert_eq!(out.status.code(), Some(1), "stderr: {}", stderr(&out));
    assert!(stderr(&out).contains("backup gate"));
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
