//! `orx rescue`: a READ-ONLY diagnostic over the `:24` root shell for when the
//! daemon's `:8080` API is unresponsive (e.g. the `/data` partition filled up).
//! It reports free space on `/data` and the stored recordings (oldest first), so
//! you can see what is there and decide what to free.
//!
//! Deleting recordings is intentionally NOT done here yet. Doing it safely means
//! stopping the daemon, removing files AND reconciling the daemon's
//! `manifest.toml`, restarting the daemon, and verifying recovery -- a path that
//! must be validated on a genuinely wedged device, which this tool cannot do
//! from a read of a healthy one. Until then `orx rescue` only reports; the manual
//! recovery steps are in docs/INSTALL.md section 9. (Follow-up: T-OR-041b.)
//!
//! The `:24` shell is not reboot-persistent; re-open it first (see INSTALL.md).
//! All device output is untrusted and parsed defensively.

use crate::transport::{Shell, safe_remote};

/// Default recording store (config `qmdl_store_path`) and the partition it lives
/// on. `rescue` reads the store path from the daemon config when it can, and
/// falls back to this default.
pub const STORE_DEFAULT: &str = "/data/rayhunter/qmdl";
pub const DATA_MOUNT: &str = "/data";
const CONFIG_PATH: &str = "/data/rayhunter/config.toml";

/// One stored recording (its compressed `.qmdl.gz`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recording {
    pub name: String,
    pub bytes: u64,
}

pub struct RescuePlan {
    pub store: String,
    /// Available KiB on the data partition (always `Some`: `plan` fails closed if
    /// free space cannot be read, which also catches an unmounted `/data`).
    pub available_kb: u64,
    /// Recordings sorted OLDEST first (names are numeric unix timestamps).
    pub recordings: Vec<Recording>,
    /// Entries in the store that are not recordings (other files, directories,
    /// symlinks, unexpected names). Counted, not listed, so the operator knows
    /// the listing is not the whole directory.
    pub other_entries: usize,
}

impl RescuePlan {
    pub fn total_bytes(&self) -> u64 {
        // Saturating: sizes are parsed from untrusted device output.
        self.recordings
            .iter()
            .fold(0u64, |acc, r| acc.saturating_add(r.bytes))
    }
}

/// Discover the recording store path from the device config. Fails closed: a
/// shell error propagates, and a `qmdl_store_path` that is present but invalid
/// is an error (we never silently fall back on a bad value). The default is used
/// ONLY when the config is unreadable or has no such key.
fn store_path(shell: &mut dyn Shell) -> Result<String, String> {
    let r = shell.run(&format!("cat {CONFIG_PATH}"))?;
    if r.status != 0 {
        return validate_store(STORE_DEFAULT);
    }
    match toml_top_level_string(&r.output, "qmdl_store_path")? {
        Some(p) => validate_store(&p),
        None => validate_store(STORE_DEFAULT),
    }
}

/// The value of a top-level `key = <string>` in a TOML document. Handles the
/// forms a config file actually uses: a basic `"..."` string (with `\"` and
/// `\\` escapes), a literal `'...'` string, and a trailing `# comment`. Keys
/// inside a `[table]` are not top-level and are ignored. A present key whose
/// value is not a string this can read is an error, never a guess.
fn toml_top_level_string(doc: &str, key: &str) -> Result<Option<String>, String> {
    let mut found: Option<String> = None;
    // Multi-line constructs a line-based scan must step over: an open array
    // (`[` depth) and an open multi-line string (its closing delimiter). A line
    // inside either is neither a key nor a table header.
    let mut depth = 0usize;
    let mut ml: Option<&'static str> = None;
    for line in doc.lines() {
        if depth > 0 || ml.is_some() {
            scan_toml_value(line, &mut depth, &mut ml);
            continue;
        }
        let line = line.trim();
        if line.starts_with('[') {
            break; // first table header: no more top-level keys
        }
        if line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        if k.trim() != key {
            scan_toml_value(v, &mut depth, &mut ml);
            continue;
        }
        if found.is_some() {
            return Err(format!("{key} appears more than once in the device config"));
        }
        found = Some(parse_toml_plain_string(key, v)?);
    }
    // An array or multi-line string still open at the end of the file swallowed
    // everything after it, possibly the key: fail closed rather than fall back
    // to the default path.
    if depth > 0 || ml.is_some() {
        return Err("the device config has an unterminated array or multi-line string".into());
    }
    Ok(found)
}

/// The byte offset just past the closing delimiter of an open multi-line string
/// in `s`, or `None` when it stays open past this line. In a basic string
/// (`"""`) a backslash escapes the next character, so `\"""` does not close it;
/// a literal string (`'''`) has no escapes. TOML lets up to two quotes sit
/// right before the closing three (`"""a""""` ends in `a"`), so a run of four or
/// five quotes is consumed whole.
fn multiline_close(s: &str, delim: &str) -> Option<usize> {
    let q = if delim == "\"\"\"" { b'"' } else { b'\'' };
    let basic = q == b'"';
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if basic && b[i] == b'\\' {
            i += 2;
            continue;
        }
        if b[i] == q {
            let run = b[i..].iter().take_while(|&&c| c == q).count();
            if run >= 3 {
                return Some(i + run.min(5));
            }
            i += run;
            continue;
        }
        i += 1;
    }
    None
}

/// Track array depth and multi-line-string state across one line (or the value
/// part of a `key = value` line), skipping single-line strings and comments.
fn scan_toml_value(s: &str, depth: &mut usize, ml: &mut Option<&'static str>) {
    let mut rest = s;
    loop {
        if let Some(delim) = *ml {
            match multiline_close(rest, delim) {
                Some(end) => {
                    rest = &rest[end..];
                    *ml = None;
                }
                None => return,
            }
        }
        let Some(c) = rest.chars().next() else {
            return;
        };
        if rest.starts_with("\"\"\"") || rest.starts_with("'''") {
            *ml = Some(if c == '"' { "\"\"\"" } else { "'''" });
            rest = &rest[3..];
            continue;
        }
        rest = &rest[c.len_utf8()..];
        match c {
            '#' => return,
            '[' => *depth += 1,
            ']' => *depth = depth.saturating_sub(1),
            '\'' => match rest.find('\'') {
                Some(i) => rest = &rest[i + 1..],
                None => return,
            },
            '"' => {
                let mut it = rest.char_indices();
                let mut end = None;
                while let Some((i, ch)) = it.next() {
                    match ch {
                        '\\' => {
                            it.next();
                        }
                        '"' => {
                            end = Some(i + 1);
                            break;
                        }
                        _ => {}
                    }
                }
                match end {
                    Some(e) => rest = &rest[e..],
                    None => return,
                }
            }
            _ => {}
        }
    }
}

/// Parse the value part of `key = "plain string"` (basic or literal, no
/// escapes beyond `\"` and `\\`, only a comment after it).
fn parse_toml_plain_string(key: &str, v: &str) -> Result<String, String> {
    let v = v.trim();
    let bad = || format!("{key} in the device config is not a plain TOML string");
    let (value, rest) = if let Some(body) = v.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = body.char_indices();
        let mut end = None;
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => {
                    end = Some(i + 1);
                    break;
                }
                '\\' => match chars.next() {
                    Some((_, '"')) => out.push('"'),
                    Some((_, '\\')) => out.push('\\'),
                    _ => return Err(bad()),
                },
                c => out.push(c),
            }
        }
        let end = end.ok_or_else(bad)?;
        (out, &body[end..])
    } else if let Some(body) = v.strip_prefix('\'') {
        let end = body.find('\'').ok_or_else(bad)?;
        (body[..end].to_string(), &body[end + 1..])
    } else {
        return Err(bad());
    };
    // Only whitespace or a comment may follow the closing quote.
    let rest = rest.trim();
    if !rest.is_empty() && !rest.starts_with('#') {
        return Err(bad());
    }
    Ok(value)
}

/// A store path must be a safe absolute path with at least one component beneath
/// `/data/` and no `..` segment (fail closed). A trailing slash is trimmed.
fn validate_store(p: &str) -> Result<String, String> {
    let p = p.trim_end_matches('/');
    // Must be under /data/ with at least one component, and EVERY component must
    // be a clean name -- no empty (`//`), `.`, or `..` segment (which could
    // resolve back to the /data mount root or escape it).
    let under_data = p.strip_prefix("/data/").is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .split('/')
                .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
    });
    if safe_remote(p) && under_data {
        Ok(p.to_string())
    } else {
        Err(format!(
            "refusing unsafe qmdl_store_path {p:?} (must be a clean path with a subdirectory under /data/)"
        ))
    }
}

/// Parse a busybox `ls -l <dir>` listing (basenames, no path) into recordings. A
/// regular-file row is EXACTLY nine whitespace tokens
/// `<perms> <links> <owner> <group> <size> <mon> <day> <time> <name>`; rows with
/// a different field count (whitespace in the name, a symlink's ` -> target`), a
/// non-regular type, or a name that is not `<digits>.qmdl.gz` are counted as
/// "other entries" (returned alongside) rather than guessed at. A recording row
/// whose size is not a decimal number, a timestamp name that overflows u64, or a
/// duplicate name is an error: those are corrupt listings, not other files.
fn parse_ls(output: &str) -> Result<(Vec<Recording>, usize), String> {
    let mut out: Vec<(u64, Recording)> = Vec::new();
    let mut other = 0usize;
    let mut seen = std::collections::BTreeSet::new();
    for line in output.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.is_empty() || (fields.len() == 2 && fields[0] == "total") {
            continue; // blank line or the `total <blocks>` header
        }
        if fields.len() != 9 || !fields[0].starts_with('-') {
            other += 1; // a symlink, directory, or a name with whitespace
            continue;
        }
        // Recording names are unix timestamps; anything else is another file.
        let Some(name) = fields[8].strip_suffix(".qmdl.gz") else {
            other += 1;
            continue;
        };
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_digit()) {
            other += 1;
            continue;
        }
        let stamp = name
            .parse::<u64>()
            .map_err(|_| format!("recording name {name} is not a valid timestamp"))?;
        let size = fields[4];
        if size.is_empty() || !size.bytes().all(|b| b.is_ascii_digit()) {
            return Err(format!("recording {name} has a malformed size {size:?}"));
        }
        let bytes = size
            .parse::<u64>()
            .map_err(|_| format!("recording {name} has an out-of-range size {size:?}"))?;
        if !seen.insert(name.to_string()) {
            return Err(format!(
                "duplicate recording name in device listing: {name}"
            ));
        }
        out.push((
            stamp,
            Recording {
                name: name.to_string(),
                bytes,
            },
        ));
    }
    // Oldest first, numerically.
    out.sort_by_key(|(stamp, _)| *stamp);
    Ok((out.into_iter().map(|(_, r)| r).collect(), other))
}

/// Build the rescue plan: free space on the data partition + stored recordings.
/// Fails closed if `/data` is not mounted or the store directory is missing.
pub fn plan(shell: &mut dyn Shell) -> Result<RescuePlan, String> {
    let store = store_path(shell)?;
    // Free space. A non-zero df, or a row that is not actually for /data (e.g.
    // unmounted, so /data resolves to /), fails closed.
    let df = shell.run(&format!("df -k {DATA_MOUNT}"))?;
    if df.status != 0 {
        return Err(format!("df -k {DATA_MOUNT} failed (exit {})", df.status));
    }
    let available_kb = crate::install::parse_df_available_kb(&df.output, DATA_MOUNT)
        .ok_or_else(|| format!("could not read free space on {DATA_MOUNT} (is it mounted?)"))?;
    // The store must be a directory whose CANONICAL path (every symlink resolved;
    // the standard install makes `/data/rayhunter` a symlink to
    // `/data/rayhunter-data`) is still a clean directory under /data/. A link that
    // leads anywhere else -- `/`, another mount, `/dev` -- is refused. A missing
    // `readlink` fails the chain. The listing below uses the canonical path, so the
    // link is resolved exactly once.
    let test = shell.run(&store_check_cmd(&store))?;
    let canonical = test
        .output
        .trim()
        .strip_prefix("OK ")
        .filter(|_| test.status == 0)
        .and_then(|c| validate_store(c).ok())
        .ok_or_else(|| {
            format!("recording store {store} is missing or resolves outside /data/ (refusing)")
        })?;
    // List the directory itself (no shell glob) so an unbounded number of files
    // cannot exceed ARG_MAX; parse_ls filters for `*.qmdl.gz`. A non-zero ls
    // (I/O error, vanished dir) fails closed rather than parsing to "0 records".
    let ls = shell.run(&format!("ls -l {canonical}"))?;
    if ls.status != 0 {
        return Err(format!(
            "ls -l {canonical} failed (exit {}); not trusting an empty listing",
            ls.status
        ));
    }
    let (recordings, other_entries) = parse_ls(&ls.output)?;
    Ok(RescuePlan {
        store,
        available_kb,
        recordings,
        other_entries,
    })
}

/// The store check: the store is a directory; print `OK <canonical path>` for the
/// caller to validate (it must stay under /data/). `store` is already validated by
/// `validate_store`.
fn store_check_cmd(store: &str) -> String {
    format!("test -d {store} && c=\"$(readlink -f {store})\" && test -d \"$c\" && echo \"OK $c\"")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::CmdResult;
    use crate::transport::fake::FakeShell;

    fn ls_line(size: u64, name: &str) -> String {
        format!("-rw-r--r--    1 root     root     {size:>9} Nov 23 13:08 {name}.qmdl.gz")
    }

    #[test]
    fn parse_ls_extracts_name_and_size_oldest_first() {
        let out = format!(
            "{}\n{}\n",
            ls_line(200, "1795457329"),
            ls_line(100, "1795442375")
        );
        let (recs, other) = parse_ls(&out).unwrap();
        assert_eq!(other, 0);
        assert_eq!(recs.len(), 2);
        assert_eq!(recs[0].name, "1795442375", "oldest first");
        assert_eq!(recs[0].bytes, 100);
        assert_eq!(recs[1].name, "1795457329");
    }

    #[test]
    fn parse_ls_skips_junk_symlinks_dirs_and_nonnumeric() {
        let out = "total 1234\n\
                   lrwxrwxrwx 1 root root 20 Nov 23 13:08 a.qmdl.gz -> /other/b.qmdl.gz\n\
                   drwxr-xr-x 2 root root 4096 Nov 23 13:08 weird.qmdl.gz\n\
                   -rw-r--r-- 1 root root 123 Nov 23 13:08 copy 1795457329.qmdl.gz\n\
                   -rw-r--r-- 1 root root 123 Nov 23 13:08 notatimestamp.qmdl.gz\n";
        let (recs, other) = parse_ls(out).unwrap();
        assert!(recs.is_empty());
        // Every non-recording entry is counted (the `total` header is not).
        assert_eq!(other, 4);
    }

    #[test]
    fn parse_ls_fails_on_a_corrupt_recording_row() {
        // A recording row whose size is not a number is a corrupt listing.
        let bad = "-rw-r--r-- 1 root root 12x Nov 23 13:08 1795442375.qmdl.gz\n";
        assert!(parse_ls(bad).is_err());
        let signed = "-rw-r--r-- 1 root root +12 Nov 23 13:08 1795442375.qmdl.gz\n";
        assert!(parse_ls(signed).is_err());
        // A timestamp name that overflows u64 is not silently sorted last.
        let huge = ls_line(1, "99999999999999999999999");
        assert!(parse_ls(&huge).is_err());
    }

    #[test]
    fn toml_store_path_handles_quotes_and_comments() {
        let get = |d: &str| toml_top_level_string(d, "qmdl_store_path");
        assert_eq!(
            get("qmdl_store_path = \"/data/x\" # where captures go\n").unwrap(),
            Some("/data/x".to_string())
        );
        assert_eq!(
            get("qmdl_store_path = '/data/y'\n").unwrap(),
            Some("/data/y".to_string())
        );
        assert_eq!(get("# qmdl_store_path = \"/etc\"\n").unwrap(), None);
        // A key inside a table is not the top-level setting.
        assert_eq!(get("[other]\nqmdl_store_path = \"/etc\"\n").unwrap(), None);
        assert!(get("qmdl_store_path = /data/bare\n").is_err());
        assert!(get("qmdl_store_path = \"/data/x\" junk\n").is_err());
        assert!(get("qmdl_store_path = \"/data/unterminated\n").is_err());
        // A duplicate top-level key is refused, not first-wins.
        assert!(get("qmdl_store_path = \"/data/a\"\nqmdl_store_path = \"/etc\"\n").is_err());
        // A multi-line array is stepped over: a nested `[...]` line inside it is
        // not a table header that ends the top-level scan.
        assert_eq!(
            get("enabled_notifications = [\n  [\"x\"],\n  \"y\",\n]\nqmdl_store_path = \"/data/z\"\n")
                .unwrap(),
            Some("/data/z".into())
        );
        // A key-like line inside a multi-line string is not a key.
        assert_eq!(
            get(
                "note = \"\"\"\nqmdl_store_path = \"/etc\"\n\"\"\"\nqmdl_store_path = \"/data/w\"\n"
            )
            .unwrap(),
            Some("/data/w".into())
        );
        assert_eq!(
            get("note = '''\nqmdl_store_path = '/etc'\n'''\n").unwrap(),
            None
        );
        // Brackets inside strings and comments do not open an array.
        assert_eq!(
            get("a = \"[\" # [\nqmdl_store_path = \"/data/v\"\n").unwrap(),
            Some("/data/v".into())
        );
        // An escaped `\"""` does not close a multi-line basic string.
        assert_eq!(
            get("s = \"\"\"\n\\\"\"\"[\n\"\"\"\nqmdl_store_path = \"/data/custom\"\n").unwrap(),
            Some("/data/custom".into())
        );
        // A four- or five-quote closing run is consumed whole, so a quote in a
        // later comment does not open a string that swallows the line.
        assert_eq!(
            get("s = \"\"\"x\"\"\"\" # a\" [\nqmdl_store_path = \"/data/custom\"\n").unwrap(),
            Some("/data/custom".into())
        );
        assert_eq!(
            get("s = '''x''''' # a' [\nqmdl_store_path = \"/data/lit\"\n").unwrap(),
            Some("/data/lit".into())
        );
        // An array or multi-line string left open to EOF is an error, not None.
        assert!(get("a = [\nqmdl_store_path = \"/data/x\"\n").is_err());
        assert!(get("s = \"\"\"\nqmdl_store_path = \"/data/x\"\n").is_err());
    }

    #[test]
    fn store_check_reports_the_canonical_path() {
        // Run the exact check under a local shell against a temp tree in which an
        // intermediate component is a symlink (as /data/rayhunter is on a device).
        let root = crate::testutil::TestDir::new("rescue");
        std::fs::create_dir_all(root.join("real/qmdl")).unwrap();
        std::os::unix::fs::symlink(root.join("real"), root.join("link")).unwrap();
        let run = |p: &std::path::Path| {
            std::process::Command::new("sh")
                .arg("-c")
                .arg(store_check_cmd(&p.display().to_string()))
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_default()
        };
        // Canonicalize the temp root first so the test is not fooled by a
        // symlinked TMPDIR.
        let real = std::fs::canonicalize(root.join("real/qmdl")).unwrap();
        let want = format!("OK {}", real.display());
        assert_eq!(run(&real), want, "a plain directory reports itself");
        let via_link = std::fs::canonicalize(&root).unwrap().join("link/qmdl");
        assert_eq!(run(&via_link), want, "a symlinked path reports its target");
        assert_eq!(
            run(&root.join("missing")),
            "",
            "a missing store prints nothing"
        );
    }

    #[test]
    fn parse_ls_fails_on_duplicate_names() {
        let out = format!(
            "{}\n{}\n",
            ls_line(100, "1795442375"),
            ls_line(200, "1795442375")
        );
        assert!(parse_ls(&out).is_err(), "duplicate names must fail closed");
    }

    #[test]
    fn validate_store_rules() {
        assert!(validate_store("/data/rayhunter/qmdl").is_ok());
        assert!(
            validate_store("/data/rayhunter/qmdl/").is_ok(),
            "trailing slash trimmed"
        );
        assert!(
            validate_store("/data/").is_err(),
            "partition root, no subdir"
        );
        assert!(validate_store("/data").is_err());
        assert!(validate_store("/etc/passwd").is_err(), "not under /data/");
        assert!(validate_store("/data/../etc").is_err(), "dotdot rejected");
        assert!(
            validate_store("/data/.").is_err(),
            "dot segment -> /data root"
        );
        assert!(
            validate_store("/data/./.").is_err(),
            "dot segments rejected"
        );
        assert!(
            validate_store("/data//qmdl").is_err(),
            "empty segment rejected"
        );
    }

    fn shell_with(df_avail_kb: u64, recs: &[(u64, &str)], store_ok: bool) -> FakeShell {
        let mut sh = FakeShell::default();
        sh.responses.insert(
            "cat /data/rayhunter/config.toml".into(),
            CmdResult {
                output: "qmdl_store_path = \"/data/rayhunter/qmdl\"\n".into(),
                status: 0,
            },
        );
        sh.responses.insert(
            "df -k /data".into(),
            CmdResult {
                output: format!(
                    "Filesystem 1K-blocks Used Available Use% Mounted on\nubi0:usrfs 219904 30000 {df_avail_kb} 13% /data\n"
                ),
                status: 0,
            },
        );
        // The standard install: /data/rayhunter is a symlink to /data/rayhunter-data.
        sh.responses.insert(
            store_check_cmd("/data/rayhunter/qmdl"),
            CmdResult {
                output: if store_ok {
                    "OK /data/rayhunter-data/qmdl\n".into()
                } else {
                    String::new()
                },
                status: if store_ok { 0 } else { 1 },
            },
        );
        let ls: String = recs
            .iter()
            .map(|(s, n)| format!("{}\n", ls_line(*s, n)))
            .collect();
        sh.responses.insert(
            "ls -l /data/rayhunter-data/qmdl".into(),
            CmdResult {
                output: ls,
                status: 0,
            },
        );
        sh
    }

    #[test]
    fn plan_reports_space_and_recordings() {
        let mut sh = shell_with(187000, &[(100, "1795442375"), (200, "1795457329")], true);
        let p = plan(&mut sh).unwrap();
        assert_eq!(p.store, "/data/rayhunter/qmdl");
        assert_eq!(p.available_kb, 187000);
        assert_eq!(p.recordings.len(), 2);
        assert_eq!(p.total_bytes(), 300);
    }

    #[test]
    fn plan_refuses_a_store_that_resolves_outside_data() {
        for canon in ["/", "/dev", "/tmp/qmdl", "/data", "/data/../etc"] {
            let mut sh = shell_with(187000, &[(100, "1795442375")], true);
            sh.responses.insert(
                store_check_cmd("/data/rayhunter/qmdl"),
                CmdResult {
                    output: format!("OK {canon}\n"),
                    status: 0,
                },
            );
            let Err(e) = plan(&mut sh) else {
                panic!("{canon}: a store resolving outside /data/ was accepted");
            };
            assert!(e.contains("resolves outside /data/"), "{canon}: {e}");
        }
    }

    #[test]
    fn plan_fails_closed_when_store_missing() {
        let mut sh = shell_with(187000, &[], false);
        assert!(plan(&mut sh).is_err(), "a missing store must fail closed");
    }

    #[test]
    fn plan_fails_closed_when_data_not_mounted() {
        let mut sh = shell_with(187000, &[], true);
        // df row for `/` instead of `/data` (the unmounted case) -> None -> err.
        sh.responses.insert(
            "df -k /data".into(),
            CmdResult {
                output: "Filesystem 1K-blocks Used Available Use% Mounted on\nubi0:rootfs 67584 49000 17000 74% /\n".into(),
                status: 0,
            },
        );
        assert!(
            plan(&mut sh).is_err(),
            "an unmounted /data must fail closed"
        );
    }

    #[test]
    fn store_path_fails_closed_on_unsafe_value() {
        let mut sh = FakeShell::default();
        sh.responses.insert(
            "cat /data/rayhunter/config.toml".into(),
            CmdResult {
                output: "qmdl_store_path = \"/etc/passwd\"\n".into(),
                status: 0,
            },
        );
        assert!(store_path(&mut sh).is_err());
    }
}
