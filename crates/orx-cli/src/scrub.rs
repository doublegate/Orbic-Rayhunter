//! T-OR-091: scrub subscriber identifiers from a QMDL for sharing.
//!
//! A pulled `<name>.qmdl` is a concatenation of HDLC frames delimited by `0x7E`
//! (ref-docs/qualcomm-diag-qmdl.md). Each frame, once de-stuffed (`0x7D 0x5E` ->
//! `0x7E`, `0x7D 0x5D` -> `0x7D`), is `payload || CRC16(2)`. Subscriber
//! identifiers appear in the payload: in NAS Mobile Identity IEs
//! (IMSI/IMEI/IMEISV), encoded with the **first digit in the high nibble of
//! octet 1 and a type/odd-even flag in the low nibble**, the rest TBCD-packed;
//! and sometimes as plain ASCII digits.
//!
//! The scrub is **frame-aware**: it de-stuffs each frame, replaces every known
//! on-wire encoding of each declared identifier in the de-stuffed payload with
//! an equal-length placeholder, **blanks the CRC of any touched frame** (so the
//! retained CRC cannot be used as a brute-force side-channel on the scrubbed
//! value -- it is NOT recomputed, since a scrubbed frame is deliberately no
//! longer authentic), then re-stuffs. Afterwards it **re-scans** the output and
//! FAILS if any known encoding of a declared identifier still appears.
//!
//! Scope and honesty -- this is BEST-EFFORT, NOT a sanitization guarantee.
//! It removes the identifiers the operator DECLARES, in the byte encodings it
//! knows (ASCII, plain TBCD, NAS mobile-identity for IMSI/IMEI/IMEISV, 4-byte
//! binary for a TMSI). It is NOT a NAS/RRC decoder: cellular OTA messages pack
//! identifiers with ASN.1 UPER at arbitrary BIT offsets (and TBCD can be
//! sub-byte aligned), so a byte matcher provably cannot catch every encoding,
//! and the post-scrub re-scan only confirms the encodings it already knows. It
//! has also NOT been validated against real captures (none exist -- the test SIM
//! is inactive; see memory `project_sim_not_activated`). Because of this,
//! [`crate::bundle`] REFUSES by default when a recording carries LTE RRC/NAS OTA
//! log codes (where undetectable identifiers live). A *guaranteed*,
//! decoder-based sanitizer is T-OR-145 (v2.4.0). Always review a bundle before
//! any public submission.

use std::path::Path;

/// Shortest identifier we will scrub (below this a needle collides with
/// unrelated payload; IMSI/IMEI are 15, ICCID ~19-20).
pub(crate) const MIN_DIGITS: usize = 6;

/// Resolve a path for safe equality/prefix comparison, collapsing `..` and
/// symlinks: canonicalize it if it exists, else canonicalize its deepest
/// existing ancestor and re-append the not-yet-created tail. (`std::path::absolute`
/// does NOT collapse `..` or resolve symlinks, so `a/../b` or a symlink could
/// otherwise bypass an anti-clobber check.)
pub fn canonical_ish(path: &std::path::Path) -> std::path::PathBuf {
    use std::path::Component;
    // Make absolute first (resolves a bare relative name against cwd); absolute()
    // does not touch the filesystem and does not collapse `..`.
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    // Walk root -> leaf: collapse `.`/`..` lexically, and canonicalize each
    // existing prefix (resolving symlinks as they appear). A not-yet-created
    // component simply stays appended.
    let mut result = std::path::PathBuf::new();
    for comp in abs.components() {
        match comp {
            Component::Prefix(_) | Component::RootDir => result.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            Component::Normal(n) => {
                result.push(n);
                if let Ok(c) = std::fs::canonicalize(&result) {
                    result = c;
                }
            }
        }
    }
    result
}

/// NAS type-of-identity values (3GPP TS 24.008 10.5.1.4 / TS 24.301).
const TYPE_IMSI: u8 = 0b001;
const TYPE_IMEI: u8 = 0b010;
const TYPE_IMEISV: u8 = 0b011;
/// LTE EPS Mobile Identity IMEI (3GPP TS 24.301 9.9.3.12).
const TYPE_EPS_IMEI: u8 = 0b011;

fn digit_values(digits: &str) -> Option<Vec<u8>> {
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(digits.bytes().map(|b| b - b'0').collect())
}

/// Plain TBCD (nibble-swapped BCD): low nibble first, odd count padded `0xF`.
pub fn tbcd_encode(digits: &str) -> Option<Vec<u8>> {
    let d = digit_values(digits)?;
    Some(tbcd_pack(&d))
}

fn tbcd_pack(d: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(d.len().div_ceil(2));
    let mut i = 0;
    while i < d.len() {
        let low = d[i];
        let high = if i + 1 < d.len() { d[i + 1] } else { 0xF };
        out.push((high << 4) | low);
        i += 2;
    }
    out
}

/// NAS Mobile Identity encoding of `digits` for `type_of_identity`: octet 1 is
/// `(digit1 << 4) | (odd_even << 3) | type`, then digits\[1..\] TBCD-packed.
fn nas_mobile_identity(digits: &[u8], type_of_identity: u8) -> Vec<u8> {
    let odd_even = (digits.len() % 2) as u8; // 1 = odd number of digits
    let mut out = Vec::with_capacity(1 + digits.len() / 2);
    out.push((digits[0] << 4) | (odd_even << 3) | (type_of_identity & 0b111));
    out.extend(tbcd_pack(&digits[1..]));
    out
}

/// Apply HDLC byte-stuffing.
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

/// Reverse HDLC byte-stuffing.
fn hdlc_destuff(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x7D && i + 1 < bytes.len() {
            out.push(bytes[i + 1] ^ 0x20);
            i += 2;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

/// A needle (in a de-stuffed payload) and its equal-length replacement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sub {
    pub label: String,
    pub needle: Vec<u8>,
    pub replacement: Vec<u8>,
}

fn push_sub(subs: &mut Vec<Sub>, label: String, needle: Vec<u8>, ascii: bool) {
    if needle.is_empty() {
        return;
    }
    let replacement = if ascii {
        vec![b'0'; needle.len()]
    } else {
        vec![0u8; needle.len()]
    };
    subs.push(Sub {
        label,
        needle,
        replacement,
    });
}

/// Build the substitutions for one labeled identifier. `label` chooses the NAS
/// type: an `imsi`/`imei`/`imeisv` label adds the NAS mobile-identity encoding;
/// a `tmsi` label is matched as a 4-byte big-endian binary value; every label
/// also gets the ASCII and plain-TBCD forms. Errors on a too-short/non-decimal
/// identifier (a TMSI is accepted as decimal or hex of a 32-bit value).
pub fn subs_for(label: &str, value: &str) -> Result<Vec<Sub>, String> {
    let mut subs = Vec::new();
    let low = label.to_ascii_lowercase();

    if low == "tmsi" || low == "m-tmsi" || low == "s-tmsi" {
        // A TMSI/M-TMSI is a 32-bit value. REQUIRE a `0x` prefix: a bare-digit
        // string is ambiguous (e.g. `12345678` could be hex or decimal) and
        // guessing wrong scrubs the wrong 4 bytes and silently leaves the real
        // value un-scrubbed. Match it both big- AND little-endian (the MDM9207 is
        // little-endian, so DIAG structs store it LE).
        let hex = value
            .strip_prefix("0x")
            .or_else(|| value.strip_prefix("0X"))
            .ok_or_else(|| format!("{label}: must be a 0x-prefixed 32-bit hex value"))?;
        let n = u32::from_str_radix(hex, 16)
            .map_err(|_| format!("{label}: not a valid 32-bit hex value"))?;
        push_sub(
            &mut subs,
            format!("{label} (BE)"),
            n.to_be_bytes().to_vec(),
            false,
        );
        push_sub(
            &mut subs,
            format!("{label} (LE)"),
            n.to_le_bytes().to_vec(),
            false,
        );
        // ASCII text forms too (in case the value appears as text in the stream),
        // labeled "(ascii)" so rescan_qmdl also scans the raw stream. Each is
        // length-gated (>= MIN_DIGITS) so a short form cannot clobber unrelated
        // bytes; the binary BE/LE needles cover the real on-wire case regardless.
        for (suffix, s) in [
            ("dec", n.to_string()),
            ("hex", format!("{n:x}")),
            ("HEX", format!("{n:X}")),
            ("0xhex", format!("0x{n:x}")),
            ("hex8", format!("{n:08x}")),
            ("HEX8", format!("{n:08X}")),
            ("0xhex8", format!("0x{n:08x}")),
        ] {
            if s.len() >= MIN_DIGITS {
                push_sub(
                    &mut subs,
                    format!("{label} {suffix} (ascii)"),
                    s.into_bytes(),
                    true,
                );
            }
        }
        return Ok(subs);
    }

    if value.len() < MIN_DIGITS || !value.bytes().all(|b| b.is_ascii_digit()) {
        // Never echo the value: it may be a real subscriber identifier, which must
        // not reach stderr/logs (project privacy rule). Report only its length.
        return Err(format!(
            "{label}: must be at least {MIN_DIGITS} decimal digits (got {} chars)",
            value.chars().count()
        ));
    }
    let d = digit_values(value).ok_or_else(|| format!("{label}: non-decimal"))?;

    push_sub(
        &mut subs,
        format!("{label} (ascii)"),
        value.as_bytes().to_vec(),
        true,
    );
    push_sub(&mut subs, format!("{label} (TBCD)"), tbcd_pack(&d), false);
    // NAS Mobile Identity type-of-identity. IMEI appears BOTH as the 2G/3G
    // Mobile Identity (TS 24.008, type 0b010) and the LTE EPS Mobile Identity
    // (TS 24.301, type 0b011) -- on this LTE target the EPS form is the common
    // one, so generate both or a declared IMEI leaks.
    let nas_types: &[u8] = match low.as_str() {
        "imsi" => &[TYPE_IMSI],
        "imei" => &[TYPE_IMEI, TYPE_EPS_IMEI],
        "imeisv" => &[TYPE_IMEISV],
        _ => &[],
    };
    for (i, &t) in nas_types.iter().enumerate() {
        push_sub(
            &mut subs,
            format!("{label} (NAS{i})"),
            nas_mobile_identity(&d, t),
            false,
        );
    }
    Ok(subs)
}

fn parse_u32(s: &str) -> Option<u32> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).ok()
    } else {
        s.parse::<u32>().ok()
    }
}

/// Replace every non-overlapping occurrence of each needle (longest first) in a
/// de-stuffed payload. Returns the new payload (same length) and whether any
/// replacement was made, plus per-sub counts.
fn replace_in_payload(payload: &[u8], order: &[&Sub]) -> (Vec<u8>, bool, Vec<(String, usize)>) {
    let mut out = payload.to_vec();
    let mut touched = false;
    let mut counts = Vec::new();
    for s in order {
        let n = s.needle.len();
        let mut count = 0;
        let mut i = 0;
        while n > 0 && i + n <= out.len() {
            if &out[i..i + n] == s.needle.as_slice() {
                out[i..i + n].copy_from_slice(&s.replacement);
                i += n;
                count += 1;
                touched = true;
            } else {
                i += 1;
            }
        }
        counts.push((s.label.clone(), count));
    }
    (out, touched, counts)
}

/// Frame-aware QMDL scrub. Splits on `0x7E`, de-stuffs each frame, scrubs its
/// payload, blanks the CRC (last 2 de-stuffed bytes) of any touched frame, and
/// re-stuffs. Returns the scrubbed bytes and per-sub replacement counts.
pub fn scrub_qmdl(data: &[u8], subs: &[Sub]) -> (Vec<u8>, Vec<(String, usize)>) {
    let mut order: Vec<&Sub> = subs.iter().filter(|s| !s.needle.is_empty()).collect();
    order.sort_by_key(|s| std::cmp::Reverse(s.needle.len()));

    let mut out = Vec::with_capacity(data.len());
    let mut totals: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();

    // Iterate frames delimited by 0x7E, preserving the flags.
    let mut start = 0;
    let mut i = 0;
    let process_frame =
        |frame: &[u8],
         has_crc: bool,
         out: &mut Vec<u8>,
         totals: &mut std::collections::BTreeMap<String, usize>| {
            if frame.is_empty() {
                return;
            }
            let destuffed = hdlc_destuff(frame);
            // Only a properly 0x7E-terminated frame carries a trailing 2-byte
            // CRC; a truncated trailing fragment (no closing flag) does not, so
            // scrub it WHOLE -- otherwise an identifier in its last 2 bytes is
            // skipped and the re-scan fails the file.
            let (payload, crc) = if has_crc && destuffed.len() >= 2 {
                (
                    destuffed[..destuffed.len() - 2].to_vec(),
                    destuffed[destuffed.len() - 2..].to_vec(),
                )
            } else {
                (destuffed.clone(), Vec::new())
            };
            let (new_payload, touched, counts) = replace_in_payload(&payload, &order);
            for (label, c) in counts {
                if c > 0 {
                    *totals.entry(label).or_insert(0) += c;
                }
            }
            let mut rebuilt = new_payload;
            if crc.len() == 2 {
                // Blank the CRC of a touched frame (side-channel fix); keep the
                // original CRC on untouched frames so they stay valid/parseable.
                rebuilt.extend_from_slice(if touched { &[0u8, 0u8] } else { &crc });
            }
            out.extend_from_slice(&hdlc_stuff(&rebuilt));
        };

    while i < data.len() {
        if data[i] == 0x7E {
            process_frame(&data[start..i], true, &mut out, &mut totals);
            out.push(0x7E);
            start = i + 1;
        }
        i += 1;
    }
    if start < data.len() {
        // Trailing fragment with no closing flag: no CRC to strip.
        process_frame(&data[start..], false, &mut out, &mut totals);
    }

    let counts = totals.into_iter().collect();
    (out, counts)
}

/// Re-scan a scrubbed QMDL: de-stuff each frame ONCE, then report any `Sub`
/// whose needle still appears in a de-stuffed payload (or, for an ASCII needle,
/// the raw stream -- ASCII is never stuffed). This is the sanitization check.
fn rescan_qmdl(data: &[u8], subs: &[Sub]) -> Vec<String> {
    let destuffed: Vec<Vec<u8>> = data.split(|&b| b == 0x7E).map(hdlc_destuff).collect();
    let mut leaked = Vec::new();
    for s in subs {
        if s.needle.is_empty() {
            continue;
        }
        let in_frame = destuffed
            .iter()
            .any(|d| d.windows(s.needle.len()).any(|w| w == s.needle.as_slice()));
        let in_raw = s.label.contains("(ascii)")
            && data
                .windows(s.needle.len())
                .any(|w| w == s.needle.as_slice());
        if in_frame || in_raw {
            leaked.push(s.label.clone());
        }
    }
    leaked
}

/// Is `code` a DIAG log code PROVEN to carry no subscriber identifier? This is a
/// deny-by-default **allowlist** (only LTE ML1 serving/neighbour/connected
/// measurement, which carry RSRP/RSRQ/PCI/EARFCN -- never a subscriber ID). The
/// bundle refuses on anything NOT here, so an unknown or newly-added OTA code
/// fails CLOSED rather than silently passing (a denylist would fail open).
fn is_identifier_free_log_code(code: u16) -> bool {
    matches!(code, 0xB17F | 0xB180 | 0xB193)
}

/// Reasons a QMDL is NOT provably identifier-free (so [`crate::bundle`] must
/// refuse without `--allow-ota`): every frame that is not a `DIAG_LOG_F`
/// (`0x10`) with an allowlisted, identifier-free log code -- including OTA/NAS
/// log codes, unknown log codes, non-`0x10` command wrappers, and truncated
/// frames (all treated as potentially identifier-bearing). An empty result means
/// every frame is known safe.
pub fn not_identifier_free_reasons(data: &[u8]) -> Vec<String> {
    let mut reasons = std::collections::BTreeSet::new();
    for frame in data.split(|&b| b == 0x7E) {
        if frame.is_empty() {
            continue;
        }
        let d = hdlc_destuff(frame);
        // Only a well-formed SINGLE-record DIAG_LOG_F with an allowlisted log
        // code is "safe". Layout: cmd(1) pending(1) outer_len(2) inner_len(2) then
        // the inner log item, then a 2-byte CRC. `inner_len` COUNTS ITSELF plus
        // log_type(2) + timestamp(8) + body (so >= 12), `outer_len == inner_len`,
        // and the content after inner_len is `inner_len - 2` bytes -- making a
        // single record exactly `6 + inner_len` de-stuffed bytes. Anything else
        // (short, oversized, multi-record, outer != inner) fails closed.
        let ok_single_record = d.len() >= 8 && d[0] == 0x10 && {
            let outer = u16::from_le_bytes([d[2], d[3]]) as usize;
            let inner = u16::from_le_bytes([d[4], d[5]]) as usize;
            inner >= 12 && outer == inner && d.len() == 6 + inner
        };
        if ok_single_record {
            let code = u16::from_le_bytes([d[6], d[7]]);
            if !is_identifier_free_log_code(code) {
                reasons.insert(format!("log 0x{code:04X}"));
            }
        } else {
            reasons.insert("unclassifiable frame".to_string());
        }
    }
    reasons.into_iter().collect()
}

/// Lowercase hex of `bytes`.
fn hex_lower(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// ASCII text needles for scrubbing a report/JSON (not HDLC): for each declared
/// identifier, its decimal string, the hex of its binary encodings (TBCD/NAS, or
/// the 4-byte TMSI) in both cases, and for a TMSI its decimal and `0x`/bare hex.
/// Each is replaced by an equal-length `9` run (so the string keeps its shape).
pub fn report_text_subs(identifiers: &[(String, String)]) -> Result<Vec<Sub>, String> {
    let mut subs = Vec::new();
    let mut add = |label: String, s: String| {
        // Floor of 4: short forms (4-5 chars) are kept so the re-scan can FAIL
        // CLOSED on a short declared identifier, but they are used for
        // verification ONLY, never replacement (see scrub_report_text_checked) --
        // replacing a 4-char numeric would corrupt an unrelated year/byte count.
        if s.len() >= 4 {
            subs.push(Sub {
                label,
                needle: s.as_bytes().to_vec(),
                // '9' (not '0' or 'X'): a run of 9s is a valid JSON number (no
                // RFC 8259 leading-zero violation that strict parsers would drop)
                // and is valid inside a quoted string; it never reconstructs the
                // identifier (unless the identifier is itself all 9s, in which
                // case needle == replacement and the re-scan fails closed).
                replacement: vec![b'9'; s.len()],
            });
        }
    };
    for sub in build_subs(identifiers)? {
        // Decimal/value text already covered by its "(ascii)" byte sub; add hex
        // of every binary needle so a hex dump in the report is caught too.
        if sub.label.contains("(ascii)") {
            add(
                format!("{} text", sub.label),
                String::from_utf8_lossy(&sub.needle).into_owned(),
            );
        } else {
            let h = hex_lower(&sub.needle);
            add(format!("{} hex", sub.label), h.clone());
            add(format!("{} HEX", sub.label), h.to_uppercase());
            add(format!("{} 0xhex", sub.label), format!("0x{h}"));
        }
    }
    // A TMSI supplied as hex has no decimal "(ascii)" sub; add its decimal and
    // hex text forms explicitly so a report that prints it either way is caught.
    for (label, value) in identifiers {
        let low = label.to_ascii_lowercase();
        let is_tmsi = low == "tmsi" || low == "m-tmsi" || low == "s-tmsi";
        if is_tmsi && let Some(n) = parse_u32(value) {
            add(format!("{label} dec"), n.to_string());
            // Both minimal and zero-padded-to-8 hex (a TMSI with leading zero
            // bytes, e.g. 0x00001234, prints 8 hex digits in many reports).
            add(format!("{label} hex"), format!("{n:x}"));
            add(format!("{label} HEX"), format!("{n:X}"));
            add(format!("{label} 0xhex"), format!("0x{n:x}"));
            add(format!("{label} hex8"), format!("{n:08x}"));
            add(format!("{label} HEX8"), format!("{n:08X}"));
            add(format!("{label} 0xhex8"), format!("0x{n:08x}"));
        }
    }
    Ok(subs)
}

/// Scrub a report/JSON text buffer with [`report_text_subs`] and re-scan; errors
/// (writing nothing) if any text needle still appears.
pub fn scrub_report_text_checked(
    data: &[u8],
    identifiers: &[(String, String)],
) -> Result<(Vec<u8>, usize), String> {
    let subs = report_text_subs(identifiers)?;
    // REPLACE only with >= MIN_DIGITS needles (a 4-5 char numeric replacement
    // would clobber an unrelated year/byte count). VERIFY with ALL needles below
    // (incl. short forms), so a short declared identifier still fails closed.
    let mut order: Vec<&Sub> = subs
        .iter()
        .filter(|s| s.needle.len() >= MIN_DIGITS)
        .collect();
    order.sort_by_key(|s| std::cmp::Reverse(s.needle.len()));
    let (out, _touched, counts) = replace_in_payload(data, &order);
    // Re-scan is BROADER than the replacement list: all needles (incl. short
    // forms) and case-insensitive, so anything the replacement missed fails
    // closed (refuse) rather than leaking.
    let out_lower = out.to_ascii_lowercase();
    for s in &subs {
        if s.needle.is_empty() {
            continue;
        }
        let needle_lower = s.needle.to_ascii_lowercase();
        if out_lower
            .windows(needle_lower.len())
            .any(|w| w == needle_lower.as_slice())
        {
            return Err(format!(
                "report scrub verification failed: {} still present",
                s.label
            ));
        }
    }
    Ok((out, counts.iter().map(|(_, c)| c).sum()))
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

/// Build the substitutions for a list of labeled identifiers.
pub fn build_subs(identifiers: &[(String, String)]) -> Result<Vec<Sub>, String> {
    let mut subs = Vec::new();
    for (label, value) in identifiers {
        subs.extend(subs_for(label, value)?);
    }
    Ok(subs)
}

/// Scrub `input` (a QMDL) into `output`, writing a report. Fails if the post
/// re-scan still finds any declared identifier encoding.
pub fn scrub_file(
    input: &Path,
    output: &Path,
    identifiers: &[(String, String)],
    report: &Path,
) -> Result<ScrubOutcome, String> {
    if identifiers.is_empty() {
        return Err("no identifiers to scrub (pass --imsi/--imei/--iccid/--tmsi/--id)".to_string());
    }
    // Refuse to clobber: output/report must each differ from the input and from
    // each other. canonical_ish collapses `..`/symlinks so `sub/../in.qmdl` or a
    // symlink to the input is still caught.
    let (ai, ao, ar) = (
        canonical_ish(input),
        canonical_ish(output),
        canonical_ish(report),
    );
    if ao == ai {
        return Err("scrub: --out must differ from the input QMDL".to_string());
    }
    if ar == ai || ar == ao {
        return Err("scrub: --report must differ from the input and output".to_string());
    }
    let subs = build_subs(identifiers)?;
    let data = std::fs::read(input).map_err(|e| format!("read {}: {e}", input.display()))?;
    let (scrubbed, counts) = scrub_qmdl(&data, &subs);

    let leaked = rescan_qmdl(&scrubbed, &subs);
    if !leaked.is_empty() {
        return Err(format!(
            "scrub verification FAILED: these identifier encodings still appear after scrubbing \
             and the output was NOT written: {}",
            leaked.join(", ")
        ));
    }
    crate::pull::write_atomic(output, &scrubbed)?;

    let mut rep = String::new();
    rep.push_str("# orx scrub report\n");
    rep.push_str(&format!("input:  {}\n", input.display()));
    rep.push_str(&format!("output: {}\n", output.display()));
    rep.push_str(&format!("input bytes: {}\n\n", data.len()));
    rep.push_str("replacements (identifier encoding -> count):\n");
    for (label, count) in &counts {
        rep.push_str(&format!("  {label}: {count}\n"));
    }
    rep.push_str(
        "\nverification: re-scan found none of the declared identifier encodings in the output.\n\
         note: touched-frame CRCs are blanked (not recomputed). This scrubs the DECLARED\n\
         identifiers in known encodings (ASCII, TBCD, NAS mobile-identity, 4-byte TMSI); it is\n\
         not a full NAS decoder and is not yet validated against real captures -- review before\n\
         any public submission. GPS/cell coarsening is T-OR-145.\n",
    );
    crate::pull::write_atomic(report, rep.as_bytes())?;

    Ok(ScrubOutcome {
        bytes: data.len(),
        counts,
    })
}

/// Scrub a QMDL buffer (frame-aware) -- used by the bundle builder.
pub fn scrub_qmdl_checked(data: &[u8], subs: &[Sub]) -> Result<(Vec<u8>, usize), String> {
    let (out, counts) = scrub_qmdl(data, subs);
    let leaked = rescan_qmdl(&out, subs);
    if !leaked.is_empty() {
        return Err(format!("scrub verification failed: {}", leaked.join(", ")));
    }
    Ok((out, counts.iter().map(|(_, c)| c).sum()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_scrub_fails_closed_on_a_short_tmsi_form() {
        // A short TMSI text form (dec "9999"/hex "270f", both 4 chars) is NOT used
        // for replacement (would clobber unrelated years), but IS in the re-scan,
        // so a report containing it is REFUSED rather than leaked.
        let ids = [("tmsi".to_string(), "0x0000270f".to_string())];
        let report = b"{\"note\":\"saw 270f here\"}";
        assert!(scrub_report_text_checked(report, &ids).is_err());
        // A report without the value scrubs cleanly.
        assert!(scrub_report_text_checked(b"{\"note\":\"nothing\"}", &ids).is_ok());
    }

    #[test]
    fn tbcd_encodes_even_and_odd() {
        assert_eq!(
            tbcd_encode("21436587").unwrap(),
            vec![0x12, 0x34, 0x56, 0x78]
        );
        assert_eq!(tbcd_encode("123").unwrap(), vec![0x21, 0xF3]);
        assert!(tbcd_encode("").is_none());
        assert!(tbcd_encode("12a4").is_none());
    }

    #[test]
    fn nas_mobile_identity_matches_spec_shape() {
        // IMSI "310410..." odd length: octet1 = digit1(3)<<4 | oddeven(1)<<3 | type(001) = 0x39.
        let d = digit_values("310410123456789").unwrap();
        let nas = nas_mobile_identity(&d, TYPE_IMSI);
        assert_eq!(nas[0], 0x39);
        // remaining digits 1,0,4,1,0,1,2,3,4,5,6,7,8,9 TBCD-packed (14 digits -> 7 octets).
        assert_eq!(nas.len(), 1 + 7);
        assert_eq!(nas[1], 0x01); // low nibble=digit 1, high nibble=digit 0
    }

    #[test]
    fn hdlc_roundtrips() {
        let raw = vec![0x01, 0x7E, 0x7D, 0x02];
        assert_eq!(hdlc_destuff(&hdlc_stuff(&raw)), raw);
    }

    #[test]
    fn subs_rejects_short_or_nondigit() {
        assert!(subs_for("imsi", "123").is_err());
        assert!(subs_for("imsi", "12345x").is_err());
        assert!(subs_for("imsi", "310410123456789").is_ok());
    }

    #[test]
    fn subs_error_never_echoes_the_value() {
        // Privacy: a bad identifier (e.g. a mistyped real IMSI with a dash) must
        // not appear in the error text, which can reach stderr/logs.
        let bad = "310-4101-2345";
        let err = subs_for("imsi", bad).unwrap_err();
        assert!(!err.contains(bad), "error leaked the value: {err}");
        assert!(!err.contains("3104101"), "error leaked a digit run: {err}");
    }

    #[test]
    fn tmsi_matches_4byte_binary() {
        let subs = subs_for("tmsi", "0xdeadbeef").unwrap();
        assert!(
            subs.iter()
                .any(|s| s.needle == vec![0xDE, 0xAD, 0xBE, 0xEF])
        );
    }

    /// Build one HDLC frame: stuff(payload || crc) wrapped by a trailing 0x7E.
    fn frame(payload: &[u8], crc: [u8; 2]) -> Vec<u8> {
        let mut inner = payload.to_vec();
        inner.extend_from_slice(&crc);
        let mut f = hdlc_stuff(&inner);
        f.push(0x7E);
        f
    }

    #[test]
    fn scrub_removes_nas_imsi_and_blanks_crc() {
        let imsi = "310410123456789";
        let d = digit_values(imsi).unwrap();
        let nas = nas_mobile_identity(&d, TYPE_IMSI);
        // A frame whose payload carries the NAS-encoded IMSI, with a nonzero CRC.
        let mut payload = vec![0x10, 0x17]; // some header + Mobile Identity IEI 0x17
        payload.extend_from_slice(&nas);
        let data = frame(&payload, [0xAB, 0xCD]);

        let subs = subs_for("imsi", imsi).unwrap();
        let (out, counts) = scrub_qmdl(&data, &subs);

        // The NAS IMSI is gone from the de-stuffed payload.
        let leaked = rescan_qmdl(&out, &subs);
        assert!(leaked.is_empty(), "leaked: {leaked:?}");
        assert!(counts.iter().map(|(_, c)| c).sum::<usize>() >= 1);

        // The CRC of the touched frame was blanked to 0x0000.
        let de = hdlc_destuff(&out[..out.len() - 1]); // drop trailing flag
        assert_eq!(&de[de.len() - 2..], &[0u8, 0u8], "CRC not blanked");
    }

    #[test]
    fn scrub_leaves_untouched_frame_crc_intact() {
        // A frame with no identifier keeps its original CRC (stays parseable).
        let data = frame(&[0x01, 0x02, 0x03], [0x11, 0x22]);
        let subs = subs_for("imsi", "310410123456789").unwrap();
        let (out, _) = scrub_qmdl(&data, &subs);
        let de = hdlc_destuff(&out[..out.len() - 1]);
        assert_eq!(&de[de.len() - 2..], &[0x11, 0x22], "untouched CRC changed");
    }

    #[test]
    fn scrub_removes_ascii_and_tbcd_and_rescans_clean() {
        let imsi = "262011234567890";
        let tbcd = tbcd_encode(imsi).unwrap();
        // Two frames: one ASCII in payload, one TBCD in payload.
        let mut data = frame(imsi.as_bytes(), [0x01, 0x02]);
        data.extend(frame(&tbcd, [0x03, 0x04]));
        let subs = subs_for("imsi", imsi).unwrap();
        let (out, _) = scrub_qmdl(&data, &subs);
        assert!(rescan_qmdl(&out, &subs).is_empty());
    }

    #[test]
    fn scrub_file_happy_path_writes_output_and_report() {
        let dir = std::env::temp_dir().join(format!("orx-scrub-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("in.qmdl");
        let output = dir.join("out.qmdl");
        let report = dir.join("scrub.txt");
        let data = frame(b"prefix-310410123456789-suffix", [0x09, 0x08]);
        std::fs::write(&input, &data).unwrap();

        let out = scrub_file(
            &input,
            &output,
            &[("imsi".to_string(), "310410123456789".to_string())],
            &report,
        )
        .unwrap();
        assert!(out.total_replacements() >= 1);
        let scrubbed = std::fs::read(&output).unwrap();
        assert!(!scrubbed.windows(15).any(|w| w == b"310410123456789"));
        assert!(
            std::fs::read_to_string(&report)
                .unwrap()
                .contains("verification")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scrub_file_fails_closed_and_writes_nothing_when_rescan_leaks() {
        // An all-zero identifier has needle == replacement (all '0'), so the
        // "replacement" leaves it in place and the re-scan finds it -> the whole
        // scrub must FAIL and write neither output nor report.
        let dir = std::env::temp_dir().join(format!("orx-scrub-fc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("in.qmdl");
        let output = dir.join("out.qmdl");
        let report = dir.join("scrub.txt");
        std::fs::write(&input, frame(b"prefix-000000-suffix", [0x01, 0x02])).unwrap();

        let r = scrub_file(
            &input,
            &output,
            &[("id".to_string(), "000000".to_string())],
            &report,
        );
        assert!(r.is_err(), "expected fail-closed");
        assert!(!output.exists(), "output must not be written");
        assert!(!report.exists(), "report must not be written");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
