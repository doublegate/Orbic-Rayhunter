//! `orx purge`: delete COMPLETED recordings from the device via the daemon API
//! (`POST /api/delete-recording/{name}`). It never deletes the active recording.
//! It is dry-run by default (lists what would be deleted); `--apply` performs
//! the deletions. Captures hold real identifiers (IMSI/IMEI); pull them with
//! `orx pull-logs` before purging if you want to keep them.

use crate::json::Json;
use crate::pull::{self, PullError};
use std::net::SocketAddr;
use std::time::Duration;

const MAX_MANIFEST: usize = 4 * 1024 * 1024;

pub struct PurgePlan {
    /// Completed recordings eligible for deletion (the active one is excluded),
    /// each with its current manifest `qmdl_size_bytes` (compressed, on-device).
    pub completed: Vec<(String, u64)>,
    /// The active recording's name, if any (never deleted).
    pub active: Option<String>,
}

pub struct PurgeOutcome {
    pub deleted: usize,
    pub failed: usize,
    /// Completed recordings left untouched because they were not verified in the
    /// pull directory (safety gate), not a failure.
    pub skipped: usize,
    /// What happened to each recording, in order, for the caller to report
    /// (the library itself prints nothing).
    pub events: Vec<PurgeEvent>,
}

/// One per-recording result of [`apply`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PurgeEvent {
    Deleted(String),
    /// Not deleted: no verified current pull of it (the reason says what).
    Skipped {
        name: String,
        reason: String,
    },
    Failed {
        name: String,
        error: String,
    },
}

impl PurgeEvent {
    /// Whether this is a problem report (stderr) rather than progress (stdout).
    pub fn is_problem(&self) -> bool {
        !matches!(self, PurgeEvent::Deleted(_))
    }
}

impl std::fmt::Display for PurgeEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PurgeEvent::Deleted(n) => write!(f, "deleted {n}"),
            PurgeEvent::Skipped { name, reason } => write!(f, "skip {name}: {reason}"),
            PurgeEvent::Failed { name, error } => write!(f, "failed to delete {name}: {error}"),
        }
    }
}

/// How `--apply` is authorized to delete. A device write is irreversible, so it
/// must be gated: either every target is confirmed present and hash-verified in
/// a local pull directory, or the operator explicitly forces an unguarded purge.
pub enum PurgeGate {
    /// Delete only recordings whose `<name>.qmdl` is present in this directory
    /// and matches its `PULL-MANIFEST.txt` SHA-256 (the pulled copy is the undo).
    VerifiedPull(std::path::PathBuf),
    /// Explicit unguarded override: delete without checking a local copy exists.
    Force,
}

/// Fetch the manifest and derive the purge plan (completed names + active name).
fn plan(addr: SocketAddr, timeout: Duration) -> Result<PurgePlan, String> {
    let body = pull::http_get_string(addr, "/api/qmdl-manifest", MAX_MANIFEST, timeout)
        .map_err(|e| format!("fetch manifest: {e}"))?;
    let v = crate::json::parse(&body).map_err(|e| format!("manifest JSON: {e}"))?;
    let entries = v
        .get("entries")
        .and_then(Json::as_array)
        .ok_or_else(|| "manifest has no `entries` array (unexpected response)".to_string())?;
    let mut completed = Vec::new();
    for e in entries {
        let name = e
            .get("name")
            .and_then(Json::as_str)
            .ok_or_else(|| "manifest entry missing name".to_string())?;
        if !pull::safe_name(name) {
            return Err(format!("unsafe recording name in manifest: {name:?}"));
        }
        // Fail closed if the size is absent/invalid: the verified-pull gate needs
        // it to confirm the pulled copy is the current completed recording.
        let size = e
            .get("qmdl_size_bytes")
            .and_then(Json::as_u64)
            .ok_or_else(|| format!("manifest entry {name:?} has no valid qmdl_size_bytes"))?;
        completed.push((name.to_string(), size));
    }
    // A present current_entry must carry a safe string name -- fail closed on a
    // malformed one rather than silently treating it as "no active recording",
    // which could let the active recording be deleted.
    let active = match v.get("current_entry") {
        // Absent field: the manifest schema is not what we expect -- fail closed
        // rather than assume there is no active recording.
        None => {
            return Err("manifest has no `current_entry` field (unexpected response)".to_string());
        }
        Some(c) if c.is_null() => None,
        Some(c) => {
            let name = c
                .get("name")
                .and_then(Json::as_str)
                .ok_or_else(|| "current_entry has no string name".to_string())?;
            if !pull::safe_name(name) {
                return Err(format!("unsafe current_entry name: {name:?}"));
            }
            Some(name.to_string())
        }
    };
    // Belt and braces: never offer the active recording for deletion even if the
    // daemon ever lists it in `entries` too.
    if let Some(a) = &active {
        completed.retain(|(n, _)| n != a);
    }
    Ok(PurgePlan { completed, active })
}

/// Compute the purge plan without deleting anything (for the dry run).
pub fn dry_run(ip: &str, timeout: Duration) -> Result<PurgePlan, String> {
    let addr = crate::probe::socket(ip, crate::probe::RAYHUNTER_PORT)?;
    plan(addr, timeout)
}

/// Delete completed recordings (never the active one), subject to `gate`.
pub fn apply(ip: &str, gate: &PurgeGate, timeout: Duration) -> Result<PurgeOutcome, String> {
    let addr = crate::probe::socket(ip, crate::probe::RAYHUNTER_PORT)?;
    apply_at(addr, gate, timeout)
}

/// As [`apply`] but against an explicit address (tests use a loopback server).
pub fn apply_at(
    addr: SocketAddr,
    gate: &PurgeGate,
    timeout: Duration,
) -> Result<PurgeOutcome, String> {
    let plan = plan(addr, timeout)?;
    // Load and validate the pull directory ONCE up front: a missing directory or
    // unreadable/absent `.orx-pull-state` / `PULL-MANIFEST.txt` is a hard error
    // (non-zero exit), never a silent per-recording skip that still exits 0.
    let pulled = match gate {
        PurgeGate::VerifiedPull(dir) => Some(PulledDir::load(dir)?),
        PurgeGate::Force => None,
    };
    let mut out = PurgeOutcome {
        deleted: 0,
        failed: 0,
        skipped: 0,
        events: Vec::new(),
    };
    // Verify EVERY local copy before deleting anything: a read error on the
    // fifth copy must not abort the run after four recordings are already gone
    // (the error would then hide which ones were deleted).
    let verified: Vec<bool> = match &pulled {
        Some(pulled) => plan
            .completed
            .iter()
            .map(|(name, size)| pulled.verifies(name, *size))
            .collect::<Result<_, _>>()
            .map_err(|e| format!("{e} (nothing was deleted)"))?,
        None => vec![true; plan.completed.len()],
    };
    // Set once a DELETE has gone to the device (from then on the preflight
    // verification may be stale).
    let mut posted = false;
    for ((name, size), verified) in plan.completed.iter().zip(verified) {
        // Safety gate: under VerifiedPull, only delete a recording we hold a
        // hash-verified local copy of that corresponds to THIS completed
        // recording; skip (never delete) anything unverified.
        if let Some(pulled) = pulled.as_ref().filter(|_| !verified) {
            out.events.push(PurgeEvent::Skipped {
                name: name.clone(),
                reason: format!(
                    "no verified current pull in {} (pull it first)",
                    pulled.dir.display()
                ),
            });
            out.skipped += 1;
            continue;
        }
        // Re-verify right before THIS delete once an earlier DELETE has been sent:
        // the preflight result may then be minutes old, and the local copy may
        // have been removed or changed meanwhile. (Before the first request the
        // preflight hash is fresh, so it is not computed twice.) A copy that no
        // longer verifies is skipped; a read error now fails only this recording
        // (earlier deletes are already reported).
        if let Some(pulled) = pulled.as_ref().filter(|_| posted) {
            match pulled.verifies(name, *size) {
                Ok(true) => {}
                Ok(false) => {
                    out.events.push(PurgeEvent::Skipped {
                        name: name.clone(),
                        reason: format!(
                            "the local copy in {} changed after verification",
                            pulled.dir.display()
                        ),
                    });
                    out.skipped += 1;
                    continue;
                }
                Err(e) => {
                    out.events.push(PurgeEvent::Failed {
                        name: name.clone(),
                        error: format!("re-verify the local copy: {e} (not deleted)"),
                    });
                    out.failed += 1;
                    continue;
                }
            }
        }
        // `safe_name` was already enforced in `plan`, so the path is clean.
        let path = format!("/api/delete-recording/{name}");
        posted = true;
        match pull::http_post(addr, &path, timeout) {
            Ok(_) => {
                out.events.push(PurgeEvent::Deleted(name.clone()));
                out.deleted += 1;
            }
            Err(PullError::Http(403)) => {
                return Err(
                    "daemon refused the delete (403): it is in debug mode -- disable debug_mode \
                     in the config and retry"
                        .to_string(),
                );
            }
            Err(e) => {
                out.events.push(PurgeEvent::Failed {
                    name: name.clone(),
                    error: e.to_string(),
                });
                out.failed += 1;
            }
        }
    }
    Ok(out)
}

/// A validated `orx pull-logs` directory: its `.orx-pull-state` (recording ->
/// pull-time compressed size) and `PULL-MANIFEST.txt` (filename -> SHA-256),
/// loaded once. Construction fails if the directory or either metadata file is
/// missing or unreadable, so an invalid `--pulled <dir>` fails closed rather
/// than silently skipping every recording.
struct PulledDir {
    dir: std::path::PathBuf,
    state: std::collections::BTreeMap<String, u64>,
    hashes: std::collections::BTreeMap<String, String>,
}

impl PulledDir {
    fn load(dir: &std::path::Path) -> Result<Self, String> {
        if !dir.is_dir() {
            return Err(format!("pull dir {} is not a directory", dir.display()));
        }
        let state_path = dir.join(".orx-pull-state");
        let state_text = pull::read_pull_metadata(&state_path)?.ok_or_else(|| {
            format!(
                "{} not found -- run `orx pull-logs --to {}` first",
                state_path.display(),
                dir.display()
            )
        })?;
        // Both files are the authority for an irreversible delete: a line that
        // does not parse (or repeats a name) means the file is not what `orx
        // pull-logs` wrote, so the whole directory is refused rather than the
        // line skipped. The loaders are the ones pull-logs itself uses.
        let refuse = |p: &std::path::Path, e: String| {
            format!(
                "{}: {e}; refusing to trust this pull directory",
                p.display()
            )
        };
        let state = pull::parse_pull_state(&state_text).map_err(|e| refuse(&state_path, e))?;
        let manifest_path = dir.join("PULL-MANIFEST.txt");
        let manifest_text = pull::read_pull_metadata(&manifest_path)?
            .ok_or_else(|| format!("{} not found", manifest_path.display()))?;
        let hashes =
            pull::parse_pull_manifest(&manifest_text).map_err(|e| refuse(&manifest_path, e))?;
        Ok(PulledDir {
            dir: dir.to_path_buf(),
            state,
            hashes,
        })
    }

    /// Whether this dir holds a verified copy of the CURRENT completed recording
    /// `name` (current manifest size `current_size`). Both must hold:
    ///
    ///  1. `.orx-pull-state` records `name` at a size equal to `current_size`.
    ///     `orx pull-logs` records that state only for recordings pulled while
    ///     already COMPLETED, so this proves the copy is of a finished recording
    ///     and unchanged since (same compressed on-device size). A copy pulled
    ///     while the recording was still active has no such entry and is rejected.
    ///  2. `<name>.qmdl` exists and its SHA-256 matches `PULL-MANIFEST.txt`.
    ///  3. If `PULL-MANIFEST.txt` lists `<name>.ndjson` (the daemon's analysis
    ///     report), that file exists and matches too. A report the daemon had
    ///     not produced at pull time (404) is not listed, and is not required.
    ///
    /// (We cannot compare the local byte length to `qmdl_size_bytes`: the
    /// manifest size is COMPRESSED while the pulled file is decompressed.)
    fn verifies(&self, name: &str, current_size: u64) -> Result<bool, String> {
        // Symlinks are never trusted as the local copy (a link could point at
        // anything that happens to hash right): regular files only.
        let qmdl = self.dir.join(format!("{name}.qmdl"));
        if !pull::is_regular_file(&qmdl) {
            return Ok(false);
        }
        if self.state.get(name) != Some(&current_size) {
            return Ok(false);
        }
        let matches = |file: &str| -> Result<bool, String> {
            let Some(want) = self.hashes.get(file) else {
                return Ok(false);
            };
            let path = self.dir.join(file);
            if !pull::is_regular_file(&path) {
                return Ok(false);
            }
            // Hash through a no-follow open, so a file swapped for a symlink
            // after the check above is refused rather than hashed.
            Ok(pull::regular_file_sha256(&path)?.is_some_and(|got| got.eq_ignore_ascii_case(want)))
        };
        if !matches(&format!("{name}.qmdl"))? {
            return Ok(false);
        }
        // A listed analysis report or GPS file (T-OR-215) must verify too: the
        // device copy of each goes with the recording.
        for listed in [format!("{name}.ndjson"), format!("{name}-gps.ndjson")] {
            if self.hashes.contains_key(&listed) && !matches(&listed)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    #[test]
    fn plan_lists_completed_excludes_active() {
        // Calls plan() itself against a loopback daemon.
        let (addr, deleted) = serve(
            r#"{"entries":[{"name":"1","qmdl_size_bytes":10},{"name":"2","qmdl_size_bytes":20}],"current_entry":{"name":"3","qmdl_size_bytes":5}}"#,
        );
        let p = plan(addr, Duration::from_secs(2)).unwrap();
        assert_eq!(
            p.completed,
            vec![("1".to_string(), 10), ("2".to_string(), 20)]
        );
        assert_eq!(p.active.as_deref(), Some("3"));
        assert!(
            deleted.lock().unwrap().is_empty(),
            "planning deletes nothing"
        );
    }

    #[test]
    fn malformed_pull_metadata_is_refused_not_skipped() {
        let (addr, deleted) =
            serve(r#"{"entries":[{"name":"1795","qmdl_size_bytes":100}],"current_entry":null}"#);
        let dir = pulled_dir("badstate", "1795", b"AAAAA", 100);
        std::fs::write(dir.join(".orx-pull-state"), "1795\t100\ngarbage line\n").unwrap();
        let gate = PurgeGate::VerifiedPull(dir.to_path_buf());
        let err = apply_at(addr, &gate, Duration::from_secs(2)).err().unwrap();
        assert!(err.contains("malformed"), "{err}");
        // Comment and blank lines are fine; a non-hex hash line is not.
        std::fs::write(dir.join(".orx-pull-state"), "# state\n\n1795\t100\n").unwrap();
        let mut m = std::fs::read_to_string(dir.join("PULL-MANIFEST.txt")).unwrap();
        m.push_str("nothex  1795.ndjson\n");
        std::fs::write(dir.join("PULL-MANIFEST.txt"), m).unwrap();
        let err = apply_at(addr, &gate, Duration::from_secs(2)).err().unwrap();
        assert!(err.contains("malformed"), "{err}");
        assert!(deleted.lock().unwrap().is_empty());
    }

    #[test]
    fn a_listed_report_must_also_verify() {
        let (addr, deleted) =
            serve(r#"{"entries":[{"name":"1795","qmdl_size_bytes":100}],"current_entry":null}"#);
        let dir = pulled_dir("ndjson", "1795", b"AAAAA", 100);
        let report = b"{\"report_version\":2}\n";
        std::fs::write(dir.join("1795.ndjson"), b"tampered").unwrap();
        let mut m = std::fs::read_to_string(dir.join("PULL-MANIFEST.txt")).unwrap();
        m.push_str(&format!("{}  1795.ndjson\n", crate::sha256::hex(report)));
        std::fs::write(dir.join("PULL-MANIFEST.txt"), m).unwrap();
        let gate = PurgeGate::VerifiedPull(dir.to_path_buf());
        let out = apply_at(addr, &gate, Duration::from_secs(2)).unwrap();
        assert_eq!((out.deleted, out.skipped), (0, 1));
        assert!(matches!(&out.events[0], PurgeEvent::Skipped { name, .. } if name == "1795"));
        // Restore the report: now it verifies and the recording is deleted.
        std::fs::write(dir.join("1795.ndjson"), report).unwrap();
        let out = apply_at(addr, &gate, Duration::from_secs(2)).unwrap();
        assert_eq!(out.deleted, 1);
        assert_eq!(out.events, vec![PurgeEvent::Deleted("1795".into())]);
        assert_eq!(deleted.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_listed_gps_file_must_also_verify() {
        let (addr, deleted) =
            serve(r#"{"entries":[{"name":"1795","qmdl_size_bytes":100}],"current_entry":null}"#);
        let dir = pulled_dir("gps", "1795", b"AAAAA", 100);
        let gps = b"{\"system_time\":1797000000,\"lat\":10.0,\"lon\":-30.0}\n";
        std::fs::write(dir.join("1795-gps.ndjson"), b"tampered").unwrap();
        let mut m = std::fs::read_to_string(dir.join("PULL-MANIFEST.txt")).unwrap();
        m.push_str(&format!("{}  1795-gps.ndjson\n", crate::sha256::hex(gps)));
        std::fs::write(dir.join("PULL-MANIFEST.txt"), m).unwrap();
        let gate = PurgeGate::VerifiedPull(dir.to_path_buf());
        let out = apply_at(addr, &gate, Duration::from_secs(2)).unwrap();
        assert_eq!((out.deleted, out.skipped), (0, 1));
        std::fs::write(dir.join("1795-gps.ndjson"), gps).unwrap();
        let out = apply_at(addr, &gate, Duration::from_secs(2)).unwrap();
        assert_eq!(out.deleted, 1);
        assert_eq!(deleted.lock().unwrap().len(), 1);
    }

    #[test]
    fn duplicate_pull_metadata_entries_are_refused() {
        let (addr, deleted) =
            serve(r#"{"entries":[{"name":"1795","qmdl_size_bytes":100}],"current_entry":null}"#);
        let dir = pulled_dir("dupes", "1795", b"AAAAA", 100);
        let gate = PurgeGate::VerifiedPull(dir.to_path_buf());
        // A second state line for the same recording (last-wins would decide).
        std::fs::write(dir.join(".orx-pull-state"), "1795\t7\n1795\t100\n").unwrap();
        let err = apply_at(addr, &gate, Duration::from_secs(2)).err().unwrap();
        assert!(err.contains("repeats"), "{err}");
        // A second manifest hash for the same file.
        std::fs::write(dir.join(".orx-pull-state"), "1795\t100\n").unwrap();
        let good = std::fs::read_to_string(dir.join("PULL-MANIFEST.txt")).unwrap();
        let other = format!("{}  1795.qmdl\n", "0".repeat(64));
        std::fs::write(dir.join("PULL-MANIFEST.txt"), format!("{other}{good}")).unwrap();
        let err = apply_at(addr, &gate, Duration::from_secs(2)).err().unwrap();
        assert!(err.contains("repeats"), "{err}");
        assert!(deleted.lock().unwrap().is_empty());
    }

    #[test]
    fn a_symlinked_local_copy_is_not_trusted() {
        let (addr, deleted) =
            serve(r#"{"entries":[{"name":"1795","qmdl_size_bytes":100}],"current_entry":null}"#);
        let dir = pulled_dir("symlink", "1795", b"AAAAA", 100);
        // Move the real bytes aside and point the capture name at them: the hash
        // would match through the link, but a link is not a verified copy.
        let real = dir.join("elsewhere.bin");
        std::fs::rename(dir.join("1795.qmdl"), &real).unwrap();
        std::os::unix::fs::symlink(&real, dir.join("1795.qmdl")).unwrap();
        let gate = PurgeGate::VerifiedPull(dir.to_path_buf());
        let out = apply_at(addr, &gate, Duration::from_secs(2)).unwrap();
        assert_eq!((out.deleted, out.skipped), (0, 1));
        assert!(deleted.lock().unwrap().is_empty());
    }

    /// Loopback daemon: serves the manifest to GET, records POST delete paths,
    /// and answers them 202. Returns (addr, deleted-paths handle).
    fn serve(manifest: &'static str) -> (SocketAddr, Arc<Mutex<Vec<String>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let deleted = Arc::new(Mutex::new(Vec::new()));
        let d2 = Arc::clone(&deleted);
        std::thread::spawn(move || {
            while let Ok((mut s, _)) = l.accept() {
                let mut req = [0u8; 2048];
                let n = s.read(&mut req).unwrap_or(0);
                let line = String::from_utf8_lossy(&req[..n]);
                let mut parts = line.split_whitespace();
                let method = parts.next().unwrap_or("");
                let path = parts.next().unwrap_or("");
                let resp = if method == "POST" {
                    d2.lock().unwrap().push(path.to_string());
                    "HTTP/1.1 202 Accepted\r\nContent-Length: 2\r\n\r\nok".to_string()
                } else {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{manifest}",
                        manifest.len()
                    )
                };
                let _ = s.write_all(resp.as_bytes());
            }
        });
        (addr, deleted)
    }

    #[test]
    fn force_deletes_completed_only() {
        let (addr, deleted) = serve(
            r#"{"entries":[{"name":"1795","qmdl_size_bytes":100},{"name":"1796","qmdl_size_bytes":200}],"current_entry":{"name":"1797","qmdl_size_bytes":5}}"#,
        );
        let out = apply_at(addr, &PurgeGate::Force, Duration::from_secs(2)).unwrap();
        assert_eq!(out.deleted, 2);
        assert_eq!(out.failed, 0);
        let paths = deleted.lock().unwrap();
        assert!(paths.contains(&"/api/delete-recording/1795".to_string()));
        assert!(paths.contains(&"/api/delete-recording/1796".to_string()));
        // The active recording must never be deleted.
        assert!(
            !paths.iter().any(|p| p.contains("1797")),
            "active deleted: {paths:?}"
        );
    }

    fn tmpdir(tag: &str) -> crate::testutil::TestDir {
        crate::testutil::TestDir::new(&format!("purge-{tag}"))
    }

    /// Write a pull dir holding `<name>.qmdl` with the given bytes, a matching
    /// PULL-MANIFEST.txt, and a .orx-pull-state recording `name` at `pulled_size`.
    fn pulled_dir(
        tag: &str,
        name: &str,
        bytes: &[u8],
        pulled_size: u64,
    ) -> crate::testutil::TestDir {
        let dir = tmpdir(tag);
        std::fs::write(dir.join(format!("{name}.qmdl")), bytes).unwrap();
        let hash = crate::sha256::hex(bytes);
        std::fs::write(
            dir.join("PULL-MANIFEST.txt"),
            format!("{hash}  {name}.qmdl\n"),
        )
        .unwrap();
        std::fs::write(
            dir.join(".orx-pull-state"),
            format!("{name}\t{pulled_size}\n"),
        )
        .unwrap();
        dir
    }

    #[test]
    fn verified_pull_deletes_only_verified_and_skips_the_rest() {
        let (addr, deleted) = serve(
            r#"{"entries":[{"name":"1795","qmdl_size_bytes":100},{"name":"1796","qmdl_size_bytes":200}],"current_entry":null}"#,
        );
        // 1795 is pulled at the current size (100); 1796 is not pulled.
        let dir = pulled_dir("vp", "1795", b"AAAAA", 100);
        let out = apply_at(
            addr,
            &PurgeGate::VerifiedPull(dir.to_path_buf()),
            Duration::from_secs(2),
        )
        .unwrap();
        assert_eq!(out.deleted, 1, "only the verified 1795 is deleted");
        assert_eq!(out.skipped, 1, "1796 (not pulled) is skipped, not deleted");
        let paths = deleted.lock().unwrap();
        assert!(paths.contains(&"/api/delete-recording/1795".to_string()));
        assert!(
            !paths.iter().any(|p| p.contains("1796")),
            "unverified deleted: {paths:?}"
        );
    }

    #[test]
    fn a_verify_error_deletes_nothing_even_after_a_verified_copy() {
        use std::os::unix::fs::PermissionsExt;
        let (addr, deleted) = serve(
            r#"{"entries":[{"name":"1795","qmdl_size_bytes":100},{"name":"1796","qmdl_size_bytes":200}],"current_entry":null}"#,
        );
        // 1795 verifies; 1796 is listed but its copy cannot be read.
        let dir = pulled_dir("vp-err", "1795", b"AAAAA", 100);
        let bad = dir.join("1796.qmdl");
        std::fs::write(&bad, b"BBBBB").unwrap();
        let mut m = std::fs::read_to_string(dir.join("PULL-MANIFEST.txt")).unwrap();
        m.push_str(&format!("{}  1796.qmdl\n", crate::sha256::hex(b"BBBBB")));
        std::fs::write(dir.join("PULL-MANIFEST.txt"), m).unwrap();
        let mut s = std::fs::read_to_string(dir.join(".orx-pull-state")).unwrap();
        s.push_str("1796\t200\n");
        std::fs::write(dir.join(".orx-pull-state"), s).unwrap();
        std::fs::set_permissions(&bad, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::File::open(&bad).is_ok() {
            return; // running as root: the unreadable copy cannot be simulated
        }
        let Err(err) = apply_at(
            addr,
            &PurgeGate::VerifiedPull(dir.to_path_buf()),
            Duration::from_secs(2),
        ) else {
            panic!("an unreadable copy must fail the run");
        };
        assert!(err.contains("nothing was deleted"), "{err}");
        assert!(
            deleted.lock().unwrap().is_empty(),
            "deleted before the error"
        );
    }

    #[test]
    fn a_copy_removed_during_an_earlier_delete_is_not_deleted() {
        // Both copies verify up front; while 1795's DELETE is in flight the
        // operator removes 1796's copy. 1796 must then be skipped, not deleted.
        let dir = pulled_dir("vp-recheck", "1795", b"AAAAA", 100);
        let second = dir.join("1796.qmdl");
        std::fs::write(&second, b"BBBBB").unwrap();
        let mut m = std::fs::read_to_string(dir.join("PULL-MANIFEST.txt")).unwrap();
        m.push_str(&format!("{}  1796.qmdl\n", crate::sha256::hex(b"BBBBB")));
        std::fs::write(dir.join("PULL-MANIFEST.txt"), m).unwrap();
        let mut s = std::fs::read_to_string(dir.join(".orx-pull-state")).unwrap();
        s.push_str("1796\t200\n");
        std::fs::write(dir.join(".orx-pull-state"), s).unwrap();

        let manifest = r#"{"entries":[{"name":"1795","qmdl_size_bytes":100},{"name":"1796","qmdl_size_bytes":200}],"current_entry":null}"#;
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let deleted = Arc::new(Mutex::new(Vec::new()));
        let d2 = Arc::clone(&deleted);
        let victim = second.clone();
        std::thread::spawn(move || {
            while let Ok((mut s, _)) = l.accept() {
                let mut req = [0u8; 2048];
                let n = s.read(&mut req).unwrap_or(0);
                let line = String::from_utf8_lossy(&req[..n]).to_string();
                let resp = if line.starts_with("POST") {
                    let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
                    if path.ends_with("/1795") {
                        let _ = std::fs::remove_file(&victim);
                    }
                    d2.lock().unwrap().push(path);
                    "HTTP/1.1 202 Accepted\r\nContent-Length: 2\r\n\r\nok".to_string()
                } else {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{manifest}",
                        manifest.len()
                    )
                };
                let _ = s.write_all(resp.as_bytes());
            }
        });
        let out = apply_at(
            addr,
            &PurgeGate::VerifiedPull(dir.to_path_buf()),
            Duration::from_secs(2),
        )
        .unwrap();
        assert_eq!(out.deleted, 1);
        assert_eq!(out.skipped, 1);
        let paths = deleted.lock().unwrap();
        assert!(
            !paths.iter().any(|p| p.contains("1796")),
            "deleted without a local copy: {paths:?}"
        );
    }

    #[test]
    fn verified_pull_skips_on_hash_mismatch() {
        let (addr, deleted) =
            serve(r#"{"entries":[{"name":"1795","qmdl_size_bytes":100}],"current_entry":null}"#);
        let dir = pulled_dir("mm", "1795", b"AAAAA", 100);
        // Corrupt the manifest hash -> local integrity check fails -> skip.
        // (A well-formed digest that does not match; a malformed one is refused
        // outright -- see malformed_pull_metadata_is_refused_not_skipped.)
        std::fs::write(
            dir.join("PULL-MANIFEST.txt"),
            format!("{}  1795.qmdl\n", "de".repeat(32)),
        )
        .unwrap();
        let out = apply_at(
            addr,
            &PurgeGate::VerifiedPull(dir.to_path_buf()),
            Duration::from_secs(2),
        )
        .unwrap();
        assert_eq!(out.deleted, 0);
        assert_eq!(out.skipped, 1);
        assert!(deleted.lock().unwrap().is_empty());
    }

    #[test]
    fn verified_pull_skips_when_recording_changed_since_pull() {
        // Current completed size (200) differs from the pulled size (100): the
        // local copy is a stale/partial pull -> must NOT delete the larger
        // completed recording. This is the silent-data-loss guard.
        let (addr, deleted) =
            serve(r#"{"entries":[{"name":"1795","qmdl_size_bytes":200}],"current_entry":null}"#);
        let dir = pulled_dir("changed", "1795", b"AAAAA", 100);
        let out = apply_at(
            addr,
            &PurgeGate::VerifiedPull(dir.to_path_buf()),
            Duration::from_secs(2),
        )
        .unwrap();
        assert_eq!(
            out.deleted, 0,
            "a recording changed since the pull must not be deleted"
        );
        assert_eq!(out.skipped, 1);
        assert!(deleted.lock().unwrap().is_empty());
    }

    #[test]
    fn verified_pull_skips_without_pull_state() {
        // A dir with the file + manifest but no state entry (e.g. pulled while the
        // recording was still active) is not a verified completed pull -> skip.
        let (addr, _deleted) =
            serve(r#"{"entries":[{"name":"1795","qmdl_size_bytes":100}],"current_entry":null}"#);
        let dir = tmpdir("nostate");
        std::fs::write(dir.join("1795.qmdl"), b"AAAAA").unwrap();
        let hash = crate::sha256::hex(b"AAAAA");
        std::fs::write(
            dir.join("PULL-MANIFEST.txt"),
            format!("{hash}  1795.qmdl\n"),
        )
        .unwrap();
        std::fs::write(dir.join(".orx-pull-state"), "").unwrap(); // no entry for 1795
        let out = apply_at(
            addr,
            &PurgeGate::VerifiedPull(dir.to_path_buf()),
            Duration::from_secs(2),
        )
        .unwrap();
        assert_eq!(out.deleted, 0);
        assert_eq!(out.skipped, 1);
    }

    #[test]
    fn apply_errors_on_missing_pull_dir() {
        let (addr, _d) =
            serve(r#"{"entries":[{"name":"1795","qmdl_size_bytes":100}],"current_entry":null}"#);
        let missing = std::env::temp_dir().join(format!("orx-purge-nope-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&missing);
        assert!(
            apply_at(
                addr,
                &PurgeGate::VerifiedPull(missing),
                Duration::from_secs(2)
            )
            .is_err(),
            "a nonexistent --pulled dir must be a hard error, not a silent skip"
        );
    }

    #[test]
    fn apply_errors_on_missing_state_file() {
        let (addr, _d) =
            serve(r#"{"entries":[{"name":"1795","qmdl_size_bytes":100}],"current_entry":null}"#);
        let dir = tmpdir("nostatefile");
        std::fs::write(dir.join("1795.qmdl"), b"AAAAA").unwrap();
        std::fs::write(dir.join("PULL-MANIFEST.txt"), "x  1795.qmdl\n").unwrap();
        // No .orx-pull-state at all -> hard error.
        assert!(
            apply_at(
                addr,
                &PurgeGate::VerifiedPull(dir.to_path_buf()),
                Duration::from_secs(2)
            )
            .is_err()
        );
    }

    #[test]
    fn plan_fails_closed_without_entries() {
        let (addr, _) = serve("{}");
        assert!(plan(addr, Duration::from_secs(2)).is_err());
    }

    #[test]
    fn plan_fails_closed_on_absent_current_entry() {
        // The field is omitted entirely (not null) -> unexpected schema -> fail.
        let (addr, _) = serve(r#"{"entries":[]}"#);
        assert!(
            plan(addr, Duration::from_secs(2)).is_err(),
            "an absent current_entry field must fail closed"
        );
    }

    #[test]
    fn plan_fails_closed_without_size() {
        let (addr, _) = serve(r#"{"entries":[{"name":"1795"}],"current_entry":null}"#);
        assert!(
            plan(addr, Duration::from_secs(2)).is_err(),
            "an entry with no qmdl_size_bytes must fail closed"
        );
    }

    #[test]
    fn plan_fails_closed_on_malformed_current_entry() {
        let (addr, _) = serve(r#"{"entries":[],"current_entry":{"foo":1}}"#);
        assert!(
            plan(addr, Duration::from_secs(2)).is_err(),
            "current_entry with no name must fail"
        );
    }

    #[test]
    fn plan_excludes_active_even_if_in_entries() {
        let (addr, _) = serve(
            r#"{"entries":[{"name":"1795","qmdl_size_bytes":100},{"name":"1797","qmdl_size_bytes":5}],"current_entry":{"name":"1797","qmdl_size_bytes":5}}"#,
        );
        let p = plan(addr, Duration::from_secs(2)).unwrap();
        assert_eq!(
            p.completed,
            vec![("1795".to_string(), 100)],
            "active 1797 excluded from completed"
        );
    }
}
