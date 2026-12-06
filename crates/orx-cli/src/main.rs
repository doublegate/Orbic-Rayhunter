use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use orx_cli::{
    alert, archive, backup, bundle, check, harden, install, probe, pull, purge, reanalyze, rescue,
    scrub, status, transport, usb, verify,
};
use transport::Shell;

const USAGE: &str = "\
orx - Orbic-Rayhunter host helper

USAGE:
    orx doctor [--ip <addr>] [--json]    Detect the Orbic over USB and probe its web UIs
    orx backup --out <dir> [--ip <addr>] [--allow-live]
                                         Archive each writable device filesystem (tar+SHA-256)
    orx verify --dir <dir>               Re-hash a backup dir against its MANIFEST.txt
    orx pull-logs --to <dir> [--ip <addr>]
                                         Download recordings (QMDL + analysis ndjson) from :8080
    orx reanalyze --dir <dir> [--check-bin <path>]
                                         Re-score a pulled archive with the patched rayhunter-check
    orx scrub <in.qmdl> -o <out.qmdl> --report <file> [--imsi D] [--imei D] [--iccid D] [--tmsi H] [--id D] [--ids-file F]
                                         Remove subscriber identifiers from a QMDL for sharing
    orx bundle --dir <dir> --out <dir> [--imsi D] [--tmsi H] [--id D] [--ids-file F] [--allow-ota]
                                         Build a BEST-EFFORT share bundle (scrubbed + SUMMARY + manifest;
                                         refuses on RRC/NAS OTA frames unless --allow-ota)
    orx check [--ip <addr>]              Read-only device health report (daemon, stats, ports)
    orx status [--ip <addr>]             Live at-a-glance snapshot (recording, detectors, storage)
    orx purge [--apply --pulled <dir>|--force] [--ip <addr>]
                                         Delete completed recordings (dry-run unless --apply; keeps active)
    orx rescue [--ip <addr>]             Read-only diagnostic over :24 when :8080 is down (df + recordings)
    orx harden [--ip <addr>] [--apply --backup-dir <dir>]   Assess (and --apply clears setuid rootshell; snapshots undo) stock-firmware exposure over :24
    orx alert status|test [--ip <addr>]  Show the daemon's ntfy alerting config / send a test notification
    orx alert set --ntfy-url <url>|--clear [--apply] [--backup-dir <dir>] [--ip <addr>]
                                         Write/clear the daemon's ntfy_url (dry-run unless --apply; restarts the
                                         daemon; snapshots the prior config to --backup-dir, default '.', first)
    orx install --dir <backup> [--dist <d>] [--daemon <f>] [--ip <addr>]
                [--allow-unstripped] [--allow-unverified] [--apply]
                                         Deploy our firmware build (dry-run unless --apply)
    orx uninstall --dir <backup> [--ip <addr>] [--apply]
                                         Reverse the install (dry-run unless --apply)
    orx --version
    orx --help

ENVIRONMENT:
    ORX_API_PASSWORD_FILE  Path to a file whose first line is the daemon API password
                           (HTTP Basic Auth); preferred over ORX_API_PASSWORD. Use mode 0600.
    ORX_API_PASSWORD       Daemon API password, if not using a file. Set only when the
                           daemon's [api_auth] is configured; unset means no auth (default).
    ORX_API_USER           API username (default: admin; set it empty to use an empty username).
    The password is read from the environment, never a command-line flag, so it stays out of the
    process argument list (and `ps`). Prefer ORX_API_PASSWORD_FILE: an inline
    `ORX_API_PASSWORD=... orx ...` can still land in shell history, and an env var is readable via
    /proc/<pid>/environ by the same user. It is sent as HTTP Basic Auth to :8080.

Notes:
    install/uninstall WRITE to the device and reboot it; they are dry-run unless --apply,
    and always refuse unless `orx verify --dir <backup>` would pass. --dist defaults to
    build/rayhunter/dist, --daemon to dist/rayhunter-daemon. install verifies the daemon
    against a SHA256SUMS beside it (refusing if it is missing unless --allow-unverified)
    and refuses an unstripped (devel) daemon unless --allow-unstripped.
    backup needs the device root shell open on TCP 24 (see docs/BACKUP-AND-RECOVERY.md).
    It writes <dir>/<fs>.tar (0600) and <dir>/MANIFEST.txt; a live rw filesystem whose
    tar exits non-zero is only accepted with --allow-live (recorded as ok-live).

EXIT CODES:
    0   success (doctor: something found; backup: every target archived)
    1   doctor: nothing found; backup: a target failed
    2   usage error, or the host environment could not be read";

/// `orx backup`: archive every writable device filesystem to `out_dir`.
fn cmd_backup(ip: &str, out_dir: &Path, allow_live: bool) -> ExitCode {
    let addr = match probe::socket(ip, 24) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    // tar of a whole filesystem streams for a while; give the transfer room but
    // still bound a true stall.
    let mut shell = transport::TcpShell::new(addr, Duration::from_secs(600));

    let mounts_raw = match shell.run("cat /proc/mounts") {
        Ok(r) if r.status == 0 => r.output,
        Ok(r) => {
            eprintln!(
                "error: reading /proc/mounts failed (status {}): is the shell open on {addr}?",
                r.status
            );
            return ExitCode::from(1);
        }
        Err(e) => {
            eprintln!(
                "error: {e} (is the root shell open on {addr}? see docs/BACKUP-AND-RECOVERY.md)"
            );
            return ExitCode::from(1);
        }
    };
    let mounts = backup::parse_mounts(&mounts_raw);
    let all_mps: Vec<String> = mounts.iter().map(|m| m.mountpoint.clone()).collect();
    let targets = backup::backup_targets(&mounts);
    if targets.is_empty() {
        eprintln!("error: no writable filesystems found to back up");
        return ExitCode::from(1);
    }

    if let Err(e) = fs::create_dir_all(out_dir) {
        eprintln!("error: cannot create {}: {e}", out_dir.display());
        return ExitCode::from(2);
    }

    let mut lines: Vec<String> = Vec::new();
    let mut failed = false;
    for t in &targets {
        let name = backup::archive_name(&t.mountpoint);
        let path = out_dir.join(format!("{name}.tar"));
        // Write to an O_EXCL temp (no symlink follow, fresh 0600), then rename
        // over the target. A rejected archive leaves no final file.
        let (mut file, tmp) = match open_tmp(&path) {
            Ok(ft) => ft,
            Err(e) => {
                eprintln!("error: cannot create temp for {}: {e}", path.display());
                failed = true;
                continue;
            }
        };
        let outcome = backup::archive_one(&mut shell, t, &all_mps, &mut file).and_then(
            |(bytes, hash, status)| {
                backup::classify(status, bytes, t.writable, allow_live)
                    .map(|state| (bytes, hash, state))
            },
        );
        drop(file);
        match outcome {
            Ok((bytes, hash, state)) => {
                if let Err(e) = fs::rename(&tmp, &path) {
                    let _ = fs::remove_file(&tmp);
                    eprintln!("  FAIL       {}: rename: {e}", t.mountpoint);
                    failed = true;
                    continue;
                }
                let res = backup::ArchiveResult {
                    mountpoint: t.mountpoint.clone(),
                    fstype: t.fstype.clone(),
                    bytes,
                    sha256: hash,
                    state: state.clone(),
                };
                println!(
                    "  {state:10} {} -> {} ({bytes} B)",
                    t.mountpoint,
                    path.display()
                );
                lines.push(res.manifest_line());
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                eprintln!("  FAIL       {}: {e}", t.mountpoint);
                failed = true;
            }
        }
    }

    // A partial backup must NOT leave a gate-passable MANIFEST.txt: the write
    // gates only look for a `/` ok line, so a manifest from a run where another
    // filesystem failed would still unlock device writes. On failure, remove any
    // stale MANIFEST.txt and write MANIFEST.incomplete.txt instead.
    let manifest = if failed {
        let stale = out_dir.join("MANIFEST.txt");
        if stale.exists() {
            let _ = fs::remove_file(&stale);
        }
        out_dir.join("MANIFEST.incomplete.txt")
    } else {
        out_dir.join("MANIFEST.txt")
    };
    let body = format!(
        "# orx backup {}{}\n# <mountpoint> <fstype> size=<bytes> sha256=<hex> <state>\n{}\n",
        ip,
        if failed {
            " (INCOMPLETE: a target failed)"
        } else {
            ""
        },
        lines.join("\n")
    );
    match open_tmp(&manifest) {
        Ok((mut f, tmp)) => {
            let w = f.write_all(body.as_bytes());
            drop(f);
            if let Err(e) = w.and_then(|()| fs::rename(&tmp, &manifest)) {
                let _ = fs::remove_file(&tmp);
                eprintln!("error: writing {}: {e}", manifest.display());
                return ExitCode::from(2);
            }
        }
        Err(e) => {
            eprintln!("error: cannot write {}: {e}", manifest.display());
            return ExitCode::from(2);
        }
    }
    println!("manifest: {}", manifest.display());
    if failed {
        eprintln!("backup INCOMPLETE: a target failed; no gate-passable MANIFEST.txt written");
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

/// Create a fresh 0600 temp file beside `final_path` with `O_EXCL` (so it never
/// follows or clobbers a pre-existing path, e.g. a planted symlink). The caller
/// writes to it and renames it over `final_path`; `rename` replaces the target
/// (symlink included) atomically, so device data is never written through a link.
fn open_tmp(final_path: &Path) -> std::io::Result<(fs::File, std::path::PathBuf)> {
    let name = final_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("out");
    let tmp = final_path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    Ok((f, tmp))
}

/// `orx verify`: re-check a backup directory against its MANIFEST.txt.
fn cmd_verify(dir: &Path) -> ExitCode {
    let manifest = dir.join("MANIFEST.txt");
    // Hardened read: rejects a symlink/non-regular manifest and caps the size.
    let text = match verify::read_manifest_text(&manifest) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    // A manifest that does not parse is itself a failed-closed integrity signal.
    let entries = match verify::parse_manifest(&text) {
        Ok(e) if !e.is_empty() => e,
        Ok(_) => {
            eprintln!("error: {} has no filesystem entries", manifest.display());
            return ExitCode::from(2);
        }
        Err(e) => {
            eprintln!("error: {} is malformed: {e}", manifest.display());
            return ExitCode::from(2);
        }
    };
    // Hash every archive once, then share the single gate policy (no re-hash).
    let verdicts = verify::verify_all(dir, &entries);
    let mut bad = false;
    for (e, v) in entries.iter().zip(&verdicts) {
        let state_ok = e.state == "ok" || e.state == "ok-live";
        // An entry passes only if its archive verifies AND its recorded state is
        // ok/ok-live: a `failed`/`ABORT` entry is never a backup, even if a stale
        // archive still hashes.
        if !v.is_ok() || !state_ok {
            bad = true;
        }
        let note = if state_ok {
            ""
        } else {
            "  <-- state not ok/ok-live"
        };
        println!(
            "  {:14} {} [{}]{}",
            v.describe(),
            e.mountpoint,
            e.state,
            note
        );
    }
    let gate = verify::gate_from_verdicts(&entries, &verdicts);
    match (&gate, bad) {
        (Ok(()), false) => println!("gate: all archives verified -- device writes may proceed"),
        // The rootfs gate can pass while a non-root archive failed; say so plainly
        // rather than printing "may proceed" next to a non-zero exit.
        (Ok(()), true) => println!(
            "gate: rootfs gate satisfied, but some archives failed above -- NOT a complete backup"
        ),
        (Err(why), _) => println!("gate: NOT satisfied -- {why}"),
    }
    if bad || gate.is_err() {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

/// Strip control characters from an untrusted device string before printing it.
fn san_device(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(200).collect()
}

/// `orx alert`: inspect / exercise the daemon's built-in ntfy alerting.
fn cmd_alert(ip: &str, sub: &str) -> ExitCode {
    let timeout = Duration::from_secs(10);
    match sub {
        "status" => match alert::status(ip, timeout) {
            Ok(s) => {
                match &s.ntfy_url {
                    Some(u) => println!("ntfy_url: {}", san_device(u)),
                    None => println!(
                        "ntfy_url: (not set) -- no alerts will be delivered until one is configured"
                    ),
                }
                let types = if s.enabled.is_empty() {
                    "(none)".to_string()
                } else {
                    s.enabled
                        .iter()
                        .map(|e| san_device(e))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                println!("enabled notifications: {types}");
                println!(
                    "The daemon alerts on analyzer detections (Warning) and LowBattery when an \
                     ntfy_url is set. Set one in the Rayhunter web UI, then `orx alert test`."
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::from(1)
            }
        },
        "test" => match alert::test(ip, timeout) {
            Ok(()) => {
                println!("test notification sent to the configured ntfy_url");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::from(1)
            }
        },
        other => usage_err(&format!(
            "unknown alert subcommand {other:?} (use status|test|set)"
        )),
    }
}

/// `orx alert set`: write (or clear) the daemon's `ntfy_url`. Dry-run (preview
/// only) unless `--apply`, since the write restarts the daemon. On `--apply` the
/// prior config is snapshotted into `backup_dir` (the undo) before the write.
fn cmd_alert_set(
    ip: &str,
    target: alert::NtfyTarget,
    apply: bool,
    backup_dir: &std::path::Path,
) -> ExitCode {
    let timeout = Duration::from_secs(10);
    match alert::set(ip, target, apply, backup_dir, timeout) {
        Ok(o) => {
            let was = match &o.previous {
                Some(u) => san_device(u),
                None => "(not set)".to_string(),
            };
            let now = match &o.applied {
                Some(u) => san_device(u),
                None => "(cleared -- no alerts will be delivered)".to_string(),
            };
            if o.wifi_client_active {
                println!(
                    "note: Wi-Fi client mode is active on the device. The daemon re-applies \
                     wpa_sta.conf when it restarts; this write does not change the stored Wi-Fi \
                     password, but confirm the device stays connected afterward."
                );
            }
            if o.written {
                println!("ntfy_url: {was} -> {now}");
                if let Some(bp) = &o.backup_path {
                    match &o.backup_sha256 {
                        Some(sha) => {
                            println!(
                                "prior config saved to {} (sha256 {sha}; the undo)",
                                bp.display()
                            )
                        }
                        None => println!("prior config saved to {} (the undo)", bp.display()),
                    }
                }
                println!(
                    "applied (the daemon is restarting). Run `orx alert status` in a few seconds \
                     to confirm, then `orx alert test` to send a test notification."
                );
            } else {
                println!("would set ntfy_url: {was} -> {now}");
                println!(
                    "this POSTs /api/config and RESTARTS the daemon (briefly interrupting the \
                     active recording); the prior config is saved to {} first. Re-run with \
                     --apply to perform the change.",
                    backup_dir.display()
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

/// `orx rescue`: read-only diagnostic over the `:24` shell (free space + stored
/// recordings) for when the `:8080` API is down. Deletion is a follow-up
/// (T-OR-041b); the manual recovery steps are printed and in INSTALL.md.
fn cmd_rescue(ip: &str) -> ExitCode {
    let addr = match probe::socket(ip, 24) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    let mut shell = transport::TcpShell::new(addr, Duration::from_secs(120));
    match rescue::plan(&mut shell) {
        Ok(p) => {
            println!(
                "{} free on {}",
                human_kib(p.available_kb),
                rescue::DATA_MOUNT
            );
            println!(
                "{} recording(s) in {} ({} bytes), oldest first:",
                p.recordings.len(),
                p.store,
                p.total_bytes()
            );
            for r in &p.recordings {
                println!("  {} ({} bytes)", r.name, r.bytes);
            }
            println!(
                "To free space: prefer `orx purge` over :8080 when the daemon is reachable. Only \
                 if the API is down, follow the manual stop -> delete oldest -> restart -> close-:24 \
                 procedure in docs/INSTALL.md section 9 (stopping the daemon FIRST)."
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!(
                "error: {e}\n(the :24 root shell must be open; see docs/INSTALL.md section 5)"
            );
            ExitCode::from(1)
        }
    }
}

/// Format kibibytes as a short human string (device `df -k` is in KiB).
fn human_kib(kb: u64) -> String {
    if kb >= 1024 * 1024 {
        format!("{:.1}G", kb as f64 / (1024.0 * 1024.0))
    } else if kb >= 1024 {
        format!("{:.1}M", kb as f64 / 1024.0)
    } else {
        format!("{kb}K")
    }
}

/// `orx purge`: delete completed recordings from the device. `gate` is `None`
/// for a dry run, or `Some(_)` to actually delete under that safety gate.
fn cmd_purge(ip: &str, gate: Option<purge::PurgeGate>) -> ExitCode {
    let timeout = Duration::from_secs(30);
    let Some(gate) = gate else {
        return match purge::dry_run(ip, timeout) {
            Ok(plan) => {
                if plan.completed.is_empty() {
                    println!("purge (dry run): no completed recordings to delete");
                } else {
                    println!(
                        "purge (dry run): {} completed recording(s) would be deleted:",
                        plan.completed.len()
                    );
                    for (name, _size) in &plan.completed {
                        println!("  {name}");
                    }
                }
                if let Some(active) = &plan.active {
                    println!("  (active recording {active} is kept)");
                }
                println!(
                    "These captures hold real identifiers. Pull them with \
                     `orx pull-logs --to <dir>`, then delete with \
                     `orx purge --apply --pulled <dir>` (verified copies only), or \
                     `orx purge --apply --force` to delete without keeping a copy."
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::from(1)
            }
        };
    };
    match purge::apply(ip, &gate, timeout) {
        Ok(o) => {
            println!(
                "purge: {} deleted, {} skipped, {} failed",
                o.deleted, o.skipped, o.failed
            );
            if o.failed > 0 {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

/// `orx status`: a concise live snapshot from the daemon API.
fn cmd_status(ip: &str) -> ExitCode {
    match status::status(ip, Duration::from_secs(10)) {
        Ok(lines) => {
            for l in &lines {
                println!("{l}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

/// `orx check`: read-only device health report (daemon + ports).
fn cmd_check(ip: &str) -> ExitCode {
    match check::check(ip, Duration::from_secs(10)) {
        Ok(report) => {
            for (level, msg) in &report.items {
                println!("{} {msg}", level.tag());
            }
            if report.healthy() {
                println!("check: device healthy");
                ExitCode::SUCCESS
            } else {
                eprintln!("check: one or more failures");
                ExitCode::from(1)
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

/// `orx pull-logs`: download the device's recordings to a host directory.
fn cmd_pull_logs(ip: &str, to: &Path) -> ExitCode {
    match pull::pull_logs(ip, to, Duration::from_secs(600)) {
        Ok(o) => {
            println!(
                "pull-logs: {} pulled, {} skipped, {} bytes -> {}",
                o.pulled,
                o.skipped,
                o.bytes,
                to.display()
            );
            // T-OR-089: refresh the local archive index from the files now on
            // disk. A failure here must not mask a successful pull (the captures
            // are safely downloaded) -- report it and still exit success.
            match archive::update(to) {
                Ok(entries) => {
                    let alerts: u32 = entries.iter().map(|e| e.alerts.total()).sum();
                    println!(
                        "archive-index: {} recording(s), {} alert(s) -> {}",
                        entries.len(),
                        alerts,
                        to.join("archive-index.json").display()
                    );
                }
                Err(e) => eprintln!("warning: archive index not updated: {e}"),
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

/// `orx reanalyze`: re-run the patched `rayhunter-check` over a pulled archive
/// and refresh its index (T-OR-090). Local-only; no device contact.
fn cmd_reanalyze(dir: &Path, check_bin: Option<&Path>) -> ExitCode {
    let bin = match reanalyze::resolve_check_bin(check_bin) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    };
    match reanalyze::reanalyze(dir, &bin) {
        Ok(o) => {
            println!(
                "reanalyze: {} recording(s) re-analyzed with {}; \
                 index now {} recording(s), {} alert(s)",
                o.analyzed,
                bin.display(),
                o.index_entries,
                o.total_alerts
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

/// Redact an unexpected CLI argument before echoing it: a token that contains a
/// digit or an `=` may carry a subscriber identifier (e.g. `--imsi=310410...`),
/// so it is reduced to its flag-name prefix / a length note rather than printed.
fn redact_arg(s: &str) -> String {
    // Keep the flag-name prefix of `--flag=value` ONLY when it is clearly an
    // option name (starts with `-`, no digits); otherwise the prefix itself might
    // be an identifier (e.g. `310410123456789=x`), so redact the whole token.
    if let Some((flag, _)) = s.split_once('=') {
        if flag.starts_with('-') && !flag.bytes().any(|b| b.is_ascii_digit()) {
            return format!("{flag}=(redacted)");
        }
        return format!("(redacted, {} chars)", s.chars().count());
    }
    if s.bytes().any(|b| b.is_ascii_digit()) {
        return format!("(redacted, {} chars)", s.chars().count());
    }
    format!("{s:?}")
}

/// Read identifiers from a file so they need not appear on argv (which leaks via
/// `/proc/<pid>/cmdline` and shell history). One per line: `<label> <value>`
/// where label is imsi|imei|imeisv|iccid|tmsi|id; blank lines and `#` comments
/// are ignored. Never echoes a value on error.
fn read_ids_file(path: &Path) -> Result<Vec<(String, String)>, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut ids = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let toks: Vec<&str> = line.split_whitespace().collect();
        // Exactly two tokens: a stray third token (second value, inline comment)
        // must fail, not be silently dropped (fail-open on malformed input).
        let ok = toks.len() == 2
            && matches!(
                toks[0],
                "imsi" | "imei" | "imeisv" | "iccid" | "tmsi" | "id"
            );
        if !ok {
            return Err(format!(
                "{}:{}: expected exactly `<label> <value>`, label imsi|imei|imeisv|iccid|tmsi|id",
                path.display(),
                n + 1
            ));
        }
        ids.push((toks[0].to_string(), toks[1].to_string()));
    }
    Ok(ids)
}

/// `orx bundle`: build a sanitized share bundle from a pulled archive
/// (T-OR-092). Local-only.
fn cmd_bundle(
    archive_dir: &Path,
    out_dir: &Path,
    ids: &[(String, String)],
    allow_ota: bool,
) -> ExitCode {
    if allow_ota {
        eprintln!(
            "warning: --allow-ota: this bundle is BEST-EFFORT, not guaranteed sanitized. \
             Cellular OTA (RRC/NAS) frames can carry identifiers in encodings the byte scrub \
             cannot see. REVIEW every file by hand before any public submission."
        );
    }
    match bundle::build_bundle(archive_dir, out_dir, ids, allow_ota) {
        Ok(o) => {
            println!(
                "bundle: {} recording(s) sanitized ({} replacement(s)), {} file(s), {} alert(s) -> {}",
                o.recordings,
                o.replacements,
                o.files,
                o.total_alerts,
                out_dir.display()
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

/// `orx scrub`: remove subscriber identifiers from a QMDL for sharing
/// (T-OR-091). Local-only.
fn cmd_scrub(input: &Path, output: &Path, ids: &[(String, String)], report: &Path) -> ExitCode {
    match scrub::scrub_file(input, output, ids, report) {
        Ok(o) => {
            println!(
                "scrub: {} replacement(s) across {} byte(s) -> {} (report: {})",
                o.total_replacements(),
                o.bytes,
                output.display(),
                report.display()
            );
            for (label, count) in &o.counts {
                if *count > 0 {
                    println!("  {label}: {count}");
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

/// Print a usage error and return exit code 2.
fn usage_err(msg: &str) -> ExitCode {
    eprintln!("error: {msg}\n\n{USAGE}");
    ExitCode::from(2)
}

/// Inputs for `orx install`, grouped so the command signature stays small.
struct InstallOpts<'a> {
    backup: &'a Path,
    dist: &'a Path,
    daemon: &'a Path,
    config: &'a Path,
    ip: &'a str,
    apply: bool,
    allow_unstripped: bool,
    allow_unverified: bool,
}

/// `orx install`: deploy our firmware build to the device (dry-run unless --apply).
fn cmd_install(o: &InstallOpts) -> ExitCode {
    let InstallOpts {
        backup,
        dist,
        daemon,
        config,
        ip,
        apply,
        allow_unstripped,
        allow_unverified,
    } = *o;
    let init = dist.join("scripts/rayhunter_daemon");
    let misc = dist.join("scripts/misc-daemon");
    let steps = match install::install_plan(daemon, &init, &misc, config) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    // Guard against pushing the wrong local artifact, checking the EXACT bytes
    // the plan will push (read once by install_plan -- no re-read, no TOCTOU).
    // SHA256SUMS beside the daemon catches a corrupted/swapped file; the
    // unstripped check catches the ~16 MB devel build staged where the ~6 MB
    // firmware release was meant. Both are install refusals (exit 1).
    let Some(daemon_bytes) = install::plan_daemon_bytes(&steps) else {
        eprintln!("error: internal: install plan has no daemon payload");
        return ExitCode::from(2);
    };
    match install::verify_daemon_against_sums(daemon, daemon_bytes) {
        Ok(true) => println!("daemon verified against SHA256SUMS."),
        Ok(false) if allow_unverified => eprintln!(
            "warning: no SHA256SUMS beside {} -- installing unverified (--allow-unverified)",
            daemon.display()
        ),
        Ok(false) => {
            eprintln!(
                "error: no SHA256SUMS beside {} -- cannot verify the daemon's integrity.\n       \
                 Build it with `scripts/build.sh firmware` (which writes SHA256SUMS), or pass\n       \
                 --allow-unverified to install it anyway.",
                daemon.display()
            );
            return ExitCode::from(1);
        }
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    }
    match install::daemon_is_unstripped(daemon_bytes) {
        Ok(true) if !allow_unstripped => {
            eprintln!(
                "error: {} is unstripped -- this looks like the devel build, not the firmware\n       \
                 release. Build it with `scripts/build.sh firmware`, or pass --allow-unstripped to\n       \
                 install it deliberately.",
                daemon.display()
            );
            return ExitCode::from(1);
        }
        Ok(true) => {
            eprintln!("warning: installing an unstripped (devel) daemon (--allow-unstripped).")
        }
        Ok(false) => {}
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    }
    // Refuse to install unless the backup can roll the install BACK: gate first,
    // then confirm it holds an unhooked stock misc-daemon (`orx uninstall`'s
    // restore source). A backup taken after an earlier install would pass the
    // gate but leave no clean rollback -- fail closed here, before any write.
    if let Err(e) = verify::gate(backup) {
        eprintln!("error: backup gate not satisfied, refusing to install: {e}");
        return ExitCode::from(1);
    }
    if let Err(e) = install::stock_misc_daemon(backup) {
        eprintln!(
            "error: backup has no stock misc-daemon to roll back to, refusing to install: {e}"
        );
        return ExitCode::from(1);
    }
    run_plan(&steps, backup, ip, apply, "install")
}

/// `orx uninstall`: reverse the install (restore stock misc-daemon, remove our
/// files), dry-run unless --apply.
fn cmd_uninstall(backup: &Path, ip: &str, apply: bool) -> ExitCode {
    // Gate FIRST, before touching root.tar: a tampered/corrupt archive must be
    // refused by the backup gate, not handed to `tar`. (execute re-checks the
    // gate; the extra rootfs hash on this rare op is acceptable.)
    if let Err(e) = verify::gate(backup) {
        eprintln!("error: backup gate not satisfied, refusing to uninstall: {e}");
        return ExitCode::from(1);
    }
    // The true stock misc-daemon comes from the (now verified) backup, not the
    // device (which may carry the hooked script).
    let stock = match install::stock_misc_daemon(backup) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1); // same as cmd_install: a refusal, not a usage error
        }
    };
    run_plan(
        &install::uninstall_plan(stock),
        backup,
        ip,
        apply,
        "uninstall",
    )
}

fn run_plan(steps: &[install::Step], backup: &Path, ip: &str, apply: bool, what: &str) -> ExitCode {
    let addr = match probe::socket(ip, 24) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    let mut shell = transport::TcpShell::new(addr, Duration::from_secs(600));
    if apply {
        println!("APPLYING {what} (device will be written to and rebooted):");
    } else {
        println!("DRY RUN of {what} (pass --apply to execute); the backup gate is still checked:");
    }
    match install::execute(&mut shell, steps, || verify::gate(backup), apply) {
        Ok(()) => {
            if apply {
                println!("{what} applied.");
            } else {
                println!("(dry run complete; backup gate satisfied)");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

/// Escape a string for embedding in the compact JSON `--json` output.
fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn opt_json(v: Option<&str>) -> String {
    v.map_or_else(|| "null".to_string(), |s| format!("\"{}\"", json_escape(s)))
}

/// A device-reported version is trusted only if it is a plain version token:
/// 1-64 chars of `[0-9A-Za-z.+-]`. Anything else (control chars, escape
/// sequences, overlong input) is dropped rather than printed.
fn sane_version(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 64
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-'))
}

/// `orx harden`: assess (read-only) and optionally remediate (`--apply`) the
/// stock-firmware security exposure an install can leave behind, over the `:24`
/// root shell. Prints a `[ok]/[warn]/[fail]` report. Fails closed: exits
/// non-zero unless EVERY item is confirmed `[ok]` (a `[warn]` means a probe
/// could not confirm the item safe, which is not success for a security tool).
/// `--apply` writes to the device and so requires `--backup-dir`, into which the
/// pre-remediation state is snapshotted as the undo record before any change.
fn cmd_harden(ip: &str, apply: bool, backup_dir: Option<&Path>) -> ExitCode {
    let addr = match probe::socket(ip, 24) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    let mut shell = transport::TcpShell::new(addr, Duration::from_secs(120));

    // Exit non-zero unless every item is Ok (fail closed on Warn and Fail).
    let all_ok = |r: &[(check::Level, String)]| r.iter().all(|(l, _)| *l == check::Level::Ok);

    let report = harden::assess(&mut shell);
    for (lvl, msg) in &report {
        println!("{} {msg}", lvl.tag());
    }

    if apply {
        let backup_dir = match backup_dir {
            Some(d) => d,
            None => {
                eprintln!(
                    "error: `orx harden --apply` writes to the device and requires \
                     --backup-dir <dir> pointing at a verified device backup"
                );
                return ExitCode::from(2);
            }
        };
        // Verified-backup gate: the same check `orx install` uses. `--backup-dir`
        // must contain a checksummed backup whose rootfs archive verifies; any
        // writable directory is NOT sufficient. Fail closed before any write.
        if let Err(e) = verify::gate(backup_dir) {
            eprintln!(
                "error: --apply requires a verified device backup in {} \
                 (run `orx backup {}` first): {e}",
                backup_dir.display(),
                ip
            );
            return ExitCode::from(1);
        }
        // Capture the pre-remediation state as the undo record. Fail closed: if
        // the device cannot be read, abort rather than write an unusable record
        // and then mutate the device anyway.
        // Capture the pre-state for the undo record. The command exits 0 for BOTH
        // a present file (`ls -ld`) and a confirmed-absent one (so an absent
        // rootshell -- normal on network/already-clean installs -- is NOT treated
        // as an error); only a genuine tooling failure gives a non-zero exit, on
        // which we fail closed and abort before any write.
        let pre_cmd = "if [ -e /bin/rootshell ] || [ -L /bin/rootshell ]; then \
                       ls -ld /bin/rootshell 2>&1; else echo '(/bin/rootshell absent)'; fi";
        let pre = match shell.run(pre_cmd) {
            Ok(r) if r.status == 0 => r.output,
            Ok(r) => {
                eprintln!(
                    "error: cannot capture pre-remediation state (exit {}: {}); aborting before any write",
                    r.status,
                    r.output.trim()
                );
                return ExitCode::from(2);
            }
            Err(e) => {
                eprintln!(
                    "error: cannot capture pre-remediation state (aborting before any write): {e}"
                );
                return ExitCode::from(2);
            }
        };
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let snap = backup_dir.join(format!("harden-before-{ts}.txt"));
        let undo = format!(
            "orx harden --apply undo record ({ts})\n\
             pre-remediation `ls -ld /bin/rootshell`:\n{pre}\n\
             if the setuid bit was cleared, restore it over the :24 shell: chmod u+s /bin/rootshell\n"
        );
        if let Err(e) = fs::write(&snap, undo) {
            eprintln!(
                "error: cannot write undo snapshot to {}: {e}",
                snap.display()
            );
            return ExitCode::from(2);
        }
        println!("\nundo snapshot: {}", snap.display());

        println!("--- applying removal path (writes to the device) ---");
        let remediation = harden::remediate(&mut shell);
        for (lvl, msg) in &remediation {
            println!("{} {msg}", lvl.tag());
        }

        println!("\n--- re-assess ---");
        let after = harden::assess(&mut shell);
        for (lvl, msg) in &after {
            println!("{} {msg}", lvl.tag());
        }
        // Exit non-zero if remediation itself reported a failure OR the re-assess
        // is not fully clean. A printed `[fail]` from remediation must not be
        // swallowed just because the re-assess happens to see a benign state.
        return if all_ok(&remediation) && all_ok(&after) {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        };
    }

    if all_ok(&report) {
        ExitCode::SUCCESS
    } else {
        println!(
            "\n(not all checks confirmed clean; see docs/SECURITY-MODEL.md and \
             docs/STOCK-HARDENING.md. Re-run with --apply --backup-dir <dir> to clear a \
             setuid rootshell)"
        );
        ExitCode::from(1)
    }
}

fn doctor(ip: &str, json: bool) -> ExitCode {
    let (stock, rh) = match (
        probe::socket(ip, probe::STOCK_UI_PORT),
        probe::socket(ip, probe::RAYHUNTER_PORT),
    ) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };

    let devices = match usb::scan(Path::new("/sys/bus/usb/devices")) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("error: cannot read /sys/bus/usb/devices: {e}");
            return ExitCode::from(2);
        }
    };

    let t = Duration::from_secs(2);
    let stock_up = probe::tcp_open(stock, t);
    let rh_up = probe::tcp_open(rh, t);
    // Read the running Rayhunter version only when the port answers; a failure
    // (version None) is informational, never an error.
    let rh_version = if rh_up {
        probe::http_get(rh, "/api/system-stats", t)
            .ok()
            .and_then(|b| probe::json_str_field(&b, "rayhunter_version"))
            // The version is attacker-influenceable (a compromised daemon or a
            // MITM on the local link), so reject anything that is not a plain
            // version token before it reaches a terminal or JSON output.
            .filter(|v| sane_version(v))
    } else {
        None
    };

    if json {
        let devs: Vec<String> = devices
            .iter()
            .map(|d| {
                format!(
                    "{{\"sysfs\":\"{}\",\"vid\":\"{:04x}\",\"pid\":\"{:04x}\",\"product\":{},\"serial\":{},\"mode\":\"{}\"}}",
                    json_escape(&d.sysfs_name),
                    d.vid,
                    d.pid,
                    opt_json(d.product.as_deref()),
                    opt_json(d.serial.as_deref()),
                    json_escape(&d.mode.describe()),
                )
            })
            .collect();
        println!(
            "{{\"usb\":[{}],\"stock_ui\":{{\"addr\":\"{stock}\",\"reachable\":{stock_up}}},\"rayhunter\":{{\"addr\":\"{rh}\",\"reachable\":{rh_up},\"version\":{}}}}}",
            devs.join(","),
            opt_json(rh_version.as_deref()),
        );
    } else {
        if devices.is_empty() {
            println!("usb:        no Qualcomm (05c6) device found");
        }
        for d in &devices {
            println!(
                "usb:        {} {:04x}:{:04x} {} serial={} mode={}",
                d.sysfs_name,
                d.vid,
                d.pid,
                // `product` is the model only; the serial is printed once, in its own field.
                d.product.as_deref().unwrap_or("?"),
                d.serial.as_deref().unwrap_or("?"),
                d.mode.describe()
            );
        }
        println!(
            "stock ui:   {stock} {}",
            if stock_up { "reachable" } else { "unreachable" }
        );
        let rh_state = match (rh_up, rh_version.as_deref()) {
            (true, Some(v)) => format!("reachable (Rayhunter {v})"),
            (true, None) => "reachable".to_string(),
            (false, _) => "not running / not installed".to_string(),
        };
        println!("rayhunter:  {rh} {rh_state}");
        // OTA posture (T-OR-086). doctor has no device shell, so it reports the
        // model, not the live block state: the carrier updater has no persistent
        // daemon -- an update check is driven by the stock UI's FotaGetVersionInfo
        // call, so opening the stock UI in a browser asks the device to check for
        // an update. The T-OR-018 block renames oma_dm/dmclient/mdm-daemon to
        // .orx-disabled; confirm that live with `orx harden` over the :24 shell.
        println!(
            "ota:        web-UI-driven (no update daemon); do not open the stock UI until blocked. \
             Verify the T-OR-018 block with `orx harden`"
        );
    }

    if devices.is_empty() && !stock_up && !rh_up {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

/// An env var, treated as unset when absent OR empty.
fn env_nonempty(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.is_empty())
}

/// Resolve the daemon API credential from the environment (never argv, so the
/// password stays out of the process argument list). The username defaults to
/// "admin" (`ORX_API_USER` overrides; an explicit empty value is kept). The
/// password comes from the first line of the file named by
/// `ORX_API_PASSWORD_FILE` (preferred -- an inline `ORX_API_PASSWORD=...` can
/// enter shell history, and an env var is readable via /proc), else from
/// `ORX_API_PASSWORD`.
///
/// Returns the ready-to-send `Authorization` header value, `Ok(None)` when no
/// credential is configured (matching the daemon's default-unauthenticated
/// behavior), or `Err` when a credential was explicitly requested but is
/// unusable -- an unreadable/empty/oversized `ORX_API_PASSWORD_FILE`, or a
/// username containing `:`. The caller fails closed on `Err` rather than
/// silently proceeding unauthenticated against an auth-enabled daemon.
fn resolve_api_auth() -> Result<Option<String>, String> {
    // Default to "admin" only when ORX_API_USER is ABSENT; preserve an
    // explicitly-set empty username (the daemon allows "").
    let user = std::env::var("ORX_API_USER").unwrap_or_else(|_| "admin".to_string());
    if user.contains(':') {
        return Err(
            "ORX_API_USER must not contain ':' (RFC 7617 forbids it in the Basic-Auth userid)"
                .to_string(),
        );
    }

    // Use the OS string for the path so a non-UTF-8 path is honored rather than
    // silently dropped (which would fall back to unauthenticated). A
    // present-but-empty value means unset.
    let password: Option<String> = match std::env::var_os("ORX_API_PASSWORD_FILE") {
        Some(p) if !p.is_empty() => Some(read_password_file(Path::new(&p))?),
        _ => env_nonempty("ORX_API_PASSWORD").filter(|p| !p.trim().is_empty()),
    };

    Ok(password.map(|p| pull::basic_auth_value(&user, &p)))
}

/// Read a password from the first line of `path`, failing closed. Only a
/// regular file is accepted -- a FIFO/device is rejected before `open`, so a
/// reader can never block waiting for a writer. The read is also byte-bounded,
/// and a group/other-readable file draws a warning (the docs say mode 0600).
fn read_password_file(path: &Path) -> Result<String, String> {
    use std::io::Read;
    const MAX: u64 = 4096;
    // Stat first (does not block on a FIFO) and refuse anything but a regular
    // file, so `File::open` below can't hang on a writer-less pipe/device.
    let md = fs::metadata(path).map_err(|e| format!("ORX_API_PASSWORD_FILE {path:?}: {e}"))?;
    if !md.is_file() {
        return Err(format!(
            "ORX_API_PASSWORD_FILE {path:?} is not a regular file"
        ));
    }
    let file = fs::File::open(path).map_err(|e| format!("ORX_API_PASSWORD_FILE {path:?}: {e}"))?;
    // Re-check the OPEN handle (fstat), not just the earlier path lookup, so a
    // file swapped for a non-regular one between the stat and the open is still
    // rejected (TOCTOU). (A swap to a writer-less FIFO could still block the
    // open itself, but that requires write access to the secret's directory,
    // which already defeats the secret; a full O_NONBLOCK fix would need a
    // platform dep this zero-dependency crate avoids.)
    let opened = file
        .metadata()
        .map_err(|e| format!("ORX_API_PASSWORD_FILE {path:?}: {e}"))?;
    if !opened.is_file() {
        return Err(format!(
            "ORX_API_PASSWORD_FILE {path:?} is not a regular file"
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if opened.permissions().mode() & 0o077 != 0 {
            eprintln!(
                "warning: ORX_API_PASSWORD_FILE {path:?} is group/other-accessible; \
                 restrict it with `chmod 600`"
            );
        }
    }
    let mut buf = String::new();
    file.take(MAX + 1)
        .read_to_string(&mut buf)
        .map_err(|e| format!("ORX_API_PASSWORD_FILE {path:?}: {e}"))?;
    if buf.len() as u64 > MAX {
        return Err(format!(
            "ORX_API_PASSWORD_FILE {path:?} is larger than {MAX} bytes; expected a single-line password"
        ));
    }
    match buf.lines().next() {
        Some(line) if !line.trim().is_empty() => Ok(line.to_string()),
        _ => Err(format!(
            "ORX_API_PASSWORD_FILE {path:?} has no password on its first line"
        )),
    }
}

/// Commands that talk to the daemon's HTTP API and therefore need the API
/// credential resolved. Local-only commands (verify, backup, --help, ...) must
/// not read the secret file or print its errors.
fn command_contacts_daemon(subcommand: Option<&str>) -> bool {
    matches!(
        subcommand,
        Some("doctor" | "pull-logs" | "check" | "status" | "alert" | "purge")
    )
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let subcommand = args.first().map(String::as_str);
    // Install the API credential (if configured) before any command talks to
    // the daemon -- but only for those commands, so a secret file is never read
    // (nor its errors surfaced) for --help/--version/verify/backup/etc. Fail
    // closed if a credential was explicitly requested but is unusable.
    if command_contacts_daemon(subcommand) {
        match resolve_api_auth() {
            Ok(auth) => pull::set_api_auth(auth),
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::from(2);
            }
        }
    }
    match subcommand {
        Some("doctor") => {
            let mut ip = probe::DEFAULT_DEVICE_IP.to_string();
            let mut json = false;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--json" => json = true,
                    "--ip" => match rest.next() {
                        Some(v) => ip = v.clone(),
                        None => {
                            eprintln!("error: --ip needs a value\n\n{USAGE}");
                            return ExitCode::from(2);
                        }
                    },
                    other => {
                        eprintln!("error: unexpected argument {other:?}\n\n{USAGE}");
                        return ExitCode::from(2);
                    }
                }
            }
            doctor(&ip, json)
        }
        Some("backup") => {
            let mut ip = probe::DEFAULT_DEVICE_IP.to_string();
            let mut out: Option<String> = None;
            let mut allow_live = false;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--allow-live" => allow_live = true,
                    "--ip" => match rest.next() {
                        Some(v) => ip = v.clone(),
                        None => {
                            eprintln!("error: --ip needs a value\n\n{USAGE}");
                            return ExitCode::from(2);
                        }
                    },
                    "--out" => match rest.next() {
                        Some(v) => out = Some(v.clone()),
                        None => {
                            eprintln!("error: --out needs a value\n\n{USAGE}");
                            return ExitCode::from(2);
                        }
                    },
                    other => {
                        eprintln!("error: unexpected argument {other:?}\n\n{USAGE}");
                        return ExitCode::from(2);
                    }
                }
            }
            match out {
                Some(dir) => cmd_backup(&ip, Path::new(&dir), allow_live),
                None => {
                    eprintln!("error: backup needs --out <dir>\n\n{USAGE}");
                    ExitCode::from(2)
                }
            }
        }
        Some("verify") => {
            let mut dir: Option<String> = None;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--dir" => match rest.next() {
                        Some(v) if dir.is_some() => {
                            let _ = v;
                            eprintln!("error: --dir given more than once\n\n{USAGE}");
                            return ExitCode::from(2);
                        }
                        Some(v) if v.is_empty() => {
                            eprintln!("error: --dir value is empty\n\n{USAGE}");
                            return ExitCode::from(2);
                        }
                        Some(v) => dir = Some(v.clone()),
                        None => {
                            eprintln!("error: --dir needs a value\n\n{USAGE}");
                            return ExitCode::from(2);
                        }
                    },
                    other => {
                        eprintln!("error: unexpected argument {other:?}\n\n{USAGE}");
                        return ExitCode::from(2);
                    }
                }
            }
            match dir {
                Some(d) => cmd_verify(Path::new(&d)),
                None => {
                    eprintln!("error: verify needs --dir <dir>\n\n{USAGE}");
                    ExitCode::from(2)
                }
            }
        }
        Some("alert") => {
            let mut ip = probe::DEFAULT_DEVICE_IP.to_string();
            let mut sub: Option<String> = None;
            let mut ntfy_url: Option<String> = None;
            let mut clear = false;
            let mut apply = false;
            let mut backup_dir: Option<String> = None;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--ip" => match rest.next() {
                        Some(v) if !v.is_empty() => ip = v.clone(),
                        _ => return usage_err("--ip needs a value"),
                    },
                    "--ntfy-url" => match rest.next() {
                        Some(v) if !v.is_empty() => ntfy_url = Some(v.clone()),
                        _ => return usage_err("--ntfy-url needs a value"),
                    },
                    "--backup-dir" => match rest.next() {
                        Some(v) if !v.is_empty() => backup_dir = Some(v.clone()),
                        _ => return usage_err("--backup-dir needs a value"),
                    },
                    "--clear" => clear = true,
                    "--apply" => apply = true,
                    s @ ("status" | "test" | "set") if sub.is_none() => sub = Some(s.to_string()),
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            match sub.as_deref() {
                Some("status") | Some("test") => {
                    if ntfy_url.is_some() || clear || apply || backup_dir.is_some() {
                        return usage_err(
                            "--ntfy-url/--clear/--apply/--backup-dir are only valid for `alert set`",
                        );
                    }
                    cmd_alert(&ip, sub.as_deref().unwrap())
                }
                Some("set") => {
                    let target = match (ntfy_url, clear) {
                        (Some(_), true) => {
                            return usage_err("give either --ntfy-url or --clear, not both");
                        }
                        (Some(u), false) => alert::NtfyTarget::Url(u),
                        (None, true) => alert::NtfyTarget::Clear,
                        (None, false) => {
                            return usage_err("alert set needs --ntfy-url <url> or --clear");
                        }
                    };
                    let dir = backup_dir.as_deref().unwrap_or(".");
                    cmd_alert_set(&ip, target, apply, std::path::Path::new(dir))
                }
                Some(_) => unreachable!("sub is constrained to status|test|set"),
                None => usage_err("alert needs a subcommand: status, test, or set"),
            }
        }
        Some("rescue") => {
            let mut ip = probe::DEFAULT_DEVICE_IP.to_string();
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--ip" => match rest.next() {
                        Some(v) if !v.is_empty() => ip = v.clone(),
                        _ => return usage_err("--ip needs a value"),
                    },
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            cmd_rescue(&ip)
        }
        Some("purge") => {
            let mut ip = probe::DEFAULT_DEVICE_IP.to_string();
            let mut apply = false;
            let mut force = false;
            let mut pulled: Option<String> = None;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--apply" => apply = true,
                    "--force" => force = true,
                    "--pulled" => match rest.next() {
                        Some(v) if !v.is_empty() => pulled = Some(v.clone()),
                        _ => return usage_err("--pulled needs a directory"),
                    },
                    "--ip" => match rest.next() {
                        Some(v) if !v.is_empty() => ip = v.clone(),
                        _ => return usage_err("--ip needs a value"),
                    },
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            if !apply && (force || pulled.is_some()) {
                return usage_err("--force/--pulled only apply with --apply");
            }
            let gate = if apply {
                match (pulled, force) {
                    (Some(_), true) => return usage_err("pass only one of --pulled or --force"),
                    (Some(dir), false) => Some(purge::PurgeGate::VerifiedPull(dir.into())),
                    (None, true) => Some(purge::PurgeGate::Force),
                    (None, false) => {
                        return usage_err(
                            "purge --apply needs --pulled <dir> (delete only verified-pulled \
                             recordings) or --force (delete without a local copy)",
                        );
                    }
                }
            } else {
                None
            };
            cmd_purge(&ip, gate)
        }
        Some("check") => {
            let mut ip = probe::DEFAULT_DEVICE_IP.to_string();
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--ip" => match rest.next() {
                        Some(v) if !v.is_empty() => ip = v.clone(),
                        _ => return usage_err("--ip needs a value"),
                    },
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            cmd_check(&ip)
        }
        Some("harden") => {
            let mut ip = probe::DEFAULT_DEVICE_IP.to_string();
            let mut apply = false;
            let mut backup_dir: Option<String> = None;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--apply" => apply = true,
                    "--backup-dir" => match rest.next() {
                        Some(v) if !v.is_empty() => backup_dir = Some(v.clone()),
                        _ => return usage_err("--backup-dir needs a directory"),
                    },
                    "--ip" => match rest.next() {
                        Some(v) if !v.is_empty() => ip = v.clone(),
                        _ => return usage_err("--ip needs a value"),
                    },
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            if backup_dir.is_some() && !apply {
                return usage_err("--backup-dir only applies with --apply");
            }
            cmd_harden(&ip, apply, backup_dir.as_deref().map(Path::new))
        }
        Some("status") => {
            let mut ip = probe::DEFAULT_DEVICE_IP.to_string();
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--ip" => match rest.next() {
                        Some(v) if !v.is_empty() => ip = v.clone(),
                        _ => return usage_err("--ip needs a value"),
                    },
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            cmd_status(&ip)
        }
        Some("pull-logs") => {
            let mut ip = probe::DEFAULT_DEVICE_IP.to_string();
            let mut to: Option<String> = None;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--ip" => match rest.next() {
                        Some(v) if !v.is_empty() => ip = v.clone(),
                        _ => return usage_err("--ip needs a value"),
                    },
                    "--to" => match rest.next() {
                        Some(v) if !v.is_empty() => to = Some(v.clone()),
                        _ => return usage_err("--to needs a value"),
                    },
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            match to {
                Some(d) => cmd_pull_logs(&ip, Path::new(&d)),
                None => usage_err("pull-logs needs --to <dir>"),
            }
        }
        Some("reanalyze") => {
            let mut dir: Option<String> = None;
            let mut check_bin: Option<String> = None;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--dir" => match rest.next() {
                        Some(v) if !v.is_empty() => dir = Some(v.clone()),
                        _ => return usage_err("--dir needs a value"),
                    },
                    "--check-bin" => match rest.next() {
                        Some(v) if !v.is_empty() => check_bin = Some(v.clone()),
                        _ => return usage_err("--check-bin needs a value"),
                    },
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            match dir {
                Some(d) => cmd_reanalyze(Path::new(&d), check_bin.as_deref().map(Path::new)),
                None => usage_err("reanalyze needs --dir <archive>"),
            }
        }
        Some("scrub") => {
            let mut input: Option<String> = None;
            let mut output: Option<String> = None;
            let mut report: Option<String> = None;
            let mut ids: Vec<(String, String)> = Vec::new();
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                let arg = arg.as_str();
                // Identifier flags: label -> next value.
                let id_label = match arg {
                    "--imsi" => Some("imsi"),
                    "--imei" => Some("imei"),
                    "--imeisv" => Some("imeisv"),
                    "--iccid" => Some("iccid"),
                    "--tmsi" => Some("tmsi"),
                    "--id" => Some("id"),
                    _ => None,
                };
                if let Some(label) = id_label {
                    match rest.next() {
                        Some(v) if !v.is_empty() => ids.push((label.to_string(), v.clone())),
                        _ => return usage_err(&format!("{arg} needs a value")),
                    }
                    continue;
                }
                match arg {
                    "-o" | "--out" => match rest.next() {
                        Some(v) if !v.is_empty() => output = Some(v.clone()),
                        _ => return usage_err("--out needs a value"),
                    },
                    "--report" => match rest.next() {
                        Some(v) if !v.is_empty() => report = Some(v.clone()),
                        _ => return usage_err("--report needs a value"),
                    },
                    "--ids-file" => match rest.next() {
                        Some(v) if !v.is_empty() => match read_ids_file(Path::new(v)) {
                            Ok(mut f) => ids.append(&mut f),
                            Err(e) => return usage_err(&e),
                        },
                        _ => return usage_err("--ids-file needs a value"),
                    },
                    "--coarsen-gps" | "--coarsen-cells" => {
                        return usage_err(
                            "GPS/cell-ID coarsening is not implemented by scrub; it is the \
                             v2.4.0 evidence-bundle work (T-OR-145)",
                        );
                    }
                    other if input.is_none() && !other.starts_with('-') => {
                        input = Some(other.to_string())
                    }
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            match (input, output, report) {
                (Some(i), Some(o), Some(r)) => {
                    cmd_scrub(Path::new(&i), Path::new(&o), &ids, Path::new(&r))
                }
                _ => usage_err("scrub needs <input.qmdl> -o <output.qmdl> --report <file>"),
            }
        }
        Some("bundle") => {
            let mut dir: Option<String> = None;
            let mut out: Option<String> = None;
            let mut allow_ota = false;
            let mut ids: Vec<(String, String)> = Vec::new();
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                let arg = arg.as_str();
                let id_label = match arg {
                    "--imsi" => Some("imsi"),
                    "--imei" => Some("imei"),
                    "--imeisv" => Some("imeisv"),
                    "--iccid" => Some("iccid"),
                    "--tmsi" => Some("tmsi"),
                    "--id" => Some("id"),
                    _ => None,
                };
                if let Some(label) = id_label {
                    match rest.next() {
                        Some(v) if !v.is_empty() => ids.push((label.to_string(), v.clone())),
                        _ => return usage_err(&format!("{arg} needs a value")),
                    }
                    continue;
                }
                match arg {
                    "--dir" => match rest.next() {
                        Some(v) if !v.is_empty() => dir = Some(v.clone()),
                        _ => return usage_err("--dir needs a value"),
                    },
                    "--out" => match rest.next() {
                        Some(v) if !v.is_empty() => out = Some(v.clone()),
                        _ => return usage_err("--out needs a value"),
                    },
                    "--ids-file" => match rest.next() {
                        Some(v) if !v.is_empty() => match read_ids_file(Path::new(v)) {
                            Ok(mut f) => ids.append(&mut f),
                            Err(e) => return usage_err(&e),
                        },
                        _ => return usage_err("--ids-file needs a value"),
                    },
                    "--allow-ota" => allow_ota = true,
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            match (dir, out) {
                (Some(d), Some(o)) => cmd_bundle(Path::new(&d), Path::new(&o), &ids, allow_ota),
                _ => usage_err("bundle needs --dir <archive> --out <bundle-dir>"),
            }
        }
        Some(cmd @ ("install" | "uninstall")) => {
            let mut ip = probe::DEFAULT_DEVICE_IP.to_string();
            let mut backup: Option<String> = None;
            let mut dist = "build/rayhunter/dist".to_string();
            let mut daemon = "dist/rayhunter-daemon".to_string();
            let mut config = "device/config/config.orbic.toml".to_string();
            let mut apply = false;
            let mut allow_unstripped = false;
            let mut allow_unverified = false;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                let need = |o: Option<&String>| -> Result<String, ()> { o.cloned().ok_or(()) };
                match arg.as_str() {
                    "--apply" => apply = true,
                    "--allow-unstripped" if cmd == "install" => allow_unstripped = true,
                    "--allow-unverified" if cmd == "install" => allow_unverified = true,
                    "--ip" => match need(rest.next()) {
                        Ok(v) => ip = v,
                        Err(()) => return usage_err("--ip needs a value"),
                    },
                    "--dir" => match need(rest.next()) {
                        Ok(v) => backup = Some(v),
                        Err(()) => return usage_err("--dir needs a value"),
                    },
                    "--dist" if cmd == "install" => match need(rest.next()) {
                        Ok(v) => dist = v,
                        Err(()) => return usage_err("--dist needs a value"),
                    },
                    "--daemon" if cmd == "install" => match need(rest.next()) {
                        Ok(v) => daemon = v,
                        Err(()) => return usage_err("--daemon needs a value"),
                    },
                    "--config" if cmd == "install" => match need(rest.next()) {
                        Ok(v) => config = v,
                        Err(()) => return usage_err("--config needs a value"),
                    },
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            let Some(backup) = backup else {
                return usage_err(&format!("{cmd} needs --dir <backup-dir>"));
            };
            if cmd == "install" {
                cmd_install(&InstallOpts {
                    backup: Path::new(&backup),
                    dist: Path::new(&dist),
                    daemon: Path::new(&daemon),
                    config: Path::new(&config),
                    ip: &ip,
                    apply,
                    allow_unstripped,
                    allow_unverified,
                })
            } else {
                cmd_uninstall(Path::new(&backup), &ip, apply)
            }
        }
        Some("--version" | "-V") => {
            println!("orx {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("--help" | "-h") | None => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("error: unknown command {other:?}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unique temp path (std-only; orx-cli has no dev-dependencies).
    fn tmp_path(tag: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        std::env::temp_dir().join(format!(
            "orx-test-{}-{}-{}",
            tag,
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn read_password_file_returns_first_line() {
        let p = tmp_path("pw-ok");
        fs::write(&p, "s3cret\nignored second line\n").unwrap();
        assert_eq!(read_password_file(&p).unwrap(), "s3cret");
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn read_password_file_fails_closed_on_missing() {
        // The key security property: an explicitly requested but unreadable file
        // is an error, never a silent fall-through to unauthenticated.
        let p = tmp_path("pw-missing");
        assert!(read_password_file(&p).is_err());
    }

    #[test]
    fn read_password_file_rejects_empty_first_line() {
        let p = tmp_path("pw-empty");
        fs::write(&p, "\n").unwrap();
        assert!(read_password_file(&p).is_err());
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn read_password_file_rejects_oversized() {
        let p = tmp_path("pw-big");
        fs::write(&p, "x".repeat(5000)).unwrap();
        assert!(read_password_file(&p).is_err());
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn read_password_file_rejects_non_regular_file() {
        // A directory stands in for any non-regular file (FIFO, device): the
        // stat-before-open guard must reject it so `File::open` can't block.
        let p = tmp_path("pw-dir");
        fs::create_dir(&p).unwrap();
        assert!(read_password_file(&p).is_err());
        let _ = fs::remove_dir(&p);
    }
}
