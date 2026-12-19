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
    // An unknown command is still a usage error even with --help.
    let out = orx(&["nonexistent", "--help"]);
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
    assert!(stderr(&out).contains("unknown command"));
    // `-h` as the VALUE of a flag is a bad value (an error), not a help request.
    let out = orx(&["status", "--ip", "-h"]);
    assert_ne!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    assert!(!String::from_utf8_lossy(&out.stdout).contains("USAGE:"));
    assert!(stderr(&out).contains("-h"), "stderr: {}", stderr(&out));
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

/// A self-contained install dry run: a verified backup whose root.tar holds a
/// stock-shaped misc-daemon, a dist dir with the init script, a fake stripped
/// ARM daemon with NO SHA256SUMS beside it, and a config template. A dry run
/// never contacts the device (the --ip is unroutable TEST-NET).
fn staged_install(tag: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("orx-cli-install-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let tree = root.join("tree/etc/init.d");
    std::fs::create_dir_all(&tree).unwrap();
    let stock = b"#!/bin/sh\n\nset -e\n\ncase \"$1\" in\n  start)\n\
        \x20       if [ -f /etc/init.d/start_atfwd_daemon ]\n        then\n\
        \x20          /etc/init.d/start_atfwd_daemon start\n        fi\n\n\
        \x20       ;;\n  stop)\n\
        \x20       if [ -f /etc/init.d/start_loc_launcher ]\n        then\n\
        \x20          /etc/init.d/start_loc_launcher stop\n        fi\n\n\
        \x20       ;;\nesac\n";
    std::fs::write(tree.join("misc-daemon"), stock).unwrap();
    let backup = root.join("backup");
    std::fs::create_dir_all(&backup).unwrap();
    let ok = Command::new("tar")
        .arg("-cf")
        .arg(backup.join("root.tar"))
        .arg("-C")
        .arg(root.join("tree"))
        .arg("./etc/init.d/misc-daemon")
        .status()
        .unwrap()
        .success();
    assert!(ok, "host tar");
    let tar = std::fs::read(backup.join("root.tar")).unwrap();
    std::fs::write(
        backup.join("MANIFEST.txt"),
        format!(
            "/ ubifs size={} sha256={} ok\n",
            tar.len(),
            orx_cli::sha256::hex(&tar)
        ),
    )
    .unwrap();
    let dist = root.join("dist");
    std::fs::create_dir_all(dist.join("scripts")).unwrap();
    std::fs::write(
        dist.join("scripts/rayhunter_daemon"),
        "#!/bin/sh\n/data/rayhunter/rayhunter-daemon &\n",
    )
    .unwrap();
    let mut elf = vec![0u8; 2048];
    elf[..4].copy_from_slice(b"\x7fELF");
    elf[4] = 1;
    elf[5] = 1;
    elf[16] = 2;
    elf[18] = 40;
    std::fs::write(root.join("daemon"), elf).unwrap();
    std::fs::write(root.join("config.toml.in"), "port = 8080\n").unwrap();
    root
}

#[test]
fn install_without_sha256sums_needs_allow_unverified() {
    let root = staged_install("unverified");
    let p = |s: &str| root.join(s).display().to_string();
    let base = [
        "install".to_string(),
        "--dir".into(),
        p("backup"),
        "--dist".into(),
        p("dist"),
        "--daemon".into(),
        p("daemon"),
        "--config".into(),
        p("config.toml.in"),
        "--ip".into(),
        "192.0.2.1".into(),
        "--allow-unverified-hook".into(),
    ];
    let run = |extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_orx"))
            .args(&base)
            .args(extra)
            .output()
            .expect("run orx")
    };
    // Without the flag: a refusal (exit 1) naming the missing SHA256SUMS.
    let out = run(&[]);
    assert_eq!(out.status.code(), Some(1), "stderr: {}", stderr(&out));
    assert!(stderr(&out).contains("no SHA256SUMS"), "{}", stderr(&out));
    // With it: the dry run completes (no device contact) and warns.
    let out = run(&["--allow-unverified"]);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    assert!(stderr(&out).contains("unverified"), "{}", stderr(&out));
    assert!(String::from_utf8_lossy(&out.stdout).contains("DRY RUN"));
    let _ = std::fs::remove_dir_all(&root);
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

#[test]
fn install_config_and_reset_config_are_exclusive_and_reset_reaches_the_gate() {
    let dir = missing_backup_dir();
    let out = orx(&[
        "install",
        "--dir",
        &dir,
        "--config",
        "x.toml",
        "--reset-config",
    ]);
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
    assert!(stderr(&out).contains("not both"), "{}", stderr(&out));
    let out = orx(&["install", "--dir", &dir, "--reset-config"]);
    assert_eq!(out.status.code(), Some(1), "stderr: {}", stderr(&out));
    assert!(stderr(&out).contains("backup gate"));
    // An install-only flag is not an uninstall flag.
    let out = orx(&["uninstall", "--dir", &dir, "--reset-config"]);
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
}

#[test]
fn check_sums_needs_shell() {
    // Refused at argument parsing: the unroutable TEST-NET address is never probed.
    let out = orx(&["check", "--sums", "x", "--ip", "192.0.2.1"]);
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
    assert!(stderr(&out).contains("--shell"), "{}", stderr(&out));
    let text = String::from_utf8_lossy(&orx(&["--help"]).stdout).into_owned();
    assert!(
        text.contains("--reset-config") && text.contains("--shell"),
        "{text}"
    );
}
