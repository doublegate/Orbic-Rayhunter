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
    /// A stale entry at that path (an earlier run whose PID was reused) is
    /// cleared first; the directory itself is then created with `create_dir`, so
    /// any other collision fails loudly instead of sharing an existing path.
    pub fn new(label: &str) -> Self {
        assert!(
            !label.contains('/') && !label.is_empty(),
            "TestDir label must be one non-empty path component: {label:?}"
        );
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("orx-{label}-{}-{n}", std::process::id()));
        remove_tree(&p);
        std::fs::create_dir(&p)
            .unwrap_or_else(|e| panic!("create test temp dir {}: {e}", p.display()));
        TestDir(p)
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
    #[should_panic(expected = "one non-empty path component")]
    fn test_dir_label_must_not_contain_a_separator() {
        let _d = TestDir::new("a/b");
    }

    /// `#[must_use]` does not fire when the guard is a method receiver, so scan
    /// this crate's sources for a guard-returning call chained straight into a
    /// method (`tmpdir().join(..)`, `TestDir::new("x").join(..)`), which would
    /// delete the directory at the end of that statement.
    #[test]
    fn no_unbound_test_dir_chains() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut bad = Vec::new();
        for entry in std::fs::read_dir(&src).unwrap().flatten() {
            let path = entry.path();
            // testutil.rs itself holds the detector's example strings.
            if path.extension().is_none_or(|e| e != "rs")
                || path.file_name().is_some_and(|n| n == "testutil.rs")
            {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for (i, line) in text.lines().enumerate() {
                let code = line.split("//").next().unwrap_or("");
                if unbound_chain(code) {
                    bad.push(format!("{}:{}: {}", path.display(), i + 1, line.trim()));
                }
            }
        }
        assert!(
            bad.is_empty(),
            "bind the TestDir to a variable:\n{}",
            bad.join("\n")
        );
    }

    /// True when `code` calls a guard-returning helper and immediately chains a
    /// method on the result: `tmp().`, `tmpdir().`, `tmpdir(<args>).`,
    /// `pulled_dir(<args>).` or `TestDir::new(<args>).`.
    fn unbound_chain(code: &str) -> bool {
        for name in ["TestDir::new(", "tmpdir(", "tmp(", "pulled_dir("] {
            let mut from = 0;
            while let Some(at) = code[from..].find(name) {
                let start = from + at;
                // A function definition (`fn tmp(`) is not a call.
                let before = code[..start].trim_end();
                let open = start + name.len() - 1;
                from = open + 1;
                if before.ends_with("fn") {
                    continue;
                }
                let mut depth = 0usize;
                for (k, ch) in code[open..].char_indices() {
                    match ch {
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                let rest = &code[open + k + 1..];
                                if rest.starts_with('.') && !rest.starts_with("..") {
                                    return true;
                                }
                                break;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        false
    }

    #[test]
    fn unbound_chain_detector_finds_the_footgun() {
        assert!(unbound_chain(r#"let f = tmpdir().join("x");"#));
        assert!(unbound_chain(r#"let f = TestDir::new("a").join("x");"#));
        assert!(unbound_chain(
            r#"let p = pulled_dir("t", "n", b"x", 1).to_path_buf();"#
        ));
        assert!(!unbound_chain(r#"let d = tmpdir();"#));
        assert!(!unbound_chain(r#"fn tmp() -> TestDir {"#));
        assert!(!unbound_chain(
            r#"let d = TestDir::new(&format!("p-{t}"));"#
        ));
    }
}
