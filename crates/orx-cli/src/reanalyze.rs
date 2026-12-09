//! T-OR-090: batch re-analysis of the local archive with our patched
//! `rayhunter-check`.
//!
//! `orx pull-logs` stores the device daemon's own `<name>.ndjson` analysis
//! report next to each `<name>.qmdl`. Those reports reflect whatever analyzer
//! set the *device* was running. Re-analysis regenerates each report from our
//! patched host build of `rayhunter-check` -- the newer/extra detectors -- so
//! the archive is scored consistently by one known analyzer version, then
//! refreshes the archive index ([`crate::archive`]).
//!
//! `rayhunter-check -p <path> -j <out>` walks `<path>` and writes ONE combined
//! report for everything it finds. To preserve the per-recording
//! `<name>.ndjson` convention (and the index's per-recording mapping) we invoke
//! it **once per QMDL**, each producing that recording's own report.
//!
//! The subprocess call is injected (`reanalyze_with` takes a runner closure) so
//! the orchestration -- enumeration, per-file reporting, index refresh, outcome
//! tally -- is unit-testable without the binary present.

use std::path::{Path, PathBuf};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ReanalyzeOutcome {
    /// Recordings re-analyzed (one `rayhunter-check` run each).
    pub analyzed: usize,
    /// Entries in the refreshed archive index.
    pub index_entries: usize,
    /// Total alerts across the refreshed index.
    pub total_alerts: u32,
}

/// Resolve the `rayhunter-check` binary: an explicit `--check-bin` path if it
/// exists, else the conventional patched-build locations relative to the
/// current directory. Errors with actionable guidance if none is found (rather
/// than silently shelling out to a `rayhunter-check` that may not be ours).
///
/// The result is always CANONICAL (absolute). `Command::new` searches `$PATH`
/// for a program name without a `/`, so returning a bare `rayhunter-check`
/// (which `is_file()` had just found in the current directory) would execute
/// whatever `rayhunter-check` is first on `$PATH` instead -- a different binary
/// than the one that was checked.
pub fn resolve_check_bin(explicit: Option<&Path>) -> Result<PathBuf, String> {
    let canonical =
        |p: &Path| std::fs::canonicalize(p).map_err(|e| format!("resolve {}: {e}", p.display()));
    if let Some(p) = explicit {
        if p.is_file() {
            return canonical(p);
        }
        return Err(format!("--check-bin {} does not exist", p.display()));
    }
    // The host `rayhunter-check` is the upstream `check` crate, NOT produced by
    // scripts/build.sh (which cross-compiles the armv7 daemon). Look in its
    // natural host build-output location and a dist/ drop. Deliberately NOT a
    // bare `./rayhunter-check` or a PATH lookup: auto-running a binary from the
    // current directory would execute an attacker-planted `rayhunter-check`.
    for cand in [
        "build/rayhunter/target/release/rayhunter-check",
        "dist/rayhunter-check",
    ] {
        let p = PathBuf::from(cand);
        if p.is_file() {
            return canonical(&p);
        }
    }
    Err(
        "rayhunter-check not found; after scripts/apply-patches.sh build it with \
         `cargo build --release -p rayhunter-check` (in build/rayhunter) and pass --check-bin \
         <path>, or copy it to dist/rayhunter-check"
            .to_string(),
    )
}

/// Enumerate `<name>.qmdl` files in `dir`, sorted by name.
fn qmdl_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    for ent in std::fs::read_dir(dir).map_err(|e| format!("read {}: {e}", dir.display()))? {
        let path = ent.map_err(|e| format!("read dir entry: {e}"))?.path();
        let is_qmdl = path.is_file()
            && path
                .file_name()
                .and_then(|n| n.to_str())
                // a non-empty stem before ".qmdl" (skip a literal ".qmdl", as
                // archive::build_index does, so the two stay consistent).
                .and_then(|n| n.strip_suffix(".qmdl"))
                .is_some_and(|stem| !stem.is_empty());
        if is_qmdl {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

/// Re-analyze every `<name>.qmdl` in `dir`, writing each recording's
/// `<name>.ndjson` via `run(qmdl, out_ndjson)`, then refresh the archive index.
/// `run` must leave a complete report at `out` on `Ok`; on `Err` the whole
/// re-analysis fails (a transient analyzer failure must not silently produce a
/// partial, misleading index).
pub fn reanalyze_with<R>(dir: &Path, run: R) -> Result<ReanalyzeOutcome, String>
where
    R: Fn(&Path, &Path) -> Result<(), String>,
{
    let qmdls = qmdl_files(dir)?;
    if qmdls.is_empty() {
        return Err(format!(
            "no .qmdl files in {} (wrong --dir?)",
            dir.display()
        ));
    }
    // All-or-nothing: run each into a `.part`, and only after EVERY run succeeds
    // rename them onto the live reports. A failure partway through removes the
    // staged parts and leaves the existing reports (and index) untouched, so the
    // archive never ends up in a mixed state (the fail-closed contract).
    let mut staged: Vec<(PathBuf, PathBuf)> = Vec::new();
    let cleanup = |staged: &[(PathBuf, PathBuf)]| {
        for (part, _) in staged {
            let _ = std::fs::remove_file(part);
        }
    };
    for qmdl in &qmdls {
        let stem = qmdl
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".qmdl"))
            .ok_or_else(|| format!("bad qmdl name: {}", qmdl.display()))?;
        let out = dir.join(format!("{stem}.ndjson"));
        // A unique per-run staging file (O_EXCL, 0600), so concurrent runs against
        // the same directory never share or clobber one another's staging path.
        let part = match crate::pull::create_temp_beside(&out) {
            Ok((p, _)) => p,
            Err(e) => {
                cleanup(&staged);
                return Err(format!("reanalyze {}: {e}", qmdl.display()));
            }
        };
        if let Err(e) = run(qmdl, &part) {
            cleanup(&staged);
            let _ = std::fs::remove_file(&part);
            return Err(format!("reanalyze {}: {e}", qmdl.display()));
        }
        staged.push((part, out));
    }
    let analyzed = staged.len();
    // Commit: rename every staged report onto its live path. A rename cannot
    // fail halfway through a file, but a later one can fail after earlier ones
    // succeeded; then remove the uncommitted parts, refresh the index so it
    // matches what IS on disk, and say exactly how far the commit got.
    // Reports replaced so far, for the pull manifest (a pulled directory's
    // PULL-MANIFEST.txt pins each `.ndjson`; see `pull::refresh_pull_manifest`).
    let replaced = |upto: usize| -> Vec<String> {
        staged[..upto]
            .iter()
            .filter_map(|(_, out)| out.file_name().and_then(|n| n.to_str()).map(String::from))
            .collect()
    };
    for (i, (part, out)) in staged.iter().enumerate() {
        if let Err(e) = std::fs::rename(part, out) {
            cleanup(&staged[i..]);
            // Nothing replaced yet: the directory is exactly as before, so there
            // is nothing to refresh, and a refresh error must not mask the
            // rename failure that is the real cause.
            if i == 0 {
                return Err(format!(
                    "commit {}: {e}; no report was replaced (the directory is unchanged)",
                    out.display()
                ));
            }
            // Some reports WERE replaced: bring the pull manifest and the index
            // in line with what is on disk. Attempt both even if the first
            // fails, so one error never leaves the other stale.
            let manifest = match crate::pull::refresh_pull_manifest(dir, &replaced(i)) {
                Ok(_) => String::new(),
                Err(me) => format!("; also could not update PULL-MANIFEST.txt: {me}"),
            };
            let index = match crate::archive::update(dir) {
                Ok(_) => "the index was refreshed to match".to_string(),
                Err(ie) => format!("the index could not be refreshed: {ie}"),
            };
            return Err(format!(
                "commit {}: {e}; {i} of {analyzed} report(s) were replaced before the failure \
                 and the rest keep their previous report ({index}){manifest}",
                out.display()
            ));
        }
    }
    // Every report is committed: refresh the index even when the manifest refresh
    // fails, so one error never leaves the other stale, and say all were replaced.
    let manifest = crate::pull::refresh_pull_manifest(dir, &replaced(analyzed));
    let entries = crate::archive::update(dir);
    if let Err(me) = manifest {
        let index = match &entries {
            Ok(_) => "the index was refreshed".to_string(),
            Err(ie) => format!("the index could not be refreshed: {ie}"),
        };
        return Err(format!(
            "all {analyzed} report(s) were replaced ({index}), but PULL-MANIFEST.txt \
             could not be updated: {me}"
        ));
    }
    let entries = entries?;
    let total_alerts = entries
        .iter()
        .fold(0u32, |acc, e| acc.saturating_add(e.alerts.total()));
    Ok(ReanalyzeOutcome {
        analyzed,
        index_entries: entries.len(),
        total_alerts,
    })
}

/// Make `out` an empty, private (0600) regular file for the checker to write:
/// the checker opens and truncates it, which keeps the mode, so the report never
/// exists under the default umask. The caller's staging file (created O_EXCL by
/// `create_temp_beside`) is reused in place -- never unlinked and recreated,
/// which would let another process claim the name in between. A symlink, or a
/// file swapped between the `lstat` and the open, is refused.
use crate::pull::O_NONBLOCK;

fn prepare_private_output(out: &Path) -> Result<(), String> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
    let err = |e: std::io::Error| format!("prepare {}: {e}", out.display());
    match std::fs::symlink_metadata(out) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(out)
                .map_err(err)?;
            Ok(())
        }
        Err(e) => Err(err(e)),
        Ok(m) if !m.file_type().is_file() => Err(format!(
            "refusing to write the report through non-regular {}",
            out.display()
        )),
        Ok(m) => {
            // Open WITHOUT truncating, confirm it is still the file we lstat-ed,
            // and only then truncate and chmod: truncating at open would empty a
            // symlink target swapped in after the lstat.
            // O_NONBLOCK: a FIFO swapped in after the lstat would otherwise block
            // this open until a reader appears; non-blocking, it fails (ENXIO) or
            // opens and is then refused by the identity check below.
            let f = std::fs::OpenOptions::new()
                .write(true)
                .custom_flags(O_NONBLOCK)
                .open(out)
                .map_err(err)?;
            let now = f.metadata().map_err(err)?;
            // The path must still name that regular file AFTER the open (as in
            // `pull::open_regular_nofollow`): a file renamed away and replaced by
            // a symlink to itself keeps its (dev, ino) behind the link.
            let post = std::fs::symlink_metadata(out).map_err(err)?;
            let same = |x: &std::fs::Metadata| (x.dev(), x.ino()) == (now.dev(), now.ino());
            if !now.is_file() || !post.file_type().is_file() || !same(&m) || !same(&post) {
                return Err(format!("{} changed while being opened", out.display()));
            }
            f.set_permissions(std::fs::Permissions::from_mode(0o600))
                .map_err(err)?;
            f.set_len(0).map_err(err)
        }
    }
}

/// Run the real `rayhunter-check` once over `qmdl`, writing its report to `out`.
/// `out` is the caller's staging path (`reanalyze_with` owns the atomic rename);
/// on any failure the partial `out` is removed so nothing stale is committed.
/// `config`, when given, is passed as `--config <file>` so the analyzer
/// selection matches a device `config.toml` (patch 0010).
pub fn run_check_bin(
    bin: &Path,
    config: Option<&Path>,
    qmdl: &Path,
    out: &Path,
) -> Result<(), String> {
    prepare_private_output(out)?;
    let mut cmd = std::process::Command::new(bin);
    if let Some(c) = config {
        cmd.arg("--config").arg(c);
    }
    let status = cmd
        .arg("-p")
        .arg(qmdl)
        .arg("-j")
        .arg(out)
        .arg("-q")
        .status()
        .map_err(|e| format!("spawn {}: {e}", bin.display()))?;
    if !status.success() {
        let _ = std::fs::remove_file(out);
        return Err(format!(
            "rayhunter-check exited with {} for {}",
            status
                .code()
                .map(|c| c.to_string())
                .unwrap_or_else(|| "signal".into()),
            qmdl.display()
        ));
    }
    // Must be a non-empty report (a 0-byte file would, once committed, overwrite
    // a valid prior report and index as "no messages").
    let len = std::fs::metadata(out).map(|m| m.len()).unwrap_or(0);
    if len == 0 {
        let _ = std::fs::remove_file(out);
        return Err(format!(
            "rayhunter-check produced an empty report for {}",
            qmdl.display()
        ));
    }
    Ok(())
}

/// Convert `rayhunter-check -j` output into the daemon's NDJSON report format.
///
/// The checker writes ONE JSON object (check/src/json.rs, `IncrementalJsonWriter`):
/// `{ "path": .., "metadata": <ReportMetadata>, "reports": [ { "events": [
/// { "timestamp": .., "analyzer": .., "event": { "event_type": .., "message": .. } } ],
/// .. } ] }`. The archive index (and every other consumer of `<name>.ndjson`)
/// reads the daemon's layout instead: the metadata object on the first line,
/// then one `{"packet_timestamp": .., "events": [..]}` row per line. Copying the
/// checker output unconverted made the index find no analyzers and no alerts.
/// Fails closed on any other shape rather than committing an unreadable report.
pub fn checker_json_to_ndjson(text: &str) -> Result<String, String> {
    use crate::json::Json;
    let v = crate::json::parse(text).map_err(|e| format!("rayhunter-check JSON: {e}"))?;
    let metadata = match v.get("metadata") {
        Some(m @ Json::Obj(_)) => m,
        _ => return Err("rayhunter-check JSON has no metadata object".to_string()),
    };
    let reports = v
        .get("reports")
        .and_then(Json::as_array)
        .ok_or_else(|| "rayhunter-check JSON has no reports array".to_string())?;
    // The daemon's row is POSITIONAL: `events[i]` belongs to
    // `metadata.analyzers[i]` (null where that analyzer reported nothing), which is
    // how the Rayhunter web UI attributes an alert. Map each checker event to its
    // analyzer's index by name; an unknown or missing analyzer fails closed.
    let names: Vec<&str> = metadata
        .get("analyzers")
        .and_then(Json::as_array)
        .ok_or_else(|| "rayhunter-check metadata has no analyzers array".to_string())?
        .iter()
        .map(|a| {
            a.get("name")
                .and_then(Json::as_str)
                .ok_or_else(|| "rayhunter-check analyzer entry has no name".to_string())
        })
        .collect::<Result<_, _>>()?;
    // Positional mapping is only unambiguous if each name appears once.
    for (i, n) in names.iter().enumerate() {
        if names[..i].contains(n) {
            return Err(format!(
                "rayhunter-check metadata repeats the analyzer name {}",
                crate::check::san(n)
            ));
        }
    }
    let mut out = metadata.to_json();
    out.push('\n');
    for report in reports {
        let events = report
            .get("events")
            .and_then(Json::as_array)
            .ok_or_else(|| "rayhunter-check report has no events array".to_string())?;
        for ev in events {
            // Must be an OBJECT whether or not an `analyzer` field is present, so a
            // malformed event fails closed instead of passing through as a scalar.
            let inner = ev
                .get("event")
                .filter(|e| matches!(e, Json::Obj(_)))
                .ok_or_else(|| "rayhunter-check event has no `event` object".to_string())?;
            let mut row = std::collections::BTreeMap::new();
            row.insert(
                "packet_timestamp".to_string(),
                ev.get("timestamp").cloned().unwrap_or(Json::Null),
            );
            let analyzer = ev
                .get("analyzer")
                .and_then(Json::as_str)
                .ok_or_else(|| "rayhunter-check event names no analyzer".to_string())?;
            let idx = names.iter().position(|n| *n == analyzer).ok_or_else(|| {
                format!(
                    "rayhunter-check event names an analyzer not in the metadata: {}",
                    crate::check::san(analyzer)
                )
            })?;
            let mut slots = vec![Json::Null; names.len()];
            slots[idx] = inner.clone();
            row.insert("events".to_string(), Json::Arr(slots));
            out.push_str(&Json::Obj(row).to_json());
            out.push('\n');
        }
    }
    Ok(out)
}

/// Upper bound on one `rayhunter-check -j` report read into memory. Reports hold
/// one entry per alert, so a real one is far smaller; anything bigger is refused
/// rather than buffered.
const MAX_CHECKER_JSON: u64 = 64 * 1024 * 1024;

/// Read `path` as UTF-8, refusing a file larger than `cap` bytes.
fn read_bounded(path: &Path, cap: u64) -> Result<String, String> {
    use std::io::Read;
    let f = std::fs::File::open(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut buf = Vec::new();
    f.take(cap.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    if buf.len() as u64 > cap {
        return Err(format!("{} is larger than {cap} bytes", path.display()));
    }
    String::from_utf8(buf).map_err(|_| format!("{} is not UTF-8", path.display()))
}

/// Run `rayhunter-check` into `out` and rewrite its output in place as
/// daemon-format NDJSON (see [`checker_json_to_ndjson`]).
fn run_and_convert(
    bin: &Path,
    config: Option<&Path>,
    qmdl: &Path,
    out: &Path,
) -> Result<(), String> {
    run_check_bin(bin, config, qmdl, out)?;
    let result = read_bounded(out, MAX_CHECKER_JSON)
        .and_then(|t| checker_json_to_ndjson(&t))
        .and_then(|nd| crate::pull::write_atomic(out, nd.as_bytes()));
    // On ANY failure (conversion or the rewrite) the staged `out` still holds
    // the raw checker output: remove it rather than leave it behind.
    if result.is_err() {
        let _ = std::fs::remove_file(out);
    }
    result
}

/// Re-analyze `dir` with the `rayhunter-check` binary at `bin`, optionally
/// selecting analyzers from the rayhunter `config` file.
pub fn reanalyze(
    dir: &Path,
    bin: &Path,
    config: Option<&Path>,
) -> Result<ReanalyzeOutcome, String> {
    if let Some(c) = config
        && !c.is_file()
    {
        return Err(format!("--config {} is not a file", c.display()));
    }
    reanalyze_with(dir, |qmdl, out| run_and_convert(bin, config, qmdl, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No staging file (unique `.<name>.<pid>.<seq>.<nonce>.tmp`) is left in `dir`.
    fn no_temps_left(dir: &Path) -> bool {
        std::fs::read_dir(dir).unwrap().all(|e| {
            let n = e.unwrap().file_name();
            !n.to_string_lossy().ends_with(".tmp")
        })
    }
    use std::sync::atomic::{AtomicUsize, Ordering};

    const META: &str = r#"{"analyzers":[{"name":"A","description":"d","version":5}],"rayhunter":{"rayhunter_version":"0.13.0"},"report_version":3}"#;

    #[test]
    fn reanalyze_runs_once_per_qmdl_and_refreshes_the_index() {
        let dir = crate::testutil::TestDir::new("reanalyze");
        std::fs::write(dir.join("a.qmdl"), b"qa").unwrap();
        std::fs::write(dir.join("b.qmdl"), b"qb").unwrap();
        // Stale device report that re-analysis should overwrite.
        std::fs::write(dir.join("a.ndjson"), b"stale").unwrap();
        // A pulled directory: its manifest pins the old report.
        let (qq, stale) = ("1".repeat(64), "2".repeat(64));
        std::fs::write(
            dir.join("PULL-MANIFEST.txt"),
            format!("# orx pull-logs manifest\n{qq}  a.qmdl\n{stale}  a.ndjson\n"),
        )
        .unwrap();

        let calls = AtomicUsize::new(0);
        // Fake runner: writes a report with one High alert for `a`, none for `b`.
        let run = |qmdl: &Path, out: &Path| -> Result<(), String> {
            calls.fetch_add(1, Ordering::SeqCst);
            let body = if qmdl.file_name().unwrap() == "a.qmdl" {
                format!(
                    "{META}\n{}\n",
                    r#"{"packet_timestamp":null,"events":[{"event_type":"High","message":"m"}]}"#
                )
            } else {
                format!("{META}\n")
            };
            std::fs::write(out, body).map_err(|e| e.to_string())
        };

        let outcome = reanalyze_with(&dir, run).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(outcome.analyzed, 2);
        assert_eq!(outcome.index_entries, 2);
        assert_eq!(outcome.total_alerts, 1);

        // `a`'s report was overwritten (no longer the stale bytes) and the index
        // reflects the patched analyzer version.
        let a_report = std::fs::read_to_string(dir.join("a.ndjson")).unwrap();
        assert!(a_report.contains("\"version\":5"));
        let index = std::fs::read_to_string(dir.join("archive-index.json")).unwrap();
        assert!(index.contains("\"high\":1") || index.contains("\"high\": 1"));
        // The pull manifest now pins the NEW report (so the next pull-logs / purge
        // --pulled verifies it), and its other lines are untouched.
        let manifest = std::fs::read_to_string(dir.join("PULL-MANIFEST.txt")).unwrap();
        let sha = crate::pull::file_sha256(&dir.join("a.ndjson")).unwrap();
        assert_eq!(
            manifest,
            format!("# orx pull-logs manifest\n{qq}  a.qmdl\n{sha}  a.ndjson\n")
        );
    }

    #[test]
    fn reanalyze_is_all_or_nothing_on_partial_failure() {
        let dir = crate::testutil::TestDir::new("reanalyze-atomic");
        std::fs::write(dir.join("a.qmdl"), b"qa").unwrap();
        std::fs::write(dir.join("b.qmdl"), b"qb").unwrap();
        // Pre-existing reports that must survive a failed batch untouched.
        std::fs::write(dir.join("a.ndjson"), b"old-a").unwrap();
        std::fs::write(dir.join("b.ndjson"), b"old-b").unwrap();

        // Runner succeeds for `a`, fails for `b`.
        let run = |qmdl: &Path, out: &Path| -> Result<(), String> {
            if qmdl.file_name().unwrap() == "b.qmdl" {
                return Err("boom".into());
            }
            std::fs::write(out, b"new-a").map_err(|e| e.to_string())
        };
        assert!(reanalyze_with(&dir, run).is_err());
        // Existing reports untouched, and no staged .part left behind.
        assert_eq!(std::fs::read(dir.join("a.ndjson")).unwrap(), b"old-a");
        assert_eq!(std::fs::read(dir.join("b.ndjson")).unwrap(), b"old-b");
        assert!(no_temps_left(&dir));
    }

    /// What `rayhunter-check -p <qmdl> -j <out>` writes, byte-for-byte in the
    /// layout of check/src/json.rs (`{ "path": .., "metadata": .., "reports": [`
    /// then `]}`), with `Report`/`EventWithTimestamp` serialized as in
    /// check/src/main.rs.
    const CHECKER_OUTPUT: &str = r#"{ "path": "/archive/1795.qmdl", "metadata": {"analyzers":[{"name":"IMSI Requested","description":"d","version":3},{"name":"Null Cipher","description":"d","version":1}],"rayhunter":{"rayhunter_version":"0.13.0","system_os":"Linux","arch":"x86_64"},"report_version":2}, "reports": [{"skipped_reasons":{},"events":[{"timestamp":"2026-11-28T10:00:00+00:00","analyzer":"IMSI Requested","event":{"event_type":"High","message":"IMSI requested"}},{"timestamp":"2026-11-28T10:00:05+00:00","analyzer":"Null Cipher","event":{"event_type":"Medium","message":"EEA0"}},{"timestamp":"2026-11-28T10:00:06+00:00","analyzer":"Null Cipher","event":{"event_type":"Informational","message":"note"}}],"total_messages":812,"warnings":0,"skipped":3,"identity_exposure":{"IMSI Requested":1}}]}"#;

    #[test]
    fn checker_output_converts_to_a_report_the_index_can_read() {
        // Unconverted, the index sees nothing (the bug this guards against).
        let (_, raw_analyzers, raw_alerts) = crate::archive::summarize_report(CHECKER_OUTPUT);
        assert!(raw_analyzers.is_empty() && raw_alerts.total() == 0);

        let nd = checker_json_to_ndjson(CHECKER_OUTPUT).unwrap();
        let (rv, analyzers, alerts) = crate::archive::summarize_report(&nd);
        assert_eq!(rv, Some(2));
        assert_eq!(
            analyzers,
            vec![
                ("IMSI Requested".to_string(), 3),
                ("Null Cipher".to_string(), 1)
            ]
        );
        assert_eq!((alerts.high, alerts.medium, alerts.low), (1, 1, 0));
        // Daemon layout: metadata line, then one row per event.
        assert_eq!(nd.lines().count(), 4);
        assert!(nd.lines().nth(1).unwrap().contains("\"packet_timestamp\""));
        // Positional: events[i] belongs to metadata.analyzers[i], null elsewhere.
        let rows: Vec<_> = nd
            .lines()
            .skip(1)
            .map(|l| crate::json::parse(l).unwrap())
            .collect();
        let slots = |r: &crate::json::Json| -> Vec<bool> {
            r.get("events")
                .and_then(crate::json::Json::as_array)
                .unwrap()
                .iter()
                .map(|e| !matches!(e, crate::json::Json::Null))
                .collect()
        };
        assert_eq!(
            slots(&rows[0]),
            vec![true, false],
            "IMSI Requested -> slot 0"
        );
        assert_eq!(slots(&rows[1]), vec![false, true], "Null Cipher -> slot 1");
        assert_eq!(slots(&rows[2]), vec![false, true]);
        assert!(
            !nd.contains("\"analyzer\":\""),
            "no extra key inside the event"
        );
        // Anything else fails closed: no reports, not JSON, an analyzer that is
        // not in the metadata, or an event that names none.
        assert!(checker_json_to_ndjson("{\"reports\":[]}").is_err());
        assert!(checker_json_to_ndjson("not json").is_err());
        let unknown =
            CHECKER_OUTPUT.replacen("\"analyzer\":\"Null Cipher\"", "\"analyzer\":\"Nope\"", 1);
        assert!(checker_json_to_ndjson(&unknown).is_err());
        let unnamed = CHECKER_OUTPUT.replacen("\"analyzer\":\"Null Cipher\",", "", 1);
        assert!(checker_json_to_ndjson(&unnamed).is_err());
        let dup = CHECKER_OUTPUT.replacen(
            "{\"name\":\"Null Cipher\"",
            "{\"name\":\"IMSI Requested\"",
            1,
        );
        assert!(dup != CHECKER_OUTPUT, "fixture edit applied");
        assert!(
            checker_json_to_ndjson(&dup)
                .unwrap_err()
                .contains("repeats")
        );
    }

    #[test]
    fn prepare_private_output_reuses_the_staging_file_and_refuses_a_symlink() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let dir = crate::testutil::TestDir::new("prep-out");
        // An existing staging file keeps its inode, is emptied and made 0600.
        let p = dir.join("stage.tmp");
        std::fs::write(&p, b"old").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
        let ino = std::fs::metadata(&p).unwrap().ino();
        prepare_private_output(&p).unwrap();
        let m = std::fs::metadata(&p).unwrap();
        assert_eq!(m.ino(), ino, "reused in place, not recreated");
        assert_eq!(m.len(), 0);
        assert_eq!(m.permissions().mode() & 0o777, 0o600);
        // A missing path is created 0600.
        let q = dir.join("new.tmp");
        prepare_private_output(&q).unwrap();
        assert_eq!(
            std::fs::metadata(&q).unwrap().permissions().mode() & 0o777,
            0o600
        );
        // A symlink is refused and its target left alone.
        let target = dir.join("target");
        std::fs::write(&target, b"keep").unwrap();
        let link = dir.join("link.tmp");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(prepare_private_output(&link).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"keep");
        // A FIFO is refused at once, never waited on for a reader.
        let fifo = dir.join("fifo.tmp");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .is_ok_and(|s| s.success());
        if made {
            assert!(prepare_private_output(&fifo).is_err());
        }
    }

    #[test]
    fn read_bounded_refuses_an_oversized_report() {
        let dir = crate::testutil::TestDir::new("rb");
        let p = dir.join("r.json");
        std::fs::write(&p, "0123456789").unwrap();
        assert_eq!(
            read_bounded(&p, 10).unwrap(),
            "0123456789",
            "at the cap is fine"
        );
        assert!(read_bounded(&p, 9).is_err(), "one byte over is refused");
        std::fs::write(&p, b"\xff\xfe").unwrap();
        assert!(read_bounded(&p, 10).is_err(), "not UTF-8");
    }

    #[test]
    fn reanalyze_with_a_real_binary_indexes_the_checker_alerts() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::testutil::TestDir::new("reanalyze-e2e");
        std::fs::write(dir.join("1795.qmdl"), b"q").unwrap();
        let sample = dir.join("sample.json");
        std::fs::write(&sample, CHECKER_OUTPUT).unwrap();
        let bin = dir.join("fake-check");
        std::fs::write(
            &bin,
            format!(
                "#!/bin/sh\nout=''\nprev=''\nfor a in \"$@\"; do [ \"$prev\" = -j ] && out=$a; prev=$a; done\n\
                 cat '{}' > \"$out\"\n",
                sample.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let o = reanalyze(&dir, &bin, None).unwrap();
        assert_eq!((o.analyzed, o.index_entries, o.total_alerts), (1, 1, 2));
    }

    #[test]
    fn a_failed_commit_leaves_no_part_and_says_how_far_it_got() {
        let dir = crate::testutil::TestDir::new("reanalyze-commit");
        std::fs::write(dir.join("a.qmdl"), b"qa").unwrap();
        std::fs::write(dir.join("b.qmdl"), b"qb").unwrap();
        // `b.ndjson` is a non-empty DIRECTORY, so renaming a file onto it fails
        // after `a` has already been committed.
        std::fs::create_dir_all(dir.join("b.ndjson/x")).unwrap();
        let run = |_q: &Path, out: &Path| -> Result<(), String> {
            std::fs::write(out, format!("{META}\n")).map_err(|e| e.to_string())
        };
        let err = reanalyze_with(&dir, run).unwrap_err();
        assert!(err.contains("1 of 2"), "got: {err}");
        assert!(no_temps_left(&dir), "uncommitted part removed");
        assert!(dir.join("a.ndjson").is_file());
    }

    #[test]
    fn a_manifest_error_after_a_partial_commit_still_refreshes_the_index() {
        let dir = crate::testutil::TestDir::new("reanalyze-mfail");
        std::fs::write(dir.join("a.qmdl"), b"qa").unwrap();
        std::fs::write(dir.join("b.qmdl"), b"qb").unwrap();
        std::fs::create_dir_all(dir.join("b.ndjson/x")).unwrap();
        // An unreadable pull manifest (a directory) makes refresh_pull_manifest fail.
        std::fs::create_dir_all(dir.join("PULL-MANIFEST.txt")).unwrap();
        let run = |_q: &Path, out: &Path| -> Result<(), String> {
            std::fs::write(out, format!("{META}\n")).map_err(|e| e.to_string())
        };
        let err = reanalyze_with(&dir, run).unwrap_err();
        assert!(err.contains("1 of 2"), "got: {err}");
        assert!(err.contains("PULL-MANIFEST.txt"), "got: {err}");
        assert!(err.contains("index was refreshed"), "got: {err}");
        assert!(dir.join("archive-index.json").is_file());
    }

    #[test]
    fn a_first_commit_failure_is_not_masked_by_a_manifest_error() {
        let dir = crate::testutil::TestDir::new("reanalyze-first");
        std::fs::write(dir.join("a.qmdl"), b"qa").unwrap();
        std::fs::create_dir_all(dir.join("a.ndjson/x")).unwrap();
        std::fs::create_dir_all(dir.join("PULL-MANIFEST.txt")).unwrap();
        let run = |_q: &Path, out: &Path| -> Result<(), String> {
            std::fs::write(out, format!("{META}\n")).map_err(|e| e.to_string())
        };
        let err = reanalyze_with(&dir, run).unwrap_err();
        assert!(err.contains("no report was replaced"), "got: {err}");
        assert!(!err.contains("PULL-MANIFEST"), "got: {err}");
        assert!(no_temps_left(&dir));
    }

    #[test]
    fn reanalyze_fails_closed_when_a_run_errors() {
        let dir = crate::testutil::TestDir::new("reanalyze-err");
        std::fs::write(dir.join("a.qmdl"), b"qa").unwrap();

        let run = |_q: &Path, _o: &Path| -> Result<(), String> { Err("analyzer crashed".into()) };
        let err = reanalyze_with(&dir, run).unwrap_err();
        assert!(err.contains("analyzer crashed"), "got: {err}");
    }

    #[test]
    fn resolve_check_bin_honors_explicit_path() {
        let dir = crate::testutil::TestDir::new("fake-check");
        let f = dir.join("rayhunter-check");
        std::fs::write(&f, b"#!/bin/sh\n").unwrap();
        assert_eq!(
            resolve_check_bin(Some(&f)).unwrap(),
            std::fs::canonicalize(&f).unwrap()
        );
        let missing = f.with_extension("nope");
        assert!(resolve_check_bin(Some(&missing)).is_err());
        let _ = std::fs::remove_file(&f);
    }

    #[test]
    fn a_bare_check_bin_name_resolves_to_an_absolute_path() {
        // cargo runs unit tests with the package root as the working directory,
        // where `Cargo.toml` exists. A slash-less name that `is_file()` finds in
        // the cwd must come back absolute: `Command::new("name")` would search
        // $PATH and run a different program than the one checked.
        let p = resolve_check_bin(Some(Path::new("Cargo.toml"))).unwrap();
        assert!(p.is_absolute(), "{}", p.display());
        assert!(p.ends_with("Cargo.toml"));
    }

    #[test]
    fn check_bin_runs_with_config_passthrough() {
        // A stand-in rayhunter-check that records its arguments as the report.
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::testutil::TestDir::new("reanalyze-cfg");
        let bin = dir.join("fake-check");
        std::fs::write(
            &bin,
            "#!/bin/sh\nout=''\nprev=''\nfor a in \"$@\"; do [ \"$prev\" = -j ] && out=$a; prev=$a; done\n\
             printf '%s\\n' \"$*\" > \"$out\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cfg = dir.join("config.toml");
        std::fs::write(&cfg, "[analyzers]\n").unwrap();
        let out = dir.join("r.ndjson.part");
        run_check_bin(&bin, Some(&cfg), &dir.join("r.qmdl"), &out).unwrap();
        let args = std::fs::read_to_string(&out).unwrap();
        assert!(
            args.starts_with(&format!("--config {}", cfg.display())),
            "{args}"
        );
        assert!(reanalyze(&dir, &bin, Some(&dir.join("missing.toml"))).is_err());
    }
}
