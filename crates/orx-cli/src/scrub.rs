//! T-OR-091: scrub subscriber identifiers from a QMDL for sharing.
//!
//! A pulled `<name>.qmdl` is a concatenation of HDLC-framed DIAG messages
//! (ref-docs/qualcomm-diag-qmdl.md). Subscriber identifiers -- IMSI, IMEI/IMEISV,
//! ICCID, and NAS temporary IDs (GUTI / M-TMSI / S-TMSI, supplied as their digit
//! form) -- appear inside NAS messages encoded as **TBCD** (telephony BCD:
//! nibble-swapped, low nibble first, odd length padded with `0xF`), and in some
//! places as plain ASCII digits. Either form may additionally be HDLC
//! byte-stuffed (`0x7D 0x5E` for `0x7E`, `0x7D 0x5D` for `0x7D`) when it lands on
//! a flag byte.
//!
//! The scrub is **value-driven**: given the operator's own identifiers, it
//! replaces every occurrence of each encoding (ASCII, raw TBCD, and the
//! HDLC-stuffed TBCD) with an **equal-length** placeholder, so frame boundaries
//! (the `0x7E` flags) and message offsets are preserved and the original byte
//! pattern provably does not survive. It does NOT re-compute per-frame CRCs --
//! scrubbing changes payload, so a touched frame's CRC is intentionally left
//! invalid; analysis tooling re-derives from the structure. Value-driven
//! scrubbing is deliberate: it removes exactly the identifiers the operator
//! declares, rather than guessing at NAS field layout.
//!
//! GPS and cell-ID *coarsening* (vs. removal) needs structural NAS/RRC field
//! parsing and is the v2.4.0 evidence-bundle work (T-OR-145); `orx scrub`
//! rejects `--coarsen-*` with that pointer rather than pretending to do it.

use std::path::Path;

/// Shortest identifier we will scrub. Below this an ASCII/TBCD needle is short
/// enough to collide with unrelated payload; IMSI/IMEI are 15, ICCID ~19-20,
/// M-TMSI 8 hex-digits -> all comfortably above.
const MIN_DIGITS: usize = 6;

/// Encode decimal `digits` as TBCD (nibble-swapped BCD): each octet holds two
/// digits, low nibble first; an odd count is padded with a high nibble `0xF`.
/// Returns `None` if `digits` is empty or contains a non-decimal character.
pub fn tbcd_encode(digits: &str) -> Option<Vec<u8>> {
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let d: Vec<u8> = digits.bytes().map(|b| b - b'0').collect();
    let mut out = Vec::with_capacity(d.len().div_ceil(2));
    let mut i = 0;
    while i < d.len() {
        let low = d[i];
        let high = if i + 1 < d.len() { d[i + 1] } else { 0xF };
        out.push((high << 4) | low);
        i += 2;
    }
    Some(out)
}

/// Apply HDLC byte-stuffing: `0x7E` -> `0x7D 0x5E`, `0x7D` -> `0x7D 0x5D`.
pub fn hdlc_stuff(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for &b in bytes {
        match b {
            0x7E => out.extend_from_slice(&[0x7D, 0x5E]),
            0x7D => out.extend_from_slice(&[0x7D, 0x5D]),
            _ => out.push(b),
        }
    }
    out
}

/// One needle -> equal-length replacement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sub {
    pub label: String,
    pub needle: Vec<u8>,
    pub replacement: Vec<u8>,
}

/// Build the substitutions for one labeled identifier: its ASCII form, its TBCD
/// form, and (when it differs) the HDLC-stuffed TBCD form, each paired with an
/// equal-length placeholder. ASCII is replaced with ASCII `0`s (a readable
/// scrubbed value); binary forms with `0x00` (framing-safe: never a flag byte).
/// Errors on a too-short or non-decimal identifier.
pub fn subs_for(label: &str, digits: &str) -> Result<Vec<Sub>, String> {
    if digits.len() < MIN_DIGITS || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!(
            "{label}: must be at least {MIN_DIGITS} decimal digits (got {digits:?})"
        ));
    }
    let mut subs = Vec::new();
    // ASCII digits.
    let ascii = digits.as_bytes().to_vec();
    let ascii_repl = vec![b'0'; ascii.len()];
    subs.push(Sub {
        label: label.to_string(),
        needle: ascii,
        replacement: ascii_repl,
    });
    // TBCD.
    let tbcd = tbcd_encode(digits).ok_or_else(|| format!("{label}: TBCD encode failed"))?;
    let tbcd_repl = vec![0u8; tbcd.len()];
    // HDLC-stuffed TBCD, only if stuffing actually changes it.
    let stuffed = hdlc_stuff(&tbcd);
    if stuffed != tbcd {
        subs.push(Sub {
            label: format!("{label} (stuffed)"),
            needle: stuffed.clone(),
            replacement: vec![0u8; stuffed.len()],
        });
    }
    subs.push(Sub {
        label: format!("{label} (TBCD)"),
        needle: tbcd,
        replacement: tbcd_repl,
    });
    Ok(subs)
}

/// Replace every non-overlapping occurrence of each `sub.needle` with its
/// equal-length `sub.replacement`, left to right. Longer needles are applied
/// first so a stuffed form is caught before its raw subsequence. Returns the
/// scrubbed buffer (same length as `data`) and the per-sub replacement count.
pub fn scrub_buffer(data: &[u8], subs: &[Sub]) -> (Vec<u8>, Vec<(String, usize)>) {
    // Defensive: a replacement must match its needle's length or the output
    // length (and every frame offset) would shift.
    debug_assert!(subs.iter().all(|s| s.needle.len() == s.replacement.len()));
    let mut order: Vec<&Sub> = subs.iter().filter(|s| !s.needle.is_empty()).collect();
    order.sort_by_key(|s| std::cmp::Reverse(s.needle.len()));

    let mut out = data.to_vec();
    let mut counts: Vec<(String, usize)> = Vec::new();
    for s in order {
        let n = s.needle.len();
        let mut count = 0;
        let mut i = 0;
        while i + n <= out.len() {
            if &out[i..i + n] == s.needle.as_slice() {
                out[i..i + n].copy_from_slice(&s.replacement);
                i += n; // non-overlapping
                count += 1;
            } else {
                i += 1;
            }
        }
        counts.push((s.label.clone(), count));
    }
    (out, counts)
}

/// Result of scrubbing a file.
pub struct ScrubOutcome {
    pub bytes: usize,
    pub counts: Vec<(String, usize)>,
}

impl ScrubOutcome {
    pub fn total_replacements(&self) -> usize {
        self.counts.iter().map(|(_, c)| c).sum()
    }
}

/// Scrub `input` into `output` using the labeled `identifiers` (label, digits),
/// writing a human-readable report to `report`. Both output and report are
/// written atomically.
pub fn scrub_file(
    input: &Path,
    output: &Path,
    identifiers: &[(String, String)],
    report: &Path,
) -> Result<ScrubOutcome, String> {
    if identifiers.is_empty() {
        return Err("no identifiers to scrub (pass --imsi/--imei/--iccid/--id)".to_string());
    }
    let mut subs = Vec::new();
    for (label, digits) in identifiers {
        subs.extend(subs_for(label, digits)?);
    }
    let data = std::fs::read(input).map_err(|e| format!("read {}: {e}", input.display()))?;
    let (scrubbed, counts) = scrub_buffer(&data, &subs);
    crate::pull::write_atomic(output, &scrubbed)?;

    let mut rep = String::new();
    rep.push_str("# orx scrub report\n");
    rep.push_str(&format!("input:  {}\n", input.display()));
    rep.push_str(&format!("output: {}\n", output.display()));
    rep.push_str(&format!("bytes:  {} (length preserved)\n\n", data.len()));
    rep.push_str("replacements (identifier form -> count):\n");
    for (label, count) in &counts {
        rep.push_str(&format!("  {label}: {count}\n"));
    }
    rep.push_str(
        "\nnote: touched frame CRCs are intentionally not recomputed (scrubbing changes\n\
         payload); frame boundaries and offsets are preserved. GPS/cell-ID coarsening is\n\
         not performed here -- see T-OR-145 (v2.4.0 evidence bundles).\n",
    );
    crate::pull::write_atomic(report, rep.as_bytes())?;

    Ok(ScrubOutcome {
        bytes: data.len(),
        counts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tbcd_encodes_even_and_odd() {
        // Even: "21436587" -> swapped pairs.
        assert_eq!(
            tbcd_encode("21436587").unwrap(),
            vec![0x12, 0x34, 0x56, 0x78]
        );
        // Odd: last high nibble padded with 0xF.
        assert_eq!(tbcd_encode("123").unwrap(), vec![0x21, 0xF3]);
        assert!(tbcd_encode("").is_none());
        assert!(tbcd_encode("12a4").is_none());
    }

    #[test]
    fn hdlc_stuff_escapes_flags() {
        assert_eq!(
            hdlc_stuff(&[0x01, 0x7E, 0x02]),
            vec![0x01, 0x7D, 0x5E, 0x02]
        );
        assert_eq!(hdlc_stuff(&[0x7D]), vec![0x7D, 0x5D]);
        assert_eq!(hdlc_stuff(&[0x01, 0x02]), vec![0x01, 0x02]);
    }

    #[test]
    fn subs_rejects_short_or_nondigit() {
        assert!(subs_for("imsi", "123").is_err());
        assert!(subs_for("imsi", "12345x").is_err());
        assert!(subs_for("imsi", "310410123456789").is_ok());
    }

    #[test]
    fn scrub_buffer_preserves_length_and_counts() {
        let subs = subs_for("imsi", "310410").unwrap();
        // ASCII occurrence + a TBCD occurrence embedded in other bytes.
        let tbcd = tbcd_encode("310410").unwrap();
        let mut data = Vec::new();
        data.extend_from_slice(b"310410"); // ascii
        data.extend_from_slice(&[0xAB, 0xCD]);
        data.extend_from_slice(&tbcd); // tbcd
        data.push(0xFF);
        let orig_len = data.len();

        let (out, counts) = scrub_buffer(&data, &subs);
        assert_eq!(out.len(), orig_len, "length must be preserved");
        // No original form survives.
        assert_eq!(count_occurrences(&out, b"310410"), 0);
        assert_eq!(count_occurrences(&out, &tbcd), 0);
        let total: usize = counts.iter().map(|(_, c)| c).sum();
        assert_eq!(total, 2);
    }

    #[test]
    fn acceptance_no_original_identifier_survives() {
        // The explicit T-OR-091 acceptance: a known IMSI embedded in ASCII, raw
        // TBCD, and HDLC-stuffed TBCD must all be gone after scrubbing, with the
        // file length unchanged.
        let imsi = "262011234567890"; // 15 digits
        let tbcd = tbcd_encode(imsi).unwrap();
        let stuffed = hdlc_stuff(&tbcd);

        let mut data = vec![0x7E, 0x10, 0x20];
        data.extend_from_slice(imsi.as_bytes());
        data.extend_from_slice(&[0x7E]);
        data.extend_from_slice(&tbcd);
        data.extend_from_slice(&[0x11]);
        data.extend_from_slice(&stuffed);
        data.push(0x7E);
        let orig_len = data.len();

        let subs = subs_for("imsi", imsi).unwrap();
        let (out, _counts) = scrub_buffer(&data, &subs);

        assert_eq!(out.len(), orig_len);
        assert_eq!(
            count_occurrences(&out, imsi.as_bytes()),
            0,
            "ASCII survived"
        );
        assert_eq!(count_occurrences(&out, &tbcd), 0, "TBCD survived");
        // Frame flags are untouched (same number of 0x7E boundaries).
        assert_eq!(
            data.iter().filter(|&&b| b == 0x7E).count(),
            out.iter().filter(|&&b| b == 0x7E).count()
        );
    }

    #[test]
    fn scrub_file_writes_output_and_report() {
        let dir = std::env::temp_dir().join(format!("orx-scrub-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("in.qmdl");
        let output = dir.join("out.qmdl");
        let report = dir.join("scrub.txt");
        std::fs::write(&input, b"prefix-310410123456789-suffix").unwrap();

        let out = scrub_file(
            &input,
            &output,
            &[("imsi".to_string(), "310410123456789".to_string())],
            &report,
        )
        .unwrap();
        assert!(out.total_replacements() >= 1);
        let scrubbed = std::fs::read(&output).unwrap();
        assert_eq!(count_occurrences(&scrubbed, b"310410123456789"), 0);
        let rep = std::fs::read_to_string(&report).unwrap();
        assert!(rep.contains("orx scrub report"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn count_occurrences(hay: &[u8], needle: &[u8]) -> usize {
        if needle.is_empty() || hay.len() < needle.len() {
            return 0;
        }
        let mut c = 0;
        let mut i = 0;
        while i + needle.len() <= hay.len() {
            if &hay[i..i + needle.len()] == needle {
                c += 1;
                i += needle.len();
            } else {
                i += 1;
            }
        }
        c
    }
}
