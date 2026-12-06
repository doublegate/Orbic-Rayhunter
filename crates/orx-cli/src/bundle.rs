//! T-OR-092: report generation and sanitized share bundles for EFF submissions.
//!
//! `orx bundle` turns a pulled archive into a **sanitized** directory safe to
//! share: every recording's QMDL and its analysis report are run through the
//! T-OR-091 scrub (so no declared subscriber identifier survives), a
//! human-readable `SUMMARY.md` is generated from the archive index (T-OR-089),
//! and a `BUNDLE-MANIFEST.txt` hashes every file in the bundle so a recipient
//! can verify integrity.
//!
//! Scrubbing is **mandatory**: the whole purpose is sanitization, so
//! [`build_bundle`] refuses to run without at least one identifier to scrub
//! rather than silently emit an un-sanitized bundle. The analyzers never log
//! raw identifier values (a project invariant), but the reports are scrubbed
//! too as defence in depth.
//!
//! The bundle is a plain directory (dependency-free, and the deliverable EFF
//! asks for); the operator can archive it with their tool of choice.

use crate::archive::ArchiveEntry;
use std::path::Path;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct BundleOutcome {
    /// Recordings (QMDLs) sanitized into the bundle.
    pub recordings: usize,
    /// Total files written to the bundle (QMDLs + reports + summary + manifest).
    pub files: usize,
    /// Total identifier replacements made while sanitizing.
    pub replacements: usize,
    /// Total alerts across the bundled recordings (from the index).
    pub total_alerts: u32,
}

/// Render a human-readable Markdown summary of the archive: one row per
/// recording with its size, alert tally, and report/analyzer status.
pub fn summary_markdown(entries: &[ArchiveEntry], allow_ota: bool) -> String {
    let mut s = String::new();
    s.push_str("# Rayhunter capture summary\n\n");
    if allow_ota {
        s.push_str(
            "> **--allow-ota was used:** the deny-by-default ML1-only gate was BYPASSED, so this \
             bundle may carry RRC/NAS OTA frames whose identifiers byte-scrubbing cannot be \
             guaranteed to remove. Review by hand before sharing.\n\n",
        );
    } else {
        s.push_str(
            "> Passed the deny-by-default gate: every frame is an allowlisted, identifier-free ML1 \
             measurement record.\n\n",
        );
    }
    let total_alerts: u32 = entries.iter().map(|e| e.alerts.total()).sum();
    s.push_str(&format!(
        "{} recording(s), {} alert(s) total.\n\n",
        entries.len(),
        total_alerts
    ));
    s.push_str("| Recording | Source size (bytes) | Report | High | Medium | Low |\n");
    s.push_str("|---|---:|---|---:|---:|---:|\n");
    for e in entries {
        let report = if e.report_present {
            match e.report_version {
                Some(v) => format!("v{v}"),
                None => "yes".to_string(),
            }
        } else {
            "none".to_string()
        };
        s.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} |\n",
            e.name, e.qmdl_size, report, e.alerts.high, e.alerts.medium, e.alerts.low
        ));
    }
    s.push_str(
        "\n> Sizes are of the SOURCE QMDL; a scrubbed file may differ slightly (HDLC re-stuffing). \
         Sanitized with `orx scrub` (T-OR-091, best-effort): declared subscriber identifiers removed; \
         touched-frame CRCs are not recomputed.\n",
    );
    s
}

/// Build a best-effort sanitized share bundle in `out_dir` from the archive at
/// `archive_dir`, scrubbing with `identifiers` (label, digits).
///
/// The scrub is byte-matching and therefore BEST-EFFORT, not a guarantee (see
/// [`crate::scrub`]). Because cellular OTA messages can carry identifiers in
/// encodings a byte-matcher cannot see, this REFUSES by default when any
/// recording contains LTE RRC/NAS OTA log codes, unless `allow_ota` is set (the
/// caller has acknowledged the limitation). A guaranteed decoder-based sanitizer
/// is T-OR-145 (v2.4.0).
pub fn build_bundle(
    archive_dir: &Path,
    out_dir: &Path,
    identifiers: &[(String, String)],
    allow_ota: bool,
) -> Result<BundleOutcome, String> {
    if identifiers.is_empty() {
        return Err(
            "refusing to build an un-sanitized bundle: pass at least one identifier to scrub \
             (--imsi/--imei/--iccid/--tmsi/--id)"
                .to_string(),
        );
    }
    let subs = crate::scrub::build_subs(identifiers)?;

    // Refuse to write into (or alongside) the source archive BEFORE creating
    // anything: writing there could overwrite the originals with scrubbed copies
    // and let the manifest scan pick up un-scrubbed source files. canonical_ish
    // collapses `..`/symlinks (so `other/../arch/sub` is caught) and works for a
    // not-yet-created out_dir.
    let arch = crate::scrub::canonical_ish(archive_dir);
    let out = crate::scrub::canonical_ish(out_dir);
    if out == arch || out.starts_with(&arch) || arch.starts_with(&out) {
        return Err(format!(
            "refusing to bundle: --out ({}) must be a separate directory from the source archive \
             ({}), not the archive itself or nested with it",
            out.display(),
            arch.display()
        ));
    }

    // Index the SOURCE archive for the summary (names, sizes, alerts).
    let entries = crate::archive::build_index(archive_dir)?;
    if entries.is_empty() {
        return Err(format!(
            "no .qmdl recordings in {} (wrong --dir?)",
            archive_dir.display()
        ));
    }

    // A recording NAME that contains a declared identifier would leak it into the
    // bundled filename and BUNDLE-MANIFEST.txt (which are not scrubbed) -- refuse.
    // A filename carries an identifier as TEXT, so check against the text needles
    // (decimal + hex forms), case-insensitively, as the report re-scan does.
    // Only needles >= MIN_DIGITS: a 4-5 char form (e.g. "2026") would false-match
    // a year/count in a legitimate recording name.
    let name_needles: Vec<_> = crate::scrub::report_text_subs(identifiers)?
        .into_iter()
        .filter(|s| s.needle.len() >= crate::scrub::MIN_DIGITS)
        .collect();
    for e in &entries {
        let name_lower = e.name.to_ascii_lowercase();
        let name = name_lower.as_bytes();
        for s in &name_needles {
            let needle = s.needle.to_ascii_lowercase();
            if !needle.is_empty() && name.windows(needle.len()).any(|w| w == needle.as_slice()) {
                // Do NOT echo the name: it contains the identifier (privacy rule).
                // Report only its length so the operator can locate it.
                return Err(format!(
                    "refusing to bundle: a recording name ({} chars) contains a declared \
                     identifier and would leak into the bundle filename/manifest; rename it first",
                    e.name.chars().count()
                ));
            }
        }
    }

    // Deny-by-default gate: unless every frame of every recording is PROVEN
    // identifier-free (allowlisted ML1 measurement codes), refuse -- an unknown
    // or NAS/RRC OTA frame, or an unclassifiable one, fails CLOSED.
    if !allow_ota {
        let mut reasons = std::collections::BTreeSet::new();
        for e in &entries {
            let q = archive_dir.join(format!("{}.qmdl", e.name));
            let data = std::fs::read(&q).map_err(|e| format!("read {}: {e}", q.display()))?;
            for r in crate::scrub::not_identifier_free_reasons(&data) {
                reasons.insert(r);
            }
        }
        if !reasons.is_empty() {
            let r: Vec<String> = reasons.into_iter().take(8).collect();
            return Err(format!(
                "refusing to bundle: recordings contain frames not proven identifier-free ({}) \
                 whose identifiers a byte-matching scrub cannot be guaranteed to remove. A \
                 guaranteed decoder-based sanitizer is T-OR-145 (v2.4.0). To proceed anyway with a \
                 BEST-EFFORT bundle that you will review by hand before sharing, pass --allow-ota.",
                r.join(", ")
            ));
        }
    }
    let total_alerts: u32 = entries.iter().map(|e| e.alerts.total()).sum();

    // Only now, after every pre-flight refusal has had its chance, create the
    // output directory (a refusal leaves no empty dir behind) and require it empty
    // (a pre-existing file would contaminate the bundle/manifest).
    std::fs::create_dir_all(out_dir).map_err(|e| format!("create {}: {e}", out_dir.display()))?;
    if std::fs::read_dir(out_dir)
        .map_err(|e| format!("read {}: {e}", out_dir.display()))?
        .next()
        .is_some()
    {
        return Err(format!(
            "refusing to bundle: --out ({}) is not empty",
            out_dir.display()
        ));
    }

    // Everything below WRITES into out_dir. Wrap it so a mid-run failure removes
    // the partially-written bundle (no stale files, no "not empty" on retry).
    let write = || -> Result<BundleOutcome, String> {
        let mut outcome = BundleOutcome {
            total_alerts,
            ..Default::default()
        };

        // Sanitize each recording's QMDL and (if present) its report into the bundle.
        for e in &entries {
            let src_qmdl = archive_dir.join(format!("{}.qmdl", e.name));
            let data = std::fs::read(&src_qmdl)
                .map_err(|e| format!("read {}: {e}", src_qmdl.display()))?;
            // Frame-aware, re-scan-verified scrub; fails closed if anything leaks.
            let (scrubbed, reps) = crate::scrub::scrub_qmdl_checked(&data, &subs)
                .map_err(|e| format!("{}: {e}", src_qmdl.display()))?;
            outcome.replacements += reps;
            crate::pull::write_atomic(&out_dir.join(format!("{}.qmdl", e.name)), &scrubbed)?;
            outcome.recordings += 1;
            outcome.files += 1;

            let src_nd = archive_dir.join(format!("{}.ndjson", e.name));
            if src_nd.is_file() {
                let nd = std::fs::read(&src_nd)
                    .map_err(|e| format!("read {}: {e}", src_nd.display()))?;
                // Checked text scrub (decimal + hex forms); fails closed if any remain.
                let (scrubbed_nd, nd_reps) =
                    crate::scrub::scrub_report_text_checked(&nd, identifiers)
                        .map_err(|e| format!("{}: {e}", src_nd.display()))?;
                outcome.replacements += nd_reps;
                crate::pull::write_atomic(
                    &out_dir.join(format!("{}.ndjson", e.name)),
                    &scrubbed_nd,
                )?;
                outcome.files += 1;
            }
        }

        // SUMMARY.md from the index, scrubbed too (defence: a recording name could
        // contain an identifier). Fails closed if a declared identifier survives.
        let summary = summary_markdown(&entries, allow_ota);
        let (summary_scrubbed, _) =
            crate::scrub::scrub_report_text_checked(summary.as_bytes(), identifiers)?;
        crate::pull::write_atomic(&out_dir.join("SUMMARY.md"), &summary_scrubbed)?;
        outcome.files += 1;

        // BUNDLE-MANIFEST.txt: sha256 of every file now in the bundle (except the
        // manifest itself), sorted.
        let mut lines = Vec::new();
        for ent in
            std::fs::read_dir(out_dir).map_err(|e| format!("read {}: {e}", out_dir.display()))?
        {
            let path = ent.map_err(|e| format!("read dir entry: {e}"))?.path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if path.is_file() && name != "BUNDLE-MANIFEST.txt" {
                lines.push(format!("{}  {name}", crate::pull::file_sha256(&path)?));
            }
        }
        lines.sort();
        let manifest = format!(
            "# orx bundle manifest\n# {} file(s)\n{}\n",
            lines.len(),
            lines.join("\n")
        );
        crate::pull::write_atomic(&out_dir.join("BUNDLE-MANIFEST.txt"), manifest.as_bytes())?;
        outcome.files += 1;

        Ok(outcome)
    };
    match write() {
        Ok(o) => Ok(o),
        Err(e) => {
            let _ = std::fs::remove_dir_all(out_dir);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::AlertSummary;

    fn entry(name: &str, high: u32) -> ArchiveEntry {
        ArchiveEntry {
            name: name.to_string(),
            qmdl_sha256: "0".repeat(64),
            qmdl_size: 100,
            report_present: true,
            report_version: Some(3),
            analyzers: vec![("A".to_string(), 1)],
            alerts: AlertSummary {
                high,
                medium: 0,
                low: 0,
            },
        }
    }

    #[test]
    fn summary_lists_recordings_and_totals() {
        let md = summary_markdown(&[entry("a", 2), entry("b", 0)], false);
        assert!(md.contains("2 recording(s), 2 alert(s) total"));
        assert!(md.contains("deny-by-default gate"));
        assert!(md.contains("| a | 100 | v3 | 2 | 0 | 0 |"));
        assert!(md.contains("| b | 100 | v3 | 0 | 0 | 0 |"));
    }

    #[test]
    fn build_bundle_sanitizes_and_manifests() {
        let root = std::env::temp_dir().join(format!("orx-bundle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let archive = root.join("archive");
        let out = root.join("bundle");
        std::fs::create_dir_all(&archive).unwrap();

        let imsi = "310410999888777";
        std::fs::write(
            archive.join("rec1.qmdl"),
            format!("payload-{imsi}-tail").as_bytes(),
        )
        .unwrap();
        std::fs::write(
            archive.join("rec1.ndjson"),
            format!("{{\"note\":\"leak {imsi}\"}}\n"),
        )
        .unwrap();

        // allow_ota: the synthetic payload is not an allowlisted ML1 frame, so
        // the deny-by-default gate would otherwise (correctly) refuse it.
        let outcome = build_bundle(
            &archive,
            &out,
            &[("imsi".to_string(), imsi.to_string())],
            true,
        )
        .unwrap();
        assert_eq!(outcome.recordings, 1);
        // qmdl + ndjson + SUMMARY.md + BUNDLE-MANIFEST.txt
        assert_eq!(outcome.files, 4);
        assert!(outcome.replacements >= 2); // scrubbed in both qmdl and report

        // No original identifier survives in the bundled files.
        let q = std::fs::read(out.join("rec1.qmdl")).unwrap();
        assert!(!contains(&q, imsi.as_bytes()));
        let nd = std::fs::read(out.join("rec1.ndjson")).unwrap();
        assert!(!contains(&nd, imsi.as_bytes()));
        assert!(out.join("SUMMARY.md").is_file());
        let manifest = std::fs::read_to_string(out.join("BUNDLE-MANIFEST.txt")).unwrap();
        assert!(manifest.contains("rec1.qmdl"));
        assert!(manifest.contains("SUMMARY.md"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn build_bundle_refuses_without_identifiers() {
        let d = std::env::temp_dir().join(format!("orx-bundle-noid-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("a")).unwrap();
        let err = build_bundle(&d.join("a"), &d.join("b"), &[], false).unwrap_err();
        assert!(err.contains("un-sanitized"), "got: {err}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn build_bundle_refuses_on_ota_without_allow() {
        let root = std::env::temp_dir().join(format!("orx-bundle-ota-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let archive = root.join("a");
        std::fs::create_dir_all(&archive).unwrap();
        // A well-formed single-record DIAG_LOG_F carrying LTE NAS OTA log code
        // 0xB0EC, so it passes the length check and is refused for its log code.
        std::fs::write(archive.join("r.qmdl"), log_frame(0xB0EC)).unwrap();

        let ids = [("imsi".to_string(), "310410123456789".to_string())];
        // Refuses by default...
        let err = build_bundle(&archive, &root.join("b1"), &ids, false).unwrap_err();
        assert!(
            err.contains("identifier-free") && err.contains("--allow-ota"),
            "got: {err}"
        );
        // ...but proceeds with the acknowledgement.
        assert!(build_bundle(&archive, &root.join("b2"), &ids, true).is_ok());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn build_bundle_refuses_out_inside_archive() {
        let root = std::env::temp_dir().join(format!("orx-bundle-clobber-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let archive = root.join("arch");
        std::fs::create_dir_all(&archive).unwrap();
        std::fs::write(archive.join("r.qmdl"), b"x").unwrap();
        let ids = [("imsi".to_string(), "310410123456789".to_string())];
        // out == archive, and out nested in archive: both refused.
        assert!(
            build_bundle(&archive, &archive, &ids, true)
                .unwrap_err()
                .contains("separate")
        );
        let nested = archive.join("bundle");
        assert!(
            build_bundle(&archive, &nested, &ids, true)
                .unwrap_err()
                .contains("separate")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    fn contains(hay: &[u8], needle: &[u8]) -> bool {
        hay.windows(needle.len()).any(|w| w == needle)
    }

    /// A well-formed single-record DIAG_LOG_F HDLC frame carrying `code`:
    /// cmd(1) pending(1) outer_len(2)=12 inner_len(2)=12 | log_type(2)=code +
    /// timestamp(8) | crc(2), de-stuffed length 6 + 12 = 18.
    fn log_frame(code: u16) -> Vec<u8> {
        let [lo, hi] = code.to_le_bytes();
        let mut d = vec![0x10u8, 0x00, 0x0C, 0x00, 0x0C, 0x00, lo, hi];
        d.extend_from_slice(&[0u8; 8]); // timestamp (completes the 12-byte inner)
        d.extend_from_slice(&[0u8, 0u8]); // 2-byte CRC
        let mut f = crate::scrub::hdlc_stuff(&d);
        f.push(0x7E);
        f
    }

    #[test]
    fn build_bundle_allows_real_ml1_only_capture_without_allow_ota() {
        // A capture whose only frame is an allowlisted ML1 measurement log
        // (0xB17F) must bundle WITHOUT --allow-ota (the deny-by-default gate must
        // not over-refuse a well-formed, identifier-free frame).
        let root = std::env::temp_dir().join(format!("orx-bundle-ml1-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let archive = root.join("a");
        std::fs::create_dir_all(&archive).unwrap();
        std::fs::write(archive.join("r.qmdl"), log_frame(0xB17F)).unwrap();
        let ids = [("imsi".to_string(), "310410123456789".to_string())];
        let out = build_bundle(&archive, &root.join("b"), &ids, false);
        assert!(out.is_ok(), "ML1-only capture should bundle: {out:?}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
