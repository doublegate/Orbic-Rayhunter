//! `orx verify`: re-check a backup directory against its `MANIFEST.txt` by
//! re-hashing each archive, and the shared backup-gate used by write commands.
//!
//! This is the host-side counterpart to `orx backup`: it proves the archives on
//! disk still match what the manifest recorded (size + SHA-256), so a backup can
//! be trusted as a rollback before any device write. No device access, so it is
//! fully unit-tested.

use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use crate::backup::archive_name;
use crate::sha256::Sha256;

/// One parsed MANIFEST.txt row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestEntry {
    pub mountpoint: String,
    pub fstype: String,
    pub size: Option<u64>,
    pub sha256: Option<String>,
    pub state: String,
}

/// Parse a MANIFEST.txt. Tokens are read by key (`size=`, `sha256=`), so both
/// the Python (`size= entries= sha256=`) and Rust (`size= sha256=`) layouts
/// parse; the state is the last whitespace token. Comment/blank lines are
/// skipped. MANIFEST.txt is an untrusted integrity boundary for a device gate,
/// so this FAILS CLOSED: a non-comment line with fewer than 3 tokens, a middle
/// token without `=`, or a duplicate `size=`/`sha256=` key is an error, not a
/// silently-dropped or last-wins row. Two rows naming the same mountpoint, or
/// two mountpoints that map to the same archive file (`/a/b` and `/a-b`), are
/// also an error: one archive would silently stand in for both.
pub fn parse_manifest(text: &str) -> Result<Vec<ManifestEntry>, String> {
    let mut out: Vec<ManifestEntry> = Vec::new();
    let mut archives: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for (n, ln) in text.lines().enumerate() {
        // Reject control and BiDi-override characters anywhere on the line (in
        // comments too) BEFORE anything is echoed: fields are printed to the
        // operator's terminal, and an ANSI/C1 escape (e.g. U+009B CSI) or a BiDi
        // override in a tampered manifest could spoof `orx verify` output.
        if ln
            .chars()
            .any(|c| c != '\t' && (c.is_control() || crate::check::is_invisible_format(c)))
        {
            return Err(format!(
                "manifest line {}: contains a control or BiDi character",
                n + 1
            ));
        }
        let t = ln.trim();
        if t.starts_with('#') || t.is_empty() {
            continue;
        }
        let f: Vec<&str> = ln.split_whitespace().collect();
        if f.len() < 3 {
            return Err(format!(
                "manifest line {}: malformed (< 3 fields): {:?}",
                n + 1,
                snip(ln)
            ));
        }
        // Parse key=val from the MIDDLE tokens only, so a row with no trailing
        // state cannot let its `sha256=` double as the state word. Every middle
        // token must be a non-empty key=val; `size`/`sha256` must not repeat and
        // a `size=` that is not a u64 is an error (not silently dropped to None).
        let mut size: Option<u64> = None;
        let mut sha256: Option<String> = None;
        for tok in &f[2..f.len() - 1] {
            let Some((k, v)) = tok.split_once('=') else {
                return Err(format!(
                    "manifest line {}: token {:?} is not key=value",
                    n + 1,
                    snip(tok)
                ));
            };
            if k.is_empty() {
                return Err(format!(
                    "manifest line {}: token {:?} has an empty key",
                    n + 1,
                    snip(tok)
                ));
            }
            match k {
                "size" => {
                    if size.is_some() {
                        return Err(format!("manifest line {}: duplicate size= key", n + 1));
                    }
                    // Plain decimal digits only: `u64::from_str` also accepts a
                    // leading `+`, which no writer of this file ever emits.
                    let parsed = Some(v)
                        .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
                        .and_then(|v| v.parse::<u64>().ok())
                        .ok_or_else(|| {
                            format!("manifest line {}: size={:?} is not a u64", n + 1, snip(v))
                        })?;
                    size = Some(parsed);
                }
                "sha256" => {
                    if sha256.is_some() {
                        return Err(format!("manifest line {}: duplicate sha256= key", n + 1));
                    }
                    if !is_sha256_hex(v) {
                        return Err(format!(
                            "manifest line {}: sha256={:?} is not 64 hex chars",
                            n + 1,
                            snip(v)
                        ));
                    }
                    sha256 = Some(v.to_string());
                }
                _ => {} // other keys (e.g. entries=) are recorded by neither field
            }
        }
        let archive = archive_name(f[0]);
        if let Some(prev) = archives.insert(archive.clone(), f[0].to_string()) {
            return Err(format!(
                "manifest line {}: mountpoint {:?} maps to archive {:?}, already used by {:?}",
                n + 1,
                snip(f[0]),
                snip(&archive),
                snip(&prev)
            ));
        }
        out.push(ManifestEntry {
            mountpoint: f[0].to_string(),
            fstype: f[1].to_string(),
            size,
            sha256,
            state: f[f.len() - 1].to_string(),
        });
    }
    Ok(out)
}

/// A bounded excerpt of untrusted manifest text for an error message, so a
/// megabyte-long line cannot flood the terminal through a parse error.
fn snip(s: &str) -> String {
    const MAX: usize = 80;
    match s.char_indices().nth(MAX) {
        Some((i, _)) => format!("{}...", &s[..i]),
        None => s.to_string(),
    }
}

/// A SHA-256 hex digest is exactly 64 hex characters.
fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The archive filename for a mountpoint must be a single safe path component --
/// no separators, no `.`/`..` -- even though the mountpoint came from an
/// untrusted MANIFEST.txt. `archive_name` already maps `/` to `-`; this is the
/// belt-and-braces check.
fn safe_archive_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
}

/// Outcome of verifying one archive against its manifest entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Ok,
    Missing,
    /// The path exists but is a symlink or not a regular file (directory/FIFO).
    NotRegularFile,
    /// The manifest row lacks a `size=` or `sha256=` token, so there is nothing
    /// to verify against. A checksum is mandatory -- a metadata-less row must
    /// never be accepted as a verified backup.
    MissingMetadata,
    TooSmall(u64),
    SizeMismatch {
        expected: u64,
        actual: u64,
    },
    HashMismatch,
    ReadError(String),
}

impl Verdict {
    pub fn is_ok(&self) -> bool {
        matches!(self, Verdict::Ok)
    }
    pub fn describe(&self) -> String {
        match self {
            Verdict::Ok => "ok".to_string(),
            Verdict::Missing => "MISSING archive".to_string(),
            Verdict::NotRegularFile => "not a regular file (symlink/dir/fifo)".to_string(),
            Verdict::MissingMetadata => "no size=/sha256= in manifest".to_string(),
            Verdict::TooSmall(n) => format!("too small ({n} B, < 1024)"),
            Verdict::SizeMismatch { expected, actual } => {
                format!("size {actual} != manifest {expected}")
            }
            Verdict::HashMismatch => "SHA-256 mismatch".to_string(),
            Verdict::ReadError(e) => format!("read error: {e}"),
        }
    }
}

/// SHA-256 of an already-open file, returning (lowercase hex, bytes read).
/// Hashing the open handle rather than re-opening by path closes the TOCTOU
/// between a size check and the hash, and counting bytes lets the caller verify
/// the length actually read.
fn hash_reader(f: &mut std::fs::File) -> Result<(String, u64), String> {
    let mut h = Sha256::new();
    let mut buf = [0u8; 1 << 16];
    let mut total: u64 = 0;
    loop {
        match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                h.update(&buf[..n]);
                total += n as u64;
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok((crate::sha256::hex_of(h), total))
}

/// A manifest row's expected size, sha256 and archive name, checked without
/// touching the disk; the verdict when the row cannot be verified at all (no
/// valid size and sha256, or an unsafe archive name).
fn checked_metadata(entry: &ManifestEntry) -> Result<(u64, &str, String), Verdict> {
    // A checksum is mandatory: without a valid size AND a valid 64-hex sha256
    // there is nothing to verify, and an unverified archive is not a backup.
    let (Some(size), Some(want)) = (entry.size, entry.sha256.as_deref()) else {
        return Err(Verdict::MissingMetadata);
    };
    if !is_sha256_hex(want) {
        return Err(Verdict::MissingMetadata);
    }
    let name = archive_name(&entry.mountpoint);
    if !safe_archive_name(&name) {
        return Err(Verdict::ReadError(format!(
            "unsafe archive name from mountpoint {:?}",
            entry.mountpoint
        )));
    }
    Ok((size, want, name))
}

/// Verify one manifest entry's archive on disk in `dir`.
pub fn verify_entry(dir: &Path, entry: &ManifestEntry) -> Verdict {
    let (expected, want, name) = match checked_metadata(entry) {
        Ok(m) => m,
        Err(v) => return v,
    };
    let path = dir.join(format!("{name}.tar"));
    // Reject a symlink or non-regular file before opening (the backup dir is
    // untrusted); `symlink_metadata` does not follow the final symlink. Keep the
    // (dev, ino) identity to detect a swap after the check.
    let pre = match std::fs::symlink_metadata(&path) {
        Ok(m) if m.file_type().is_symlink() || !m.is_file() => return Verdict::NotRegularFile,
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Verdict::Missing,
        Err(e) => return Verdict::ReadError(e.to_string()),
    };
    let mut f = match std::fs::File::open(&path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Verdict::Missing,
        Err(e) => return Verdict::ReadError(e.to_string()),
    };
    // The OPEN handle must still be the SAME regular file: a swap between the
    // check and the open -- even to another regular file via a symlink -- changes
    // (dev, ino). Portable, no arch-specific O_NOFOLLOW.
    match f.metadata() {
        Ok(m) if m.is_file() && m.dev() == pre.dev() && m.ino() == pre.ino() => {}
        Ok(_) => return Verdict::NotRegularFile,
        Err(e) => return Verdict::ReadError(e.to_string()),
    }
    // Cheap rejections first: a wrong on-disk size fails without hashing a
    // multi-megabyte archive. The length actually read is re-checked below, so a
    // file that changes size during the hash still cannot pass.
    let on_disk = pre.len();
    if on_disk < 1024 {
        return Verdict::TooSmall(on_disk);
    }
    if expected != on_disk {
        return Verdict::SizeMismatch {
            expected,
            actual: on_disk,
        };
    }
    let (got, actual) = match hash_reader(&mut f) {
        Ok(x) => x,
        Err(e) => return Verdict::ReadError(e),
    };
    if actual < 1024 {
        return Verdict::TooSmall(actual);
    }
    if expected != actual {
        return Verdict::SizeMismatch { expected, actual };
    }
    if !got.eq_ignore_ascii_case(want) {
        // Case-insensitive: a manifest might record uppercase hex.
        return Verdict::HashMismatch;
    }
    Verdict::Ok
}

/// Verify every entry's archive, hashing each once.
pub fn verify_all(dir: &Path, entries: &[ManifestEntry]) -> Vec<Verdict> {
    entries.iter().map(|e| verify_entry(dir, e)).collect()
}

/// The single gate policy, evaluated over PRE-COMPUTED verdicts so no archive is
/// hashed twice: the manifest has exactly one rootfs `/` entry, and EVERY entry
/// is `ok`/`ok-live` and its archive verified -- a full backup, not just the
/// rootfs (PR #89 review). Both `gate` and `orx verify` use it.
pub fn gate_from_verdicts(entries: &[ManifestEntry], verdicts: &[Verdict]) -> Result<(), String> {
    if entries.len() != verdicts.len() {
        return Err("internal error: entries/verdicts length mismatch".to_string());
    }
    precheck(entries)?;
    for (e, v) in entries.iter().zip(verdicts) {
        if !matches!(v, Verdict::Ok) {
            return Err(failed(e, v));
        }
    }
    Ok(())
}

/// Every gate check that needs no hashing, in the one order both gates use:
/// exactly one rootfs `/` entry, then each row's state and its size, sha256
/// and archive name. A manifest that fails it is refused before any archive
/// is read, and a new check added here reaches both gates.
fn precheck(entries: &[ManifestEntry]) -> Result<(), String> {
    rootfs_index(entries)?;
    for e in entries {
        check_state(e)?;
        if let Err(v) = checked_metadata(e) {
            return Err(failed(e, &v));
        }
    }
    Ok(())
}

fn failed(e: &ManifestEntry, v: &Verdict) -> String {
    format!(
        "{} archive does not verify: {}",
        describe_mount(e),
        v.describe()
    )
}

/// The manifest state must be `ok` or `ok-live`. Checked on its own so `gate`
/// can refuse a failed backup before hashing any archive.
fn check_state(e: &ManifestEntry) -> Result<(), String> {
    if e.state != "ok" && e.state != "ok-live" {
        // The state comes from the backup's manifest: clip it in the error.
        return Err(format!(
            "{} state is {:?}, not ok/ok-live",
            describe_mount(e),
            crate::pull::clip(&e.state)
        ));
    }
    Ok(())
}

/// `rootfs '/'` or the mountpoint, clipped (it comes from the manifest).
fn describe_mount(e: &ManifestEntry) -> String {
    if e.mountpoint == "/" {
        "rootfs '/'".to_string()
    } else {
        format!("{:?}", crate::pull::clip(&e.mountpoint))
    }
}

/// The index of the one rootfs `/` entry, or an error for none/duplicates.
fn rootfs_index(entries: &[ManifestEntry]) -> Result<usize, String> {
    let roots: Vec<usize> = (0..entries.len())
        .filter(|&i| entries[i].mountpoint == "/")
        .collect();
    match roots.as_slice() {
        [] => Err("manifest has no rootfs '/' entry".to_string()),
        [i] => Ok(*i),
        _ => Err("manifest has multiple rootfs '/' entries (ambiguous)".to_string()),
    }
}

/// Read a MANIFEST.txt that the backup directory does not fully control: reject a
/// symlink / non-regular file and cap the size so a FIFO cannot hang the read and
/// an oversized file cannot exhaust memory.
pub fn read_manifest_text(manifest: &Path) -> Result<String, String> {
    const MAX_MANIFEST: u64 = 1 << 20; // 1 MiB is enormous for a few-line manifest
    // Pre-check rejects an obvious symlink/non-regular file; keep (dev, ino).
    let pre = match std::fs::symlink_metadata(manifest) {
        Ok(m) if m.file_type().is_symlink() || !m.is_file() => {
            return Err(format!("{} is not a regular file", manifest.display()));
        }
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!("{} not found", manifest.display()));
        }
        Err(e) => return Err(format!("cannot stat {}: {e}", manifest.display())),
    };
    // The OPEN handle must be the SAME regular file (matching dev/ino), so a
    // symlink/type swap after the pre-check cannot slip past; the read is bounded
    // so a growing or virtual file cannot exceed the cap. (A swap to a FIFO can
    // still block inside File::open -- a self-inflicted hang in one's own backup
    // directory, not an integrity bypass.)
    let f = std::fs::File::open(manifest)
        .map_err(|e| format!("cannot open {}: {e}", manifest.display()))?;
    match f.metadata() {
        Ok(m) if m.is_file() && m.dev() == pre.dev() && m.ino() == pre.ino() => {}
        Ok(_) => return Err(format!("{} is not a regular file", manifest.display())),
        Err(e) => return Err(format!("cannot stat {}: {e}", manifest.display())),
    }
    let mut buf = Vec::new();
    f.take(MAX_MANIFEST + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("cannot read {}: {e}", manifest.display()))?;
    if buf.len() as u64 > MAX_MANIFEST {
        return Err(format!(
            "{} is implausibly large (> {} B)",
            manifest.display(),
            MAX_MANIFEST
        ));
    }
    String::from_utf8(buf).map_err(|_| format!("{} is not valid UTF-8", manifest.display()))
}

/// The backup-gate for write commands: a directory holds a usable rollback only
/// if its MANIFEST.txt parses, has one rootfs `/` entry, records every entry as
/// `ok`/`ok-live`, and every archive verifies (the project rule is a verified
/// FULL backup before any device write). The Rust counterpart of
/// `orbic-ota-block.py`'s `_backup_gate`.
pub fn gate(dir: &Path) -> Result<(), String> {
    gate_with(dir, verify_entry)
}

/// `gate` with the per-archive check given (tests count the calls). Everything
/// that needs no hashing is checked for every entry first, so a bad manifest
/// row is refused without reading any archive; the archives are then verified
/// in order, stopping at the first that fails (one bad archive already makes
/// the backup unusable). `orx verify` still checks every archive, to report
/// them all.
fn gate_with(
    dir: &Path,
    mut verify: impl FnMut(&Path, &ManifestEntry) -> Verdict,
) -> Result<(), String> {
    let entries = parse_manifest(&read_manifest_text(&dir.join("MANIFEST.txt"))?)?;
    precheck(&entries)?;
    for e in &entries {
        let v = verify(dir, e);
        if !matches!(v, Verdict::Ok) {
            return Err(failed(e, &v));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const MANIFEST: &str = "\
# orx backup 192.168.1.1
# <mountpoint> <fstype> size=<bytes> sha256=<hex> <state>
/ ubifs size=4096 sha256=SHA ok
/data ubifs size=4096 entries=3 sha256=SHA ok-live";

    fn setup(dir: &Path, root_bytes: &[u8]) -> String {
        let sha = crate::sha256::hex(root_bytes);
        let text = MANIFEST.replace("SHA", &sha);
        std::fs::write(dir.join("MANIFEST.txt"), &text).unwrap();
        std::fs::write(dir.join("root.tar"), root_bytes).unwrap();
        std::fs::write(dir.join("data.tar"), root_bytes).unwrap();
        text
    }

    fn parse(text: &str) -> Vec<ManifestEntry> {
        parse_manifest(text).expect("manifest should parse")
    }

    #[test]
    fn parse_reads_both_layouts_and_middle_tokens_only() {
        let hex = "a".repeat(64);
        let e = parse(&MANIFEST.replace("SHA", &hex));
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].mountpoint, "/");
        assert_eq!(e[0].size, Some(4096));
        assert_eq!(e[0].sha256.as_deref(), Some(hex.as_str()));
        assert_eq!(e[1].state, "ok-live"); // entries= did not confuse the state
        // A row with no trailing state must NOT let sha256= double as the state.
        // (`sha256=<64 hex>` as the last token is the STATE slot, not a middle token.)
        let e2 = parse(&format!("/ ubifs size=4096 sha256={hex}"));
        assert_eq!(e2[0].state, format!("sha256={hex}"));
        assert_eq!(e2[0].sha256, None);
    }

    #[test]
    fn parse_fails_closed_on_malformed_and_duplicates() {
        let hex = "a".repeat(64);
        let hex2 = "b".repeat(64);
        let err = |t: &str| parse_manifest(t).unwrap_err();
        assert!(err("/ ubifs").contains("< 3 fields"));
        assert!(err("/ ubifs bareword=x sha256=zz ok").contains("not 64 hex")); // bad hex
        assert!(err("/ ubifs notakeyval token ok").contains("not key=value"));
        // Duplicate keys reach the duplicate branch (valid values each).
        assert!(err("/ ubifs size=1 size=2 ok").contains("duplicate size="));
        assert!(
            err(&format!("/ ubifs sha256={hex} sha256={hex2} ok")).contains("duplicate sha256=")
        );
        assert!(err("/ ubifs size=corrupt ok").contains("not a u64"));
        assert!(err("/ ubifs =val ok").contains("empty key"));
        assert!(err("/ ubifs \x1b[31m ok").contains("control or BiDi"));
    }

    #[test]
    fn parse_rejects_c1_controls_and_bidi_overrides() {
        let err = |t: &str| parse_manifest(t).unwrap_err();
        // U+009B is the single-character C1 CSI; not an ASCII control.
        assert!(err("/ ubifs \u{9b}31m ok").contains("control or BiDi"));
        // A right-to-left override reorders what the terminal shows.
        assert!(err("/ ubifs size=1 \u{202e}ko").contains("control or BiDi"));
        assert!(err("/ ubifs \u{2066}x ok").contains("control or BiDi"));
        // The shared invisible-character list also covers zero-width, soft
        // hyphen and the line separator.
        assert!(err("/ ubifs \u{200b}x ok").contains("control or BiDi"));
        assert!(err("/ ubifs \u{ad}x ok").contains("control or BiDi"));
        assert!(err("/ ubifs \u{2028}x ok").contains("control or BiDi"));
        // Comment lines are echoed nowhere, but are refused too (fail closed).
        assert!(err("# \u{1b}[2J\n/ ubifs size=1 ok").contains("line 1"));
        // A tab is ordinary field whitespace.
        assert!(parse_manifest("/\tubifs\tsize=1\tok").is_ok());
    }

    #[test]
    fn parse_size_is_plain_decimal_and_errors_are_bounded() {
        let err = |t: &str| parse_manifest(t).unwrap_err();
        assert!(err("/ ubifs size=+4096 ok").contains("not a u64"));
        assert!(err("/ ubifs size= ok").contains("not a u64"));
        assert_eq!(parse("/ ubifs size=4096 ok")[0].size, Some(4096));
        // A huge malformed line does not end up whole in the error text.
        let long = format!("/ {}", "x".repeat(1 << 20));
        let e = err(&long);
        assert!(e.len() < 200, "error is {} bytes", e.len());
        let e = err(&format!("/ ubifs {}junk ok", "y".repeat(1 << 20)));
        assert!(e.len() < 200, "error is {} bytes", e.len());
    }

    #[test]
    fn parse_rejects_duplicate_mountpoints_and_archive_collisions() {
        let err = |t: &str| parse_manifest(t).unwrap_err();
        assert!(err("/data ubifs size=1 ok\n/data ubifs size=2 ok").contains("already used"));
        // `/a/b` and `/a-b` both archive to a-b.tar.
        assert!(err("/a/b ubifs size=1 ok\n/a-b ubifs size=1 ok").contains("a-b"));
        // `/` archives to root.tar, as would `/root`.
        assert!(err("/ ubifs size=1 ok\n/root ubifs size=1 ok").contains("root"));
        assert_eq!(parse("/ ubifs size=1 ok\n/data ubifs size=1 ok").len(), 2);
    }

    #[test]
    fn gate_refuses_a_failed_state_before_reading_the_archive() {
        let d = TempDir::new();
        let sha = "a".repeat(64);
        std::fs::write(
            d.path().join("MANIFEST.txt"),
            format!("/ ubifs size=4096 sha256={sha} failed\n"),
        )
        .unwrap();
        // No root.tar at all: the state error, not "MISSING archive", is reported.
        let e = gate(d.path()).unwrap_err();
        assert!(e.contains("state"), "{e}");
    }

    #[test]
    fn gate_checks_every_row_before_hashing_and_stops_at_the_first_bad_archive() {
        let d = TempDir::new();
        let sha = "a".repeat(64);
        let calls = std::cell::Cell::new(0);
        let count = |_: &Path, _: &ManifestEntry| {
            calls.set(calls.get() + 1);
            Verdict::HashMismatch
        };
        // A later row without a sha256: refused before any archive is read.
        std::fs::write(
            d.path().join("MANIFEST.txt"),
            format!("/ ubifs size=4096 sha256={sha} ok\n/data ubifs size=4096 ok-live\n"),
        )
        .unwrap();
        let e = gate_with(d.path(), count).unwrap_err();
        assert!(e.contains("/data") && e.contains("does not verify"), "{e}");
        assert_eq!(calls.get(), 0, "no archive read for a bad row");

        // Complete rows: the first failing archive ends the check.
        std::fs::write(
            d.path().join("MANIFEST.txt"),
            format!(
                "/ ubifs size=4096 sha256={sha} ok\n/data ubifs size=4096 sha256={sha} ok-live\n"
            ),
        )
        .unwrap();
        let e = gate_with(d.path(), count).unwrap_err();
        assert!(e.contains("rootfs '/'"), "{e}");
        assert_eq!(calls.get(), 1, "stopped at the first bad archive");
    }

    #[test]
    fn size_mismatch_is_reported_without_a_full_hash() {
        // The on-disk length is compared first; the verdict carries it.
        let d = TempDir::new();
        std::fs::write(d.path().join("root.tar"), [7u8; 2048]).unwrap();
        let sha = "a".repeat(64);
        assert_eq!(
            verify_entry(
                d.path(),
                &parse(&format!("/ ubifs size=4096 sha256={sha} ok"))[0]
            ),
            Verdict::SizeMismatch {
                expected: 4096,
                actual: 2048
            }
        );
    }

    #[test]
    fn read_manifest_text_fails_closed() {
        let d = TempDir::new();
        let m = d.path().join("MANIFEST.txt");
        assert!(read_manifest_text(&m).unwrap_err().contains("not found"));
        std::fs::write(&m, "/ ubifs size=1 ok\n").unwrap();
        assert_eq!(read_manifest_text(&m).unwrap(), "/ ubifs size=1 ok\n");
        // Not UTF-8.
        std::fs::write(&m, [0xffu8, 0xfe, b'\n']).unwrap();
        assert!(read_manifest_text(&m).unwrap_err().contains("UTF-8"));
        // Over the 1 MiB cap.
        std::fs::write(&m, vec![b'#'; (1 << 20) + 1]).unwrap();
        assert!(read_manifest_text(&m).unwrap_err().contains("large"));
        // A symlink, even to a valid manifest, and a directory are refused.
        let real = d.path().join("real.txt");
        std::fs::write(&real, "/ ubifs size=1 ok\n").unwrap();
        std::fs::remove_file(&m).unwrap();
        std::os::unix::fs::symlink(&real, &m).unwrap();
        assert!(
            read_manifest_text(&m)
                .unwrap_err()
                .contains("not a regular file")
        );
        std::fs::remove_file(&m).unwrap();
        std::fs::create_dir(&m).unwrap();
        assert!(
            read_manifest_text(&m)
                .unwrap_err()
                .contains("not a regular file")
        );
    }

    #[test]
    fn verify_entry_matches_and_catches_corruption() {
        let d = TempDir::new();
        let text = setup(d.path(), &[7u8; 4096]);
        let entries = parse(&text);
        assert!(verify_entry(d.path(), &entries[0]).is_ok());
        std::fs::write(d.path().join("data.tar"), [9u8; 4096]).unwrap();
        assert_eq!(verify_entry(d.path(), &entries[1]), Verdict::HashMismatch);
        std::fs::remove_file(d.path().join("root.tar")).unwrap();
        assert_eq!(verify_entry(d.path(), &entries[0]), Verdict::Missing);
    }

    #[test]
    fn verify_entry_requires_valid_metadata() {
        let d = TempDir::new();
        std::fs::write(d.path().join("root.tar"), [7u8; 4096]).unwrap();
        // A row with no sha256= at all parses but is unverifiable.
        assert_eq!(
            verify_entry(d.path(), &parse("/ ubifs size=4096 ok")[0]),
            Verdict::MissingMetadata
        );
        // A malformed sha256= is now rejected at parse time (accurate error).
        assert!(parse_manifest("/ ubifs size=4096 sha256=notvalidhex ok").is_err());
    }

    #[test]
    fn verify_entry_rejects_symlink() {
        let d = TempDir::new();
        let payload = [7u8; 4096];
        std::fs::write(d.path().join("real.bin"), payload).unwrap();
        std::os::unix::fs::symlink(d.path().join("real.bin"), d.path().join("root.tar")).unwrap();
        let sha = crate::sha256::hex(&payload);
        let e = parse(&format!("/ ubifs size=4096 sha256={sha} ok"));
        assert_eq!(verify_entry(d.path(), &e[0]), Verdict::NotRegularFile);
    }

    #[test]
    fn verify_entry_size_mismatch_uppercase_and_nonregular() {
        let d = TempDir::new();
        std::fs::write(d.path().join("root.tar"), [7u8; 4096]).unwrap();
        let sha = crate::sha256::hex(&[7u8; 4096]);
        assert_eq!(
            verify_entry(
                d.path(),
                &parse(&format!("/ ubifs size=9999 sha256={sha} ok"))[0]
            ),
            Verdict::SizeMismatch {
                expected: 9999,
                actual: 4096
            }
        );
        // Uppercase hex in the manifest still matches.
        let up = sha.to_uppercase();
        assert!(
            verify_entry(
                d.path(),
                &parse(&format!("/ ubifs size=4096 sha256={up} ok"))[0]
            )
            .is_ok()
        );
        // A directory at <name>.tar is not a regular file.
        std::fs::create_dir(d.path().join("data.tar")).unwrap();
        assert_eq!(
            verify_entry(
                d.path(),
                &parse(&format!("/data ubifs size=4096 sha256={sha} ok"))[0]
            ),
            Verdict::NotRegularFile
        );
    }

    #[test]
    fn unsafe_mountpoint_is_rejected() {
        // archive_name maps `/` to `-`, so a crafted mountpoint cannot escape the
        // dir; the guard is belt-and-braces. `/..` -> ".." -> rejected.
        assert!(!safe_archive_name(".."));
        assert!(!safe_archive_name("a/b"));
        assert!(safe_archive_name("root"));
    }

    #[test]
    fn both_gates_refuse_an_unsafe_mountpoint_before_reading_any_archive() {
        let d = TempDir::new();
        let sha = "a".repeat(64);
        // `/..` parses, but its archive name is `..`.
        let text =
            format!("/ ubifs size=4096 sha256={sha} ok\n/.. ubifs size=4096 sha256={sha} ok\n");
        std::fs::write(d.path().join("MANIFEST.txt"), &text).unwrap();
        let calls = std::cell::Cell::new(0);
        let e = gate_with(d.path(), |_: &Path, _: &ManifestEntry| {
            calls.set(calls.get() + 1);
            Verdict::Ok
        })
        .unwrap_err();
        assert!(e.contains("unsafe archive name"), "{e}");
        assert_eq!(calls.get(), 0, "no archive read for an unsafe row");
        // The shared pre-check refuses it even given verdicts that all passed.
        let entries = parse(&text);
        let passed: Vec<Verdict> = entries.iter().map(|_| Verdict::Ok).collect();
        let e = gate_from_verdicts(&entries, &passed).unwrap_err();
        assert!(e.contains("unsafe archive name"), "{e}");
    }

    #[test]
    fn gate_requires_verified_rootfs() {
        let d = TempDir::new();
        setup(d.path(), &[7u8; 4096]);
        assert!(gate(d.path()).is_ok());
        std::fs::write(d.path().join("root.tar"), [7u8; 10]).unwrap();
        assert!(gate(d.path()).is_err()); // below the 1 KiB floor
    }

    #[test]
    fn gate_requires_every_archive_not_just_the_rootfs() {
        // The project rule is a verified FULL backup (PR #89 review): a good
        // root.tar no longer carries a bad, missing or failed data archive.
        let d = TempDir::new();
        let text = setup(d.path(), &[7u8; 4096]);
        assert!(gate(d.path()).is_ok());

        // data.tar corrupted (same size, different bytes).
        std::fs::write(d.path().join("data.tar"), [8u8; 4096]).unwrap();
        let e = gate(d.path()).unwrap_err();
        assert!(e.contains("\"/data\"") && e.contains("verify"), "{e}");

        // data.tar missing.
        std::fs::remove_file(d.path().join("data.tar")).unwrap();
        assert!(gate(d.path()).unwrap_err().contains("/data"));

        // data recorded as failed: refused on state, before any hashing.
        std::fs::write(d.path().join("data.tar"), [7u8; 4096]).unwrap();
        let failed = text.replace(" ok-live", " failed");
        std::fs::write(d.path().join("MANIFEST.txt"), &failed).unwrap();
        let e = gate(d.path()).unwrap_err();
        assert!(e.contains("/data") && e.contains("state"), "{e}");

        // And the shared policy agrees with the gate.
        let entries = parse(&text);
        std::fs::write(d.path().join("data.tar"), [8u8; 4096]).unwrap();
        assert!(gate_entries(d.path(), &entries).is_err());
    }

    fn gate_entries(dir: &Path, entries: &[ManifestEntry]) -> Result<(), String> {
        let v = verify_all(dir, entries);
        gate_from_verdicts(entries, &v)
    }

    #[test]
    fn gate_rejects_missing_file_bad_state_and_duplicates() {
        let d = TempDir::new();
        // Missing MANIFEST.txt entirely.
        assert!(gate(d.path()).is_err());
        // No rootfs entry.
        let hex = "a".repeat(64);
        assert!(
            gate_entries(
                d.path(),
                &parse(&format!("/data ubifs size=4096 sha256={hex} ok"))
            )
            .is_err()
        );
        // Bad state.
        let sha = crate::sha256::hex(&[7u8; 4096]);
        std::fs::write(d.path().join("root.tar"), [7u8; 4096]).unwrap();
        assert!(
            gate_entries(
                d.path(),
                &parse(&format!("/ ubifs size=4096 sha256={sha} failed"))
            )
            .is_err()
        );
        // Duplicate rootfs rows -> ambiguous -> rejected by the parser, and by the
        // gate policy too if two '/' entries ever reach it.
        let two_roots =
            format!("/ ubifs size=4096 sha256={sha} ok\n/ rootfs size=4096 sha256={sha} ok");
        assert!(parse_manifest(&two_roots).is_err());
        let one = parse(&format!("/ ubifs size=4096 sha256={sha} ok"));
        let dup = vec![one[0].clone(), one[0].clone()];
        assert!(
            gate_entries(d.path(), &dup)
                .unwrap_err()
                .contains("multiple")
        );
    }

    /// std-only temp dir with a collision-resistant name and Drop cleanup, so a
    /// panicking assertion does not leak the directory.
    struct TempDir(std::path::PathBuf);
    static N: AtomicUsize = AtomicUsize::new(0);
    impl TempDir {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "orx-verify-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            // create_dir, not create_dir_all: a pre-existing dir of the same
            // name (a leftover from a crashed run) must fail, not be reused.
            std::fs::create_dir(&p).unwrap();
            Self(p)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
