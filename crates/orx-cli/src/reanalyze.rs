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
            return Ok(p);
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
        let part = dir.join(format!("{stem}.ndjson.part"));
        let _ = std::fs::remove_file(&part);
        if let Err(e) = run(qmdl, &part) {
            cleanup(&staged);
            let _ = std::fs::remove_file(&part);
            return Err(format!("reanalyze {}: {e}", qmdl.display()));
        }
        staged.push((part, out));
    }
    let analyzed = staged.len();
    // Commit: rename every staged report onto its live path.
    for (part, out) in &staged {
        std::fs::rename(part, out).map_err(|e| format!("commit {}: {e}", out.display()))?;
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
/// `out` is the caller's staging path (`reanalyze_with` owns the atomic rename);
/// on any failure the partial `out` is removed so nothing stale is committed.
pub fn run_check_bin(bin: &Path, qmdl: &Path, out: &Path) -> Result<(), String> {
    let _ = std::fs::remove_file(out);
    let status = std::process::Command::new(bin)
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
    fn reanalyze_is_all_or_nothing_on_partial_failure() {
        let dir = std::env::temp_dir().join(format!("orx-reanalyze-atomic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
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
        assert!(!dir.join("a.ndjson.part").exists());
        assert!(!dir.join("b.ndjson.part").exists());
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
