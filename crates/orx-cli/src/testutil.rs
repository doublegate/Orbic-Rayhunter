//! Test-only helpers.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A unique temporary directory that is removed when the guard is dropped --
/// including when the test panics -- so a test run never leaves directories
/// behind in `/tmp`. Derefs to `Path`.
///
/// Bind it to a variable: `TestDir::new("x").join("y")` drops the guard (and
/// the directory) at the end of that statement. `#[must_use]` cannot catch that
/// form (the guard is used, as a method receiver), so the
/// `no_unbound_test_dir_chains` test scans this crate's sources for it.
#[must_use = "the directory is removed as soon as the TestDir is dropped; bind it to a variable"]
pub struct TestDir(PathBuf);

impl TestDir {
    /// Create `<tmp>/orx-<label>-<pid>-<n>`, unique per call in this process.
    /// The label is one path component (no `/`, no NUL, not empty); spaces are
    /// fine. The directory is created with `create_dir`, which never reuses an
    /// existing path: an entry left by an earlier run whose PID was reused is
    /// skipped (the next `n` is tried), never deleted -- it may not be ours.
    pub fn new(label: &str) -> Self {
        assert!(
            !label.is_empty() && !label.contains(['/', '\0']),
            "TestDir label must be one non-empty path component: {label:?}"
        );
        static N: AtomicUsize = AtomicUsize::new(0);
        for _ in 0..1000 {
            let n = N.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!("orx-{label}-{}-{n}", std::process::id()));
            match std::fs::create_dir(&p) {
                Ok(()) => return TestDir(p),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("create test temp dir {}: {e}", p.display()),
            }
        }
        panic!("no free test temp dir name for label {label:?} after 1000 tries");
    }
}

impl std::ops::Deref for TestDir {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for TestDir {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        remove_tree(&self.0);
    }
}

/// Create an executable script at `path` holding `contents`, without this
/// process ever opening `path` for writing.
///
/// Writing a script with `std::fs::write` and then running it races every other
/// test thread that spawns a process. A child forked while the write descriptor
/// is open inherits it, and keeps it until the child calls `exec` (`O_CLOEXEC`
/// closes it only then). Linux refuses to execute a file that any process holds
/// open for writing (`ETXTBSY`, "Text file busy"), so the spawn fails at random:
/// `reanalyze::tests::check_bin_runs_with_config_passthrough` did so about once
/// in 300 runs. Here the contents go to a sibling file that is never executed,
/// and a child process (`install`) creates `path`. The only writable descriptor
/// on `path` belongs to that child, which has exited before this returns.
pub fn write_executable(path: &Path, contents: &str) {
    let mut src = path.as_os_str().to_owned();
    src.push(".script-src");
    let src = PathBuf::from(src);
    std::fs::write(&src, contents).expect("write the script source");
    let status = std::process::Command::new("install")
        .arg("-m")
        .arg("755")
        .arg("--")
        .arg(&src)
        .arg(path)
        .status()
        .expect("run install");
    assert!(
        status.success(),
        "install {} failed: {status}",
        path.display()
    );
    std::fs::remove_file(&src).expect("remove the script source");
}

/// Remove `p` (a directory tree, a file or a symlink). If a test left a
/// directory without owner write/exec permission (to force a write failure)
/// the first attempt fails; restore owner permissions throughout and retry.
fn remove_tree(p: &Path) {
    let Ok(meta) = std::fs::symlink_metadata(p) else {
        return;
    };
    if !meta.is_dir() {
        let _ = std::fs::remove_file(p);
        return;
    }
    if std::fs::remove_dir_all(p).is_ok() {
        return;
    }
    restore_owner_perms(p);
    let _ = std::fs::remove_dir_all(p);
}

/// Give every DIRECTORY under `dir` owner rwx so its entries can be removed.
/// Uses `symlink_metadata`, so a symlink is never followed and its target
/// (which may lie outside the test directory) is never chmod-ed.
fn restore_owner_perms(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let Ok(meta) = std::fs::symlink_metadata(dir) else {
        return;
    };
    if !meta.is_dir() {
        return;
    }
    let mode = (meta.permissions().mode() & 0o7777) | 0o700;
    let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode));
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            restore_owner_perms(&e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// Gone, checked without following a symlink (unlike `Path::exists`).
    fn gone(p: &Path) -> bool {
        std::fs::symlink_metadata(p).is_err()
    }

    #[test]
    fn test_dir_is_removed_on_drop_and_on_panic() {
        let kept;
        {
            let d = TestDir::new("testutil");
            std::fs::write(d.join("f"), b"x").unwrap();
            kept = d.to_path_buf();
            assert!(kept.is_dir());
        }
        assert!(gone(&kept), "removed on drop");
        let path = std::panic::catch_unwind(|| {
            let d = TestDir::new("testutil-panic");
            std::fs::write(d.join("f"), b"x").unwrap();
            assert!(d.is_dir());
            std::panic::panic_any(d.to_path_buf());
        })
        .unwrap_err()
        .downcast::<PathBuf>()
        .unwrap();
        assert!(gone(&path), "a non-empty dir is removed while unwinding");
    }

    #[test]
    fn test_dir_is_removed_even_when_left_read_only() {
        let kept;
        {
            let d = TestDir::new("testutil-ro");
            let sub = d.join("sub");
            std::fs::create_dir(&sub).unwrap();
            std::fs::write(sub.join("f"), b"x").unwrap();
            std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o500)).unwrap();
            kept = d.to_path_buf();
        }
        assert!(
            gone(&kept),
            "a read-only subdirectory does not leak the tree"
        );
    }

    #[test]
    fn permission_restore_never_follows_a_symlink() {
        // A read-only file OUTSIDE the guard, linked from inside a read-only
        // subdirectory of it: cleanup must remove the link and leave the target
        // (content and 0400 mode) untouched.
        let outside = TestDir::new("testutil-outside");
        let target = outside.join("target");
        std::fs::write(&target, b"keep").unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o400)).unwrap();
        let kept;
        {
            let d = TestDir::new("testutil-link");
            let sub = d.join("sub");
            std::fs::create_dir(&sub).unwrap();
            std::os::unix::fs::symlink(&target, sub.join("link")).unwrap();
            std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o500)).unwrap();
            kept = d.to_path_buf();
        }
        assert!(gone(&kept), "the tree holding the link is removed");
        assert_eq!(std::fs::read(&target).unwrap(), b"keep");
        let mode = std::fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o400, "the link target's mode is untouched");
    }

    #[test]
    fn cleanup_never_follows_a_symlink_to_a_directory() {
        // A directory OUTSIDE the guard, linked from inside it: dropping the
        // guard removes the link, never the linked directory or its contents.
        let outside = TestDir::new("testutil-outdir");
        std::fs::write(outside.join("keep"), b"k").unwrap();
        let kept;
        {
            let d = TestDir::new("testutil-dirlink");
            std::os::unix::fs::symlink(&*outside, d.join("link")).unwrap();
            kept = d.to_path_buf();
        }
        assert!(gone(&kept));
        assert_eq!(std::fs::read(outside.join("keep")).unwrap(), b"k");
    }

    #[test]
    fn an_existing_path_is_skipped_not_cleared() {
        // Pre-create the next few candidate names (as a stale earlier run with
        // this PID would have): new() must pick a free name and leave them alone.
        let probe = TestDir::new("testutil-collide");
        let next = probe
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.rsplit('-').next())
            .and_then(|n| n.parse::<usize>().ok())
            .unwrap();
        let stale: Vec<PathBuf> = (1..=50)
            .map(|k| {
                std::env::temp_dir().join(format!(
                    "orx-testutil-collide-{}-{}",
                    std::process::id(),
                    next + k
                ))
            })
            .collect();
        // Only directories THIS test created are written to and removed: a
        // candidate that already exists is someone else's and is left alone.
        let mine: Vec<&PathBuf> = stale
            .iter()
            .filter(|s| std::fs::create_dir(s).is_ok())
            .collect();
        for s in &mine {
            std::fs::write(s.join("theirs"), b"t").unwrap();
        }
        let d = TestDir::new("testutil-collide");
        assert!(!stale.contains(&d.to_path_buf()), "reused a stale path");
        for s in &mine {
            assert!(s.join("theirs").exists(), "a stale entry was cleared");
            std::fs::remove_dir_all(s).unwrap();
        }
    }

    #[test]
    #[should_panic(expected = "one non-empty path component")]
    fn test_dir_label_must_not_contain_a_separator() {
        let _d = TestDir::new("a/b");
    }

    #[test]
    #[should_panic(expected = "one non-empty path component")]
    fn test_dir_label_must_not_contain_a_nul() {
        let _d = TestDir::new("a\0b");
    }

    /// `#[must_use]` does not fire when the guard is a method receiver, so scan
    /// this crate's sources for a guard-returning call chained straight into a
    /// method (`tmpdir().join(..)`, `TestDir::new("x").join(..)`), which would
    /// delete the directory at the end of that statement.
    #[test]
    fn no_unbound_test_dir_chains() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        collect_rs(&src, &mut files);
        let mut bad = Vec::new();
        for path in files {
            // testutil.rs itself holds the detector's example strings.
            if path.file_name().is_some_and(|n| n == "testutil.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for line in unbound_chains(&strip_comments(&text)) {
                bad.push(format!("{}:{line}", path.display()));
            }
        }
        assert!(
            bad.is_empty(),
            "bind the TestDir to a variable:\n{}",
            bad.join("\n")
        );
    }

    /// Every `.rs` file under `dir`, recursively.
    fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_rs(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    /// `text` with `//` and `/* */` comments blanked (newlines kept, so line
    /// numbers survive), leaving string, raw-string and char literals intact: a
    /// `//` inside `"http://x"` is not a comment.
    fn strip_comments(text: &str) -> String {
        let b = text.as_bytes();
        let mut out = String::with_capacity(text.len());
        let mut i = 0;
        let copy = |out: &mut String, from: usize, to: usize| out.push_str(&text[from..to]);
        while i < b.len() {
            match b[i] {
                b'/' if b.get(i + 1) == Some(&b'/') => {
                    while i < b.len() && b[i] != b'\n' {
                        i += 1;
                    }
                }
                b'/' if b.get(i + 1) == Some(&b'*') => {
                    // Rust block comments nest: `/* a /* b */ c */` is one.
                    i += 2;
                    let mut depth = 1usize;
                    while i < b.len() && depth > 0 {
                        if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
                            depth += 1;
                            i += 2;
                        } else if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                            depth -= 1;
                            i += 2;
                        } else {
                            if b[i] == b'\n' {
                                out.push('\n');
                            }
                            i += 1;
                        }
                    }
                }
                b'r' | b'b' | b'c'
                    if (i == 0 || !is_ident(b[i - 1])) && raw_string_prefix(&b[i..]).is_some() =>
                {
                    // Raw string: r"..", r#".."#, and the byte/C forms br/cr.
                    let start = i;
                    let mut j = i + raw_string_prefix(&b[i..]).unwrap_or(1);
                    let mut hashes = 0;
                    while b.get(j) == Some(&b'#') {
                        hashes += 1;
                        j += 1;
                    }
                    if b.get(j) != Some(&b'"') {
                        copy(&mut out, i, i + 1);
                        i += 1;
                        continue;
                    }
                    let close = format!("\"{}", "#".repeat(hashes));
                    let end = text[j + 1..]
                        .find(&close)
                        .map_or(b.len(), |k| j + 1 + k + close.len());
                    copy(&mut out, start, end);
                    i = end;
                }
                b'"' => {
                    let start = i;
                    i += 1;
                    while i < b.len() && b[i] != b'"' {
                        i += if b[i] == b'\\' { 2 } else { 1 };
                    }
                    i = (i + 1).min(b.len());
                    copy(&mut out, start, i);
                }
                b'\'' => {
                    // A char literal ('x', '\n', '"') or a lifetime ('a).
                    let start = i;
                    let end = if b.get(i + 1) == Some(&b'\\') {
                        // `get`: a truncated `'\` or one followed by a multi-byte
                        // char must not panic on a non-char boundary.
                        text.get(i + 3..)
                            .and_then(|t| t.find('\''))
                            .map(|k| i + 3 + k + 1)
                    } else {
                        let len = text[i + 1..].chars().next().map_or(0, char::len_utf8);
                        (b.get(i + 1 + len) == Some(&b'\'')).then_some(i + 2 + len)
                    };
                    i = end.unwrap_or(i + 1);
                    copy(&mut out, start, i);
                }
                _ => {
                    let len = text[i..].chars().next().map_or(1, char::len_utf8);
                    copy(&mut out, i, i + len);
                    i += len;
                }
            }
        }
        out
    }

    fn is_ident(c: u8) -> bool {
        c.is_ascii_alphanumeric() || c == b'_'
    }

    /// Length of a raw-string prefix (`r`, `br`, `cr`) at the start of `b`
    /// when it is followed by `"` or `#`, else `None`.
    fn raw_string_prefix(b: &[u8]) -> Option<usize> {
        let n = match b {
            [b'r', ..] => 1,
            [b'b' | b'c', b'r', ..] => 2,
            _ => return None,
        };
        matches!(b.get(n), Some(b'"' | b'#')).then_some(n)
    }

    /// The 1-based line numbers (with the line text) where `code` calls a
    /// guard-returning helper and chains a method on the result -- `tmp().`,
    /// `tmpdir(..).`, `pulled_dir(..).`, `TestDir::new(..).` -- including a
    /// chain continued on the next line. A name that is only a suffix of a
    /// longer identifier (`my_tmp(`) or a definition (`fn tmp(`) is not a call.
    fn unbound_chains(code: &str) -> Vec<String> {
        let b = code.as_bytes();
        let mut hits = Vec::new();
        for name in ["TestDir::new(", "tmpdir(", "tmp(", "pulled_dir("] {
            let mut from = 0;
            while let Some(at) = code[from..].find(name) {
                let start = from + at;
                let open = start + name.len() - 1;
                from = open + 1;
                // A suffix of a longer identifier (`my_tmp(`) is another
                // function; so is a path-qualified helper (`x::tmp(`). The
                // constructor stays a match when qualified
                // (`crate::testutil::TestDir::new(..)`), since it is the same
                // guard.
                let qualified_ok = name == "TestDir::new(";
                if start > 0 && (is_ident(b[start - 1]) || (b[start - 1] == b':' && !qualified_ok))
                {
                    continue;
                }
                if code[..start].trim_end().ends_with("fn") {
                    continue;
                }
                let mut depth = 0usize;
                for (k, ch) in code[open..].char_indices() {
                    match ch {
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                let rest = code[open + k + 1..].trim_start();
                                if rest.starts_with('.') && !rest.starts_with("..") {
                                    let line_no = code[..start].matches('\n').count() + 1;
                                    let line = code.lines().nth(line_no - 1).unwrap_or("");
                                    hits.push(format!("{line_no}: {}", line.trim()));
                                }
                                break;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        hits
    }

    fn unbound_chain(code: &str) -> bool {
        !unbound_chains(&strip_comments(code)).is_empty()
    }

    #[test]
    fn unbound_chain_detector_finds_the_footgun() {
        assert!(unbound_chain(r#"let f = tmpdir().join("x");"#));
        assert!(unbound_chain(r#"let f = TestDir::new("a").join("x");"#));
        assert!(unbound_chain(
            r#"let p = pulled_dir("t", "n", b"x", 1).to_path_buf();"#
        ));
        // A chain continued on the next line.
        assert!(unbound_chain("let f = tmpdir()\n    .join(\"x\");"));
        // A `//` inside a string does not hide the rest of the line.
        assert!(unbound_chain(
            r#"let f = tmpdir_url("http://x", tmpdir().join("y"));"#
        ));
        assert!(!unbound_chain(r#"let d = tmpdir();"#));
        assert!(!unbound_chain(r#"fn tmp() -> TestDir {"#));
        assert!(!unbound_chain(
            r#"let d = TestDir::new(&format!("p-{t}"));"#
        ));
        // Identifier boundary: `my_tmp(` / `x::tmp(` are other functions.
        assert!(!unbound_chain(r#"let s = my_tmp().len();"#));
        // A commented-out chain is not code.
        assert!(!unbound_chain("// let f = tmpdir().join(\"x\");"));
        assert!(!unbound_chain("/* tmpdir().join(\"x\") */ let a = 1;"));
        // A range after the call is not a method chain.
        assert!(!unbound_chain("for _ in tmp()..10 {}"));
        // The constructor qualified by a path is still the guard.
        assert!(unbound_chain(
            r#"let f = crate::testutil::TestDir::new("x").join("f");"#
        ));
        // Byte/C raw strings and nested block comments hide nothing.
        assert!(unbound_chain(
            "let s = br#\"// x\"#; let f = tmpdir().join(\"y\");"
        ));
        assert!(!unbound_chain(
            "/* a /* tmpdir().join(\"x\") */ b */ let a = 1;"
        ));
        assert!(unbound_chain(
            "/* a /* b */ c */ let f = tmpdir().join(\"x\");"
        ));
    }

    /// The `ETXTBSY` race `write_executable` avoids, made frequent: background
    /// threads spawn processes nonstop while this thread creates and runs fresh
    /// scripts. Writing them with `std::fs::write` fails here within a few
    /// dozen iterations.
    #[test]
    fn a_new_executable_runs_while_other_threads_spawn() {
        use std::sync::Arc;
        use std::sync::atomic::AtomicBool;
        let dir = TestDir::new("exec-race");
        // Set `stop` on unwind too, so a panic in the loop below does not leave
        // the spawner threads running until the test binary exits.
        struct StopOnDrop(Arc<AtomicBool>);
        impl Drop for StopOnDrop {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
            }
        }
        let stop = Arc::new(AtomicBool::new(false));
        let guard = StopOnDrop(Arc::clone(&stop));
        // Two spawner threads (half the original four, for shared CI
        // runners) and 200 scripts: with the old write-then-run helper this
        // failed on 8 of 8 runs measured, where 64 scripts caught it 3 times.
        let spawners: Vec<_> = (0..2)
            .map(|_| {
                let stop = Arc::clone(&stop);
                std::thread::spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        let _ = std::process::Command::new("true").status();
                    }
                })
            })
            .collect();
        let mut failures = Vec::new();
        for i in 0..200 {
            let bin = dir.join(format!("x{i}"));
            write_executable(&bin, "#!/bin/sh\nexit 0\n");
            match std::process::Command::new(&bin).status() {
                Ok(s) if s.success() => {}
                other => failures.push(format!("{i}: {other:?}")),
            }
        }
        drop(guard);
        for t in spawners {
            t.join().unwrap();
        }
        assert!(failures.is_empty(), "{failures:?}");
        assert!(!dir.join("x0.script-src").exists());
    }
}
