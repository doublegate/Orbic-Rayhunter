//! `orx check`: a read-only device health report. It queries the Rayhunter
//! daemon's `:8080` API (`/api/system-stats`, `/api/qmdl-manifest`) and probes a
//! few ports, then prints a per-item `[ok]/[warn]/[fail]` summary. It never
//! writes to the device.

use crate::json::Json;
use crate::probe;
use std::net::SocketAddr;
use std::time::Duration;

/// Port the device-side `nc` root shell listens on when present (NOT
/// reboot-persistent; should be CLOSED on a healthy post-install device).
const ROOTSHELL_PORT: u16 = 24;
/// Port `orx install` opens transiently for its lossless transfer; should be
/// CLOSED when no install is in progress.
const INSTALLER_PORT: u16 = 8081;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Ok,
    Warn,
    Fail,
}

impl Level {
    pub fn tag(self) -> &'static str {
        match self {
            Level::Ok => "[ok]  ",
            Level::Warn => "[warn]",
            Level::Fail => "[fail]",
        }
    }
}

pub struct CheckReport {
    pub items: Vec<(Level, String)>,
}

impl CheckReport {
    /// Overall health: no `Fail` items (warnings do not fail the check).
    pub fn healthy(&self) -> bool {
        self.items.iter().all(|(l, _)| *l != Level::Fail)
    }
    fn push(&mut self, level: Level, msg: impl Into<String>) {
        self.items.push((level, msg.into()));
    }
}

/// Run the health check against the device at `ip`.
pub fn check(ip: &str, timeout: Duration) -> Result<CheckReport, String> {
    let daemon = probe::socket(ip, probe::RAYHUNTER_PORT)?;
    let rootshell = probe::socket(ip, ROOTSHELL_PORT)?;
    let installer = probe::socket(ip, INSTALLER_PORT)?;
    Ok(check_inner(daemon, rootshell, installer, timeout))
}

/// Core check against explicit addresses. The daemon API is queried on `daemon`
/// (and its port is what the daemon-port probe tests); `rootshell` and
/// `installer` are the ports that must be CLOSED. Tests inject closed ephemeral
/// addresses so the result never depends on services running on the host.
///
/// Fails closed: a broken or unexpected API response, or an exposed shell / stale
/// installer listener, is a `Fail`, not a `Warn` -- the check must not report
/// "healthy" when it cannot actually confirm health.
pub fn check_inner(
    daemon: SocketAddr,
    rootshell: SocketAddr,
    installer: SocketAddr,
    timeout: Duration,
) -> CheckReport {
    let mut r = CheckReport { items: Vec::new() };

    // 0. A device that does not answer at all would make every probe below
    // wait out its own timeout in turn (~5 x timeout). Probe the daemon port
    // once first; if the host is unreachable (timeout, not a refusal), stop and
    // fail every check explicitly -- none of them can be confirmed.
    let (state, why) = probe::tcp_probe_reason(daemon, timeout);
    if state == probe::PortState::Unreachable {
        r.push(
            Level::Fail,
            format!("device unreachable at {} (daemon port: {why})", daemon.ip()),
        );
        for what in [
            "system stats",
            "recording status",
            "root shell port closed",
            "installer port closed",
        ] {
            r.push(
                Level::Fail,
                format!("{what}: not checked (device unreachable)"),
            );
        }
        return r;
    }

    // 1. Daemon reachable + system stats. Anything that stops us confirming a
    // Rayhunter daemon (unreachable, non-JSON, or missing the version) fails.
    match crate::pull::http_get_string(daemon, "/api/system-stats", 256 * 1024, timeout) {
        Ok(body) => match crate::json::parse(&body) {
            Ok(stats) => {
                // "[ok] reachable" only once the answer is confirmed to be a
                // Rayhunter daemon; otherwise the Fail below stands alone.
                let mark = r.items.len();
                if report_stats(&mut r, &stats) {
                    r.items
                        .insert(mark, (Level::Ok, format!("daemon reachable on {daemon}")));
                } else {
                    r.push(
                        Level::Fail,
                        "system-stats has no runtime_metadata.rayhunter_version \
                         (not a Rayhunter daemon?)"
                            .to_string(),
                    );
                }
            }
            Err(e) => r.push(
                Level::Fail,
                format!("daemon returned unparsable system-stats: {e}"),
            ),
        },
        Err(e) => r.push(
            Level::Fail,
            format!("daemon NOT reachable on {daemon}: {e}"),
        ),
    }

    // 2. Recording status. A broken manifest endpoint is a failure of the API.
    match crate::pull::http_get_string(daemon, "/api/qmdl-manifest", 4 * 1024 * 1024, timeout) {
        Ok(body) => match crate::json::parse(&body) {
            Ok(m) => report_recording(&mut r, &m),
            Err(e) => r.push(Level::Fail, format!("manifest unparsable: {e}")),
        },
        Err(e) => r.push(Level::Fail, format!("manifest unavailable: {e}")),
    }

    // 3. Port posture. The daemon port should be open; the root shell and the
    // installer transfer port should be CLOSED on a settled device. These use a
    // precise probe: a port is "closed" only when the connection is actively
    // REFUSED. A timeout / filtered / unreachable result is indeterminate -- we
    // cannot confirm a security-sensitive port is closed, so it fails closed
    // rather than reporting a reassuring "[ok] closed".
    match probe::tcp_probe(daemon, timeout) {
        probe::PortState::Open => r.push(Level::Ok, format!("daemon port {} open", daemon.port())),
        probe::PortState::Refused => r.push(
            Level::Fail,
            format!("daemon port {} closed (refused)", daemon.port()),
        ),
        probe::PortState::Unreachable => r.push(
            Level::Fail,
            format!("daemon port {} unreachable", daemon.port()),
        ),
    }
    report_closed_port(
        &mut r,
        "root shell",
        rootshell,
        "exposed; expected closed",
        timeout,
    );
    report_closed_port(
        &mut r,
        "installer",
        installer,
        "stale transfer listener?",
        timeout,
    );

    r
}

/// Report a port that is EXPECTED to be closed. Only an actively refused
/// connection confirms it; open is a security exposure and an unreachable
/// (timeout/filtered) result cannot confirm closure -- both fail closed.
fn report_closed_port(
    r: &mut CheckReport,
    label: &str,
    addr: SocketAddr,
    open_hint: &str,
    timeout: Duration,
) {
    match probe::tcp_probe(addr, timeout) {
        probe::PortState::Refused => {
            r.push(Level::Ok, format!("{label} port {} closed", addr.port()))
        }
        probe::PortState::Open => r.push(
            Level::Fail,
            format!("{label} port {} is OPEN ({open_hint})", addr.port()),
        ),
        probe::PortState::Unreachable => r.push(
            Level::Fail,
            format!(
                "{label} port {} unreachable (cannot confirm closed)",
                addr.port()
            ),
        ),
    }
}

/// Report the stats fields; returns whether the rayhunter version was present
/// (its absence means the response is not a Rayhunter daemon's stats).
fn report_stats(r: &mut CheckReport, stats: &Json) -> bool {
    let meta = stats.get("runtime_metadata");
    // Require a non-empty version; its absence means it is not a Rayhunter
    // daemon's stats (check_inner then records the Fail). Don't print an
    // "[ok] rayhunter ?" line in that case.
    // Sanitize FIRST, then require non-empty: a version made only of control
    // characters is empty once printed and confirms nothing.
    let version = meta
        .and_then(|m| m.get("rayhunter_version"))
        .and_then(Json::as_str)
        .map(san)
        .filter(|v| !v.trim().is_empty());
    if let (Some(meta), Some(ver)) = (meta, &version) {
        let os = meta.get("system_os").and_then(Json::as_str).unwrap_or("?");
        let arch = meta.get("arch").and_then(Json::as_str).unwrap_or("?");
        r.push(
            Level::Ok,
            format!("rayhunter {ver} on {} ({})", san(os), san(arch)),
        );
    }
    if let Some(disk) = stats.get("disk_stats") {
        let used = disk.get("used_size").and_then(Json::as_str).unwrap_or("?");
        let total = disk.get("total_size").and_then(Json::as_str).unwrap_or("?");
        let avail = disk
            .get("available_size")
            .and_then(Json::as_str)
            .unwrap_or("?");
        let pct = disk
            .get("used_percent")
            .and_then(Json::as_str)
            .unwrap_or("?");
        // Warn when the capture partition is nearly full (daemon stops recording).
        // Parse as a float so a fractional "95.2%" still warns, and an
        // unreadable percentage is a Warn too (fullness cannot be confirmed).
        let used_pct = pct
            .trim()
            .trim_end_matches('%')
            .parse::<f64>()
            .ok()
            // A negative or >100 percentage is not a real reading: fail closed.
            .filter(|p| p.is_finite() && (0.0..=100.0).contains(p));
        let level = if used_pct.is_none_or(|p| p >= 90.0) {
            Level::Warn
        } else {
            Level::Ok
        };
        r.push(
            level,
            format!(
                "disk {}/{} used ({}), {} free",
                san(used),
                san(total),
                san(pct),
                san(avail)
            ),
        );
    }
    if let Some(mem) = stats.get("memory_stats") {
        let used = mem.get("used").and_then(Json::as_str).unwrap_or("?");
        let total = mem.get("total").and_then(Json::as_str).unwrap_or("?");
        r.push(
            Level::Ok,
            format!("memory {}/{} used", san(used), san(total)),
        );
    }
    if let Some(bat) = stats.get("battery_status") {
        let level = battery_level(bat);
        let plugged = bat.get("is_plugged_in").and_then(Json::as_bool);
        let pct = level
            .map(|l| format!("{l}%"))
            .unwrap_or_else(|| "unknown".to_string());
        let src = match plugged {
            Some(true) => "charging",
            Some(false) => "on battery",
            None => "power source unknown",
        };
        // Fail closed like the disk line: an unreadable level (missing,
        // wrong-typed, out of range, or a null battery_status) cannot confirm
        // the battery is fine, so it warns. Low and not confirmed charging warns.
        let warn = level.is_none_or(|l| l < 20 && plugged != Some(true));
        r.push(
            if warn { Level::Warn } else { Level::Ok },
            format!("battery {pct} ({src})"),
        );
    }
    version.is_some()
}

/// The battery charge level from a `battery_status` object, as a whole percent:
/// `None` when it is missing, not a number, non-finite or outside 0..=100. The
/// one reader `check` and `status` share, so they cannot classify differently.
pub(crate) fn battery_level(bat: &Json) -> Option<i64> {
    bat.get("level")
        .and_then(Json::as_f64)
        .filter(|l| l.is_finite() && (0.0..=100.0).contains(l))
        .map(|l| l as i64)
}

/// Strip control characters from an untrusted device string before printing, so
/// a compromised device or rogue `--ip` target cannot inject ANSI escapes or
/// forge `[ok]` status lines in the terminal. Also length-bounded.
pub(crate) fn san(s: &str) -> String {
    // Invisible format characters (BiDi overrides, zero-width) are dropped too:
    // they can reorder or hide what the line shows.
    s.chars()
        .filter(|&c| !c.is_control() && !is_invisible_format(c))
        .take(120)
        .collect()
}

/// The ONE list of invisible or reordering characters that every printer and
/// validator of untrusted text refuses or drops (they are not
/// `char::is_control`): soft hyphen, the BiDi marks/embeddings/overrides/
/// isolates (U+061C, U+200E/F, U+202A..E, U+2066..9), zero-width and invisible
/// operators (U+180E, U+200B..D, U+2060..5), the line/paragraph separators
/// (U+2028/9, which some terminals and log viewers render as a line break), and
/// the BOM/ZWNBSP. Shared so the call sites cannot drift apart.
///
/// `scripts/orbic-ota-block.py` (`_is_invisible_format`) mirrors this list for
/// its backup gate; change both together (its selftest probes each entry and
/// range).
pub fn is_invisible_format(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{061C}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2069}'
            | '\u{FEFF}'
    )
}

fn report_recording(r: &mut CheckReport, manifest: &Json) {
    // The manifest must carry an `entries` array; its absence means the response
    // is not a real qmdl-manifest (fail closed rather than silently pass).
    let Some(entries) = manifest.get("entries").and_then(Json::as_array) else {
        r.push(
            Level::Fail,
            "manifest has no `entries` array (unexpected response)".to_string(),
        );
        return;
    };
    // "Active" only when current_entry is an object with a non-empty string name;
    // a missing, null, or malformed current_entry means no active recording.
    let active = manifest
        .get("current_entry")
        .filter(|c| !c.is_null())
        .and_then(|c| c.get("name"))
        .and_then(Json::as_str)
        .map(san)
        .filter(|n| !n.trim().is_empty());
    match active {
        Some(name) => r.push(
            Level::Ok,
            format!("recording active (current entry {name})"),
        ),
        None => r.push(Level::Warn, "no recording active".to_string()),
    }
    r.push(
        Level::Ok,
        format!("{} completed recording(s) stored", entries.len()),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn healthy_requires_no_fail() {
        let mut r = CheckReport { items: Vec::new() };
        r.push(Level::Ok, "a");
        r.push(Level::Warn, "b");
        assert!(r.healthy());
        r.push(Level::Fail, "c");
        assert!(!r.healthy());
    }

    #[test]
    fn report_stats_reads_fields_and_warns_on_full_disk() {
        let stats = crate::json::parse(
            r#"{"disk_stats":{"total_size":"214.7M","used_size":"200M","available_size":"14M","used_percent":"95%"},"memory_stats":{"total":"159.8M","used":"136.1M"},"runtime_metadata":{"rayhunter_version":"0.13.0","system_os":"Linux 3.18.48","arch":"armv7l"},"battery_status":{"level":100,"is_plugged_in":false}}"#,
        )
        .unwrap();
        let mut r = CheckReport { items: Vec::new() };
        report_stats(&mut r, &stats);
        let text = r
            .items
            .iter()
            .map(|(_, m)| m.clone())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("rayhunter 0.13.0"));
        assert!(text.contains("armv7l"));
        // 95% disk -> a Warn item exists.
        assert!(
            r.items
                .iter()
                .any(|(l, m)| *l == Level::Warn && m.contains("disk"))
        );
    }

    #[test]
    fn report_recording_detects_active_and_count() {
        let m = crate::json::parse(
            r#"{"entries":[{"name":"1"},{"name":"2"}],"current_entry":{"name":"3"}}"#,
        )
        .unwrap();
        let mut r = CheckReport { items: Vec::new() };
        report_recording(&mut r, &m);
        let text = r
            .items
            .iter()
            .map(|(_, x)| x.clone())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("recording active"));
        assert!(text.contains("2 completed"));
    }

    /// A loopback daemon that keeps its listener alive (so the daemon-port probe
    /// after the two API reads still sees it open) and answers both API paths.
    fn serve_stats(stats: &'static str, manifest: &'static str) -> SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            while let Ok((mut s, _)) = l.accept() {
                let mut req = [0u8; 1024];
                let n = s.read(&mut req).unwrap_or(0);
                let line = String::from_utf8_lossy(&req[..n]);
                let path = line.split_whitespace().nth(1).unwrap_or("");
                let body = if path.contains("system-stats") {
                    stats
                } else {
                    manifest
                };
                let _ = s.write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                );
            }
        });
        addr
    }

    /// An address guaranteed to refuse without freeing a port a parallel test
    /// could re-bind (probing it would then steal that test's accept): hold
    /// `127.0.0.1:<p>` for the rest of the test process and return
    /// `127.0.0.2:<p>`, where nothing can listen.
    fn closed_addr() -> SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let p = l.local_addr().unwrap().port();
        Box::leak(Box::new(l));
        SocketAddr::from(([127, 0, 0, 2], p))
    }

    #[test]
    fn check_inner_reports_daemon_up_and_ports_healthy() {
        let daemon = serve_stats(
            r#"{"runtime_metadata":{"rayhunter_version":"0.13.0","system_os":"Linux","arch":"armv7l"}}"#,
            r#"{"entries":[],"current_entry":{"name":"9"}}"#,
        );
        let rootshell = closed_addr();
        let installer = closed_addr();
        let r = check_inner(daemon, rootshell, installer, Duration::from_secs(2));
        let text = r
            .items
            .iter()
            .map(|(l, m)| format!("{} {m}", l.tag()))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("daemon reachable"), "{text}");
        assert!(text.contains("rayhunter 0.13.0"), "{text}");
        assert!(text.contains("recording active"), "{text}");
        assert!(
            text.contains(&format!("root shell port {} closed", rootshell.port())),
            "{text}"
        );
        assert!(r.healthy(), "all items ok -> healthy: {text}");
    }

    #[test]
    fn check_inner_fails_on_exposed_root_shell() {
        let daemon = serve_stats(
            r#"{"runtime_metadata":{"rayhunter_version":"0.13.0"}}"#,
            r#"{"entries":[]}"#,
        );
        // A live listener for the "root shell" -> an OPEN port -> Fail.
        let shell = TcpListener::bind("127.0.0.1:0").unwrap();
        let shell_addr = shell.local_addr().unwrap();
        let r = check_inner(daemon, shell_addr, closed_addr(), Duration::from_secs(2));
        assert!(!r.healthy(), "an exposed root shell must fail the check");
        assert!(
            r.items
                .iter()
                .any(|(l, m)| *l == Level::Fail && m.contains("root shell")),
        );
    }

    #[test]
    fn report_recording_fails_without_entries_array() {
        for body in ["{}", "[]", "null", r#"{"entries":"nope"}"#] {
            let m = crate::json::parse(body).unwrap();
            let mut r = CheckReport { items: Vec::new() };
            report_recording(&mut r, &m);
            assert!(!r.healthy(), "manifest {body:?} should fail");
        }
        // A malformed current_entry is "no recording active", not active.
        let m = crate::json::parse(r#"{"entries":[],"current_entry":{}}"#).unwrap();
        let mut r = CheckReport { items: Vec::new() };
        report_recording(&mut r, &m);
        let text = r
            .items
            .iter()
            .map(|(_, x)| x.clone())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("no recording active"), "{text}");
    }

    #[test]
    fn device_strings_are_sanitized() {
        // An injected ANSI escape + a forged status line must be stripped.
        let stats = crate::json::parse(
            "{\"runtime_metadata\":{\"rayhunter_version\":\"\\u001b[31m0.13\",\"system_os\":\"a\\nb\",\"arch\":\"x\"}}",
        )
        .unwrap();
        let mut r = CheckReport { items: Vec::new() };
        assert!(report_stats(&mut r, &stats));
        let text = r
            .items
            .iter()
            .map(|(_, m)| m.clone())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!text.contains('\u{1b}'), "escape not stripped: {text:?}");
        // The os value's newline is stripped, so no single item spans two lines.
        assert!(r.items.iter().all(|(_, m)| !m.contains('\n')), "{text:?}");
        assert!(text.contains("0.13") && text.contains("on ab ("), "{text}");
    }

    #[test]
    fn a_version_of_only_control_or_format_chars_confirms_nothing() {
        let stats =
            crate::json::parse("{\"runtime_metadata\":{\"rayhunter_version\":\"\\u001b\\u202e\"}}")
                .unwrap();
        let mut r = CheckReport { items: Vec::new() };
        assert!(!report_stats(&mut r, &stats));
        // And a current_entry name that sanitizes to nothing is not "active".
        let m = crate::json::parse("{\"entries\":[],\"current_entry\":{\"name\":\"\\u001b\"}}")
            .unwrap();
        report_recording(&mut r, &m);
        assert!(
            r.items
                .iter()
                .any(|(_, x)| x.contains("no recording active"))
        );
    }

    #[test]
    fn fractional_disk_percent_and_unknown_power_are_handled() {
        let stats = crate::json::parse(
            r#"{"runtime_metadata":{"rayhunter_version":"1"},"disk_stats":{"used_percent":"95.2%"},"battery_status":{"level":10}}"#,
        )
        .unwrap();
        let mut r = CheckReport { items: Vec::new() };
        report_stats(&mut r, &stats);
        assert!(
            r.items
                .iter()
                .any(|(l, m)| *l == Level::Warn && m.contains("disk"))
        );
        // No is_plugged_in: not claimed "on battery"; low level still warns.
        assert!(
            r.items
                .iter()
                .any(|(l, m)| *l == Level::Warn && m.contains("power source unknown"))
        );
    }

    #[test]
    fn implausible_disk_and_unreadable_battery_fail_closed_to_warn() {
        let level_of = |stats: &str, what: &str| {
            let stats = crate::json::parse(stats).unwrap();
            let mut r = CheckReport { items: Vec::new() };
            report_stats(&mut r, &stats);
            r.items.into_iter().find(|(_, m)| m.contains(what)).unwrap()
        };
        let rt = r#""runtime_metadata":{"rayhunter_version":"1"}"#;
        // A negative (or >100) used percentage is not a reading.
        for pct in ["-5%", "150%", "NaN%"] {
            let s = format!(r#"{{{rt},"disk_stats":{{"used_percent":"{pct}"}}}}"#);
            assert_eq!(level_of(&s, "disk").0, Level::Warn, "{pct}");
        }
        let s = format!(r#"{{{rt},"disk_stats":{{"used_percent":"42%"}}}}"#);
        assert_eq!(level_of(&s, "disk").0, Level::Ok);
        // Battery level missing, wrong-typed, out of range, or a null object:
        // Warn (even when charging), shown as "unknown".
        for bat in [
            r#"{"is_plugged_in":true}"#,
            r#"{"level":"80","is_plugged_in":true}"#,
            r#"{"level":250,"is_plugged_in":true}"#,
            r#"{"level":-1,"is_plugged_in":true}"#,
            "null",
        ] {
            let s = format!(r#"{{{rt},"battery_status":{bat}}}"#);
            let (l, m) = level_of(&s, "battery");
            assert_eq!(l, Level::Warn, "{bat}: {m}");
            assert!(m.contains("battery unknown"), "{bat}: {m}");
        }
        let s = format!(r#"{{{rt},"battery_status":{{"level":80.6,"is_plugged_in":false}}}}"#);
        let (l, m) = level_of(&s, "battery");
        assert_eq!((l, m.as_str()), (Level::Ok, "battery 80% (on battery)"));
    }

    #[test]
    fn an_unreachable_device_fails_fast_without_probing_everything() {
        // 192.0.2.1 is TEST-NET-1: never routed, so every probe would time out.
        let t = Duration::from_millis(300);
        let a = |p| SocketAddr::from(([192, 0, 2, 1], p));
        let start = std::time::Instant::now();
        let r = check_inner(a(8080), a(24), a(8081), t);
        assert!(!r.healthy());
        assert!(r.items.iter().any(|(_, m)| m.contains("not checked")));
        assert!(!r.items.iter().any(|(l, _)| *l == Level::Ok));
        assert!(start.elapsed() < t * 3, "took {:?}", start.elapsed());
    }

    #[test]
    fn empty_version_is_not_confirmed() {
        let stats = crate::json::parse(r#"{"runtime_metadata":{"rayhunter_version":""}}"#).unwrap();
        let mut r = CheckReport { items: Vec::new() };
        assert!(
            !report_stats(&mut r, &stats),
            "empty version must not confirm a daemon"
        );
        // and no contradictory "[ok] rayhunter" line is emitted
        assert!(!r.items.iter().any(|(_, m)| m.contains("rayhunter")));
    }

    #[test]
    fn check_inner_fails_on_unparsable_stats() {
        let daemon = serve_stats("<html>not json</html>", r#"{"entries":[]}"#);
        let r = check_inner(daemon, closed_addr(), closed_addr(), Duration::from_secs(2));
        assert!(!r.healthy(), "unparsable system-stats must fail the check");
    }
}
