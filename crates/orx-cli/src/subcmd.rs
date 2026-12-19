//! Small shared helpers for the v2.4.0 host-platform commands (`cells`, `gps`,
//! `map`, `bundle`, `interop`): strict flag parsing with the same rules as `orx`'s other
//! commands, RFC 3339 times without a date library, and private files.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

/// Parsed `--flag value` options and bare `--switch`es.
#[derive(Debug, Default)]
pub struct Flags {
    values: BTreeMap<String, String>,
    switches: Vec<String>,
}

impl Flags {
    pub fn value(&self, flag: &str) -> Option<&str> {
        self.values.get(flag).map(String::as_str)
    }

    pub fn has(&self, switch: &str) -> bool {
        self.switches.iter().any(|s| s == switch)
    }
}

/// Parse `args` against the allowed value flags and switches. A value must be
/// present, non-empty and not another option; a flag may appear once; anything
/// else is an error, so a typo is never silently ignored.
pub fn parse(args: &[String], value_flags: &[&str], switches: &[&str]) -> Result<Flags, String> {
    let mut flags = Flags::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if value_flags.contains(&arg.as_str()) {
            let v = it.next().ok_or_else(|| format!("{arg} needs a value"))?;
            if v.is_empty() {
                return Err(format!("{arg} value is empty"));
            }
            if v.starts_with('-') {
                return Err(format!("{arg} needs a value, got an option"));
            }
            if flags.values.insert(arg.clone(), v.clone()).is_some() {
                return Err(format!("{arg} given more than once"));
            }
        } else if switches.contains(&arg.as_str()) {
            if flags.has(arg) {
                return Err(format!("{arg} given more than once"));
            }
            flags.switches.push(arg.clone());
        } else {
            return Err(format!("unexpected argument {}", crate::subcmd::short(arg)));
        }
    }
    Ok(flags)
}

/// An argument shortened for an error message (it may be a pasted secret).
/// Any argument containing a digit is redacted (it may be an IMSI, IMEI or
/// ICCID), as `main.rs`'s `redact_arg` does; others are cut to 24 characters.
pub fn short(arg: &str) -> String {
    if arg.bytes().any(|b| b.is_ascii_digit()) {
        return format!("(redacted, {} chars)", arg.chars().count());
    }
    let mut s: String = arg.chars().take(24).collect();
    if arg.chars().count() > 24 {
        s.push_str("...");
    }
    s
}

/// Days since 1970-01-01 of a civil date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (i64::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Parse an RFC 3339 / ISO 8601 timestamp (`2026-12-13T15:00:23.325+00:00`,
/// `...Z`, fractional seconds optional) to Unix seconds. `None` for anything
/// else.
pub fn parse_time(s: &str) -> Option<i64> {
    let b = s.trim().as_bytes();
    let num = |r: std::ops::Range<usize>| -> Option<i64> {
        let part = std::str::from_utf8(b.get(r)?).ok()?;
        part.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| part.parse().ok())?
    };
    if b.len() < 19
        || b[4] != b'-'
        || b[7] != b'-'
        || !matches!(b[10], b'T' | b't' | b' ')
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, sec) = (num(11..13)?, num(14..16)?, num(17..19)?);
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let month_days = match mo {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if !(1..=month_days).contains(&d) || h > 23 || mi > 59 || sec > 60 {
        return None;
    }
    let mut i = 19;
    if b.get(i) == Some(&b'.') {
        i += 1;
        let start = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == start {
            return None; // a '.' with no digits
        }
    }
    let offset = match b.get(i) {
        Some(b'Z' | b'z') if i + 1 == b.len() => 0,
        Some(sign @ (b'+' | b'-')) if b.len() == i + 6 && b[i + 3] == b':' => {
            let oh = num(i + 1..i + 3)?;
            let om = num(i + 4..i + 6)?;
            if oh > 23 || om > 59 {
                return None;
            }
            let o = oh * 3600 + om * 60;
            if *sign == b'+' { o } else { -o }
        }
        None => 0,
        _ => return None,
    };
    let days = days_from_civil(y, mo as u32, d as u32);
    Some(days * 86_400 + h * 3600 + mi * 60 + sec - offset)
}

/// Format Unix seconds as `YYYY-MM-DDTHH:MM:SSZ`.
pub fn format_time(t: i64) -> String {
    let days = t.div_euclid(86_400);
    let secs = t.rem_euclid(86_400);
    // Inverse of days_from_civil.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        secs / 3600,
        (secs / 60) % 60,
        secs % 60
    )
}

/// Create `dir` (and parents) owner-only (0700): it holds cell identities,
/// positions or evidence.
pub fn private_dir(dir: &Path) -> Result<(), String> {
    // The database directory (the parent, `data/` or `--db`) too: created 0700
    // when missing, and never a symlink, so the private files cannot land in
    // a directory the user did not choose. An existing one keeps its mode.
    if let Some(parent) = dir.parent().filter(|p| !p.as_os_str().is_empty()) {
        if std::fs::symlink_metadata(parent).is_err() {
            let mut builder = std::fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder
                .create(parent)
                .map_err(|e| format!("create {}: {e}", parent.display()))?;
        }
        let meta = std::fs::symlink_metadata(parent)
            .map_err(|e| format!("stat {}: {e}", parent.display()))?;
        if !meta.file_type().is_dir() {
            return Err(format!(
                "{} is a symlink or not a directory; refusing to write private data through it",
                parent.display()
            ));
        }
    }
    if std::fs::symlink_metadata(dir).is_err() {
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .create(dir)
            .map_err(|e| format!("create {}: {e}", dir.display()))?;
    }
    // create_dir_all accepts a symlink to a directory; chmod and the writes
    // that follow would then land in the link's target. Refuse it.
    let meta =
        std::fs::symlink_metadata(dir).map_err(|e| format!("stat {}: {e}", dir.display()))?;
    if !meta.file_type().is_dir() {
        return Err(format!(
            "{} is a symlink or not a directory; refusing to write private data through it",
            dir.display()
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("chmod {}: {e}", dir.display()))?;
    }
    Ok(())
}

/// A name no other call in this process (or, with the pid and the clock, any
/// other process) uses.
pub fn unique_suffix() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!(
        "{}-{nanos}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

/// Write `contents` to `path` owner-only (0600), atomically: a new temporary
/// file in the same directory, then a rename. The temporary file is created
/// with `create_new` (O_CREAT|O_EXCL), so it is never an existing file or a
/// planted symlink; its name is unique, and a collision retries.
pub fn write_private(path: &Path, contents: &[u8]) -> Result<(), String> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let base = path.file_name().and_then(|n| n.to_str()).unwrap_or("out");
    for _ in 0..8 {
        let tmp = dir.join(format!(".{base}.{}.tmp", unique_suffix()));
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = match opts.open(&tmp) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("create {}: {e}", tmp.display())),
        };
        if let Err(e) = f.write_all(contents).and_then(|()| f.sync_all()) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("write {}: {e}", tmp.display()));
        }
        return std::fs::rename(&tmp, path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("rename to {}: {e}", path.display())
        });
    }
    Err(format!(
        "could not create a temporary file beside {}",
        path.display()
    ))
}

/// A new private (0700) directory under the system temporary directory, for a
/// file another program writes. `create_dir` fails if the name exists, so the
/// directory cannot be pre-planted. The caller removes it.
pub fn private_temp_dir(tag: &str) -> Result<std::path::PathBuf, String> {
    for _ in 0..8 {
        let d = std::env::temp_dir().join(format!("orx-{tag}-{}", unique_suffix()));
        // Created 0700 in one step: no window with the umask's mode.
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&d) {
            Ok(()) => return Ok(d),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("create {}: {e}", d.display())),
        }
    }
    Err("could not create a private temporary directory".to_string())
}

/// `p` without its trailing `/`s, compared as bytes so a non-UTF-8 path is kept
/// intact (a lossy conversion would name a different file). `lstat` of `link/`
/// follows the link, so callers that must see a symlink itself use this form.
/// A path of slashes only becomes empty.
pub fn without_trailing_slashes(p: &Path) -> std::path::PathBuf {
    use std::os::unix::ffi::OsStrExt;
    let mut b = p.as_os_str().as_bytes();
    while let Some(rest) = b.strip_suffix(b"/") {
        b = rest;
    }
    std::path::PathBuf::from(std::ffi::OsStr::from_bytes(b))
}

/// Great-circle distance in kilometres (haversine).
pub fn distance_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let dp = (lat2 - lat1).to_radians();
    let dl = (lon2 - lon1).to_radians();
    let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    // Rounding can push `a` just past 1 for antipodal points; asin would be NaN.
    2.0 * 6371.0 * a.clamp(0.0, 1.0).sqrt().asin()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn short_never_echoes_a_digit_string() {
        assert_eq!(short("001010123456789"), "(redacted, 15 chars)");
        assert_eq!(short("--nope"), "--nope");
    }

    #[cfg(unix)]
    #[test]
    fn private_dir_refuses_a_symlink() {
        let base = std::env::temp_dir().join(format!("orx-pd-{}", unique_suffix()));
        let victim = base.join("victim");
        std::fs::create_dir_all(&victim).unwrap();
        let link = base.join("link");
        std::os::unix::fs::symlink(&victim, &link).unwrap();
        assert!(private_dir(&link).is_err());
        // A symlinked database directory is refused too (agy, PR #87).
        assert!(private_dir(&link.join("cells")).is_err());
        assert!(!victim.join("cells").exists());
        assert!(private_dir(&base.join("real")).is_ok());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn flags_are_strict() {
        let f = parse(&a(&["--db", "d", "--all"]), &["--db"], &["--all"]).unwrap();
        assert_eq!(f.value("--db"), Some("d"));
        assert!(f.has("--all"));
        for bad in [
            a(&["--db"]),
            a(&["--db", ""]),
            a(&["--db", "--all"]),
            a(&["--db", "a", "--db", "b"]),
            a(&["--all", "--all"]),
            a(&["--nope"]),
        ] {
            assert!(parse(&bad, &["--db"], &["--all"]).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn times_round_trip_and_offsets_apply() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_time("2026-12-13T15:00:23.325+00:00"),
            Some(1_797_174_023)
        );
        assert_eq!(parse_time("2026-12-13T10:00:23-05:00"), Some(1_797_174_023));
        assert_eq!(format_time(1_797_174_023), "2026-12-13T15:00:23Z");
        for t in [0i64, 951_782_400, 1_797_174_023, 4_102_444_799] {
            assert_eq!(parse_time(&format_time(t)), Some(t), "{t}");
        }
        for bad in [
            "",
            "2026-13-01T00:00:00Z",
            "2026-12-13",
            "2026-12-13T25:00:00Z",
            "x026-12-13T00:00:00Z",
            "2026-02-31T00:00:00Z",
            "2026-12-13T10-00-00Z",
            "2026-12-13T10:00:00.Z",
            "2026-12-13T10:00:00+99:99",
        ] {
            assert_eq!(parse_time(bad), None, "{bad}");
        }
    }

    #[test]
    fn trailing_slashes_are_trimmed_bytewise() {
        use std::os::unix::ffi::OsStrExt;
        let raw = std::ffi::OsStr::from_bytes(b"/x/caf\xe9//");
        let bare = without_trailing_slashes(Path::new(raw));
        assert_eq!(bare.as_os_str().as_bytes(), b"/x/caf\xe9", "non-UTF-8 kept");
        assert_eq!(without_trailing_slashes(Path::new("a/b")), Path::new("a/b"));
        assert_eq!(without_trailing_slashes(Path::new("//")), Path::new(""));
    }

    #[test]
    fn distances_are_sane() {
        // One degree of latitude is about 111 km.
        assert!((distance_km(0.0, 0.0, 1.0, 0.0) - 111.2).abs() < 0.5);
        assert!(distance_km(10.0, 20.0, 10.0, 20.0) < 1e-9);
    }
}
