use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use orx_cli::{
    alert, archive, backup, check, harden, install, probe, pull, purge, reanalyze, rescue,
    services, status, transport, usb, verify,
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
                                         Download recordings (QMDL + analysis ndjson + GPS) and
                                         the daemon's current log from :8080
    orx reanalyze --dir <dir> [--check-bin <path>] [--config <toml>]
                                         Re-score a pulled archive with the patched rayhunter-check
                                         (--config: analyzer selection from a rayhunter config.toml)
    orx check [--ip <addr>] [--shell [--sums <path>]]
                                         Read-only device health report (daemon, stats, ports);
                                         --shell also checks the installed daemon against
                                         SHA256SUMS (default dist/SHA256SUMS) and the boot hook,
                                         over the :24 shell only if it is already open
    orx status [--ip <addr>]             Live at-a-glance snapshot (recording, detectors, storage)
    orx purge [--apply (--pulled <dir> | --force)] [--ip <addr>]
                                         Delete completed recordings (dry-run unless --apply; keeps active)
    orx rescue [--ip <addr>]             Read-only diagnostic over :24 when :8080 is down (df + recordings)
    orx services [--ip <addr>]           Read-only process-footprint + /etc/init.d inventory over :24 (T-OR-151)
    orx harden [--ip <addr>] [--apply --backup-dir <dir>]   Assess (and --apply clears setuid rootshell; snapshots undo) stock-firmware exposure over :24
    orx alert status|test [--ip <addr>]  Show the daemon's ntfy alerting config / send a test notification
    orx alert set --ntfy-url <url>|--clear [--apply] [--backup-dir <dir>] [--ip <addr>]
                                         Write/clear the daemon's ntfy_url (dry-run unless --apply; restarts the
                                         daemon; snapshots the prior config to --backup-dir, default '.', first)
    orx install --dir <backup> [--dist <d>] [--daemon <f>] [--config <toml> | --reset-config]
                [--ip <addr>] [--allow-unstripped] [--allow-unverified] [--allow-unverified-hook]
                [--apply]
                                         Deploy our firmware build (dry-run unless --apply)
    orx uninstall --dir <backup> [--ip <addr>] [--apply]
                                         Reverse the install (dry-run unless --apply); removes
                                         only what install deployed
    orx cells import --dir <pull archive> [--db <dir>] [--check-bin <path>]
                                         Add a pull's cell observations to the cell database
    orx cells list [--db <dir>]          Every cell seen: first/last seen, observations, recordings
    orx cells new --recording <name> [--db <dir>]
                                         Cells a recording saw that are new (here, with a GPS track)
    orx cells known-import --from <cell_towers.csv> [--mcc <list> | --all-mccs] [--db <dir>]
                                         Load an OpenCelliD/beaconDB CSV export (uncompressed)
    orx cells recordings [--db <dir>]    Each recording's device facts at pull time (versions, capture, detectors)
    orx cells known-check [--db <dir>]   Observed cells: known, unknown, or far from their position
    orx gps import (--from <gpx|json> | --dir <pull archive>) [--db <dir>]
                                         Add a GPX track, Google location history or a pull's
                                         device GPS files (--dir) to the track
    orx map --out <file.geojson> [--archive <pull dir>] [--db <dir>]
                                         GeoJSON of the track, cells and placed warnings
    orx bundle create --dir <pull archive> --recording <name> --out <dir> [--config <toml>]
                      [--prev <bundle>] [--sign-key <ssh key>] [--check-bin <path>]
                                         Shareable evidence bundle: regenerated report, redacted
                                         config, capture hash; scanned, hash-chained, ssh-signed.
                                         Carries NO capture bytes (identifiers cannot be scrubbed)
    orx bundle verify --dir <bundle> [--prev <bundle>] [--allowed-signers <f> --identity <id>]
                                         Re-hash, re-scan, check the chain link and the signature
    orx interop compare --ours <capture> --theirs <capture> [--tolerance <pct>]
                                         Compare GSMTAP message counts per type: our --pcapify vs
                                         SCAT/QCSuper output of the same recording (exit 1 on drift)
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
    build/rayhunter/dist, --daemon to dist/rayhunter-daemon and --config to
    device/config/config.orbic.toml (all relative to the current directory: run from the
    repository root). install KEEPS the device's existing config.toml (it checks over the
    :24 shell, also in a dry run, and refuses if it cannot tell); only a device without one
    gets the template. --config <toml> writes that file instead, and --reset-config writes
    the template over an existing config. install verifies the daemon
    against a SHA256SUMS beside it (refusing if it is missing unless --allow-unverified)
    and refuses an unstripped (devel) daemon unless --allow-unstripped. It writes the
    boot-hooked misc-daemon only when the backup's stock script is the boot-verified
    ORB400L_V1.2.0_BVZRT one; other firmware needs --allow-unverified-hook (spare units only).
    backup needs the device root shell open on TCP 24 (see docs/BACKUP-AND-RECOVERY.md).
    It writes <dir>/<fs>.tar (0600) and <dir>/MANIFEST.txt; a live rw filesystem whose
    tar exits non-zero is only accepted with --allow-live (recorded as ok-live).

    `orx <command> --help` prints this text.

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
    // The gate covers every archive, so it passes exactly when no line above
    // failed; `bad` is kept as a belt-and-braces check on the exit code.
    match &gate {
        Ok(()) => println!("gate: all archives verified -- device writes may proceed"),
        Err(why) => println!("gate: NOT satisfied -- {why}"),
    }
    if bad || gate.is_err() {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

/// Make an untrusted device string safe to print: control characters and
/// invisible format characters (category Cf: BiDi overrides, zero-width marks)
/// are dropped, and the result is capped at 200 chars with a visible `...` so a
/// truncation is never silent.
fn san_device(s: &str) -> String {
    const MAX: usize = 200;
    let mut clean = s
        .chars()
        .filter(|&c| !c.is_control() && !check::is_invisible_format(c));
    let mut out: String = clean.by_ref().take(MAX).collect();
    if clean.next().is_some() {
        out.push_str("...");
    }
    out
}

/// An ntfy URL for the terminal: sanitized, with any query/fragment (which can
/// carry an access token, e.g. `?auth=`) redacted.
fn show_url(u: &str) -> String {
    san_device(&alert::redact_url(u))
}

/// `orx alert status`: show the daemon's built-in ntfy alerting configuration.
fn cmd_alert_status(ip: &str) -> ExitCode {
    match alert::status(ip, Duration::from_secs(10)) {
        Ok(s) => {
            match &s.ntfy_url {
                Some(u) => println!("ntfy_url: {}", show_url(u)),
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
            // Setup guidance only when there is something to set up.
            if s.ntfy_url.is_none() {
                println!(
                    "The daemon alerts on analyzer detections (Warning) and LowBattery once an \
                     ntfy_url is set: `orx alert set --ntfy-url <url> --apply` (or the Rayhunter \
                     web UI), then `orx alert test`."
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

/// `orx alert test`: ask the daemon to send a test notification.
fn cmd_alert_test(ip: &str) -> ExitCode {
    match alert::test(ip, Duration::from_secs(10)) {
        Ok(()) => {
            println!("test notification sent to the configured ntfy_url");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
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
                Some(u) => show_url(u),
                None => "(not set)".to_string(),
            };
            let now = match &o.applied {
                Some(u) => show_url(u),
                None => "(cleared -- no alerts will be delivered)".to_string(),
            };
            if o.unchanged {
                println!("ntfy_url is already {was}; nothing to change (no POST, no restart).");
                return ExitCode::SUCCESS;
            }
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

/// `orx services` (T-OR-151): read-only process-footprint and `/etc/init.d`
/// inventory over the `:24` root shell. It changes nothing on the device -- it
/// is the "before" picture for the manual disable/measure/revert procedure in
/// docs/STOCK-HARDENING.md.
fn cmd_services(ip: &str) -> ExitCode {
    let addr = match probe::socket(ip, 24) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    let mut shell = transport::TcpShell::new(addr, Duration::from_secs(30));
    match services::inventory(&mut shell) {
        Ok(report) => {
            print!("{}", services::render(&report));
            ExitCode::SUCCESS
        }
        Err(e) => {
            if orx_cli::transport::is_connect_error(&e) {
                eprintln!(
                    "error: {e}\n(the :24 root shell must be open; see docs/INSTALL.md section 5)"
                );
            } else {
                eprintln!("error: {e}");
            }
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
    // Every rescue command is a quick read (cat/df/test/ls); 30 s bounds a hung
    // shell without the 120 s an install-sized transfer needs.
    let mut shell = transport::TcpShell::new(addr, Duration::from_secs(30));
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
            if p.other_entries > 0 {
                println!(
                    "  ({} other entr{} in {} not shown: not <timestamp>.qmdl.gz regular files)",
                    p.other_entries,
                    if p.other_entries == 1 { "y" } else { "ies" },
                    p.store
                );
            }
            println!(
                "To free space: prefer `orx purge` over :8080 when the daemon is reachable. Only \
                 if the API is down, follow the manual stop -> delete oldest -> restart -> close-:24 \
                 procedure in docs/INSTALL.md section 9 (stopping the daemon FIRST)."
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            // The ":24 must be open" hint only when the shell could not be
            // reached; a device-side refusal is reported as itself.
            if orx_cli::transport::is_connect_error(&e) {
                eprintln!(
                    "error: {e}\n(the :24 root shell must be open; see docs/INSTALL.md section 5)"
                );
            } else {
                eprintln!("error: {e}");
            }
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
                if !plan.completed.is_empty() {
                    println!(
                        "These captures hold real identifiers. Pull them with \
                         `orx pull-logs --to <dir>`, then delete with \
                         `orx purge --apply --pulled <dir>` (verified copies only), or \
                         `orx purge --apply --force` to delete without keeping a copy."
                    );
                }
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
            for ev in &o.events {
                if ev.is_problem() {
                    eprintln!("{ev}");
                } else {
                    println!("{ev}");
                }
            }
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

/// `orx check`: read-only device health report (daemon + ports; with `sums`,
/// the `--shell` checks too).
fn cmd_check(ip: &str, sums: Option<&Path>) -> ExitCode {
    match check::check(ip, Duration::from_secs(10), sums) {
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
            if let Some(log) = &o.daemon_log {
                println!("daemon log -> {}", log.display());
            }
            // T-OR-089: refresh the local archive index from the files now on
            // disk. A failure here must not mask a successful pull (the captures
            // are safely downloaded) -- report it and still exit success.
            match archive::update(to) {
                Ok(entries) => {
                    let alerts = entries
                        .iter()
                        .fold(0u32, |acc, e| acc.saturating_add(e.alerts.total()));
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
fn cmd_reanalyze(dir: &Path, check_bin: Option<&Path>, config: Option<&Path>) -> ExitCode {
    let bin = match reanalyze::resolve_check_bin(check_bin) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    };
    match reanalyze::reanalyze(dir, &bin, config) {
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
    /// `--config`: write this file (otherwise the device config is kept).
    config: Option<&'a Path>,
    /// `--reset-config`: write the template over an existing device config.
    reset_config: bool,
    ip: &'a str,
    apply: bool,
    allow_unstripped: bool,
    allow_unverified: bool,
    allow_unverified_hook: bool,
}

/// `orx install`: deploy our firmware build to the device (dry-run unless --apply).
fn cmd_install(o: &InstallOpts) -> ExitCode {
    let InstallOpts {
        backup,
        dist,
        daemon,
        config,
        reset_config,
        ip,
        apply,
        allow_unstripped,
        allow_unverified,
        allow_unverified_hook,
    } = *o;
    // Gate FIRST, before touching root.tar (a tampered archive must be refused by
    // the gate, not handed to `tar`), then take the stock misc-daemon from it:
    // it is both the rollback source and the base the boot hook is inserted into
    // (T-OR-095). A backup with no recoverable stock script cannot roll the
    // install back, so refuse before any write.
    if let Err(e) = verify::gate(backup) {
        eprintln!("error: backup gate not satisfied, refusing to install: {e}");
        return ExitCode::from(1);
    }
    let stock_misc = match install::stock_misc_daemon(backup) {
        Ok(b) => b,
        Err(e) => {
            eprintln!(
                "error: backup has no stock misc-daemon to roll back to, refusing to install: {e}"
            );
            return ExitCode::from(1);
        }
    };
    // Safety gate (exit 1, like the backup gate): only a boot-verified hook is
    // written. install_plan re-checks it silently as a backstop; the warning for an
    // explicitly allowed unverified hook is printed here, once.
    // A stock script the hook cannot be inserted into is the same kind of
    // refusal (exit 1), reported here rather than surfacing later from
    // install_plan as a generic exit 2.
    let hooked = match install::insert_hook(&stock_misc) {
        Ok(h) => h,
        Err(e) => {
            eprintln!(
                "error: cannot insert the boot hook into the backup's stock misc-daemon: {e}"
            );
            return ExitCode::from(1);
        }
    };
    match install::check_boot_verified_hook(&stock_misc, &hooked, allow_unverified_hook) {
        Ok(verification) => {
            if let Some(warning) = verification.warning() {
                eprintln!("{warning}");
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    }
    let mut shell = match device_shell(ip) {
        Ok(s) => s,
        Err(code) => return code,
    };
    // T-OR-173: keep the device's config.toml unless told otherwise. The probe
    // runs over the :24 shell (dry run too) and only when neither --config nor
    // --reset-config decides it; a probe that cannot tell refuses the install.
    let template = Path::new(DEFAULT_CONFIG_TEMPLATE);
    let config = match install::choose_config(config, reset_config, template, || {
        shell.set_timeout(Duration::from_secs(30));
        let r = install::device_has_config(&mut shell);
        shell.set_timeout(Duration::from_secs(600));
        r
    }) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    };
    match (config, o.config, reset_config) {
        (install::ConfigPlan::Keep, _, _) => println!(
            "config: keeping the device's existing config.toml (not overwritten; \
             --reset-config replaces it with the template)"
        ),
        (install::ConfigPlan::Write(p), Some(_), _) => {
            println!("config: writing {} (--config)", p.display())
        }
        (install::ConfigPlan::Write(p), None, true) => println!(
            "config: writing the template {} over any existing config.toml (--reset-config)",
            p.display()
        ),
        (install::ConfigPlan::Write(p), None, false) => println!(
            "config: the device has no config.toml; writing the template {}",
            p.display()
        ),
    }
    let init = dist.join("scripts/rayhunter_daemon");
    let steps =
        match install::install_plan(daemon, &init, &stock_misc, config, allow_unverified_hook) {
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
            "warning: no SHA256SUMS beside {} -- the daemon is unverified (allowed by \
             --allow-unverified)",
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
        Ok(true) => eprintln!(
            "warning: the daemon is unstripped (devel build; allowed by --allow-unstripped)"
        ),
        Ok(false) => {}
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    }
    run_plan(&mut shell, &steps, backup, apply, "install")
}

/// `orx uninstall`: reverse the install (restore stock misc-daemon, remove our
/// files), dry-run unless --apply.
fn cmd_uninstall(backup: &Path, ip: &str, apply: bool) -> ExitCode {
    // Gate FIRST, before touching root.tar: a tampered/corrupt archive must be
    // refused by the backup gate, not handed to `tar`. (execute re-checks the
    // gate; hashing a ~120 MB backup twice on this rare op is acceptable.)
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
    let mut shell = match device_shell(ip) {
        Ok(s) => s,
        Err(code) => return code,
    };
    run_plan(
        &mut shell,
        &install::uninstall_plan(stock),
        backup,
        apply,
        "uninstall",
    )
}

/// The default `orx install` config template (relative to the repository root).
const DEFAULT_CONFIG_TEMPLATE: &str = "device/config/config.orbic.toml";

/// The `:24` shell install and uninstall use (no connection is made here).
fn device_shell(ip: &str) -> Result<transport::TcpShell, ExitCode> {
    match probe::socket(ip, 24) {
        Ok(addr) => Ok(transport::TcpShell::new(addr, Duration::from_secs(600))),
        Err(e) => {
            eprintln!("error: {e}");
            Err(ExitCode::from(2))
        }
    }
}

fn run_plan(
    shell: &mut transport::TcpShell,
    steps: &[install::Step],
    backup: &Path,
    apply: bool,
    what: &str,
) -> ExitCode {
    if apply {
        println!("APPLYING {what} (device will be written to and rebooted):");
    } else {
        println!("DRY RUN of {what} (pass --apply to execute); the backup gate is still checked:");
    }
    match install::execute(shell, steps, || verify::gate(backup), apply) {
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
    // Every local refusal happens BEFORE the device is contacted, so a bad
    // invocation fails fast with no :24 traffic (and no 30 s probe timeouts).
    let backup_dir = if apply {
        let Some(d) = backup_dir else {
            eprintln!(
                "error: `orx harden --apply` writes to the device and requires \
                 --backup-dir <dir> pointing at a verified device backup"
            );
            return ExitCode::from(2);
        };
        // Verified-backup gate: the same check `orx install` uses. `--backup-dir`
        // must contain a checksummed backup whose rootfs archive verifies; any
        // writable directory is NOT sufficient. Fail closed before any write.
        if let Err(e) = verify::gate(d) {
            eprintln!(
                "error: --apply requires a verified device backup in {} \
                 (run `orx backup --out {} --ip {}` first): {e}",
                d.display(),
                d.display(),
                ip
            );
            return ExitCode::from(1);
        }
        Some(d)
    } else {
        None
    };
    // 30 s, as `orx rescue` uses: every harden step is a single quick shell
    // builtin/`ls`/`netstat`/`chmod` (see harden::*_PROBE / REMEDIATE_CMD), so
    // nothing needs longer, and a dead :24 shell is reported in 30 s, not 120 s.
    let mut shell = transport::TcpShell::new(addr, Duration::from_secs(30));

    // Exit non-zero unless every item is Ok (fail closed on Warn and Fail).
    let all_ok = |r: &[(check::Level, String)]| r.iter().all(|(l, _)| *l == check::Level::Ok);

    let report = harden::assess(&mut shell);
    for (lvl, msg) in &report {
        println!("{} {msg}", lvl.tag());
    }

    if let Some(backup_dir) = backup_dir {
        // Capture the pre-remediation state as the undo record. A present and a
        // confirmed-absent rootshell both succeed (absent is normal on network or
        // already-clean installs); any tooling failure aborts before any write.
        let pre = match harden::capture_pre_state(&mut shell) {
            Ok(p) => p,
            Err(e) => {
                eprintln!(
                    "error: cannot capture pre-remediation state ({e}); aborting before any write"
                );
                // A runtime failure, not a usage error: exit 1 (2 is for usage).
                return ExitCode::from(1);
            }
        };
        let snap = match harden::write_undo_record(backup_dir, &pre) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("error: cannot write the undo snapshot: {e}; aborting before any write");
                return ExitCode::from(1);
            }
        };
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
        // `ota` mirrors the text-mode advisory: doctor has no device shell, so
        // it reports the updater model, not the live block state.
        println!(
            "{{\"usb\":[{}],\"stock_ui\":{{\"addr\":\"{stock}\",\"reachable\":{stock_up}}},\"rayhunter\":{{\"addr\":\"{rh}\",\"reachable\":{rh_up},\"version\":{}}},\"ota\":{{\"model\":\"web-ui-driven\",\"block_state\":null,\"verify_with\":\"orx harden\"}}}}",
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

/// An env var as raw OS bytes (`None` when absent), so a non-UTF-8 value is
/// seen and refused rather than silently read as "unset".
fn env_os(key: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(key)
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
    resolve_api_auth_from(env_os)
}

/// Pure core of [`resolve_api_auth`], reading variables through `get` so tests
/// need not mutate the process environment. Fails closed: a variable that is
/// SET but unusable -- not UTF-8, or a password that is only whitespace -- is an
/// error, never a silent fall-through to unauthenticated requests.
fn resolve_api_auth_from(
    get: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Result<Option<String>, String> {
    // Default to "admin" only when ORX_API_USER is ABSENT; preserve an
    // explicitly-set empty username (the daemon allows "").
    let user = match get("ORX_API_USER") {
        None => "admin".to_string(),
        Some(v) => v
            .into_string()
            .map_err(|_| "ORX_API_USER is not valid UTF-8".to_string())?,
    };
    if user.contains(':') {
        return Err(
            "ORX_API_USER must not contain ':' (RFC 7617 forbids it in the Basic-Auth userid)"
                .to_string(),
        );
    }

    // Use the OS string for the path so a non-UTF-8 path is honored rather than
    // silently dropped (which would fall back to unauthenticated). A
    // present-but-empty value means unset.
    let password: Option<String> = match get("ORX_API_PASSWORD_FILE") {
        Some(p) if !p.is_empty() => Some(read_password_file(Path::new(&p))?),
        _ => match get("ORX_API_PASSWORD") {
            None => None,
            Some(p) if p.is_empty() => None,
            Some(p) => {
                let p = p
                    .into_string()
                    .map_err(|_| "ORX_API_PASSWORD is not valid UTF-8".to_string())?;
                if p.trim().is_empty() {
                    return Err("ORX_API_PASSWORD is set but contains only whitespace; \
                         unset it (no auth) or set the real password"
                        .to_string());
                }
                Some(p)
            }
        },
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
    // Read BYTES, check the size, then decode: decoding the capped read directly
    // could cut a multi-byte character at the cap and report an oversized file
    // as "not UTF-8" instead of "too large".
    let mut bytes = Vec::new();
    file.take(MAX + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("ORX_API_PASSWORD_FILE {path:?}: {e}"))?;
    if bytes.len() as u64 > MAX {
        return Err(format!(
            "ORX_API_PASSWORD_FILE {path:?} is larger than {MAX} bytes; expected a single-line password"
        ));
    }
    let buf = String::from_utf8(bytes)
        .map_err(|_| format!("ORX_API_PASSWORD_FILE {path:?} is not valid UTF-8"))?;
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

/// Read the value of `flag` from the argument iterator into `slot`. A usage
/// error (exit 2) when the value is missing or empty, when it is another option
/// (`--dir --apply` must not swallow `--apply` as the directory), or when the
/// flag was already given (no silent last-wins between two values).
fn take_value(
    rest: &mut std::slice::Iter<'_, String>,
    flag: &str,
    slot: &mut Option<String>,
) -> Result<(), ExitCode> {
    let v = match rest.next() {
        None => return Err(usage_err(&format!("{flag} needs a value"))),
        Some(v) if v.is_empty() => return Err(usage_err(&format!("{flag} value is empty"))),
        // Any dash-led value is an option, not a value: no orx flag takes a negative
        // number, and `--to -h` must not create a directory called `-h`.
        Some(v) if v.starts_with('-') => {
            return Err(usage_err(&format!(
                "{flag} needs a value, got the option {}",
                redact_arg(v)
            )));
        }
        Some(v) => v,
    };
    if slot.is_some() {
        return Err(usage_err(&format!("{flag} given more than once")));
    }
    *slot = Some(v.clone());
    Ok(())
}

/// The subcommands `main` dispatches (keep in step with its `match`).
const COMMANDS: &[&str] = &[
    "bundle",
    "cells",
    "interop",
    "gps",
    "map",
    "doctor",
    "backup",
    "verify",
    "alert",
    "rescue",
    "services",
    "purge",
    "check",
    "harden",
    "status",
    "pull-logs",
    "reanalyze",
    "install",
    "uninstall",
];

/// `orx <command> --help` (or `-h`) anywhere among a KNOWN command's arguments. An
/// unknown command with `--help` falls through to the unknown-command usage error
/// (exit 2) instead of reporting success.
fn wants_help(args: &[String]) -> bool {
    let Some(cmd) = args.first().filter(|c| COMMANDS.contains(&c.as_str())) else {
        return false;
    };
    let flags = value_flags(cmd);
    // A value flag followed by nothing, an empty string or anything dash-led
    // (`--ip -h`, `--dir --apply`) is a malformed command, not a help request:
    // fall through to option parsing, which reports it (`take_value` rejects
    // empty and dash-led values).
    let mut rest = args.iter().skip(1);
    while let Some(a) = rest.next() {
        if flags.contains(&a.as_str()) {
            if rest
                .next()
                .is_none_or(|v| v.is_empty() || v.starts_with('-'))
            {
                return false;
            }
        } else if a == "--help" || a == "-h" {
            return true;
        }
    }
    false
}

/// The options that take a value for subcommand `cmd` (keep in step with the
/// `value!` uses in `main`): a flag that is a value flag for one subcommand is
/// an unknown option for another, not a reason to skip the next argument.
fn value_flags(cmd: &str) -> &'static [&'static str] {
    match cmd {
        "backup" => &["--ip", "--out"],
        "verify" => &["--dir"],
        "alert" => &["--ip", "--ntfy-url", "--backup-dir"],
        "purge" => &["--pulled", "--ip"],
        "harden" => &["--backup-dir", "--ip"],
        "pull-logs" => &["--ip", "--to"],
        "reanalyze" => &["--dir", "--check-bin", "--config"],
        "install" => &["--ip", "--dir", "--dist", "--daemon", "--config"],
        "uninstall" => &["--ip", "--dir"],
        "check" => &["--ip", "--sums"],
        "doctor" | "rescue" | "services" | "status" => &["--ip"],
        "bundle" => orx_cli::bundle::VALUE_FLAGS,
        "cells" => orx_cli::cells::VALUE_FLAGS,
        "interop" => orx_cli::interop::VALUE_FLAGS,
        "gps" => orx_cli::geo::GPS_FLAGS,
        "map" => orx_cli::geo::MAP_FLAGS,
        // Not a subcommand: `wants_help` never gets here (it checks COMMANDS).
        _ => &[],
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let subcommand = args.first().map(String::as_str);
    // Per-command help is answered before anything else: before credential
    // resolution (so `orx purge --help` works with a broken password file) and
    // before argument validation (so it is not a usage error, exit 2).
    if wants_help(&args) {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    // Take the value of a `--flag <value>` option, returning the usage error.
    macro_rules! value {
        ($rest:expr, $flag:literal, $slot:expr) => {
            if let Err(code) = take_value(&mut $rest, $flag, &mut $slot) {
                return code;
            }
        };
    }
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
        // The v2.4.0 host-platform commands parse their own arguments.
        Some("bundle") => orx_cli::bundle::cmd_bundle(&args[1..]),
        Some("cells") => orx_cli::cells::cmd_cells(&args[1..]),
        Some("interop") => orx_cli::interop::cmd_interop(&args[1..]),
        Some("gps") => orx_cli::geo::cmd_gps(&args[1..]),
        Some("map") => orx_cli::geo::cmd_map(&args[1..]),
        Some("doctor") => {
            let mut ip: Option<String> = None;
            let mut json = false;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--json" => json = true,
                    "--ip" => value!(rest, "--ip", ip),
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            doctor(ip.as_deref().unwrap_or(probe::DEFAULT_DEVICE_IP), json)
        }
        Some("backup") => {
            let mut ip: Option<String> = None;
            let mut out: Option<String> = None;
            let mut allow_live = false;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--allow-live" => allow_live = true,
                    "--ip" => value!(rest, "--ip", ip),
                    "--out" => value!(rest, "--out", out),
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            let ip = ip.as_deref().unwrap_or(probe::DEFAULT_DEVICE_IP);
            match out {
                Some(dir) => cmd_backup(ip, Path::new(&dir), allow_live),
                None => usage_err("backup needs --out <dir>"),
            }
        }
        Some("verify") => {
            let mut dir: Option<String> = None;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--dir" => value!(rest, "--dir", dir),
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            match dir {
                Some(d) => cmd_verify(Path::new(&d)),
                None => usage_err("verify needs --dir <dir>"),
            }
        }
        Some("alert") => {
            let mut ip: Option<String> = None;
            let mut sub: Option<String> = None;
            let mut ntfy_url: Option<String> = None;
            let mut clear = false;
            let mut apply = false;
            let mut backup_dir: Option<String> = None;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--ip" => value!(rest, "--ip", ip),
                    "--ntfy-url" => value!(rest, "--ntfy-url", ntfy_url),
                    "--backup-dir" => value!(rest, "--backup-dir", backup_dir),
                    "--clear" => clear = true,
                    "--apply" => apply = true,
                    s @ ("status" | "test" | "set") if sub.is_none() => sub = Some(s.to_string()),
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            let ip = ip.as_deref().unwrap_or(probe::DEFAULT_DEVICE_IP);
            let set_only = ntfy_url.is_some() || clear || apply || backup_dir.is_some();
            match sub.as_deref() {
                Some("status") if !set_only => cmd_alert_status(ip),
                Some("test") if !set_only => cmd_alert_test(ip),
                Some("status" | "test") => usage_err(
                    "--ntfy-url/--clear/--apply/--backup-dir are only valid for `alert set`",
                ),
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
                    cmd_alert_set(ip, target, apply, std::path::Path::new(dir))
                }
                _ => usage_err("alert needs a subcommand: status, test, or set"),
            }
        }
        Some("rescue") => {
            let mut ip: Option<String> = None;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--ip" => value!(rest, "--ip", ip),
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            cmd_rescue(ip.as_deref().unwrap_or(probe::DEFAULT_DEVICE_IP))
        }
        Some("services") => {
            let mut ip: Option<String> = None;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--ip" => value!(rest, "--ip", ip),
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            cmd_services(ip.as_deref().unwrap_or(probe::DEFAULT_DEVICE_IP))
        }
        Some("purge") => {
            let mut ip: Option<String> = None;
            let mut apply = false;
            let mut force = false;
            let mut pulled: Option<String> = None;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--apply" => apply = true,
                    "--force" => force = true,
                    "--pulled" => value!(rest, "--pulled", pulled),
                    "--ip" => value!(rest, "--ip", ip),
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            let ip = ip.unwrap_or_else(|| probe::DEFAULT_DEVICE_IP.to_string());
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
            let mut ip: Option<String> = None;
            let mut sums: Option<String> = None;
            let mut shell = false;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--ip" => value!(rest, "--ip", ip),
                    "--sums" => value!(rest, "--sums", sums),
                    "--shell" => shell = true,
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            if sums.is_some() && !shell {
                return usage_err("--sums only applies with --shell");
            }
            let sums = shell.then(|| sums.unwrap_or_else(|| "dist/SHA256SUMS".to_string()));
            cmd_check(
                ip.as_deref().unwrap_or(probe::DEFAULT_DEVICE_IP),
                sums.as_deref().map(Path::new),
            )
        }
        Some("harden") => {
            let mut ip: Option<String> = None;
            let mut apply = false;
            let mut backup_dir: Option<String> = None;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--apply" => apply = true,
                    "--backup-dir" => value!(rest, "--backup-dir", backup_dir),
                    "--ip" => value!(rest, "--ip", ip),
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            // Both directions are argument errors, rejected before any device
            // contact.
            if backup_dir.is_some() && !apply {
                return usage_err("--backup-dir only applies with --apply");
            }
            if apply && backup_dir.is_none() {
                return usage_err(
                    "`orx harden --apply` writes to the device and requires --backup-dir <dir> \
                     pointing at a verified device backup",
                );
            }
            cmd_harden(
                ip.as_deref().unwrap_or(probe::DEFAULT_DEVICE_IP),
                apply,
                backup_dir.as_deref().map(Path::new),
            )
        }
        Some("status") => {
            let mut ip: Option<String> = None;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--ip" => value!(rest, "--ip", ip),
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            cmd_status(ip.as_deref().unwrap_or(probe::DEFAULT_DEVICE_IP))
        }
        Some("pull-logs") => {
            let mut ip: Option<String> = None;
            let mut to: Option<String> = None;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--ip" => value!(rest, "--ip", ip),
                    "--to" => value!(rest, "--to", to),
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            match to {
                Some(d) => cmd_pull_logs(
                    ip.as_deref().unwrap_or(probe::DEFAULT_DEVICE_IP),
                    Path::new(&d),
                ),
                None => usage_err("pull-logs needs --to <dir>"),
            }
        }
        Some("reanalyze") => {
            let mut dir: Option<String> = None;
            let mut check_bin: Option<String> = None;
            let mut config: Option<String> = None;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--dir" => value!(rest, "--dir", dir),
                    "--check-bin" => value!(rest, "--check-bin", check_bin),
                    "--config" => value!(rest, "--config", config),
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            match dir {
                Some(d) => cmd_reanalyze(
                    Path::new(&d),
                    check_bin.as_deref().map(Path::new),
                    config.as_deref().map(Path::new),
                ),
                None => usage_err("reanalyze needs --dir <archive>"),
            }
        }
        Some(cmd @ ("install" | "uninstall")) => {
            let mut ip: Option<String> = None;
            let mut backup: Option<String> = None;
            let mut dist: Option<String> = None;
            let mut daemon: Option<String> = None;
            let mut config: Option<String> = None;
            let mut apply = false;
            let mut allow_unstripped = false;
            let mut allow_unverified = false;
            let mut allow_unverified_hook = false;
            let mut reset_config = false;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--apply" => apply = true,
                    "--allow-unstripped" if cmd == "install" => allow_unstripped = true,
                    "--allow-unverified" if cmd == "install" => allow_unverified = true,
                    "--allow-unverified-hook" if cmd == "install" => allow_unverified_hook = true,
                    "--reset-config" if cmd == "install" => reset_config = true,
                    "--ip" => value!(rest, "--ip", ip),
                    "--dir" => value!(rest, "--dir", backup),
                    "--dist" if cmd == "install" => value!(rest, "--dist", dist),
                    "--daemon" if cmd == "install" => value!(rest, "--daemon", daemon),
                    "--config" if cmd == "install" => value!(rest, "--config", config),
                    other => {
                        return usage_err(&format!("unexpected argument {}", redact_arg(other)));
                    }
                }
            }
            let Some(backup) = backup else {
                return usage_err(&format!("{cmd} needs --dir <backup-dir>"));
            };
            let ip = ip.unwrap_or_else(|| probe::DEFAULT_DEVICE_IP.to_string());
            if cmd == "install" {
                if config.is_some() && reset_config {
                    return usage_err(
                        "give --config <toml> (write that file) or --reset-config (write the \
                         template), not both",
                    );
                }
                let dist = dist.unwrap_or_else(|| "build/rayhunter/dist".to_string());
                let daemon = daemon.unwrap_or_else(|| "dist/rayhunter-daemon".to_string());
                cmd_install(&InstallOpts {
                    backup: Path::new(&backup),
                    dist: Path::new(&dist),
                    daemon: Path::new(&daemon),
                    config: config.as_deref().map(Path::new),
                    reset_config,
                    ip: &ip,
                    apply,
                    allow_unstripped,
                    allow_unverified,
                    allow_unverified_hook,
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

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn value_flags_cover_every_value_option_main_parses() {
        // For EACH subcommand, the flags its own `main` arm parses with the
        // `value!` macro must be exactly its `value_flags`: a missing one makes
        // `orx <cmd> --x -h` print help; an extra one swallows the next word.
        let src = include_str!("main.rs");
        // From `fn main()` up to the test module, so this test's own text is
        // never scanned as a parser arm.
        let from = src.find("fn main()").unwrap();
        let to = src.rfind("#[cfg(test)]").unwrap();
        let main_src = &src[from..to];
        let mut seen = std::collections::BTreeSet::new();
        // Commands that parse their own arguments in the library: their value
        // flags come from the module's VALUE_FLAGS list (each subcommand
        // accepts a subset of it; `subcmd::parse` rejects anything else).
        for (cmd, flags) in [
            ("bundle", orx_cli::bundle::VALUE_FLAGS),
            ("cells", orx_cli::cells::VALUE_FLAGS),
            ("interop", orx_cli::interop::VALUE_FLAGS),
            ("gps", orx_cli::geo::GPS_FLAGS),
            ("map", orx_cli::geo::MAP_FLAGS),
        ] {
            assert_eq!(value_flags(cmd), flags, "value_flags({cmd:?})");
            seen.insert(cmd);
        }
        for arm in main_src.split("\n        Some(").skip(1) {
            let head = &arm[..arm.find("=>").unwrap()];
            if [
                "\"bundle\"",
                "\"cells\"",
                "\"interop\"",
                "\"gps\"",
                "\"map\"",
            ]
            .iter()
            .any(|c| head.contains(c))
            {
                continue;
            }
            let cmds: Vec<&str> = COMMANDS
                .iter()
                .copied()
                .filter(|c| head.contains(&format!("\"{c}\"")))
                .collect();
            for cmd in &cmds {
                let mut parsed: Vec<&str> = Vec::new();
                for line in arm.lines() {
                    let Some(at) = line.find("value!(rest, \"") else {
                        continue;
                    };
                    // `"--dist" if cmd == "install" => value!(..)` is install-only.
                    if line.contains("if cmd == \"install\"") && *cmd != "install" {
                        continue;
                    }
                    let rest = &line[at + "value!(rest, \"".len()..];
                    parsed.push(&rest[..rest.find('"').unwrap()]);
                }
                parsed.sort_unstable();
                let mut declared = value_flags(cmd).to_vec();
                declared.sort_unstable();
                assert_eq!(
                    parsed, declared,
                    "value_flags({cmd:?}) out of step with main"
                );
                seen.insert(*cmd);
            }
        }
        assert_eq!(
            seen.len(),
            COMMANDS.len(),
            "every subcommand arm checked: {seen:?}"
        );
    }

    #[test]
    fn wants_help_only_for_known_commands_and_not_as_a_flag_value() {
        // Known command, help anywhere among its arguments.
        assert!(wants_help(&args(&["status", "--help"])));
        assert!(wants_help(&args(&["status", "-h"])));
        assert!(wants_help(&args(&["verify", "--dir", "d", "--help"])));
        assert!(wants_help(&args(&["harden", "--apply", "-h"])));
        // Unknown command or none: falls through to the usage error (exit 2).
        assert!(!wants_help(&args(&["frobnicate", "--help"])));
        assert!(!wants_help(&args(&[])));
        assert!(!wants_help(&args(&["--help"])));
        // The value of a value flag is not a help request; option parsing then
        // rejects the option-like value (exit 2).
        assert!(!wants_help(&args(&["status", "--ip", "-h"])));
        assert!(!wants_help(&args(&["verify", "--dir", "--help"])));
        // A value flag that swallows another option is malformed, so a later
        // --help does not turn it into exit-0 help.
        assert!(!wants_help(&args(&[
            "install", "--dir", "--apply", "--help"
        ])));
        assert!(!wants_help(&args(&["status", "--ip"])));
        // An empty value is malformed too (option parsing reports it).
        assert!(!wants_help(&args(&["verify", "--dir", "", "--help"])));
        // Value flags are per subcommand: `--out` takes a value only for
        // `backup`, so for `status` the following `-h` is a help request.
        assert!(!wants_help(&args(&["backup", "--out", "-h"])));
        assert!(wants_help(&args(&["status", "--out", "-h"])));
        assert!(!wants_help(&args(&["install", "--dist", "-h"])));
        assert!(wants_help(&args(&["uninstall", "--dist", "-h"])));
        // No help flag at all.
        assert!(!wants_help(&args(&["status", "--ip", "1.2.3.4"])));
    }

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

    #[test]
    fn read_password_file_reports_size_not_utf8_at_the_cap() {
        // A multi-byte character straddling the 4096-byte cap: the error must be
        // "too large", not a misleading "not UTF-8".
        let p = tmp_path("pw-cap");
        fs::write(&p, format!("{}\u{e9}", "x".repeat(4095))).unwrap();
        let e = read_password_file(&p).unwrap_err();
        assert!(e.contains("larger than"), "{e}");
        fs::write(&p, [0xff, 0xfe, b'\n']).unwrap();
        assert!(read_password_file(&p).unwrap_err().contains("UTF-8"));
        let _ = fs::remove_file(&p);
    }

    /// An environment lookup over a fixed list, for `resolve_api_auth_from`.
    fn env_of<'a>(
        vars: &'a [(&'a str, std::ffi::OsString)],
    ) -> impl Fn(&str) -> Option<std::ffi::OsString> + 'a {
        move |k| vars.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone())
    }

    #[test]
    fn api_auth_fails_closed_on_unusable_values() {
        use std::os::unix::ffi::OsStringExt;
        let bad = std::ffi::OsString::from_vec(vec![0xff, b'p']);
        // Unset: no auth (the daemon default).
        assert_eq!(resolve_api_auth_from(env_of(&[])), Ok(None));
        // Set but empty: treated as unset.
        assert_eq!(
            resolve_api_auth_from(env_of(&[("ORX_API_PASSWORD", "".into())])),
            Ok(None)
        );
        // A real password: a Basic header for the default user.
        assert_eq!(
            resolve_api_auth_from(env_of(&[("ORX_API_PASSWORD", "pass".into())])),
            Ok(Some(pull::basic_auth_value("admin", "pass")))
        );
        // Set but unusable: an error, NEVER a silent unauthenticated run.
        assert!(resolve_api_auth_from(env_of(&[("ORX_API_PASSWORD", " \t".into())])).is_err());
        assert!(resolve_api_auth_from(env_of(&[("ORX_API_PASSWORD", bad.clone())])).is_err());
        assert!(
            resolve_api_auth_from(env_of(&[
                ("ORX_API_USER", bad),
                ("ORX_API_PASSWORD", "p".into())
            ]))
            .is_err()
        );
        assert!(
            resolve_api_auth_from(env_of(&[
                ("ORX_API_USER", "a:b".into()),
                ("ORX_API_PASSWORD", "p".into())
            ]))
            .is_err()
        );
        // A named password file that does not exist is an error too.
        let missing = tmp_path("pw-none");
        assert!(
            resolve_api_auth_from(env_of(&[("ORX_API_PASSWORD_FILE", missing.into())])).is_err()
        );
    }

    #[test]
    fn redact_arg_hides_identifier_like_tokens() {
        assert_eq!(redact_arg("--bogus"), "\"--bogus\"");
        assert_eq!(redact_arg("--imsi=310410123456789"), "--imsi=(redacted)");
        assert_eq!(redact_arg("310410123456789"), "(redacted, 15 chars)");
        assert_eq!(redact_arg("3104=x"), "(redacted, 6 chars)");
        assert_eq!(redact_arg("--x9=1"), "(redacted, 6 chars)");
    }

    #[test]
    fn san_device_drops_controls_and_format_chars_and_marks_truncation() {
        assert_eq!(san_device("ok\x1b[2J\u{9b}x"), "ok[2Jx");
        assert_eq!(san_device("a\u{202e}b\u{200b}c"), "abc");
        let long = "y".repeat(500);
        let s = san_device(&long);
        assert!(s.ends_with("...") && s.len() == 203, "{}", s.len());
        assert_eq!(san_device(&"z".repeat(200)), "z".repeat(200));
    }

    #[test]
    fn take_value_rejects_options_empties_and_repeats() {
        let args: Vec<String> = ["--apply", "", "dir", "two"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let mut slot = None;
        let mut it = args[..1].iter();
        assert!(
            take_value(&mut it, "--dir", &mut slot).is_err(),
            "option as value"
        );
        let short: Vec<String> = vec!["-h".into()];
        assert!(
            take_value(&mut short.iter(), "--to", &mut None).is_err(),
            "single-dash option as value"
        );
        let mut it = args[1..2].iter();
        assert!(
            take_value(&mut it, "--dir", &mut slot).is_err(),
            "empty value"
        );
        let mut it = args[2..].iter();
        assert!(take_value(&mut it, "--dir", &mut slot).is_ok());
        assert_eq!(slot.as_deref(), Some("dir"));
        assert!(
            take_value(&mut it, "--dir", &mut slot).is_err(),
            "repeated flag"
        );
        let mut empty = args[..0].iter();
        assert!(
            take_value(&mut empty, "--dir", &mut None).is_err(),
            "missing value"
        );
    }
}
