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
pub fn resolve_check_bin(explicit: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(p) = explicit {
        if p.is_file() {
            return Ok(p.to_path_buf());
        }
        return Err(format!("--check-bin {} does not exist", p.display()));
    }
    // Only the project build output `dist/rayhunter-check`. Deliberately NOT a
    // bare `./rayhunter-check` or a PATH lookup: auto-running a binary from the
    // current directory would execute an attacker-planted `rayhunter-check`.
    let p = PathBuf::from("dist/rayhunter-check");
    if p.is_file() {
        return Ok(p);
    }
    Err(
        "rayhunter-check not found; build it with scripts/build.sh and pass \
         --check-bin <path> (expected dist/rayhunter-check)"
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
                .is_some_and(|n| n.ends_with(".qmdl"));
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
    let mut analyzed = 0;
    for qmdl in &qmdls {
        // `foo.qmdl` -> `foo.ndjson` (strip only the final `.qmdl`).
        let stem = qmdl
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".qmdl"))
            .ok_or_else(|| format!("bad qmdl name: {}", qmdl.display()))?;
        let out = dir.join(format!("{stem}.ndjson"));
        run(qmdl, &out).map_err(|e| format!("reanalyze {}: {e}", qmdl.display()))?;
        analyzed += 1;
    }
    let entries = crate::archive::update(dir)?;
    let total_alerts = entries.iter().map(|e| e.alerts.total()).sum();
    Ok(ReanalyzeOutcome {
        analyzed,
        index_entries: entries.len(),
        total_alerts,
    })
}

/// Run the real `rayhunter-check` once over `qmdl`, writing its report to `out`.
pub fn run_check_bin(bin: &Path, qmdl: &Path, out: &Path) -> Result<(), String> {
    // Stage to a temp beside the target and rename on success only, so a failed
    // or crashed run never truncates/destroys the recording's existing report
    // (fail-closed: the prior report survives an error).
    let tmp = out.with_extension("ndjson.part");
    let _ = std::fs::remove_file(&tmp);
    let status = std::process::Command::new(bin)
        .arg("-p")
        .arg(qmdl)
        .arg("-j")
        .arg(&tmp)
        .arg("-q")
        .status()
        .map_err(|e| format!("spawn {}: {e}", bin.display()))?;
    if !status.success() {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!(
            "rayhunter-check exited with {} for {}",
            status
                .code()
                .map(|c| c.to_string())
                .unwrap_or_else(|| "signal".into()),
            qmdl.display()
        ));
    }
    if !tmp.is_file() {
        return Err(format!(
            "rayhunter-check produced no report for {}",
            qmdl.display()
        ));
    }
    std::fs::rename(&tmp, out).map_err(|e| format!("rename {}: {e}", tmp.display()))?;
    Ok(())
}

/// Re-analyze `dir` with the `rayhunter-check` binary at `bin`.
pub fn reanalyze(dir: &Path, bin: &Path) -> Result<ReanalyzeOutcome, String> {
    reanalyze_with(dir, |qmdl, out| run_check_bin(bin, qmdl, out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const META: &str = r#"{"analyzers":[{"name":"A","description":"d","version":5}],"rayhunter":{"rayhunter_version":"0.13.0"},"report_version":3}"#;

    #[test]
    fn reanalyze_runs_once_per_qmdl_and_refreshes_the_index() {
        let dir = std::env::temp_dir().join(format!("orx-reanalyze-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.qmdl"), b"qa").unwrap();
        std::fs::write(dir.join("b.qmdl"), b"qb").unwrap();
        // Stale device report that re-analysis should overwrite.
        std::fs::write(dir.join("a.ndjson"), b"stale").unwrap();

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

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reanalyze_fails_closed_when_a_run_errors() {
        let dir = std::env::temp_dir().join(format!("orx-reanalyze-err-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.qmdl"), b"qa").unwrap();

        let run = |_q: &Path, _o: &Path| -> Result<(), String> { Err("analyzer crashed".into()) };
        let err = reanalyze_with(&dir, run).unwrap_err();
        assert!(err.contains("analyzer crashed"), "got: {err}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_check_bin_honors_explicit_path() {
        let f = std::env::temp_dir().join(format!("orx-fake-check-{}", std::process::id()));
        std::fs::write(&f, b"#!/bin/sh\n").unwrap();
        assert_eq!(resolve_check_bin(Some(&f)).unwrap(), f);
        let missing = f.with_extension("nope");
        assert!(resolve_check_bin(Some(&missing)).is_err());
        let _ = std::fs::remove_file(&f);
    }
}
