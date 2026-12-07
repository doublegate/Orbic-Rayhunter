//! `orx status`: a concise live view of the running daemon, read from its
//! `:8080` API (`/api/system-stats`, `/api/qmdl-manifest`, `/api/config`, and
//! the current recording's `/api/analysis-report/<name>`). Unlike `orx check`
//! (a pass/fail health gate), this is an at-a-glance operational snapshot: what
//! is recording, which detectors are on, how full storage is, and whether any
//! warning has fired on the current recording. (T-OR-079)

use std::net::SocketAddr;
use std::time::Duration;

use crate::json::{self, Json};
use crate::probe;

/// Resolve `ip` to the daemon address and fetch the status lines.
pub fn status(ip: &str, timeout: Duration) -> Result<Vec<String>, String> {
    let daemon = probe::socket(ip, probe::RAYHUNTER_PORT)?;
    status_lines(daemon, timeout)
}

/// Fetch and format the status lines for `daemon`. Returns the lines (without a
/// trailing newline each) or an error string if the daemon is unreachable or
/// returns something unparsable. Split out from I/O so it can be tested against
/// a mock server.
pub fn status_lines(daemon: SocketAddr, timeout: Duration) -> Result<Vec<String>, String> {
    // ONE deadline for the whole snapshot (up to four requests), so a slow
    // daemon costs `timeout` in total, not `timeout` per request.
    let deadline = std::time::Instant::now() + timeout;
    let left = move || {
        let d = deadline.saturating_duration_since(std::time::Instant::now());
        if d.is_zero() {
            Err("status: deadline exceeded".to_string())
        } else {
            Ok(d)
        }
    };
    let get = |path: &str, max: usize| crate::pull::http_get_string(daemon, path, max, left()?);

    let stats = json::parse(&get("/api/system-stats", 256 * 1024)?)
        .map_err(|e| format!("unparsable system-stats: {e}"))?;
    let manifest = json::parse(&get("/api/qmdl-manifest", 4 * 1024 * 1024)?)
        .map_err(|e| format!("unparsable manifest: {e}"))?;
    let config = json::parse(&get("/api/config", 256 * 1024)?)
        .map_err(|e| format!("unparsable config: {e}"))?;

    let mut lines = Vec::new();
    lines.push(format!("Rayhunter status @ {daemon}"));

    // Version
    if let Some(meta) = stats.get("runtime_metadata") {
        let ver = meta
            .get("rayhunter_version")
            .and_then(Json::as_str)
            .unwrap_or("?");
        let os = meta.get("system_os").and_then(Json::as_str).unwrap_or("?");
        let arch = meta.get("arch").and_then(Json::as_str).unwrap_or("?");
        lines.push(format!(
            "  version:   rayhunter {} on {} ({})",
            san(ver),
            san(os),
            san(arch)
        ));
    }

    // Current recording + warnings
    if let Some(ce) = manifest.get("current_entry").filter(|c| !c.is_null()) {
        let name = ce.get("name").and_then(Json::as_str).unwrap_or("?");
        let size = ce
            .get("qmdl_size_bytes")
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let warn = left().ok().and_then(|t| count_warnings(daemon, name, t));
        let warn_s = match warn {
            Some(0) => "no warnings".to_string(),
            Some(n) => format!("{n} warning(s)"),
            None => "warnings: n/a".to_string(),
        };
        lines.push(format!(
            "  recording: {} (active), {}, {warn_s}",
            san(name),
            human_bytes(size)
        ));
    } else {
        lines.push("  recording: none active".to_string());
    }
    let completed = manifest
        .get("entries")
        .and_then(Json::as_array)
        .map(|a| a.len())
        .unwrap_or(0);
    lines.push(format!("  stored:    {completed} completed recording(s)"));

    // Detectors + capture profile + retention
    let on = config.get("analyzers").map(count_enabled).unwrap_or(0);
    // A missing field is unknown, not the default: older daemons lack it.
    let profile = config
        .get("capture_profile")
        .and_then(Json::as_str)
        .unwrap_or("?");
    lines.push(format!(
        "  detectors: {on} enabled (capture_profile={})",
        san(profile)
    ));
    let cap = config
        .get("max_recording_store_size_mb")
        .and_then(Json::as_u64)
        .unwrap_or(0);
    let age = config
        .get("max_recording_age_days")
        .and_then(Json::as_u64)
        .unwrap_or(0);
    lines.push(format!(
        "  retention: {} store cap, {} age cap",
        if cap == 0 {
            "off".to_string()
        } else {
            format!("{cap} MB")
        },
        if age == 0 {
            "off".to_string()
        } else {
            format!("{age} d")
        },
    ));

    // Storage + battery
    if let Some(d) = stats.get("disk_stats") {
        let used = d.get("used_size").and_then(Json::as_str).unwrap_or("?");
        let avail = d
            .get("available_size")
            .and_then(Json::as_str)
            .unwrap_or("?");
        lines.push(format!(
            "  storage:   {} used, {} free",
            san(used),
            san(avail)
        ));
    }
    if let Some(b) = stats.get("battery_status") {
        // The same level reader as `orx check` (as_f64, range-checked), so a
        // fractional or out-of-range level is treated alike in both.
        let level = crate::check::battery_level(b)
            .map_or_else(|| "unknown".to_string(), |l| format!("{l}%"));
        let src = match b.get("is_plugged_in").and_then(Json::as_bool) {
            Some(true) => "charging",
            Some(false) => "on battery",
            None => "power source unknown",
        };
        lines.push(format!("  battery:   {level} ({src})"));
    }

    Ok(lines)
}

/// Count enabled analyzers (`true`-valued keys) in the `[analyzers]` object.
fn count_enabled(analyzers: &Json) -> usize {
    match analyzers {
        Json::Obj(m) => m.values().filter(|v| v.as_bool() == Some(true)).count(),
        _ => 0,
    }
}

/// Count warnings (events above Informational) in a recording's analysis
/// report. Returns None if the report can't be fetched. The NDJSON is parsed
/// (the same summary the archive index uses, both event encodings), not
/// substring-matched: a message text that happens to contain
/// `"event_type":"High"` must not count as an alert.
fn count_warnings(daemon: SocketAddr, name: &str, timeout: Duration) -> Option<u32> {
    // The name comes from the device (untrusted). Reject anything that is not a
    // plain recording name rather than interpolate it into the HTTP request line.
    if !is_safe_name(name) {
        return None;
    }
    let body = crate::pull::http_get_string(
        daemon,
        &format!("/api/analysis-report/{name}"),
        8 * 1024 * 1024,
        timeout,
    )
    .ok()?;
    Some(crate::archive::summarize_report(&body).2.total())
}

/// A recording name is safe to place in an HTTP path only if it is a non-empty
/// run of ASCII alphanumerics (recording names are Unix timestamps). This
/// excludes spaces, CRLF, `/` and `?`, so it cannot alter the request line.
fn is_safe_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn human_bytes(n: u64) -> String {
    if n >= 1024 * 1024 * 1024 {
        format!("{:.1} GB", n as f64 / 1024.0 / 1024.0 / 1024.0)
    } else if n >= 1024 * 1024 {
        format!("{:.1} MB", n as f64 / 1024.0 / 1024.0)
    } else if n >= 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{n} B")
    }
}

/// Sanitize device-sourced strings before printing (the daemon's output is
/// untrusted): the one shared sanitizer, so the two cannot drift.
fn san(s: &str) -> String {
    crate::check::san(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};

    fn serve(routes: Vec<(&'static str, &'static str)>) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                handle(stream, &routes);
            }
        });
        addr
    }

    fn handle(mut s: TcpStream, routes: &[(&'static str, &'static str)]) {
        let mut buf = [0u8; 1024];
        let n = s.read(&mut buf).unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]);
        let path = req.split_whitespace().nth(1).unwrap_or("/");
        let body = routes
            .iter()
            .find(|(p, _)| path.starts_with(p))
            .map(|(_, b)| *b)
            .unwrap_or("{}");
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = s.write_all(resp.as_bytes());
    }

    #[test]
    fn status_lines_reads_the_live_fields() {
        let stats = r#"{"disk_stats":{"used_size":"21.7M","available_size":"193.0M"},"battery_status":{"level":100,"is_plugged_in":false},"runtime_metadata":{"rayhunter_version":"0.13.0","system_os":"Linux 3.18.48","arch":"armv7l"}}"#;
        let manifest = r#"{"entries":[{"name":"a"},{"name":"b"}],"current_entry":{"name":"1795888212","qmdl_size_bytes":126400}}"#;
        let config = r#"{"analyzers":{"imsi_requested":true,"rat_downgrade":true,"test_analyzer":false},"capture_profile":"full","max_recording_store_size_mb":128,"max_recording_age_days":0}"#;
        let report = "{\"events\":[{\"event_type\":\"Low\",\"message\":\"x\"}]}\n{\"events\":[{\"event_type\":\"Informational\"}]}\n";
        let addr = serve(vec![
            ("/api/system-stats", stats),
            ("/api/qmdl-manifest", manifest),
            ("/api/config", config),
            ("/api/analysis-report/", report),
        ]);
        let lines = status_lines(addr, Duration::from_secs(5)).unwrap();
        let joined = lines.join("\n");
        assert!(
            joined.contains("rayhunter 0.13.0 on Linux 3.18.48 (armv7l)"),
            "{joined}"
        );
        assert!(
            joined.contains("1795888212 (active), 123.4 KB, 1 warning(s)"),
            "{joined}"
        );
        assert!(joined.contains("stored:    2 completed"), "{joined}");
        assert!(
            joined.contains("detectors: 2 enabled (capture_profile=full)"),
            "{joined}"
        );
        assert!(
            joined.contains("retention: 128 MB store cap, off age cap"),
            "{joined}"
        );
        assert!(
            joined.contains("storage:   21.7M used, 193.0M free"),
            "{joined}"
        );
        assert!(joined.contains("battery:   100% (on battery)"), "{joined}");
    }

    #[test]
    fn is_safe_name_rejects_injection() {
        assert!(is_safe_name("1795888212"));
        assert!(is_safe_name("abc123"));
        assert!(!is_safe_name(""));
        assert!(!is_safe_name("1795 HTTP/1.1"));
        assert!(!is_safe_name("a\r\nHost: evil"));
        assert!(!is_safe_name("../secret"));
        assert!(!is_safe_name("a?x=1"));
    }

    #[test]
    fn status_lines_handles_no_active_recording() {
        let stats = r#"{"runtime_metadata":{"rayhunter_version":"0.13.0","system_os":"Linux","arch":"armv7l"}}"#;
        let manifest = r#"{"entries":[],"current_entry":null}"#;
        let config = r#"{"analyzers":{},"capture_profile":"signalling","max_recording_store_size_mb":0,"max_recording_age_days":0}"#;
        let addr = serve(vec![
            ("/api/system-stats", stats),
            ("/api/qmdl-manifest", manifest),
            ("/api/config", config),
        ]);
        let lines = status_lines(addr, Duration::from_secs(5)).unwrap();
        let joined = lines.join("\n");
        assert!(joined.contains("recording: none active"), "{joined}");
        assert!(
            joined.contains("retention: off store cap, off age cap"),
            "{joined}"
        );
        assert!(joined.contains("capture_profile=signalling"), "{joined}");
    }

    #[test]
    fn warnings_are_parsed_not_substring_matched_and_unknowns_say_so() {
        let stats =
            r#"{"runtime_metadata":{"rayhunter_version":"0.13.0"},"battery_status":{"level":50}}"#;
        let manifest =
            r#"{"entries":[],"current_entry":{"name":"7","qmdl_size_bytes":3221225472}}"#;
        // No capture_profile key (an older daemon).
        let config = r#"{"analyzers":{}}"#;
        // One real High; a message whose TEXT contains an event_type string.
        let report = "{\"events\":[{\"event_type\":\"High\",\"message\":\"x\"}]}\n\
                      {\"events\":[{\"event_type\":\"Informational\",\"message\":\"saw \\\"event_type\\\":\\\"High\\\"\"}]}\n";
        let addr = serve(vec![
            ("/api/system-stats", stats),
            ("/api/qmdl-manifest", manifest),
            ("/api/config", config),
            ("/api/analysis-report/", report),
        ]);
        let joined = status_lines(addr, Duration::from_secs(5))
            .unwrap()
            .join("\n");
        assert!(joined.contains("3.0 GB, 1 warning(s)"), "{joined}");
        assert!(joined.contains("capture_profile=?"), "{joined}");
        assert!(joined.contains("50% (power source unknown)"), "{joined}");
    }

    #[test]
    fn a_null_battery_status_reads_unknown() {
        let stats = r#"{"runtime_metadata":{"rayhunter_version":"0.13.0"},"battery_status":null}"#;
        let addr = serve(vec![
            ("/api/system-stats", stats),
            (
                "/api/qmdl-manifest",
                r#"{"entries":[],"current_entry":null}"#,
            ),
            ("/api/config", r#"{"analyzers":{}}"#),
        ]);
        let joined = status_lines(addr, Duration::from_secs(5))
            .unwrap()
            .join("\n");
        assert!(
            joined.contains("battery:   unknown (power source unknown)"),
            "{joined}"
        );
        assert!(!joined.contains("?%"), "{joined}");
    }
}
