//! T-OR-089: a local archive index over pulled recordings.
//!
//! `orx pull-logs` leaves `<name>.qmdl` plus (when the daemon has one)
//! `<name>.ndjson` analysis report in the pull directory. This module builds a
//! structured `archive-index.json` summarizing each recording: the QMDL SHA-256
//! and size, whether an analysis report is present, the report-format version,
//! the analyzer set (name + deployed version), and an alert tally by severity.
//!
//! The index is the host-pipeline's catalog: it is additive (an entry is kept
//! for every `<name>.qmdl` on disk, even one since purged off the device) and is
//! recomputed from the files present, so it never drifts from the directory.
//! Re-analysis (T-OR-090) rewrites the `<name>.ndjson` reports and then calls
//! [`update`] again, which re-reads the new analyzer versions and alert counts.
//!
//! std-only, matching the rest of orx-cli (no serde; the hand-rolled
//! [`crate::json`] reader/writer).

use crate::json::Json;
use std::collections::BTreeMap;
use std::path::Path;

/// Alert counts for one recording, by the heuristic severity the daemon emits.
/// `Informational` events are not alerts and are not counted.
#[derive(Debug, Default, PartialEq, Eq, Clone)]
pub struct AlertSummary {
    pub high: u32,
    pub medium: u32,
    pub low: u32,
}

impl AlertSummary {
    pub fn total(&self) -> u32 {
        // Counts come from untrusted report files: saturate, never overflow.
        self.high
            .saturating_add(self.medium)
            .saturating_add(self.low)
    }
}

/// One recording's entry in the archive index.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct ArchiveEntry {
    pub name: String,
    pub qmdl_sha256: String,
    pub qmdl_size: u64,
    /// Whether a `<name>.ndjson` analysis report is present alongside the QMDL.
    pub report_present: bool,
    /// The report-format version from the report metadata line (`None` if there
    /// is no report, or its metadata omits/!parses the field).
    pub report_version: Option<u64>,
    /// `(analyzer name, deployed version)` from the report metadata, sorted by
    /// name; empty when there is no report.
    pub analyzers: Vec<(String, u64)>,
    pub alerts: AlertSummary,
}

/// Severity rank of an analysis `event_type`, tolerant of both encodings the
/// daemon has shipped: the current bare string (`"High"`) and the legacy tagged
/// object (`{"type":"QualitativeWarning","severity":"High"}`). Returns `0`
/// informational, `1` low, `2` medium, `3` high; anything unrecognized is `0`.
fn severity_rank(event_type: &Json) -> u8 {
    let rank = |s: &str| match s {
        "High" => 3,
        "Medium" => 2,
        "Low" => 1,
        _ => 0,
    };
    // New form: a bare string.
    if let Some(s) = event_type.as_str() {
        return rank(s);
    }
    // Legacy form: {"type":"QualitativeWarning","severity":"..."} or
    // {"type":"Informational"}.
    if event_type.get("type").and_then(|t| t.as_str()) == Some("QualitativeWarning") {
        return event_type
            .get("severity")
            .and_then(|s| s.as_str())
            .map(rank)
            .unwrap_or(0);
    }
    0
}

/// A report summary: `(report_version, analyzers (name, version), alerts)`.
pub type ReportSummary = (Option<u64>, Vec<(String, u64)>, AlertSummary);

/// Summarize an NDJSON analysis report: `(report_version, analyzers, alerts)`.
///
/// The first non-empty line is the report metadata (`analyzers`, `report_version`);
/// each following line is an analysis row whose `events` (and `additional_events`,
/// patch 0048) are tallied by severity.
/// A line that does not parse is skipped (fail-soft: a truncated report still
/// yields the counts from its intact rows rather than erroring the whole index).
pub fn summarize_report(ndjson: &str) -> ReportSummary {
    // Reading from a &str cannot fail.
    summarize_lines(ndjson.lines().map(|l| Ok(l.to_string()))).unwrap_or_default()
}

/// Lines of `r`, each decoded lossily (a byte sequence cut mid-character becomes
/// U+FFFD instead of failing the read), without loading the whole input. A line
/// longer than [`MAX_REPORT_LINE`] is an error (and ends the iteration) instead
/// of being buffered: a newline-free file must not be read whole into memory.
fn read_lines_lossy<R: std::io::BufRead>(r: R) -> impl Iterator<Item = std::io::Result<String>> {
    read_lines_lossy_capped(r, MAX_REPORT_LINE)
}

/// Longest report line accepted (a real analysis row is a few KiB at most).
const MAX_REPORT_LINE: usize = 1024 * 1024;

fn read_lines_lossy_capped<R: std::io::BufRead>(
    mut r: R,
    max: usize,
) -> impl Iterator<Item = std::io::Result<String>> {
    use std::io::{BufRead, Read};
    let mut buf = Vec::new();
    let mut done = false;
    std::iter::from_fn(move || {
        if done {
            return None;
        }
        buf.clear();
        // Read at most `max` bytes plus the newline; anything longer is refused.
        let cap = u64::try_from(max).unwrap_or(u64::MAX).saturating_add(1);
        match r.by_ref().take(cap).read_until(b'\n', &mut buf) {
            Ok(0) => None,
            Ok(n) if n as u64 == cap && buf.last() != Some(&b'\n') => {
                done = true;
                Some(Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("a report line exceeds {max} bytes"),
                )))
            }
            Ok(_) => Some(Ok(String::from_utf8_lossy(&buf).into_owned())),
            Err(e) => {
                done = true;
                Some(Err(e))
            }
        }
    })
}

/// [`summarize_report`] over a stream of lines; an I/O error is returned.
fn summarize_lines<I>(lines: I) -> std::io::Result<ReportSummary>
where
    I: IntoIterator<Item = std::io::Result<String>>,
{
    let mut report_version = None;
    let mut analyzers = Vec::new();
    let mut alerts = AlertSummary::default();
    let mut seen_metadata = false;

    for line in lines {
        let line = line?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(v) = crate::json::parse(line) else {
            continue;
        };
        // Treat a line as the metadata header only if it actually looks like one
        // (`analyzers`/`report_version` and no `events`). Otherwise a truncated or
        // missing metadata line would cause the first analysis row to be consumed
        // as metadata, silently dropping its alerts.
        let looks_like_metadata = v.get("events").is_none()
            && (v.get("analyzers").is_some() || v.get("report_version").is_some());
        if !seen_metadata && looks_like_metadata {
            seen_metadata = true;
            report_version = v.get("report_version").and_then(|r| r.as_u64());
            if let Some(arr) = v.get("analyzers").and_then(|a| a.as_array()) {
                for a in arr {
                    if let (Some(name), Some(ver)) = (
                        a.get("name").and_then(|n| n.as_str()),
                        a.get("version").and_then(|ver| ver.as_u64()),
                    ) {
                        analyzers.push((name.to_string(), ver));
                    }
                }
            }
            analyzers.sort();
            continue;
        }
        // An analysis row: tally its events by severity -- each analyzer's slot
        // in `events`, plus any `additional_events` (`{"analyzer", "event"}`,
        // patch 0048 / T-OR-126: further events one analyzer raised for the
        // same packet; absent from older reports).
        let slots = v.get("events").and_then(|e| e.as_array());
        let extra = v.get("additional_events").and_then(|e| e.as_array());
        let all = slots
            .into_iter()
            .flatten()
            .chain(extra.into_iter().flatten().filter_map(|a| a.get("event")));
        for ev in all {
            if ev.is_null() {
                continue;
            }
            let Some(ety) = ev.get("event_type") else {
                continue;
            };
            match severity_rank(ety) {
                3 => alerts.high = alerts.high.saturating_add(1),
                2 => alerts.medium = alerts.medium.saturating_add(1),
                1 => alerts.low = alerts.low.saturating_add(1),
                _ => {}
            }
        }
    }
    Ok((report_version, analyzers, alerts))
}

fn entry_to_json(e: &ArchiveEntry) -> Json {
    let mut obj = BTreeMap::new();
    obj.insert("name".into(), Json::Str(e.name.clone()));
    obj.insert("qmdl_sha256".into(), Json::Str(e.qmdl_sha256.clone()));
    obj.insert("qmdl_size".into(), Json::Num(e.qmdl_size as f64));
    obj.insert("report_present".into(), Json::Bool(e.report_present));
    obj.insert(
        "report_version".into(),
        match e.report_version {
            Some(v) => Json::Num(v as f64),
            None => Json::Null,
        },
    );
    obj.insert(
        "analyzers".into(),
        Json::Arr(
            e.analyzers
                .iter()
                .map(|(n, v)| {
                    let mut a = BTreeMap::new();
                    a.insert("name".into(), Json::Str(n.clone()));
                    a.insert("version".into(), Json::Num(*v as f64));
                    Json::Obj(a)
                })
                .collect(),
        ),
    );
    let mut al = BTreeMap::new();
    al.insert("high".into(), Json::Num(e.alerts.high as f64));
    al.insert("medium".into(), Json::Num(e.alerts.medium as f64));
    al.insert("low".into(), Json::Num(e.alerts.low as f64));
    obj.insert("alerts".into(), Json::Obj(al));
    Json::Obj(obj)
}

/// Serialize the index to the on-disk JSON form.
pub fn index_to_json(entries: &[ArchiveEntry]) -> String {
    let mut root = BTreeMap::new();
    root.insert("version".into(), Json::Num(1.0));
    root.insert(
        "entries".into(),
        Json::Arr(entries.iter().map(entry_to_json).collect()),
    );
    Json::Obj(root).to_json()
}

/// Build the index from the files present in `dir`: one entry per `<name>.qmdl`,
/// each with its SHA-256, size, and (if `<name>.ndjson` is present) its analyzer
/// versions and alert tally. Sorted by recording name.
pub fn build_index(dir: &Path) -> Result<Vec<ArchiveEntry>, String> {
    let mut entries = Vec::new();
    for ent in std::fs::read_dir(dir).map_err(|e| format!("read {}: {e}", dir.display()))? {
        let path = ent.map_err(|e| format!("read dir entry: {e}"))?.path();
        // Regular files only, never through a symlink (a link could point at
        // anything outside the archive directory).
        if !crate::pull::is_regular_file(&path) {
            continue;
        }
        let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let Some(name) = fname.strip_suffix(".qmdl") else {
            continue;
        };
        if name.is_empty() {
            continue; // a literal ".qmdl" file has no recording name
        }
        let Some(qf) = crate::pull::open_regular_nofollow(&path)? else {
            continue; // removed since the directory was listed
        };
        // Size and hash from one pass, so they always describe the same bytes.
        let (qmdl_sha256, qmdl_size) = crate::pull::reader_sha256_len(qf, &path)?;

        let nd = dir.join(format!("{name}.ndjson"));
        // A report reached through a symlink is an error, not silently read or
        // absent; a missing or non-regular one (a directory) is not present.
        let report = match std::fs::symlink_metadata(&nd) {
            Ok(m) if m.file_type().is_symlink() => {
                return Err(format!("{} is a symlink", nd.display()));
            }
            Ok(m) if m.file_type().is_file() => crate::pull::open_regular_nofollow(&nd)?,
            // A directory or other non-regular entry is not a report.
            Ok(_) => None,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            // Permission or I/O errors fail the index: never "no report".
            Err(e) => return Err(format!("stat {}: {e}", nd.display())),
        };
        let (report_present, report_version, analyzers, alerts) = if let Some(f) = report {
            // Stream it line by line (reports can be large; never hold the whole
            // file), decoding each line lossily: a live-pulled report may be
            // truncated mid multi-byte UTF-8, and summarize_lines tolerates a
            // partial line rather than failing the whole index. Each line is
            // capped (MAX_REPORT_LINE).
            let (rv, an, al) = summarize_lines(read_lines_lossy(std::io::BufReader::new(f)))
                .map_err(|e| format!("read {}: {e}", nd.display()))?;
            (true, rv, an, al)
        } else {
            (false, None, Vec::new(), AlertSummary::default())
        };
        entries.push(ArchiveEntry {
            name: name.to_string(),
            qmdl_sha256,
            qmdl_size,
            report_present,
            report_version,
            analyzers,
            alerts,
        });
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(entries)
}

/// Rebuild `archive-index.json` in `dir` from the files present and return the
/// entries. Written atomically so a crash never leaves a truncated index.
pub fn update(dir: &Path) -> Result<Vec<ArchiveEntry>, String> {
    let entries = build_index(dir)?;
    let json = index_to_json(&entries);
    crate::pull::write_atomic(&dir.join("archive-index.json"), json.as_bytes())?;
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    const META_NEW: &str = r#"{"analyzers":[{"name":"IMSI Requested","description":"d","version":2},{"name":"Null Cipher","description":"d","version":1}],"rayhunter":{"rayhunter_version":"0.13.0"},"report_version":3}"#;

    #[test]
    fn severity_rank_handles_both_encodings() {
        // New bare-string form.
        assert_eq!(severity_rank(&crate::json::parse(r#""High""#).unwrap()), 3);
        assert_eq!(
            severity_rank(&crate::json::parse(r#""Medium""#).unwrap()),
            2
        );
        assert_eq!(severity_rank(&crate::json::parse(r#""Low""#).unwrap()), 1);
        assert_eq!(
            severity_rank(&crate::json::parse(r#""Informational""#).unwrap()),
            0
        );
        // Legacy tagged-object form.
        assert_eq!(
            severity_rank(
                &crate::json::parse(r#"{"type":"QualitativeWarning","severity":"High"}"#).unwrap()
            ),
            3
        );
        assert_eq!(
            severity_rank(&crate::json::parse(r#"{"type":"Informational"}"#).unwrap()),
            0
        );
    }

    #[test]
    fn summarize_counts_alerts_across_both_forms() {
        // metadata + 3 rows: one High (new form), one Medium + Low (legacy form),
        // one Informational (not counted) + a null event (skipped).
        let ndjson = format!(
            "{META_NEW}\n\
             {}\n\
             {}\n\
             {}\n",
            r#"{"packet_timestamp":null,"events":[{"event_type":"High","message":"m"}]}"#,
            r#"{"packet_timestamp":null,"events":[{"event_type":{"type":"QualitativeWarning","severity":"Medium"},"message":"m"},{"event_type":{"type":"QualitativeWarning","severity":"Low"},"message":"m"}]}"#,
            r#"{"packet_timestamp":null,"events":[{"event_type":"Informational","message":"m"},null]}"#,
        );
        let (rv, analyzers, alerts) = summarize_report(&ndjson);
        assert_eq!(rv, Some(3));
        assert_eq!(
            analyzers,
            vec![
                ("IMSI Requested".to_string(), 2),
                ("Null Cipher".to_string(), 1)
            ]
        );
        assert_eq!(
            alerts,
            AlertSummary {
                high: 1,
                medium: 1,
                low: 1
            }
        );
        assert_eq!(alerts.total(), 3);
    }

    #[test]
    fn summarize_counts_additional_events() {
        // patch 0048 (T-OR-126): one analyzer's slot holds its most severe
        // event; further events for the same packet are in additional_events.
        let ndjson = format!(
            "{META_NEW}\n{}\n",
            r#"{"packet_timestamp":null,"events":[null,{"event_type":"Medium","message":"m"}],"additional_events":[{"analyzer":1,"event":{"event_type":"Low","message":"a"}},{"analyzer":1,"event":{"event_type":"Informational","message":"i"}}]}"#,
        );
        let (_, _, alerts) = summarize_report(&ndjson);
        assert_eq!(
            alerts,
            AlertSummary {
                high: 0,
                medium: 1,
                low: 1
            }
        );
    }

    #[test]
    fn summarize_metadata_only_report_has_no_alerts() {
        let (rv, analyzers, alerts) = summarize_report(&format!("{META_NEW}\n"));
        assert_eq!(rv, Some(3));
        assert_eq!(analyzers.len(), 2);
        assert_eq!(alerts, AlertSummary::default());
    }

    #[test]
    fn streamed_lines_decode_lossily_and_match_the_str_path() {
        // A report cut mid multi-byte character, read through the streaming
        // path, yields the same summary as the in-memory path over lossy text.
        let mut bytes = format!(
            "{META_NEW}\n{}\n",
            r#"{"events":[{"event_type":"High","message":"m"}]}"#
        )
        .into_bytes();
        bytes.extend_from_slice(b"{\"events\":[{\"event_type\":\"Low\",\"message\":\"\xc3");
        let streamed = summarize_lines(read_lines_lossy(std::io::Cursor::new(&bytes))).unwrap();
        let in_memory = summarize_report(&String::from_utf8_lossy(&bytes));
        assert_eq!(streamed, in_memory);
        assert_eq!(streamed.2.high, 1);
        assert_eq!(streamed.2.low, 0, "the truncated row is skipped");
    }

    #[test]
    fn an_overlong_report_line_is_an_error_not_buffered() {
        // Exactly the cap (plus newline) is fine; one byte more is refused.
        let ok = format!("{}\nnext\n", "a".repeat(16));
        let lines: Vec<_> = read_lines_lossy_capped(std::io::Cursor::new(ok), 16).collect();
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(Result::is_ok));
        let ok_eof = "a".repeat(16);
        let lines: Vec<_> = read_lines_lossy_capped(std::io::Cursor::new(ok_eof), 16).collect();
        assert!(matches!(lines.as_slice(), [Ok(_)]));
        let long = format!("{}\nnext\n", "a".repeat(17));
        let lines: Vec<_> = read_lines_lossy_capped(std::io::Cursor::new(long), 16).collect();
        assert_eq!(lines.len(), 1, "iteration stops at the error");
        let err = lines.into_iter().next().unwrap().unwrap_err();
        assert!(err.to_string().contains("exceeds 16 bytes"), "{err}");
        // And through summarize_lines, the error propagates.
        let no_newline = vec![b'x'; 40];
        assert!(
            summarize_lines(read_lines_lossy_capped(
                std::io::Cursor::new(no_newline),
                16
            ))
            .is_err()
        );
    }

    #[test]
    fn alert_totals_saturate() {
        let a = AlertSummary {
            high: u32::MAX,
            medium: 1,
            low: 1,
        };
        assert_eq!(a.total(), u32::MAX);
    }

    #[test]
    fn summarize_skips_a_truncated_line_rather_than_erroring() {
        // A half-written final row (common when a capture is pulled live) must
        // not discard the counts from the intact rows before it.
        let ndjson = format!(
            "{META_NEW}\n{}\n{{\"packet_timestamp\":nul",
            r#"{"packet_timestamp":null,"events":[{"event_type":"High","message":"m"}]}"#,
        );
        let (_, _, alerts) = summarize_report(&ndjson);
        assert_eq!(alerts.high, 1);
    }

    #[test]
    fn build_index_never_follows_a_symlink() {
        let outside = crate::testutil::TestDir::new("archive-outside");
        std::fs::write(outside.join("secret"), b"not a recording").unwrap();
        let dir = crate::testutil::TestDir::new("archive-links");
        // A linked .qmdl is skipped, never hashed.
        std::os::unix::fs::symlink(outside.join("secret"), dir.join("l.qmdl")).unwrap();
        std::fs::write(dir.join("r.qmdl"), b"q").unwrap();
        assert_eq!(build_index(&dir).unwrap().len(), 1);
        // A report reached through a symlink is refused, not read.
        std::os::unix::fs::symlink(outside.join("secret"), dir.join("r.ndjson")).unwrap();
        assert!(build_index(&dir).is_err());
    }

    #[test]
    fn build_index_over_a_dir_with_and_without_reports() {
        let dir = crate::testutil::TestDir::new("archive-test");

        // Recording A: qmdl + a report with one High alert.
        std::fs::write(dir.join("a.qmdl"), b"qmdl-a-bytes").unwrap();
        std::fs::write(
            dir.join("a.ndjson"),
            format!(
                "{META_NEW}\n{}\n",
                r#"{"packet_timestamp":null,"events":[{"event_type":"High","message":"m"}]}"#
            ),
        )
        .unwrap();
        // Recording B: qmdl only, no report yet.
        std::fs::write(dir.join("b.qmdl"), b"qmdl-b").unwrap();
        // A non-recording file that must be ignored.
        std::fs::write(dir.join("PULL-MANIFEST.txt"), b"x").unwrap();

        let entries = update(&dir).unwrap();
        assert_eq!(entries.len(), 2);

        let a = &entries[0];
        assert_eq!(a.name, "a");
        assert_eq!(a.qmdl_size, 12);
        assert_eq!(a.qmdl_sha256.len(), 64);
        assert!(a.report_present);
        assert_eq!(a.report_version, Some(3));
        assert_eq!(a.alerts.high, 1);

        let b = &entries[1];
        assert_eq!(b.name, "b");
        assert!(!b.report_present);
        assert_eq!(b.report_version, None);
        assert_eq!(b.alerts.total(), 0);

        // The written index is valid JSON and round-trips through the reader.
        let on_disk = std::fs::read_to_string(dir.join("archive-index.json")).unwrap();
        let parsed = crate::json::parse(&on_disk).unwrap();
        assert_eq!(
            parsed
                .get("entries")
                .and_then(|e| e.as_array())
                .map(|a| a.len()),
            Some(2)
        );
        assert_eq!(parsed.get("version").and_then(|v| v.as_u64()), Some(1));
    }
}
