//! `orx harden`: assess (and, with `--apply`, remediate) the stock-firmware
//! security exposure that installing Rayhunter can leave behind on the device.
//!
//! Four surfaces, all confirmed by the on-device recon and the v1.5.0 NAND-image
//! reverse engineering (see `ref-docs/orbic-nand-image-re-2026-11-28.md` and its
//! errata, and `docs/SECURITY-MODEL.md`):
//!
//! This module assesses THREE of them (over the `:24` shell):
//!
//! 1. **Installer transfer listener** -- `orx install` opens TCP 8081 transiently;
//!    a stale listener should not survive an install.
//! 2. **setuid `/bin/rootshell`** -- the upstream rootshell helper is a setuid-root
//!    binary. Left setuid, any local process can escalate.
//! 3. **Carrier OTA updater** -- `oma_dm`/`dmclient`/`mdm-daemon`. The T-OR-018
//!    block renames each to `<name>.orx-disabled`; the NAND image confirms the
//!    renamed state ships on the hardened unit. Auto-FOTA is already off in
//!    `/etc/xml/fota/fota_cfg.xml` (autocheck/autodown/autoinstall = 0).
//!
//! The fourth surface, the BusyBox `nc` **root shell on TCP 24** (spawns `/bin/sh`
//! as root; not reboot-persistent), is deliberately NOT assessed here: `orx
//! harden` runs OVER `:24`, so it is listening for this session and flagging it
//! would be self-contradictory. Its closed-state on an idle device is checked
//! over TCP by `orx check`. This module is the shell-side filesystem/process view
//! and the only place that can *remediate*. Assessment is read-only; remediation
//! runs only on `--apply` (gated on a verified backup) and is the documented
//! removal path for the setuid helper.

use crate::check::Level;
use crate::transport::Shell;

/// Device probe for `/bin/rootshell`, using `test` primitives (robust to symlinks
/// and to `ls` output format). Shared by `assess` and its tests. Every outcome is
/// an EXPLICIT positive test; the terminal `else` is `RS_ERR` (not `RS_ABSENT`),
/// so a failing `[` (missing, or exit 2 on a bad flag) -- which POSIX `if`/`elif`
/// treat as false -- lands on `RS_ERR` (-> Warn, fail closed) rather than falsely
/// reporting the file absent.
pub(crate) const ROOTSHELL_PROBE: &str = "if [ -L /bin/rootshell ]; then echo RS_SYMLINK; elif [ -u /bin/rootshell ]; then echo RS_SETUID; elif [ -f /bin/rootshell ]; then echo RS_PLAIN; elif [ ! -e /bin/rootshell ]; then echo RS_ABSENT; else echo RS_ERR; fi";
/// Listener table probe.
pub(crate) const LISTENER_PROBE: &str = "netstat -ltn 2>&1";
/// OTA updater presence probe (`ls -1d`, one path per line).
pub(crate) const OTA_PROBE: &str = "ls -1d /usr/bin/oma_dm /usr/bin/oma_dm.orx-disabled /usr/bin/dmclient /usr/bin/dmclient.orx-disabled /usr/bin/mdm-daemon /usr/bin/mdm-daemon.orx-disabled 2>&1";
/// Remediation command: refuse symlinks, only `chmod u-s` a confirmed-setuid
/// regular file. Shared by `remediate` and its tests. The `chmod` branch carries
/// its OWN `[ ! -L ] && [ -f ] && [ -u ]` guard (defence in depth, so a failing
/// leading `[ -L ]` test cannot let chmod reach a symlink target), and the
/// terminal `else` is `RS_ERR` (-> Fail), so a failing `[` never falls through
/// into `chmod`.
pub(crate) const REMEDIATE_CMD: &str = "if [ -L /bin/rootshell ]; then echo RS_SYMLINK; elif [ ! -e /bin/rootshell ]; then echo RS_ABSENT; elif [ ! -L /bin/rootshell ] && [ -f /bin/rootshell ] && [ -u /bin/rootshell ]; then chmod u-s /bin/rootshell && echo RS_CLEARED || echo RS_CHMODFAIL; elif [ -f /bin/rootshell ] && [ ! -u /bin/rootshell ]; then echo RS_NOTSUID; else echo RS_ERR; fi";

/// Pre-remediation capture of `/bin/rootshell` for the `--apply` undo record.
/// Same fail-closed shape as `ROOTSHELL_PROBE`: present -> `ls -ld` (whose own
/// exit status propagates), confirmed absent -> a marker line, and a failing
/// `[` (which `if`/`elif` read as false) -> `exit 1`, never a false "absent".
pub(crate) fn pre_state_cmd(path: &str) -> String {
    // Single-quoted for the shell (the real caller passes a fixed path, but a test
    // passes a temp path that may contain spaces).
    let quote = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
    let p = quote(path);
    let absent = quote(&format!("({path} absent)"));
    format!(
        "if [ -e {p} ] || [ -L {p} ]; then ls -ld {p} 2>&1; \
         elif [ ! -e {p} ] && [ ! -L {p} ]; then echo {absent}; \
         else exit 1; fi"
    )
}

/// Is `token` one of the output's lines (trimmed)? Sentinels are matched as
/// whole lines, never as substrings: every `RS_*` token also appears inside the
/// command text itself, so a shell that echoes its input (a PTY, `set -x`) must
/// not be able to satisfy a check with the echoed command.
fn has_line(output: &str, token: &str) -> bool {
    output.lines().any(|l| l.trim() == token)
}

/// The carrier OTA updater state as seen in a directory listing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OtaState {
    /// The updater binaries are renamed `.orx-disabled` (T-OR-018 block in place).
    Blocked,
    /// At least one updater binary is present under its real name (not blocked).
    Active,
    /// No updater binary found under either name.
    Absent,
    /// Could not determine from the listing.
    Unknown,
}

/// Does a BusyBox `netstat -ltn` listing show a LISTEN socket on `port`?
/// Only the columns of a `tcp`/`tcp6` row are read: the local address (column 4)
/// must end in `:<port>` and the state (column 6) must be exactly `LISTEN`, for
/// both IPv4 and IPv6 forms (`0.0.0.0:24`, `:::24`, `127.0.0.1:24`). A foreign
/// address that happens to end in `:<port>` is not a listener.
pub fn port_in_listen(netstat: &str, port: u16) -> bool {
    let want = port.to_string();
    netstat.lines().any(|line| {
        let cols: Vec<&str> = line.split_whitespace().collect();
        cols.len() >= 6
            && cols[0].starts_with("tcp")
            && cols[5] == "LISTEN"
            && cols[3].rsplit_once(':').is_some_and(|(_, p)| p == want)
    })
}

/// Classify the OTA updater state from a `ls -1d <real...> <.orx-disabled...>
/// 2>&1` listing (one path or error per line). Blocked needs, for EVERY updater,
/// its `.orx-disabled` twin listed AND its real name confirmed absent by a
/// "No such file" error line: a real name that errored for another reason (I/O,
/// permission) is unresolved, not absent.
pub fn ota_state_from_ls(ls: &str) -> OtaState {
    const BASES: [&str; 3] = [
        "/usr/bin/oma_dm",
        "/usr/bin/dmclient",
        "/usr/bin/mdm-daemon",
    ];
    // Exact trimmed-line match only. `ls -1d` prints one path per line; an error
    // line ("ls: cannot stat /usr/bin/oma_dm.orx-disabled", "ls: ...: No such
    // file") never equals a bare path, so a listing error can never be mistaken
    // for the file existing.
    let present = |p: &str| ls.lines().any(|l| l.trim() == p);
    // A "No such file" error naming exactly `p` (BusyBox `ls: /p: No such file
    // ...`, GNU `ls: cannot access '/p': No such file ...`). The character after
    // the path must close it, so `/usr/bin/oma_dm` is not matched by an error
    // about `/usr/bin/oma_dm.orx-disabled`; and the character BEFORE it must
    // open it (start of line, whitespace or a quote), so an error about
    // `/tmp/usr/bin/oma_dm` does not confirm `/usr/bin/oma_dm` absent.
    let confirmed_absent = |p: &str| {
        ls.lines().any(|l| {
            l.contains("No such file")
                && l.match_indices(p).any(|(i, _)| {
                    let opens = l[..i]
                        .chars()
                        .next_back()
                        .is_none_or(|c| c.is_whitespace() || c == '\'');
                    opens && matches!(l[i + p.len()..].chars().next(), Some(':' | '\''))
                })
        })
    };
    // Classify EACH updater: real-name present (active); `.orx-disabled` twin
    // present AND real name confirmed absent (blocked); anything else is
    // unresolved -- a clean absence of both names, or a listing error on either
    // name -- and is never assumed safe.
    let mut active = 0usize;
    let mut blocked = 0usize;
    for base in BASES {
        if present(base) {
            active += 1;
        } else if present(&format!("{base}.orx-disabled")) && confirmed_absent(base) {
            blocked += 1;
        }
    }
    let unresolved = BASES.len() - active - blocked;
    let any_twin = BASES.iter().any(|b| present(&format!("{b}.orx-disabled")));
    if active > 0 {
        // Any updater under its real name means it is NOT blocked.
        OtaState::Active
    } else if !any_twin && BASES.iter().all(|b| confirmed_absent(b)) {
        // Every real name confirmed absent and no disabled twin listed.
        OtaState::Absent
    } else if unresolved > 0 {
        // Some confirmed `.orx-disabled`, but at least one candidate could not be
        // confirmed either way -- do not report Blocked off an incomplete listing.
        OtaState::Unknown
    } else {
        // All three confirmed `.orx-disabled`.
        OtaState::Blocked
    }
}

/// Read-only security-posture assessment over a device shell. Never writes.
/// Returns `(level, message)` lines; a `Fail` is a confirmed exposure, a `Warn`
/// an indeterminate result that could not be confirmed safe.
pub fn assess(shell: &mut dyn Shell) -> Vec<(Level, String)> {
    let mut out = Vec::new();

    // 1. setuid /bin/rootshell. Decide with device `test` primitives rather than
    //    parsing `ls`: `[ -u ]` tests the setuid bit directly (following a symlink
    //    to its target), `[ -L ]` detects a symlink, `[ -e ]` existence. Fail
    //    closed: a symlink is Warn (inspect the target, not auto-resolved); any
    //    tooling failure (missing `test`/`sh`, non-zero exit) is Warn, never Ok.
    match shell.run(ROOTSHELL_PROBE) {
        Ok(r) if r.status != 0 => out.push((
            Level::Warn,
            format!(
                "cannot inspect /bin/rootshell (exit {}): {:.80}",
                r.status,
                crate::check::san(r.output.trim())
            ),
        )),
        Ok(r) if has_line(&r.output, "RS_SETUID") => out.push((
            Level::Fail,
            "/bin/rootshell is setuid-root (local privilege escalation; `--apply` clears it)"
                .to_string(),
        )),
        Ok(r) if has_line(&r.output, "RS_PLAIN") => out.push((
            Level::Ok,
            "/bin/rootshell present but not setuid".to_string(),
        )),
        Ok(r) if has_line(&r.output, "RS_SYMLINK") => out.push((
            Level::Warn,
            "/bin/rootshell is a symlink; inspect its target manually (not auto-resolved)"
                .to_string(),
        )),
        Ok(r) if has_line(&r.output, "RS_ABSENT") => {
            out.push((Level::Ok, "/bin/rootshell not present".to_string()))
        }
        Ok(r) => out.push((
            Level::Warn,
            format!(
                "cannot confirm /bin/rootshell state (unexpected output: {:.80})",
                crate::check::san(r.output.trim())
            ),
        )),
        Err(e) => out.push((Level::Warn, format!("cannot inspect /bin/rootshell: {e}"))),
    }

    // 2. Installer transfer listener (:8081). The :24 root-shell listener is
    //    deliberately NOT assessed here: `orx harden` runs OVER :24, so :24 is
    //    expected to be listening for this session (flagging it would be
    //    self-contradictory and could never clear). Its closed-state on a settled
    //    device is checked by `orx check` over TCP from the host when no orx shell
    //    is open. Fail closed: a netstat that fails cannot confirm closed -> Warn.
    match shell.run(LISTENER_PROBE) {
        Ok(r) if r.status == 0 && r.output.to_ascii_lowercase().contains("proto") => {
            if port_in_listen(&r.output, 8081) {
                out.push((
                    Level::Fail,
                    "installer transfer listener on TCP 8081 (stale; clears on reboot or close)"
                        .to_string(),
                ));
            } else {
                out.push((
                    Level::Ok,
                    "no listener on TCP 8081 (installer transfer)".to_string(),
                ));
            }
        }
        Ok(r) => out.push((
            Level::Warn,
            format!(
                "cannot confirm :8081 closed (netstat exit {}): {:.80}",
                r.status,
                crate::check::san(r.output.trim())
            ),
        )),
        Err(e) => out.push((Level::Warn, format!("cannot read listeners: {e}"))),
    }

    // 3. OTA updater state (T-OR-086). The T-OR-018 block renames the updaters.
    //    `ls -1d` prints one path per line (exact-line matching below); a 127
    //    exit means `ls` itself is missing -> cannot inspect -> Warn.
    match shell.run(OTA_PROBE) {
        Ok(r) if r.status == 127 => out.push((
            Level::Warn,
            "cannot inspect OTA updater (`ls` not found)".to_string(),
        )),
        // `ls` exits 1 (BusyBox) or 2 (GNU) when a listed path is missing, which
        // is the normal case here; anything higher is a tooling failure, reported
        // as such rather than classified as "no updater found".
        Ok(r) if r.status > 2 || r.status < 0 => out.push((
            Level::Warn,
            format!(
                "cannot inspect OTA updater (`ls` exit {}): {:.80}",
                r.status,
                crate::check::san(r.output.trim())
            ),
        )),
        Ok(r) => out.push(match ota_state_from_ls(&r.output) {
            OtaState::Blocked => (
                Level::Ok,
                "carrier OTA updater blocked (binaries renamed .orx-disabled, T-OR-018)"
                    .to_string(),
            ),
            OtaState::Active => (
                Level::Fail,
                "carrier OTA updater present and enabled (oma_dm/dmclient/mdm-daemon not blocked)"
                    .to_string(),
            ),
            OtaState::Absent => (
                Level::Warn,
                "no OTA updater binary found (unexpected; verify the firmware build)".to_string(),
            ),
            OtaState::Unknown => (
                Level::Warn,
                "OTA updater state indeterminate from listing".to_string(),
            ),
        }),
        Err(e) => out.push((Level::Warn, format!("cannot inspect OTA updater: {e}"))),
    }

    out
}

/// Capture the pre-remediation state of `/bin/rootshell` for the undo record.
/// Both a present file and a confirmed-absent one succeed; any other outcome (a
/// failing `[`, an `ls` error, a transport error) is an `Err`, on which the
/// caller must abort before any device write.
pub fn capture_pre_state(shell: &mut dyn Shell) -> Result<String, String> {
    match shell.run(&pre_state_cmd("/bin/rootshell")) {
        Ok(r) if r.status == 0 && !r.output.trim().is_empty() => Ok(r.output),
        Ok(r) => Err(format!(
            "exit {}: {:.80}",
            r.status,
            crate::check::san(r.output.trim())
        )),
        Err(e) => Err(e),
    }
}

/// Write the `--apply` undo record into `dir` as a new 0600 file. Never
/// overwrites: the name carries a sub-second timestamp and the file is created
/// with `create_new`, so a second run cannot clobber an earlier record (which may
/// be the only copy of the original `-rwsr-xr-x` state).
pub fn write_undo_record(dir: &std::path::Path, pre: &str) -> Result<std::path::PathBuf, String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| format!("system clock before 1970: {e}"))?;
    let (secs, nanos) = (now.as_secs(), now.subsec_nanos());
    let path = dir.join(format!("harden-before-{secs}.{nanos:09}.txt"));
    let body = format!(
        "orx harden --apply undo record ({secs})\n\
         pre-remediation `ls -ld /bin/rootshell`:\n{pre}\n\
         if the setuid bit was cleared, restore it over the :24 shell: chmod u+s /bin/rootshell\n"
    );
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .map_err(|e| format!("cannot create {}: {e}", path.display()))?;
    f.write_all(body.as_bytes())
        .and_then(|()| f.sync_all())
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

/// The documented removal path (T-OR-083). Runs only on `--apply`. Clears the
/// setuid bit on `/bin/rootshell` -- the only *persistent* exposure of the four.
///
/// It deliberately does NOT kill the TCP 24 / 8081 listeners: `orx` reaches the
/// device *over* the `:24` root shell, so killing that listener would sever the
/// very connection this command runs on before any later step could complete.
/// Those listeners are transient (not reboot-persistent), so the removal path
/// for them is to close the shell or reboot -- reported by `assess`, not acted
/// on here. It does NOT touch the OTA updaters (the reversible T-OR-018 block)
/// and never removes Rayhunter itself.
pub fn remediate(shell: &mut dyn Shell) -> Vec<(Level, String)> {
    let mut out = Vec::new();

    // Clear setuid on /bin/rootshell -- but ONLY on a regular file that is
    // actually setuid. The order matters for safety:
    //  * `[ -L ]` first and REFUSE: `chmod` follows symlinks, so chmod-ing a
    //    symlinked /bin/rootshell would strip setuid off its target (e.g.
    //    /bin/busybox). A symlink is a Fail, never silently "cleared".
    //  * `[ ! -e ]` -> absent, nothing to do.
    //  * `[ ! -u ]` -> already not setuid, do NOT chmod (so `chmod u+s` is never
    //    wrongly suggested as a rollback on a file we did not change).
    //  * else `chmod u-s` -- the exact inverse of the `chmod u+s` rollback, and
    //    it does not touch the setgid bit (which `a-s` would have).
    match shell.run(REMEDIATE_CMD) {
        Ok(r) if r.status != 0 => out.push((
            Level::Fail,
            format!("remediation command failed (exit {}); not cleared", r.status),
        )),
        Ok(r) if has_line(&r.output, "RS_CLEARED") => out.push((
            Level::Ok,
            "cleared setuid bit on /bin/rootshell (rollback over :24: `chmod u+s /bin/rootshell`)"
                .to_string(),
        )),
        Ok(r) if has_line(&r.output, "RS_NOTSUID") => out.push((
            Level::Ok,
            "/bin/rootshell is not setuid; nothing to clear".to_string(),
        )),
        Ok(r) if has_line(&r.output, "RS_ABSENT") => out.push((
            Level::Ok,
            "/bin/rootshell not present; nothing to clear".to_string(),
        )),
        Ok(r) if has_line(&r.output, "RS_SYMLINK") => out.push((
            Level::Fail,
            "/bin/rootshell is a symlink; refusing to chmod (would affect its target) -- inspect manually"
                .to_string(),
        )),
        Ok(r) if has_line(&r.output, "RS_CHMODFAIL") => out.push((
            Level::Fail,
            "chmod u-s /bin/rootshell FAILED (read-only rootfs or EPERM); not cleared".to_string(),
        )),
        Ok(r) => out.push((
            Level::Fail,
            format!(
                "remediation produced unexpected output (not cleared): {:.80}",
                crate::check::san(r.output.trim())
            ),
        )),
        Err(e) => out.push((Level::Fail, format!("could not run remediation: {e}"))),
    }

    out.push((
        Level::Ok,
        "note: any :24/:8081 listener is transient -- close the shell or reboot to clear it"
            .to_string(),
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::CmdResult;
    use crate::transport::fake::FakeShell;

    #[test]
    fn listen_parsing() {
        let ns = "Proto Recv-Q Send-Q Local Address Foreign Address State\n\
                  tcp 0 0 0.0.0.0:8080 0.0.0.0:* LISTEN\n\
                  tcp 0 0 0.0.0.0:24 0.0.0.0:* LISTEN\n\
                  tcp 0 0 127.0.0.1:53 0.0.0.0:* LISTEN\n";
        assert!(port_in_listen(ns, 24));
        assert!(port_in_listen(ns, 8080));
        assert!(!port_in_listen(ns, 8081));
        assert!(!port_in_listen(ns, 2)); // must not match the :24 suffix
        // IPv6 wildcard form.
        assert!(port_in_listen("tcp 0 0 :::8081 :::* LISTEN\n", 8081));
        // Only the local-address column counts, and only in state LISTEN: an
        // established connection whose FOREIGN port is 8081 is not a listener.
        let est = "tcp 0 0 192.168.1.1:24 192.168.1.10:8081 ESTABLISHED\n\
                   tcp 0 0 192.168.1.1:8081 192.168.1.10:5000 ESTABLISHED\n";
        assert!(!port_in_listen(est, 8081));
        // A LISTEN token outside the state column (e.g. in a header) is ignored.
        assert!(!port_in_listen("Proto LISTEN x 0.0.0.0:8081 y z\n", 8081));
    }

    /// BusyBox `ls -1d` output for the blocked state: the three twins listed,
    /// the three real names reported missing.
    const OTA_BLOCKED: &str = "ls: /usr/bin/oma_dm: No such file or directory\n\
        ls: /usr/bin/dmclient: No such file or directory\n\
        ls: /usr/bin/mdm-daemon: No such file or directory\n\
        /usr/bin/oma_dm.orx-disabled\n/usr/bin/dmclient.orx-disabled\n\
        /usr/bin/mdm-daemon.orx-disabled";

    #[test]
    fn ota_classification() {
        assert_eq!(ota_state_from_ls(OTA_BLOCKED), OtaState::Blocked);
        // GNU quoting of the missing path also counts as confirmed absence.
        let gnu = OTA_BLOCKED.replace(
            "ls: /usr/bin/oma_dm:",
            "ls: cannot access '/usr/bin/oma_dm':",
        );
        assert_eq!(ota_state_from_ls(&gnu), OtaState::Blocked);
        let active = "/usr/bin/oma_dm\n/usr/bin/dmclient\n/usr/bin/mdm-daemon";
        assert_eq!(ota_state_from_ls(active), OtaState::Active);
        let absent = "ls: /usr/bin/oma_dm: No such file or directory\n\
             ls: /usr/bin/oma_dm.orx-disabled: No such file or directory\n\
             ls: /usr/bin/dmclient: No such file or directory\n\
             ls: /usr/bin/dmclient.orx-disabled: No such file or directory\n\
             ls: /usr/bin/mdm-daemon: No such file or directory\n\
             ls: /usr/bin/mdm-daemon.orx-disabled: No such file or directory";
        assert_eq!(ota_state_from_ls(absent), OtaState::Absent);
        // Output that confirms nothing is not "absent".
        assert_eq!(ota_state_from_ls("ls: no matches"), OtaState::Unknown);
        // A real binary coexisting with its disabled twin is NOT blocked.
        let twin = format!("{OTA_BLOCKED}\n/usr/bin/dmclient");
        assert_eq!(ota_state_from_ls(&twin), OtaState::Active);
        // Twins all present but one real name errored for another reason (I/O):
        // that real name is unresolved, so the state must not read as Blocked.
        let partial = OTA_BLOCKED.replace(
            "ls: /usr/bin/dmclient: No such file or directory",
            "ls: /usr/bin/dmclient: Input/output error",
        );
        assert_eq!(ota_state_from_ls(&partial), OtaState::Unknown);
        // One confirmed blocked, two candidates un-inspectable (I/O error, not a
        // clean "No such file"): must be Unknown, never Blocked.
        let indeterminate = "/usr/bin/oma_dm.orx-disabled\n\
             ls: /usr/bin/dmclient.orx-disabled: Input/output error\n\
             ls: /usr/bin/mdm-daemon.orx-disabled: Input/output error";
        assert_eq!(ota_state_from_ls(indeterminate), OtaState::Unknown);
        // An error about a path that merely ENDS in the real name (here under
        // /tmp) does not confirm the real name absent.
        let suffix = OTA_BLOCKED.replace(
            "ls: /usr/bin/oma_dm: No such file",
            "ls: /tmp/usr/bin/oma_dm: No such file",
        );
        assert_eq!(ota_state_from_ls(&suffix), OtaState::Unknown);
        let quoted_suffix = gnu.replace("'/usr/bin/oma_dm'", "'/x/usr/bin/oma_dm'");
        assert_eq!(ota_state_from_ls(&quoted_suffix), OtaState::Unknown);
    }

    fn resp(sh: &mut FakeShell, cmd: &str, output: &str, status: i32) {
        sh.responses.insert(
            cmd.to_string(),
            CmdResult {
                output: output.to_string(),
                status,
            },
        );
    }

    const HDR: &str = "Proto Recv-Q Send-Q Local Address Foreign Address State\n";

    #[test]
    fn assess_clean_hardened_device() {
        let mut sh = FakeShell::default();
        resp(&mut sh, ROOTSHELL_PROBE, "RS_ABSENT", 0);
        resp(
            &mut sh,
            LISTENER_PROBE,
            &format!("{HDR}tcp 0 0 0.0.0.0:8080 0.0.0.0:* LISTEN\n"),
            0,
        );
        resp(&mut sh, OTA_PROBE, OTA_BLOCKED, 1);
        let report = assess(&mut sh);
        assert!(
            report.iter().all(|(l, _)| *l == Level::Ok),
            "clean hardened device: every item must be Ok: {report:?}"
        );
    }

    #[test]
    fn assess_flags_exposures() {
        let mut sh = FakeShell::default();
        resp(&mut sh, ROOTSHELL_PROBE, "RS_SETUID", 0);
        resp(
            &mut sh,
            LISTENER_PROBE,
            &format!("{HDR}tcp 0 0 0.0.0.0:8081 0.0.0.0:* LISTEN\n"),
            0,
        );
        resp(
            &mut sh,
            OTA_PROBE,
            "/usr/bin/oma_dm\n/usr/bin/dmclient\n/usr/bin/mdm-daemon",
            0,
        );
        let report = assess(&mut sh);
        let fails = report.iter().filter(|(l, _)| *l == Level::Fail).count();
        assert_eq!(
            fails, 3,
            "setuid + :8081 listener + active OTA = 3 fails: {report:?}"
        );
    }

    #[test]
    fn assess_symlink_rootshell_is_warn_not_ok() {
        let mut sh = FakeShell::default();
        resp(&mut sh, ROOTSHELL_PROBE, "RS_SYMLINK", 0);
        resp(&mut sh, LISTENER_PROBE, HDR, 0);
        resp(
            &mut sh,
            OTA_PROBE,
            "/usr/bin/oma_dm.orx-disabled\n/usr/bin/dmclient.orx-disabled\n/usr/bin/mdm-daemon.orx-disabled",
            0,
        );
        let report = assess(&mut sh);
        assert!(
            report
                .iter()
                .any(|(l, m)| *l == Level::Warn && m.contains("symlink")),
            "a symlink rootshell must be Warn, not Ok: {report:?}"
        );
    }

    #[test]
    fn remediate_clears_setuid_and_never_kills_its_own_shell() {
        let mut sh = FakeShell::default();
        resp(&mut sh, REMEDIATE_CMD, "RS_CLEARED", 0);
        let report = remediate(&mut sh);
        assert!(report.iter().all(|(l, _)| *l != Level::Fail));
        // Uses the reversible `u-s` (exact inverse of the `u+s` rollback), not `a-s`.
        assert!(
            sh.cmds
                .iter()
                .any(|c| c.contains("chmod u-s /bin/rootshell"))
        );
        assert!(!sh.cmds.iter().any(|c| c.contains("chmod a-s")));
        // Must NOT kill the :24 listener it is connected over.
        assert!(!sh.cmds.iter().any(|c| c.contains("pkill")));
    }

    #[test]
    fn remediate_refuses_symlink_and_noops_plain() {
        let mut sh = FakeShell::default();
        resp(&mut sh, REMEDIATE_CMD, "RS_SYMLINK", 0);
        assert!(
            remediate(&mut sh)
                .iter()
                .any(|(l, m)| *l == Level::Fail && m.contains("symlink")),
            "a symlink rootshell must be refused (Fail), never chmod'd"
        );
        let mut sh2 = FakeShell::default();
        resp(&mut sh2, REMEDIATE_CMD, "RS_NOTSUID", 0);
        let r2 = remediate(&mut sh2);
        assert!(r2.iter().all(|(l, _)| *l != Level::Fail));
        // An already-plain file must NOT be reported as "cleared" (which would
        // wrongly suggest the `u+s` rollback).
        assert!(!r2.iter().any(|(_, m)| m.contains("cleared setuid")));
    }

    #[test]
    fn remediate_reports_chmod_failure_as_fail() {
        let mut sh = FakeShell::default();
        resp(&mut sh, REMEDIATE_CMD, "RS_CHMODFAIL", 0);
        let report = remediate(&mut sh);
        assert!(
            report.iter().any(|(l, _)| *l == Level::Fail),
            "a failed chmod must be a Fail, not masked as absent: {report:?}"
        );
    }

    #[test]
    fn assess_fails_closed_when_probes_error() {
        // Realistic failure shapes: a failing `[` in ROOTSHELL_PROBE lands on the
        // explicit `else echo RS_ERR` (exit 0, NOT 127); netstat/ls invoked
        // directly are missing-command 127. None may read as Ok.
        let mut sh = FakeShell::default();
        resp(&mut sh, ROOTSHELL_PROBE, "RS_ERR", 0);
        resp(&mut sh, LISTENER_PROBE, "sh: netstat: not found", 127);
        resp(&mut sh, OTA_PROBE, "sh: ls: not found", 127);
        let report = assess(&mut sh);
        let oks = report.iter().filter(|(l, _)| *l == Level::Ok).count();
        assert_eq!(
            oks, 0,
            "fail-closed: no Ok when nothing could be confirmed: {report:?}"
        );
        assert!(report.iter().all(|(l, _)| *l == Level::Warn));
    }

    #[test]
    fn remediate_rs_err_is_fail_not_chmod() {
        // A failing `[` chain lands on `else echo RS_ERR`; it must be a Fail.
        let mut sh = FakeShell::default();
        resp(&mut sh, REMEDIATE_CMD, "RS_ERR", 0);
        assert!(remediate(&mut sh).iter().any(|(l, _)| *l == Level::Fail));
    }

    #[test]
    fn an_echoed_command_cannot_satisfy_a_sentinel() {
        // A shell that echoes its input prints the whole command (which contains
        // every RS_* token) before the real result line.
        let mut sh = FakeShell::default();
        resp(
            &mut sh,
            REMEDIATE_CMD,
            &format!("{REMEDIATE_CMD}\nRS_SYMLINK"),
            0,
        );
        let r = remediate(&mut sh);
        assert!(
            !r.iter().any(|(_, m)| m.contains("cleared setuid")),
            "{r:?}"
        );
        assert!(
            r.iter()
                .any(|(l, m)| *l == Level::Fail && m.contains("symlink"))
        );
        // Echo alone, no result line: unexpected output, a Fail.
        let mut sh2 = FakeShell::default();
        resp(&mut sh2, REMEDIATE_CMD, REMEDIATE_CMD, 0);
        assert!(remediate(&mut sh2).iter().any(|(l, _)| *l == Level::Fail));
        // Same for the read-only probe: an echo is never "not present".
        let mut sh3 = FakeShell::default();
        resp(&mut sh3, ROOTSHELL_PROBE, ROOTSHELL_PROBE, 0);
        resp(&mut sh3, LISTENER_PROBE, HDR, 0);
        resp(&mut sh3, OTA_PROBE, OTA_BLOCKED, 1);
        let a = assess(&mut sh3);
        assert!(!a.iter().any(|(_, m)| m.contains("not present")), "{a:?}");
    }

    #[test]
    fn ota_tooling_failure_is_reported_not_classified() {
        let mut sh = FakeShell::default();
        resp(&mut sh, ROOTSHELL_PROBE, "RS_ABSENT", 0);
        resp(&mut sh, LISTENER_PROBE, HDR, 0);
        resp(&mut sh, OTA_PROBE, "sh: ls: Permission denied", 126);
        let a = assess(&mut sh);
        assert!(
            a.iter()
                .any(|(l, m)| *l == Level::Warn && m.contains("exit 126")),
            "{a:?}"
        );
        assert!(!a.iter().any(|(_, m)| m.contains("no OTA updater binary")));
    }

    #[test]
    fn pre_state_cmd_fails_closed_under_a_real_shell() {
        // A space in the directory name: the path must be quoted for the shell.
        let dir = std::env::temp_dir().join(format!("orx harden-pre-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let run = |p: &std::path::Path| {
            let o = std::process::Command::new("sh")
                .arg("-c")
                .arg(pre_state_cmd(&p.display().to_string()))
                .output()
                .unwrap();
            (
                o.status.code(),
                String::from_utf8_lossy(&o.stdout).into_owned(),
            )
        };
        // Present: `ls -ld` output, exit 0.
        let f = dir.join("rootshell");
        std::fs::write(&f, "x").unwrap();
        let (code, out) = run(&f);
        assert_eq!(code, Some(0));
        assert!(
            out.contains("rootshell") && !out.contains("absent"),
            "{out}"
        );
        // Confirmed absent: the marker line, exit 0.
        let (code, out) = run(&dir.join("nope"));
        assert_eq!(code, Some(0));
        assert!(out.contains("absent"), "{out}");
        // A dangling symlink is present (as a link), not absent.
        let l = dir.join("dangling");
        std::os::unix::fs::symlink(dir.join("missing-target"), &l).unwrap();
        let (code, out) = run(&l);
        assert_eq!(code, Some(0));
        assert!(!out.contains("absent"), "{out}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn capture_pre_state_refuses_errors() {
        let cmd = pre_state_cmd("/bin/rootshell");
        let mut sh = FakeShell::default();
        resp(&mut sh, &cmd, "", 1); // the `else exit 1` branch
        assert!(capture_pre_state(&mut sh).is_err());
        let mut sh = FakeShell::default();
        resp(&mut sh, &cmd, "", 0); // no output at all
        assert!(capture_pre_state(&mut sh).is_err());
        let mut sh = FakeShell::default();
        resp(&mut sh, &cmd, "(/bin/rootshell absent)\n", 0);
        assert!(capture_pre_state(&mut sh).unwrap().contains("absent"));
    }

    #[test]
    fn undo_records_are_private_and_never_overwritten() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("orx-harden-undo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let a = write_undo_record(&dir, "-rwsr-xr-x 1 root root /bin/rootshell").unwrap();
        let b = write_undo_record(&dir, "-rwxr-xr-x 1 root root /bin/rootshell").unwrap();
        assert_ne!(a, b);
        assert!(std::fs::read_to_string(&a).unwrap().contains("-rwsr-xr-x"));
        let mode = std::fs::metadata(&a).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
