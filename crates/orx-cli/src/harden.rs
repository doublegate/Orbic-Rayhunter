//! `orx harden`: assess (and, with `--apply`, remediate) the stock-firmware
//! security exposure that installing Rayhunter can leave behind on the device.
//!
//! Four surfaces, all confirmed by the on-device recon and the v1.5.0 NAND-image
//! reverse engineering (see `ref-docs/orbic-nand-image-re-2026-11-28.md` and its
//! errata, and `docs/SECURITY-MODEL.md`):
//!
//! 1. **Network root shell** -- the install path opens a BusyBox `nc` listener on
//!    TCP 24 that spawns `/bin/sh` as root. It is not reboot-persistent, but a
//!    lingering one is a root-without-auth exposure on the LAN.
//! 2. **Installer transfer listener** -- `orx install` opens TCP 8081 transiently;
//!    a stale listener should not survive an install.
//! 3. **setuid `/bin/rootshell`** -- the upstream rootshell helper is a setuid-root
//!    binary. Left setuid, any local process can escalate.
//! 4. **Carrier OTA updater** -- `oma_dm`/`dmclient`/`mdm-daemon`. The T-OR-018
//!    block renames each to `<name>.orx-disabled`; the NAND image confirms the
//!    renamed state ships on the hardened unit. Auto-FOTA is already off in
//!    `/etc/xml/fota/fota_cfg.xml` (autocheck/autodown/autoinstall = 0).
//!
//! The port posture (24/8081) is also checked over TCP by `orx check` without a
//! shell; this module is the shell-side filesystem/process view and the only
//! place that can *remediate*. Assessment is read-only; remediation runs only on
//! `--apply` and is the documented removal path for USB installs.

use crate::check::Level;
use crate::transport::Shell;

/// One port we expect to find no listener on after a settled install.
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

/// Parse the first field of a `ls -l` line (the mode string, e.g.
/// `-rwsr-xr-x`) and report whether the setuid bit is set (the owner-exec slot
/// is `s`/`S`). Returns `None` unless the field is a *well-formed* 10-char mode
/// string: a valid type sigil followed by 9 permission characters each drawn
/// from `rwxsStT-`. This rejects error tokens (`ls:`, `permission`, `cannot`)
/// so a failed stat can never be mistaken for "present and not setuid".
pub fn mode_is_setuid(ls_line: &str) -> Option<bool> {
    let field = ls_line.split_whitespace().next()?;
    let bytes = field.as_bytes();
    // Exactly type + 9 perms (allow one trailing ACL/attr marker like '.'/'+').
    if bytes.len() != 10 && !(bytes.len() == 11 && matches!(bytes[10], b'.' | b'+' | b'@')) {
        return None;
    }
    if !matches!(bytes[0], b'-' | b'l' | b'd' | b'c' | b'b' | b'p' | b's') {
        return None;
    }
    // All nine permission slots must be real mode characters.
    if !bytes[1..10]
        .iter()
        .all(|c| matches!(c, b'r' | b'w' | b'x' | b's' | b'S' | b't' | b'T' | b'-'))
    {
        return None;
    }
    // Owner-execute slot (index 3): 's' or 'S' means setuid is set.
    Some(matches!(bytes[3], b's' | b'S'))
}

/// Does a BusyBox `netstat -ltn` listing show a LISTEN socket on `port`?
/// Matches the local-address column ending in `:<port>` on a LISTEN line, for
/// both IPv4 and IPv6 forms (`0.0.0.0:24`, `:::24`, `127.0.0.1:24`).
pub fn port_in_listen(netstat: &str, port: u16) -> bool {
    let needle = format!(":{port}");
    netstat.lines().any(|line| {
        if !line.contains("LISTEN") {
            return false;
        }
        line.split_whitespace().any(|col| {
            col.rsplit_once(':')
                .is_some_and(|(_, p)| p == port.to_string())
                && col.ends_with(&needle)
        })
    })
}

/// Classify the OTA updater state from a listing of candidate paths produced by
/// `ls -d <real...> <.orx-disabled...> 2>&1` (one path or error per token).
/// Blocked wins only when a real name is absent AND a disabled twin is present.
pub fn ota_state_from_ls(ls: &str) -> OtaState {
    const BASES: [&str; 3] = [
        "/usr/bin/oma_dm",
        "/usr/bin/dmclient",
        "/usr/bin/mdm-daemon",
    ];
    let present = |p: &str| {
        ls.lines().any(|l| {
            let l = l.trim();
            l == p
                || l.ends_with(&format!("/{}", p.rsplit('/').next().unwrap_or(p)))
                    && !l.contains("No such")
                    && !l.contains("can't")
        })
    };
    // Classify EACH updater: real-name present (active), `.orx-disabled` twin
    // present (blocked), or neither resolved (unresolved -- could be a clean
    // absence or a per-candidate listing error; we must not assume absence).
    // active = present under the real name; unresolved = confirmed under neither
    // name (clean absence OR a per-candidate listing error -- not assumed absent).
    // The remainder (not active, not unresolved) are the confirmed `.orx-disabled`.
    let mut active = 0usize;
    let mut unresolved = 0usize;
    for base in BASES {
        if present(base) {
            active += 1;
        } else if !present(&format!("{base}.orx-disabled")) {
            unresolved += 1;
        }
    }
    if active > 0 {
        // Any updater under its real name means it is NOT blocked.
        OtaState::Active
    } else if unresolved == BASES.len() {
        // Nothing seen under either name at all.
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

    // 1. setuid /bin/rootshell. Fail closed: only an exit-0 stat with a parseable
    //    mode decides setuid vs not; a genuine "No such file" is Ok (absent); any
    //    other error or unexpected output is Warn (could not confirm) -- never Ok.
    match shell.run("ls -l /bin/rootshell 2>&1") {
        Ok(r) if r.status == 0 => match mode_is_setuid(&r.output) {
            Some(true) => out.push((
                Level::Fail,
                "/bin/rootshell is setuid-root (local privilege escalation; `--apply` clears it)"
                    .to_string(),
            )),
            Some(false) => out.push((
                Level::Ok,
                "/bin/rootshell present but not setuid".to_string(),
            )),
            None => out.push((
                Level::Warn,
                format!(
                    "cannot confirm /bin/rootshell mode (unexpected `ls` output: {:.80})",
                    r.output.trim()
                ),
            )),
        },
        Ok(r) if r.output.contains("No such file") || r.output.contains("not found") => {
            out.push((Level::Ok, "/bin/rootshell not present".to_string()))
        }
        Ok(r) => out.push((
            Level::Warn,
            format!(
                "cannot stat /bin/rootshell (exit {}): {:.80}",
                r.status,
                r.output.trim()
            ),
        )),
        Err(e) => out.push((Level::Warn, format!("cannot stat /bin/rootshell: {e}"))),
    }

    // 2. root shell / installer listeners (shell-side process view; `orx check`
    //    also probes these over TCP). Fail closed: a `netstat` that fails or
    //    returns no table cannot confirm "closed", so it is Warn, not Ok.
    match shell.run("netstat -ltn 2>&1") {
        Ok(r) if r.status == 0 && r.output.to_ascii_lowercase().contains("proto") => {
            for (port, label) in [(24u16, "root shell"), (8081u16, "installer transfer")] {
                if port_in_listen(&r.output, port) {
                    out.push((
                        Level::Fail,
                        format!(
                            "{label} listener on TCP {port} (transient; clears on reboot or when \
                             the shell is closed -- not reboot-persistent)"
                        ),
                    ));
                } else {
                    out.push((Level::Ok, format!("no listener on TCP {port} ({label})")));
                }
            }
        }
        Ok(r) => out.push((
            Level::Warn,
            format!(
                "cannot confirm listeners closed (netstat exit {}): {:.80}",
                r.status,
                r.output.trim()
            ),
        )),
        Err(e) => out.push((Level::Warn, format!("cannot read listeners: {e}"))),
    }

    // 3. OTA updater state (T-OR-086). The T-OR-018 block renames the updaters.
    let ota_cmd = "ls -d /usr/bin/oma_dm /usr/bin/oma_dm.orx-disabled \
                   /usr/bin/dmclient /usr/bin/dmclient.orx-disabled \
                   /usr/bin/mdm-daemon /usr/bin/mdm-daemon.orx-disabled 2>&1";
    match shell.run(ota_cmd) {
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

    // Clear setuid on /bin/rootshell if present (the one persistent exposure).
    // Existence and the chmod result are reported SEPARATELY so a failed chmod
    // (read-only rootfs, EPERM) surfaces as Fail instead of collapsing into an
    // `|| echo absent` branch and reading as success.
    let cmd = "if [ -e /bin/rootshell ]; then \
               chmod a-s /bin/rootshell && echo RS_CLEARED || echo RS_CHMODFAIL; \
               else echo RS_ABSENT; fi";
    match shell.run(cmd) {
        Ok(r) if r.output.contains("RS_CLEARED") => out.push((
            Level::Ok,
            "cleared setuid bit on /bin/rootshell".to_string(),
        )),
        Ok(r) if r.output.contains("RS_ABSENT") => out.push((
            Level::Ok,
            "/bin/rootshell not present; nothing to clear".to_string(),
        )),
        Ok(r) if r.output.contains("RS_CHMODFAIL") => out.push((
            Level::Fail,
            "chmod a-s /bin/rootshell FAILED (read-only rootfs or EPERM); not cleared".to_string(),
        )),
        Ok(r) => out.push((
            Level::Fail,
            format!(
                "remediation produced unexpected output (not cleared): {:.80}",
                r.output.trim()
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
    fn mode_parsing() {
        assert_eq!(
            mode_is_setuid("-rwsr-xr-x 1 root root 1234 /bin/rootshell"),
            Some(true)
        );
        assert_eq!(mode_is_setuid("-rwSr-xr-x 1 root root 1234 x"), Some(true)); // setuid, no exec
        assert_eq!(mode_is_setuid("-rwxr-xr-x 1 root root 1234 x"), Some(false));
        assert_eq!(
            mode_is_setuid("ls: /bin/rootshell: No such file or directory"),
            None
        );
        assert_eq!(mode_is_setuid(""), None);
    }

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
    }

    #[test]
    fn ota_classification() {
        let blocked = "/usr/bin/oma_dm.orx-disabled\n/usr/bin/dmclient.orx-disabled\n\
                       /usr/bin/mdm-daemon.orx-disabled\n\
                       ls: /usr/bin/oma_dm: No such file or directory";
        assert_eq!(ota_state_from_ls(blocked), OtaState::Blocked);
        let active = "/usr/bin/oma_dm\n/usr/bin/dmclient\n/usr/bin/mdm-daemon";
        assert_eq!(ota_state_from_ls(active), OtaState::Active);
        let absent = "ls: no matches";
        assert_eq!(ota_state_from_ls(absent), OtaState::Absent);
        // One confirmed blocked, two candidates un-inspectable (I/O error, not a
        // clean "No such file"): must be Unknown, never Blocked.
        let indeterminate = "/usr/bin/oma_dm.orx-disabled\n\
             ls: /usr/bin/dmclient.orx-disabled: Input/output error\n\
             ls: /usr/bin/mdm-daemon.orx-disabled: Input/output error";
        assert_eq!(ota_state_from_ls(indeterminate), OtaState::Unknown);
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

    #[test]
    fn assess_clean_hardened_device() {
        let mut sh = FakeShell::default();
        resp(
            &mut sh,
            "ls -l /bin/rootshell 2>&1",
            "ls: /bin/rootshell: No such file or directory",
            1,
        );
        resp(
            &mut sh,
            "netstat -ltn 2>&1",
            "Proto Recv-Q Send-Q Local Address Foreign Address State\ntcp 0 0 0.0.0.0:8080 0.0.0.0:* LISTEN\n",
            0,
        );
        resp(
            &mut sh,
            "ls -d /usr/bin/oma_dm /usr/bin/oma_dm.orx-disabled /usr/bin/dmclient /usr/bin/dmclient.orx-disabled /usr/bin/mdm-daemon /usr/bin/mdm-daemon.orx-disabled 2>&1",
            "/usr/bin/oma_dm.orx-disabled\n/usr/bin/dmclient.orx-disabled\n/usr/bin/mdm-daemon.orx-disabled",
            0,
        );
        let report = assess(&mut sh);
        assert!(
            report.iter().all(|(l, _)| *l != Level::Fail),
            "clean device must not Fail: {report:?}"
        );
    }

    #[test]
    fn assess_flags_exposures() {
        let mut sh = FakeShell::default();
        resp(
            &mut sh,
            "ls -l /bin/rootshell 2>&1",
            "-rwsr-xr-x 1 root root 9000 /bin/rootshell",
            0,
        );
        resp(
            &mut sh,
            "netstat -ltn 2>&1",
            "Proto Recv-Q Send-Q Local Address Foreign Address State\ntcp 0 0 0.0.0.0:24 0.0.0.0:* LISTEN\ntcp 0 0 0.0.0.0:8081 0.0.0.0:* LISTEN\n",
            0,
        );
        resp(
            &mut sh,
            "ls -d /usr/bin/oma_dm /usr/bin/oma_dm.orx-disabled /usr/bin/dmclient /usr/bin/dmclient.orx-disabled /usr/bin/mdm-daemon /usr/bin/mdm-daemon.orx-disabled 2>&1",
            "/usr/bin/oma_dm\n/usr/bin/dmclient\n/usr/bin/mdm-daemon",
            0,
        );
        let report = assess(&mut sh);
        let fails = report.iter().filter(|(l, _)| *l == Level::Fail).count();
        assert_eq!(
            fails, 4,
            "setuid + 2 listeners + active OTA = 4 fails: {report:?}"
        );
    }

    #[test]
    fn remediate_clears_setuid_and_never_kills_its_own_shell() {
        let mut sh = FakeShell::default();
        let cmd = "if [ -e /bin/rootshell ]; then \
                   chmod a-s /bin/rootshell && echo RS_CLEARED || echo RS_CHMODFAIL; \
                   else echo RS_ABSENT; fi";
        resp(&mut sh, cmd, "RS_CLEARED", 0);
        let report = remediate(&mut sh);
        assert!(report.iter().all(|(l, _)| *l != Level::Fail));
        assert!(
            sh.cmds
                .iter()
                .any(|c| c.contains("chmod a-s /bin/rootshell"))
        );
        // Must NOT kill the :24 listener it is connected over.
        assert!(!sh.cmds.iter().any(|c| c.contains("pkill")));
    }

    #[test]
    fn remediate_reports_chmod_failure_as_fail() {
        let mut sh = FakeShell::default();
        let cmd = "if [ -e /bin/rootshell ]; then \
                   chmod a-s /bin/rootshell && echo RS_CLEARED || echo RS_CHMODFAIL; \
                   else echo RS_ABSENT; fi";
        resp(&mut sh, cmd, "RS_CHMODFAIL", 0);
        let report = remediate(&mut sh);
        assert!(
            report.iter().any(|(l, _)| *l == Level::Fail),
            "a failed chmod must be a Fail, not masked as absent: {report:?}"
        );
    }

    #[test]
    fn assess_fails_closed_when_probes_error() {
        // netstat missing and ls erroring (not ENOENT) must NOT read as Ok.
        let mut sh = FakeShell::default();
        resp(
            &mut sh,
            "ls -l /bin/rootshell 2>&1",
            "ls: cannot access: Permission denied",
            2,
        );
        resp(&mut sh, "netstat -ltn 2>&1", "sh: netstat: not found", 127);
        resp(
            &mut sh,
            "ls -d /usr/bin/oma_dm /usr/bin/oma_dm.orx-disabled /usr/bin/dmclient /usr/bin/dmclient.orx-disabled /usr/bin/mdm-daemon /usr/bin/mdm-daemon.orx-disabled 2>&1",
            "ls: no such files",
            2,
        );
        let report = assess(&mut sh);
        // None of the indeterminate probes may report Ok for a security item.
        let oks = report.iter().filter(|(l, _)| *l == Level::Ok).count();
        assert_eq!(
            oks, 0,
            "fail-closed: no Ok when nothing could be confirmed: {report:?}"
        );
        assert!(report.iter().all(|(l, _)| *l == Level::Warn));
    }
}
