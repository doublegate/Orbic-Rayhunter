//! `orx services` (T-OR-151): a READ-ONLY inventory of the device's running
//! processes with their memory footprint, plus the boot-time service scripts in
//! `/etc/init.d`, over the `:24` root shell.
//!
//! It never stops, starts or edits anything. The one-at-a-time
//! disable + measure + revert experiment the ticket calls for is a deliberate
//! runtime procedure done by hand (see `docs/STOCK-HARDENING.md`): a *persistent*
//! service disable is a boot-affecting change, gated on the offline-recovery
//! proof this release does not perform, so it stays off the primary. This tool
//! supplies the "before" picture -- what runs and what it costs -- that the
//! procedure needs.
//!
//! The process list is read from `/proc` rather than parsed out of `ps`, whose
//! busybox column layout varies between builds.

use std::fmt::Write as _;

use crate::transport::Shell;

/// One shell command, emitting `pid|name|rss_kb|cmdline` per process. `rss` is
/// blank for a process with no `VmRSS` (a kernel thread); `cmdline` is blank for
/// a kernel thread (fall back to the name in `[...]`).
///
/// One `awk` per process parses `Name:`/`VmRSS:` from `status` (replacing the two
/// `sed` passes), cutting the probe's forks from three per process to two on the
/// single-core armv7 modem (T-OR-235). `cmdline` keeps a `tr` because it is
/// NUL-separated and busybox `awk` does not translate embedded NULs reliably.
const PROC_CMD: &str = "for d in /proc/[0-9]*; do \
[ -r \"$d/status\" ] || continue; \
pid=${d#/proc/}; \
awk -v pid=\"$pid\" '/^Name:/{n=$2;for(i=3;i<=NF;i++)n=n\" \"$i} /^VmRSS:/{r=$2} END{gsub(/[|\\r]/,\"\",n);printf \"%s|%s|%s|\",pid,n,r}' \"$d/status\" 2>/dev/null; \
tr '\\0\\n\\r' '   ' < \"$d/cmdline\" 2>/dev/null; \
printf '\\n'; done";

#[derive(Debug, PartialEq, Eq)]
pub struct Proc {
    pub pid: u32,
    pub name: String,
    pub rss_kb: Option<u64>,
    pub cmd: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct InitdEntry {
    pub name: String,
    /// True when a `/etc/rc*.d` entry links this script (it starts at boot).
    pub boot_enabled: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ServicesReport {
    pub procs: Vec<Proc>,
    pub initd: Vec<InitdEntry>,
}

/// Parse the `pid|name|rss|cmd` lines. Non-numeric or short lines are skipped.
/// The result is sorted by RSS descending (processes with no RSS last), then by
/// pid, so the heaviest services surface first.
pub fn parse_procs(output: &str) -> Vec<Proc> {
    let mut procs: Vec<Proc> = output
        .lines()
        .filter_map(|line| {
            // All four `pid|name|rss|cmd` fields must be present, so a short or
            // wrapped line (e.g. "42" or "42|foo") is skipped, not accepted as a
            // phantom process. rss and cmd may be empty (a kernel thread).
            let mut it = line.splitn(4, '|');
            let pid = it.next()?.trim().parse::<u32>().ok()?;
            let name = it.next()?.trim().to_string();
            let rss_kb = it.next()?.trim().parse::<u64>().ok();
            let cmd = it.next()?.trim().to_string();
            Some(Proc {
                pid,
                name,
                rss_kb,
                cmd,
            })
        })
        .collect();
    procs.sort_by(|a, b| b.rss_kb.cmp(&a.rss_kb).then_with(|| a.pid.cmp(&b.pid)));
    procs
}

/// Strip a System-V *start* link prefix (`S90foo` -> `foo`). Returns `None` for a
/// line that is not an `S` + digits link -- a `K*` kill/stop link, a busybox `ls`
/// directory header like `/etc/rcS.d:`, or a blank line. Only `S` links start a
/// service; `K` links stop one (an explicitly disabled service keeps a `K` link),
/// so they must not count as boot-enabled (T-OR-234 review).
fn rcd_base(entry: &str) -> Option<&str> {
    let first = entry.chars().next()?;
    if first != 'S' {
        return None;
    }
    let rest = &entry[1..];
    let split = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    if split == 0 {
        return None; // needs at least one digit after S/K
    }
    let base = &rest[split..];
    (!base.is_empty()).then_some(base)
}

/// Parse `ls -1 /etc/init.d` (one script per line) together with the start links
/// of the boot/multi-user runlevels (`rcS.d`, `rc1.d`..`rc5.d`; the caller
/// excludes the halt/reboot runlevels `rc0.d`/`rc6.d`). Script names are trimmed,
/// sorted and de-duplicated; each is marked boot-enabled when an `S*` start link
/// points at it (T-OR-235). The init.d listing alone does not say what runs at
/// boot, and a `K*` stop link means the opposite, so only `S*` links count.
pub fn parse_initd(initd_ls: &str, rcd_ls: &str) -> Vec<InitdEntry> {
    let enabled: std::collections::BTreeSet<&str> =
        rcd_ls.lines().filter_map(|l| rcd_base(l.trim())).collect();
    let mut names: Vec<&str> = initd_ls
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    names.sort_unstable();
    names.dedup();
    names
        .into_iter()
        .map(|name| InitdEntry {
            name: name.to_string(),
            boot_enabled: enabled.contains(name),
        })
        .collect()
}

/// Run the two read-only probes and assemble the report.
pub fn inventory(shell: &mut dyn Shell) -> Result<ServicesReport, String> {
    let procs_res = shell.run(PROC_CMD)?;
    if procs_res.status != 0 {
        return Err(format!(
            "reading /proc failed (status {}): {}",
            procs_res.status,
            crate::check::san(procs_res.output.trim())
        ));
    }
    let procs = parse_procs(&procs_res.output);
    if procs.is_empty() {
        return Err("no processes parsed from /proc (unexpected shell output)".to_string());
    }
    // `ls` exits non-zero if /etc/init.d is absent; an empty list is reported,
    // not an error, so a device without it still gives the process inventory.
    let initd_res = shell.run("ls -1 /etc/init.d 2>/dev/null")?;
    // The start links on the device's actual boot sequence: sysinit (`rcS.d`),
    // always run, plus the default runlevel. The RC400L boots to runlevel 5
    // (`init [5]`), so `rc5.d` is the entered runlevel; `rc0.d`/`rc6.d`
    // (halt/reboot) and the unentered runlevels `rc1.d`..`rc4.d` are excluded, so
    // a service is marked boot-enabled only when it actually starts at boot
    // (T-OR-234 review). Absent dirs just yield empty output, so a device without
    // them still gives the init.d list, unmarked.
    let rcd_res = shell.run("ls -1 /etc/rcS.d /etc/rc5.d 2>/dev/null")?;
    let initd = parse_initd(&initd_res.output, &rcd_res.output);
    Ok(ServicesReport { procs, initd })
}

/// A human-readable rendering (process footprint table + init.d list).
pub fn render(report: &ServicesReport) -> String {
    let mut out = String::new();
    // saturating, so crafted/corrupt device output cannot overflow (panic in
    // debug, wrap in release).
    let total: u64 = report
        .procs
        .iter()
        .filter_map(|p| p.rss_kb)
        .fold(0u64, |acc, k| acc.saturating_add(k));
    let _ = writeln!(
        out,
        "processes: {} ({} with a measured RSS totalling {} KiB)",
        report.procs.len(),
        report.procs.iter().filter(|p| p.rss_kb.is_some()).count(),
        total
    );
    let _ = writeln!(out, "{:>6}  {:>9}  COMMAND", "PID", "RSS(KiB)");
    for p in &report.procs {
        let rss = p
            .rss_kb
            .map(|k| k.to_string())
            .unwrap_or_else(|| "-".into());
        // name/cmd are untrusted device strings: strip control/invisible chars
        // so a crafted process name cannot inject ANSI escapes or forge lines.
        let label = if p.cmd.is_empty() {
            format!("[{}]", crate::check::san(&p.name))
        } else {
            crate::check::san(&p.cmd)
        };
        let _ = writeln!(out, "{:>6}  {:>9}  {}", p.pid, rss, label);
    }
    let boot_enabled = report.initd.iter().filter(|e| e.boot_enabled).count();
    let _ = writeln!(
        out,
        "\n/etc/init.d ({} scripts, {} boot-enabled):",
        report.initd.len(),
        boot_enabled
    );
    for e in &report.initd {
        // name is an untrusted device string: sanitise before display.
        let mark = if e.boot_enabled { "  (boot)" } else { "" };
        let _ = writeln!(out, "  {}{}", crate::check::san(&e.name), mark);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_procs_reads_fields_and_sorts_by_rss() {
        let out = "1|init|820|/sbin/init\n\
                   77|qt_daemon|12044|/usr/bin/qt_daemon\n\
                   3|kworker/0|| \n\
                   42|rayhunter-daemon|6400|/data/rayhunter/rayhunter-daemon";
        let procs = parse_procs(out);
        assert_eq!(procs.len(), 4);
        // Heaviest first; the kernel thread with no RSS is last.
        assert_eq!(procs[0].pid, 77);
        assert_eq!(procs[0].rss_kb, Some(12044));
        assert_eq!(procs[1].pid, 42);
        assert_eq!(procs.last().unwrap().pid, 3);
        assert_eq!(procs.last().unwrap().rss_kb, None);
        assert_eq!(procs.last().unwrap().cmd, "");
        assert_eq!(procs.last().unwrap().name, "kworker/0");
    }

    #[test]
    fn parse_procs_skips_non_numeric_and_short_lines() {
        // A header, a numeric-but-fieldless line, a two-field wrap, and a
        // non-numeric pid are all skipped; only the full 4-field line is kept.
        let out = "header line with no pipes\n42\n43|foo\nPID|name|rss|cmd\n5|sh|100|/bin/sh";
        let procs = parse_procs(out);
        assert_eq!(procs.len(), 1);
        assert_eq!(procs[0].pid, 5);
    }

    #[test]
    fn parse_procs_keeps_pipes_in_the_command() {
        let out = "9|sh|50|sh -c a | b";
        let procs = parse_procs(out);
        assert_eq!(procs[0].cmd, "sh -c a | b");
    }

    #[test]
    fn parse_initd_sorts_dedupes_and_marks_boot_enabled() {
        let initd = "misc-daemon\natfwd\n\nmisc-daemon\nnetwork\natfwd-stopped\n";
        // busybox `ls -1 <rcS.d rc1.d..rc5.d>` output: dir headers, S links, a
        // blank, and a K (stop) link that must NOT count as boot-enabled.
        let rcd = "/etc/rcS.d:\nS40network\nS90misc-daemon\n\n/etc/rc5.d:\nK30atfwd-stopped\n";
        let got = parse_initd(initd, rcd);
        let names: Vec<&str> = got.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["atfwd", "atfwd-stopped", "misc-daemon", "network"]
        );
        assert!(!got[0].boot_enabled, "atfwd has no link");
        assert!(
            !got[1].boot_enabled,
            "atfwd-stopped is a K (stop) link, not boot-enabled"
        );
        assert!(got[2].boot_enabled, "misc-daemon linked via S90");
        assert!(got[3].boot_enabled, "network linked via S40");
    }

    #[test]
    fn rcd_base_takes_start_links_only() {
        assert_eq!(rcd_base("S90misc-daemon"), Some("misc-daemon"));
        assert_eq!(rcd_base("K10network"), None); // kill/stop link, not boot-enabled
        assert_eq!(rcd_base("/etc/rcS.d:"), None); // busybox dir header
        assert_eq!(rcd_base("README"), None);
        assert_eq!(rcd_base("S90"), None); // no base name
        assert_eq!(rcd_base("Sfoo"), None); // no digits
    }

    #[test]
    fn render_reports_totals_and_lists() {
        let report = ServicesReport {
            procs: vec![
                Proc {
                    pid: 77,
                    name: "qt_daemon".into(),
                    rss_kb: Some(12044),
                    cmd: "/usr/bin/qt_daemon".into(),
                },
                Proc {
                    pid: 3,
                    name: "kworker/0".into(),
                    rss_kb: None,
                    cmd: String::new(),
                },
            ],
            initd: vec![InitdEntry {
                name: "misc-daemon".into(),
                boot_enabled: true,
            }],
        };
        let text = render(&report);
        assert!(text.contains("totalling 12044 KiB"));
        assert!(text.contains("/usr/bin/qt_daemon"));
        assert!(text.contains("[kworker/0]"));
        assert!(text.contains("/etc/init.d (1 scripts, 1 boot-enabled)"));
        assert!(text.contains("misc-daemon  (boot)"));
    }

    #[test]
    fn render_strips_escape_bidi_and_newline_from_device_strings() {
        // A crafted process on the device must not inject ANSI escapes, a BiDi
        // override, or a forged line into the operator's terminal.
        let report = ServicesReport {
            procs: vec![Proc {
                pid: 66,
                name: "evil".into(),
                rss_kb: Some(10),
                cmd: "sh\x1b[31m\u{202e}evil\n  12345  99999  [ok] forged".into(),
            }],
            initd: vec![InitdEntry {
                name: "ok\x1b[0m\u{200e}svc".into(),
                boot_enabled: false,
            }],
        };
        let text = render(&report);
        assert!(!text.contains('\x1b'), "ANSI escape leaked: {text:?}");
        assert!(!text.contains('\u{202e}'), "BiDi override leaked");
        assert!(!text.contains('\u{200e}'), "BiDi mark leaked");
        // The embedded newline is dropped, so no forged `[ok]` line is created:
        // the only two lines after the header are the one process and (blank +)
        // the init.d header and its one entry.
        assert!(!text.contains("\n  12345  99999  [ok] forged"));
        // The printable residue survives (only the escape/invisible chars go).
        assert!(text.contains("evil"));
        assert!(text.contains("svc"));
    }

    // --- inventory() over a scripted mock shell ---

    use crate::transport::CmdResult;
    use std::io::Write as IoWrite;

    /// A `Shell` that returns pre-scripted results, one per `run` call in order.
    struct MockShell {
        responses: Vec<Result<CmdResult, String>>,
        calls: usize,
    }
    impl MockShell {
        fn new(responses: Vec<Result<CmdResult, String>>) -> Self {
            MockShell {
                responses,
                calls: 0,
            }
        }
    }
    impl Shell for MockShell {
        fn run(&mut self, _command: &str) -> Result<CmdResult, String> {
            let r = self.responses.get(self.calls).cloned();
            self.calls += 1;
            r.unwrap_or_else(|| Err("mock: no more responses".into()))
        }
        fn run_to(&mut self, _command: &str, _sink: &mut dyn IoWrite) -> Result<i32, String> {
            unimplemented!("inventory does not use run_to")
        }
        fn put(&mut self, _remote: &str, _bytes: &[u8]) -> Result<(), String> {
            unimplemented!("inventory does not use put")
        }
    }

    fn ok(output: &str) -> Result<CmdResult, String> {
        Ok(CmdResult {
            output: output.into(),
            status: 0,
        })
    }

    #[test]
    fn inventory_errs_on_nonzero_proc_status() {
        let mut sh = MockShell::new(vec![Ok(CmdResult {
            output: "boom".into(),
            status: 1,
        })]);
        let err = inventory(&mut sh).unwrap_err();
        assert!(err.contains("reading /proc failed (status 1)"), "{err}");
    }

    #[test]
    fn inventory_errs_on_empty_proc_output() {
        let mut sh = MockShell::new(vec![ok("")]);
        let err = inventory(&mut sh).unwrap_err();
        assert!(err.contains("no processes parsed"), "{err}");
    }

    #[test]
    fn inventory_ok_with_absent_initd() {
        // /proc parses; `ls /etc/init.d 2>/dev/null` on a device without the dir
        // returns empty output with a non-zero status (the command still ran, so
        // the transport returns Ok, not Err). initd is empty and inventory is Ok.
        let mut sh = MockShell::new(vec![
            ok("5|sh|100|/bin/sh\n77|qt_daemon|12044|/usr/bin/qt_daemon"),
            Ok(CmdResult {
                output: String::new(),
                status: 2,
            }),
            // the rc*.d probe also returns empty on a device without the dirs
            Ok(CmdResult {
                output: String::new(),
                status: 2,
            }),
        ]);
        let report = inventory(&mut sh).unwrap();
        assert_eq!(report.procs.len(), 2);
        assert_eq!(report.procs[0].pid, 77); // heaviest first
        assert!(report.initd.is_empty());
    }
}
