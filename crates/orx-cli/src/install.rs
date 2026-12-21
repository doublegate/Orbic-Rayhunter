//! `orx install` / `orx uninstall`: deploy our production firmware build to the
//! device and reverse it. High blast radius (a bad `/etc/init.d` write can break
//! boot, and there is no software unbrick path), so both are DRY-RUN by default
//! and gated on a verified backup (`verify::gate`); `--apply` executes.
//!
//! Design choices that keep this safe:
//! - **Atomic writes.** Every file is sent to a temp beside its target, chmod'd,
//!   then `mv`'d into place (same filesystem). A dropped connection or failed
//!   chmod can never leave `/etc/init.d/misc-daemon` half-written or
//!   non-executable, and `mv`-over-a-running-binary avoids `ETXTBSY`.
//! - **Stock `misc-daemon` comes from the VERIFIED BACKUP, not the device.** The
//!   device may already carry the *hooked* `misc-daemon`, so a device `cp` would
//!   stash the hooked script as "stock". Both commands extract
//!   `./etc/init.d/misc-daemon` from the backup's `root.tar` (which `verify::gate`
//!   has already checked); a canonical hook in it is stripped exactly.
//! - **Minimal boot hook (T-OR-095).** Install deploys the stock script plus two
//!   self-guarding blocks inserted at unique anchors (`insert_hook`), not a whole
//!   script copied from upstream, so every stock byte is preserved and an
//!   unrecognised stock script is refused instead of overwritten.
//!
//! A step plan is built with all payload bytes resolved up front, so it prints
//! (dry run) and is unit-tested against a fake shell; only `execute(.., true)`
//! writes.

use std::path::Path;
use std::time::Duration;

use crate::transport::{Shell, safe_remote};

const DAEMON_REMOTE: &str = "/data/rayhunter/rayhunter-daemon";
const CONFIG_REMOTE: &str = "/data/rayhunter/config.toml";
const RAYHUNTER_INIT: &str = "/etc/init.d/rayhunter_daemon";
const MISC_DAEMON: &str = "/etc/init.d/misc-daemon";
/// The directories install creates. It deploys nothing into them, but upstream's
/// installer puts its Wi-Fi client helpers in `bin/`, so uninstall removes them
/// only when empty (T-OR-174).
const INSTALL_DIRS: [&str; 2] = ["/data/rayhunter/scripts", "/data/rayhunter/bin"];
const INSTALL_DIRS_CMD: &str = "mkdir -p /data/rayhunter/scripts /data/rayhunter/bin";

/// One ordered step. Payloads are bytes so a step is self-contained.
pub enum Step {
    Cmd {
        desc: String,
        command: String,
    },
    /// Transfer `bytes` to `remote` atomically (temp -> chmod -> mv), verified by
    /// the device's sha256 against what was sent.
    Put {
        desc: String,
        remote: String,
        bytes: Vec<u8>,
        chmod: &'static str,
    },
}

impl Step {
    pub fn describe(&self) -> String {
        match self {
            Step::Cmd { desc, command } => format!("{desc}: {command}"),
            Step::Put {
                desc,
                remote,
                bytes,
                chmod,
            } => {
                format!(
                    "{desc}: put {} bytes -> {remote} (chmod {chmod}, atomic)",
                    bytes.len()
                )
            }
        }
    }
}

/// Render `config.toml.in` into the device config: set `device = "orbic"` exactly
/// once, in the ROOT table, before the first `[section]` (so it is never placed
/// inside a sub-table), replacing any existing/commented `device` line. Drops the
/// stray `# cat config.toml` hint line.
pub fn render_config(template: &str) -> String {
    let is_device_line = |t: &str| -> bool {
        let s = t.trim_start_matches('#').trim_start();
        s.strip_prefix("device")
            .map(|r| r.trim_start().starts_with('='))
            .unwrap_or(false)
    };
    let mut out = String::with_capacity(template.len() + 32);
    let mut in_root = true;
    let mut emitted = false;
    for line in template.lines() {
        let t = line.trim_start();
        if t.trim_end() == "# cat config.toml" {
            continue;
        }
        if t.starts_with('[') {
            // Leaving the root table: set device here if not already done.
            if in_root && !emitted {
                out.push_str("device = \"orbic\"\n");
                emitted = true;
            }
            in_root = false;
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if in_root && is_device_line(t) {
            if !emitted {
                out.push_str("device = \"orbic\"\n");
                emitted = true;
            }
            continue; // drop the original (possibly commented) device line
        }
        out.push_str(line);
        out.push('\n');
    }
    if !emitted {
        out.push_str("device = \"orbic\"\n");
    }
    out
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))
}

/// A device init script must be non-empty and start with a `#!` shebang (reject a
/// truncated or CRLF-mangled script before it can break boot).
fn check_init_script(bytes: &[u8], what: &str) -> Result<(), String> {
    if bytes.len() < 10 || !bytes.starts_with(b"#!") {
        return Err(format!(
            "{what} is not a plausible shell script (too short or no #! shebang)"
        ));
    }
    // CR first: a CRLF script would otherwise fail the shebang check below
    // (`/bin/sh\r` is not `/bin/sh`) and be reported with the wrong cause.
    if bytes.contains(&b'\r') {
        return Err(format!(
            "{what} contains CR (CRLF line endings break BusyBox sh)"
        ));
    }
    // The first line is the shebang and must invoke exactly /bin/sh (BusyBox on
    // the RC400L has no /bin/bash), optionally with arguments: `#!/bin/shx` or
    // `#!/usr/bin/sh-wrapper` merely CONTAIN "/bin/sh" and are refused.
    let first_line_end = bytes
        .iter()
        .position(|&b| b == b'\n')
        .ok_or_else(|| format!("{what} has no newline after the shebang"))?;
    let interp = bytes[2..first_line_end].trim_ascii_start();
    let exact_sh = interp == b"/bin/sh"
        || interp
            .strip_prefix(b"/bin/sh")
            .is_some_and(|rest| rest.starts_with(b" ") || rest.starts_with(b"\t"));
    if !exact_sh {
        return Err(format!("{what} shebang does not invoke /bin/sh"));
    }
    // A shebang alone (or only comments) does nothing at boot: require a body.
    let has_body = bytes[first_line_end + 1..]
        .split(|&b| b == b'\n')
        .map(<[u8]>::trim_ascii)
        .any(|l| !l.is_empty() && !l.starts_with(b"#"));
    if !has_body {
        return Err(format!("{what} has no commands after the shebang"));
    }
    if bytes.contains(&0) {
        return Err(format!("{what} contains a NUL byte (not a text script)"));
    }
    if std::str::from_utf8(bytes).is_err() {
        return Err(format!(
            "{what} is not valid UTF-8 (corrupt or wrong file?)"
        ));
    }
    Ok(())
}

/// Whether `hay` contains the byte sequence `needle`.
fn contains(hay: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
}

/// A 32-bit little-endian ARM ELF (the RC400L is armv7). Rejects a host x86-64
/// binary, a text file, or a corrupt artifact before it is deployed as the
/// daemon. `e_machine == 40` is EM_ARM; `EI_CLASS == 1` 32-bit; `EI_DATA == 1` LE.
fn is_arm32_elf(bytes: &[u8]) -> bool {
    if bytes.len() < 52 || &bytes[..4] != b"\x7fELF" || bytes[4] != 1 || bytes[5] != 1 {
        return false;
    }
    let e_type = u16::from_le_bytes([bytes[16], bytes[17]]);
    let e_machine = u16::from_le_bytes([bytes[18], bytes[19]]);
    // ET_EXEC (2) or ET_DYN (3) -- not an ET_REL object; EM_ARM (40).
    (e_type == 2 || e_type == 3) && e_machine == 40
}

/// Inspect a 32-bit LE ELF's section table for a symbol table (`SHT_SYMTAB`):
/// - `Some(true)`  -- has a `SHT_SYMTAB` (NOT stripped -- a devel build);
/// - `Some(false)` -- no section table (`e_shoff == 0`) or none is `SHT_SYMTAB`
///   (a stripped release build);
/// - `None`        -- the section table is malformed or points past EOF (a
///   truncated/corrupt binary) -- the caller must fail closed.
fn elf32_symbol_table(bytes: &[u8]) -> Option<bool> {
    // Every read is bounds-checked and returns None (fail closed) on any surprise.
    let rd_u32 = |o: usize| -> Option<u32> {
        bytes
            .get(o..o.checked_add(4)?)?
            .try_into()
            .ok()
            .map(u32::from_le_bytes)
    };
    let rd_u16 = |o: usize| -> Option<u16> {
        bytes
            .get(o..o.checked_add(2)?)?
            .try_into()
            .ok()
            .map(u16::from_le_bytes)
    };
    // ELF32 header: e_shoff@0x20 (u32), e_shentsize@0x2e (u16), e_shnum@0x30 (u16).
    if bytes.len() < 0x34 {
        return None; // too short to be the ELF32 we vet -> corrupt/truncated
    }
    let e_shoff = rd_u32(0x20)? as usize;
    let e_shentsize = rd_u16(0x2e)? as usize;
    let mut e_shnum = rd_u16(0x30)? as usize;
    if e_shoff == 0 {
        // Valid only with e_shnum == 0 (genuinely no section table -> stripped);
        // e_shoff==0 with e_shnum!=0 is inconsistent.
        return if e_shnum == 0 { Some(false) } else { None };
    }
    if e_shoff < 0x34 {
        return None; // a section table overlapping the ELF header is malformed
    }
    if e_shentsize != 40 {
        return None; // Elf32_Shdr is exactly 40 bytes
    }
    // Section header 0 must be fully present before we can trust the table.
    if bytes.len() < e_shoff.checked_add(e_shentsize)? {
        return None;
    }
    if e_shnum == 0 {
        // Extended section numbering: when the count is >= SHN_LORESERVE
        // (0xff00), e_shnum is 0 and the real count is section 0's sh_size
        // (Elf32_Shdr offset 0x14). (SHN_XINDEX is the analogous escape for
        // e_shstrndx, which this check does not read.)
        e_shnum = rd_u32(e_shoff + 0x14)? as usize;
        if e_shnum == 0 {
            return None;
        }
    }
    // The WHOLE section table must be in bounds before we scan it, so a truncated
    // table can never be partially scanned and an early SHT_SYMTAB accepted.
    let table_end = e_shoff.checked_add(e_shnum.checked_mul(e_shentsize)?)?;
    if table_end > bytes.len() {
        return None;
    }
    for i in 0..e_shnum {
        let off = e_shoff + i * e_shentsize;
        // sh_type is the u32 at offset 4 of each section header; SHT_SYMTAB == 2.
        if rd_u32(off + 4)? == 2 {
            return Some(true);
        }
    }
    Some(false)
}

/// Verify `daemon` against a `SHA256SUMS` beside it (the format `build.sh` writes:
/// `<64-hex>  <basename>`), when that file exists. Returns:
/// - `Ok(true)`  -- SHA256SUMS present and the daemon's hash matches its entry;
/// - `Ok(false)` -- no SHA256SUMS beside the daemon (cannot verify);
/// - `Err`       -- SHA256SUMS present but the daemon is absent from it or its
///   hash does not match (a corrupted or swapped artifact) -- fail closed.
pub fn verify_daemon_against_sums(daemon: &Path, daemon_bytes: &[u8]) -> Result<bool, String> {
    let sums = match daemon.parent() {
        Some(dir) => dir.join("SHA256SUMS"),
        None => return Ok(false),
    };
    // Only a genuine absence (NotFound) downgrades to "cannot verify"; a broken
    // symlink or an unreadable file must fail closed, not be treated as absent.
    match std::fs::symlink_metadata(&sums) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("cannot stat {}: {e}", sums.display())),
        Ok(_) => {}
    }
    let name = daemon
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "daemon has no file name".to_string())?;
    let text =
        String::from_utf8(read(&sums)?).map_err(|_| format!("{} is not UTF-8", sums.display()))?;
    let want = sums_entry(&text, name, &sums.display().to_string())?;
    let got = crate::sha256::hex(daemon_bytes);
    // sha256sum manifests may use uppercase hex; compare case-insensitively.
    if !got.eq_ignore_ascii_case(&want) {
        return Err(format!(
            "{} hash {got} does not match SHA256SUMS entry {want} (corrupt or swapped artifact)",
            daemon.display()
        ));
    }
    Ok(true)
}

/// The SHA-256 a `SHA256SUMS` text (`where_` names it in errors) lists for the
/// file `name`. Exactly one entry must match: none, or more than one, is an
/// error. Shared by `orx install` and `orx check --shell` (T-OR-190).
pub fn sums_entry(text: &str, name: &str, where_: &str) -> Result<String, String> {
    // `sha256sum` lines are `<64-hex><sep><filename>`, where <sep> is two spaces
    // (text mode, build.sh) or a space + `*` (binary mode). The release workflow
    // runs `sha256sum -- ./*`, so entries carry a leading `./`. Match the daemon's
    // exact name, allowing only that leading `./` -- NOT an arbitrary directory
    // prefix (an entry for `other/dir/<name>` is for a different file).
    let matches: Vec<&str> = text
        .lines()
        .filter_map(|l| {
            let l = l.trim_end();
            // Check the raw bytes BEFORE slicing: `l[..64]` would panic if byte 64
            // fell mid-character. Once bytes 0..64 are all ASCII hex (single-byte
            // chars), 64 is a char boundary and split_at(64) is safe.
            let b = l.as_bytes();
            if b.len() < 66 || !b[..64].iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            let (hash, rest) = l.split_at(64);
            // The separator must be exactly two spaces (text) or space+`*`
            // (binary). This also rejects a SHA-512 line, whose 65th/66th chars
            // are hex, not a separator.
            if rest.as_bytes()[0] != b' ' || !matches!(rest.as_bytes()[1], b' ' | b'*') {
                return None;
            }
            // No trim: the line is already trim_end'd, and a name with leading
            // whitespace (a three-space separator) is a different entry.
            let file = &rest[2..];
            let file = file.strip_prefix("./").unwrap_or(file);
            (file == name).then_some(hash)
        })
        .collect();
    match matches.as_slice() {
        [] => Err(format!(
            "{where_} does not list {name} (stale or wrong SHA256SUMS?)"
        )),
        [one] => Ok(one.to_string()),
        _ => Err(format!(
            "{where_} has multiple entries for {name} (ambiguous); refusing"
        )),
    }
}

/// Whether `daemon_bytes` is an unstripped build (carries a symbol table): the
/// devel profile, not the stripped ~6 MB firmware release. `Err` if the ELF
/// section table is truncated/corrupt, so the caller fails closed rather than
/// treating a damaged binary as a clean stripped release.
pub fn daemon_is_unstripped(daemon_bytes: &[u8]) -> Result<bool, String> {
    // Self-contained: validate ELF identity here too, so a caller that did not go
    // through install_plan cannot feed a non-ELF buffer (e.g. all-zero bytes,
    // which have e_shoff == e_shnum == 0) and have it read as a stripped release.
    if !is_arm32_elf(daemon_bytes) {
        return Err("daemon is not a 32-bit little-endian ARM ELF".to_string());
    }
    elf32_symbol_table(daemon_bytes).ok_or_else(|| {
        "daemon ELF section table is out of bounds (truncated or corrupt)".to_string()
    })
}

/// The daemon payload captured in a plan built by `install_plan` -- the exact
/// bytes that will be pushed -- so pre-write checks verify what is deployed
/// instead of re-reading the file (no extra I/O, no TOCTOU gap).
pub fn plan_daemon_bytes(steps: &[Step]) -> Option<&[u8]> {
    steps.iter().find_map(|s| match s {
        Step::Put { remote, bytes, .. } if remote == DAEMON_REMOTE => Some(bytes.as_slice()),
        _ => None,
    })
}

/// What `orx install` does with the device's `config.toml` (T-OR-173).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigPlan<'a> {
    /// Write this file (rendered by `render_config`, so `device = "orbic"`).
    Write(&'a Path),
    /// Leave the device's existing config untouched. The apply re-checks that it
    /// is still a regular file before anything is written.
    Keep,
}

/// Device probe for an existing `config.toml`. Every outcome is an explicit
/// positive test and the terminal `else` is `CFG_OTHER`, so a failing `[`
/// (which `if`/`elif` read as false) is never taken for "absent".
pub const CONFIG_PROBE: &str = "if [ -L /data/rayhunter/config.toml ]; then echo CFG_LINK; \
     elif [ -f /data/rayhunter/config.toml ]; then echo CFG_PRESENT; \
     elif [ ! -e /data/rayhunter/config.toml ]; then echo CFG_ABSENT; \
     else echo CFG_OTHER; fi";

/// Whether the device already has a `config.toml`, from [`CONFIG_PROBE`] over
/// the `:24` shell. Fails closed: a shell error, a non-zero exit, a symlink or
/// non-regular file, or output that is not exactly one known token (a shell
/// that echoes the command must not satisfy it) is an error, never "absent".
pub fn device_has_config(shell: &mut dyn Shell) -> Result<bool, String> {
    let r = shell.run(CONFIG_PROBE)?;
    if r.status != 0 {
        return Err(format!(
            "the probe exited {}: {}",
            r.status,
            san_output(&r.output)
        ));
    }
    let lines: Vec<&str> = r
        .output
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    match lines.as_slice() {
        ["CFG_PRESENT"] => Ok(true),
        ["CFG_ABSENT"] => Ok(false),
        ["CFG_LINK"] => Err(format!("{CONFIG_REMOTE} is a symlink")),
        ["CFG_OTHER"] => Err(format!("{CONFIG_REMOTE} exists but is not a regular file")),
        _ => Err(format!(
            "unrecognised probe output: {}",
            san_output(&r.output)
        )),
    }
}

/// Decide what install does with the device config (T-OR-173): `--config`
/// writes that file; `--reset-config` writes the template; otherwise an
/// existing device config is kept and only a device without one gets the
/// template. `probe` (the device check) runs only in that last case, and an
/// error from it refuses the install rather than guess.
pub fn choose_config<'a>(
    explicit: Option<&'a Path>,
    reset: bool,
    template: &'a Path,
    probe: impl FnOnce() -> Result<bool, String>,
) -> Result<ConfigPlan<'a>, String> {
    if let Some(p) = explicit {
        return Ok(ConfigPlan::Write(p));
    }
    if reset {
        return Ok(ConfigPlan::Write(template));
    }
    match probe() {
        Ok(true) => Ok(ConfigPlan::Keep),
        Ok(false) => Ok(ConfigPlan::Write(template)),
        Err(e) => Err(format!(
            "cannot tell whether the device already has {CONFIG_REMOTE} ({e}); refusing to \
             install. Open the :24 shell, or pass --config <file> or --reset-config to write \
             one deliberately"
        )),
    }
}

/// Build the install step plan. Validates every source (fail before any device
/// write); remote paths are the fixed constants above. `stock_misc` is the stock
/// `misc-daemon` (from the verified backup, via `stock_misc_daemon`); the deployed
/// script is `insert_hook(stock_misc)` (T-OR-095). `config` says whether the
/// device config is written or kept (T-OR-173).
pub fn install_plan(
    daemon: &Path,
    rayhunter_init: &Path,
    stock_misc: &[u8],
    config: ConfigPlan,
    allow_unverified_hook: bool,
) -> Result<Vec<Step>, String> {
    let daemon_bytes = read(daemon)?;
    if !is_arm32_elf(&daemon_bytes) {
        return Err(format!(
            "{} is not a 32-bit little-endian ARM ELF (wrong arch, or not a daemon binary)",
            daemon.display()
        ));
    }
    let init_bytes = read(rayhunter_init)?;
    check_init_script(&init_bytes, "rayhunter_daemon")?;
    // The init script must actually start OUR daemon; otherwise the install would
    // boot to a hook that starts nothing.
    if !contains(&init_bytes, b"/data/rayhunter/rayhunter-daemon") {
        return Err(
            "rayhunter_daemon init does not reference /data/rayhunter/rayhunter-daemon".to_string(),
        );
    }
    // Stock script + minimal hook; refuses an unrecognised stock script rather
    // than overwrite it with one built for other firmware.
    let misc_bytes = insert_hook(stock_misc)?;
    check_boot_verified_hook(stock_misc, &misc_bytes, allow_unverified_hook)?;
    let config_step = match config {
        ConfigPlan::Write(template) => {
            let config_text = String::from_utf8(read(template)?)
                .map_err(|_| "config template is not UTF-8".to_string())?;
            Step::Put {
                // config.toml holds secrets (ntfy topic/auth, WebDAV password), so
                // write it owner-only (600) rather than world-readable 644. The
                // daemon runs as root and reads it fine (T-OR-087). render_config
                // sets device = "orbic" in whatever file is written.
                desc: format!("config (from {})", template.display()),
                remote: CONFIG_REMOTE.into(),
                bytes: render_config(&config_text).into_bytes(),
                chmod: "600",
            }
        }
        // First, before any write: if the config is gone or replaced by a link
        // since the probe, the apply stops here with nothing changed.
        ConfigPlan::Keep => Step::Cmd {
            desc: "keep the device's existing config.toml (not overwritten; \
                   --reset-config replaces it)"
                .into(),
            command: format!("[ -f {CONFIG_REMOTE} ] && [ ! -L {CONFIG_REMOTE} ]"),
        },
    };
    // The keep check goes first; a written config goes after the daemon, as before.
    let (first, after_daemon) = match config {
        ConfigPlan::Keep => (Some(config_step), None),
        ConfigPlan::Write(_) => (None, Some(config_step)),
    };
    let mut steps: Vec<Step> = first.into_iter().collect();
    steps.push(Step::Cmd {
        desc: "create install dirs".into(),
        command: INSTALL_DIRS_CMD.into(),
    });
    steps.push(Step::Put {
        desc: "daemon".into(),
        remote: DAEMON_REMOTE.into(),
        bytes: daemon_bytes,
        chmod: "755",
    });
    steps.extend(after_daemon);
    steps.extend([
        Step::Put {
            desc: "rayhunter init".into(),
            remote: RAYHUNTER_INIT.into(),
            bytes: init_bytes,
            chmod: "755",
        },
        // The hooked misc-daemon goes LAST before reboot: once it is in place the
        // boot path references rayhunter_daemon, which is already deployed above.
        Step::Put {
            desc: "misc-daemon (stock + boot hook)".into(),
            remote: MISC_DAEMON.into(),
            bytes: misc_bytes,
            chmod: "755",
        },
        Step::Cmd {
            desc: "flush to flash".into(),
            command: "sync".into(),
        },
        Step::Cmd {
            desc: "reboot".into(),
            command: "reboot".into(),
        },
    ]);
    Ok(steps)
}

// T-OR-095: the minimal boot hook. Rather than ship a whole hooked `misc-daemon`
// copied from upstream (which must match this firmware's stock script byte for
// byte), derive it from the device's own stock script: insert exactly these two
// self-guarding blocks, each immediately after a unique anchor. Every stock byte
// is preserved, and for the RC400L firmware the result is byte-identical to the
// hooked script upstream ships (checked against the device). `remove_hook` undoes
// it exactly and refuses anything that is not precisely `insert_hook(stock)`.
// Each anchor starts with "\n" so it can only match whole lines (never the tail of
// a commented-out or deeper-indented line); the insertion point, its end, is unchanged.
const HOOK_START_ANCHOR: &[u8] =
    b"\n           /etc/init.d/start_atfwd_daemon start\n        fi\n\n";
const HOOK_START_BLOCK: &[u8] = b"        if [ -f /etc/init.d/rayhunter_daemon ]\n        then\n           /etc/init.d/rayhunter_daemon start\n        fi\n\n";
const HOOK_STOP_ANCHOR: &[u8] = b"\n           /etc/init.d/start_loc_launcher stop\n        fi\n\n";
const HOOK_STOP_BLOCK: &[u8] = b"        if [ -f /etc/init.d/rayhunter_daemon ]\n        then\n           /etc/init.d/rayhunter_daemon stop\n        fi\n\n";
const HOOK_MARKER: &[u8] = b"rayhunter_daemon";

/// SHA-256 of the stock `/etc/init.d/misc-daemon` on `ORB400L_V1.2.0_BVZRT`, the
/// only firmware whose hooked script has been boot-verified on hardware.
pub const BOOT_VERIFIED_STOCK_MISC_SHA256: &str =
    "8f9bb4ce79eb878af49b366af2f784a44127736a62cce7992e4ab1c8fe3f1cf9";
/// SHA-256 of `insert_hook` applied to that stock script: the boot-verified hooked
/// script (identical to the copy upstream's installer ships).
pub const BOOT_VERIFIED_HOOKED_MISC_SHA256: &str =
    "dc8a6e9982ed320cda2b774432db57283f1900691d6c5b75173700f069e577bd";

/// Outcome of `check_boot_verified_hook` when the hook may be written.
#[derive(Debug, PartialEq, Eq)]
pub enum HookVerification {
    /// Stock and derived scripts are the boot-verified ORB400L pair.
    BootVerified,
    /// Allowed by `--allow-unverified-hook`; these bytes were never booted.
    Unverified { stock_sha: String },
}

impl HookVerification {
    /// The operator warning for an unverified hook, if any.
    pub fn warning(&self) -> Option<String> {
        match self {
            HookVerification::BootVerified => None,
            HookVerification::Unverified { stock_sha } => Some(format!(
                "warning: stock misc-daemon {stock_sha} is not the boot-verified \
                 ORB400L_V1.2.0_BVZRT script; the hooked result has never been booted \
                 (--allow-unverified-hook: spare units only)"
            )),
        }
    }
}

/// Pre-apply gate for the derived `misc-daemon`: it may be written only when the
/// stock script is the boot-verified one AND the derived bytes are the boot-verified
/// hooked script. Any other stock script yields bytes never booted on hardware, so it
/// is refused unless `allow_unverified` is set (spare units only; a boot failure there
/// needs EDL, as stock recovery cannot repair the root filesystem).
///
/// Returns whether the hook was allowed although never boot-verified, so the caller can
/// warn once; this function prints nothing.
pub fn check_boot_verified_hook(
    stock: &[u8],
    hooked: &[u8],
    allow_unverified: bool,
) -> Result<HookVerification, String> {
    check_hook_shas(
        crate::sha256::hex(stock),
        &crate::sha256::hex(hooked),
        allow_unverified,
    )
}

/// The policy of [`check_boot_verified_hook`] over the two digests, so it can be
/// tested with the boot-verified stock digest (whose script is not committed).
fn check_hook_shas(
    stock_sha: String,
    hooked_sha: &str,
    allow_unverified: bool,
) -> Result<HookVerification, String> {
    if stock_sha == BOOT_VERIFIED_STOCK_MISC_SHA256 {
        if hooked_sha != BOOT_VERIFIED_HOOKED_MISC_SHA256 {
            return Err(format!(
                "derived misc-daemon {hooked_sha} is not the boot-verified hooked script \
                 {BOOT_VERIFIED_HOOKED_MISC_SHA256}; refusing to write it"
            ));
        }
        return Ok(HookVerification::BootVerified);
    }
    if allow_unverified {
        return Ok(HookVerification::Unverified { stock_sha });
    }
    Err(format!(
        "stock misc-daemon {stock_sha} is not the boot-verified ORB400L_V1.2.0_BVZRT script \
         ({BOOT_VERIFIED_STOCK_MISC_SHA256}); the hooked result has never been booted on this \
         firmware. Rehearse on a spare unit with --allow-unverified-hook first"
    ))
}

/// Offsets of every occurrence of `needle` in `hay`.
fn find_all(hay: &[u8], needle: &[u8]) -> Vec<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return Vec::new();
    }
    (0..=hay.len() - needle.len())
        .filter(|&i| &hay[i..i + needle.len()] == needle)
        .collect()
}

/// The offset just past the single occurrence of `anchor`; an error if it is
/// missing (unrecognised firmware) or repeated (ambiguous).
fn unique_end(hay: &[u8], anchor: &[u8], what: &str) -> Result<usize, String> {
    match find_all(hay, anchor).as_slice() {
        [i] => Ok(i + anchor.len()),
        [] => Err(format!(
            "misc-daemon has no {what} anchor; refusing to hook an unrecognised script"
        )),
        all => Err(format!(
            "misc-daemon has {} {what} anchors; refusing to guess where the hook goes",
            all.len()
        )),
    }
}

/// Insert the boot hook into a stock `misc-daemon`. Refuses a script that already
/// references `rayhunter_daemon` (never hook twice), or whose anchors are missing,
/// repeated, or out of order (the `start)` case must precede the `stop)` case).
pub fn insert_hook(stock: &[u8]) -> Result<Vec<u8>, String> {
    check_init_script(stock, "stock misc-daemon")?;
    if contains(stock, HOOK_MARKER) {
        return Err(
            "misc-daemon already references rayhunter_daemon; refusing to hook it twice"
                .to_string(),
        );
    }
    let start = unique_end(stock, HOOK_START_ANCHOR, "start_atfwd_daemon start")?;
    let stop = unique_end(stock, HOOK_STOP_ANCHOR, "start_loc_launcher stop")?;
    // The stop anchor must begin at or after the start anchor's end. Comparing only
    // end offsets would accept anchors that share a newline, splicing the start
    // block inside the stop anchor.
    if stop - HOOK_STOP_ANCHOR.len() < start {
        return Err(
            "misc-daemon anchors are out of order or overlap (start case must precede stop case)"
                .to_string(),
        );
    }
    let mut out = Vec::with_capacity(stock.len() + HOOK_START_BLOCK.len() + HOOK_STOP_BLOCK.len());
    out.extend_from_slice(&stock[..start]);
    out.extend_from_slice(HOOK_START_BLOCK);
    out.extend_from_slice(&stock[start..stop]);
    out.extend_from_slice(HOOK_STOP_BLOCK);
    out.extend_from_slice(&stock[stop..]);
    Ok(out)
}

/// Remove the boot hook exactly, returning the stock script. Refuses a foreign,
/// hand-edited or partial hook, so nothing is ever "stripped" into a script that
/// was not the stock one.
pub fn remove_hook(hooked: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = hooked.to_vec();
    for (anchor, block, what) in [
        (HOOK_START_ANCHOR, HOOK_START_BLOCK, "start"),
        (HOOK_STOP_ANCHOR, HOOK_STOP_BLOCK, "stop"),
    ] {
        let full = [anchor, block].concat();
        let at = match find_all(&out, &full).as_slice() {
            [i] => *i,
            _ => {
                return Err(format!(
                    "misc-daemon does not carry exactly one canonical {what} hook; refusing to strip a foreign hook"
                ));
            }
        };
        out.drain(at + anchor.len()..at + full.len());
    }
    if contains(&out, HOOK_MARKER) {
        return Err(
            "misc-daemon references rayhunter_daemon outside the canonical hook; refusing to strip it"
                .to_string(),
        );
    }
    // Exactness: re-hooking the result must reproduce the input byte for byte.
    if insert_hook(&out)? != hooked {
        return Err("misc-daemon hook is not canonical; refusing to strip it".to_string());
    }
    Ok(out)
}

/// The stock script behind a `misc-daemon`: itself when unhooked, otherwise the
/// exact strip of our canonical hook. A foreign hook is refused.
pub fn stock_of(misc: &[u8]) -> Result<Vec<u8>, String> {
    if contains(misc, HOOK_MARKER) {
        remove_hook(misc)
    } else {
        check_init_script(misc, "misc-daemon")?;
        Ok(misc.to_vec())
    }
}

/// What an installed `misc-daemon` says about the boot hook (`orx check --shell`,
/// T-OR-190): `Ok` only for the boot-verified hooked script; `Warn` for our exact
/// hook on a stock script that was never booted with it; `Fail` when the hook is
/// missing (the daemon would not start at boot) or is not exactly ours.
pub fn hook_state(misc: &[u8]) -> (crate::check::Level, String) {
    use crate::check::Level;
    let sha = crate::sha256::hex(misc);
    if sha == BOOT_VERIFIED_HOOKED_MISC_SHA256 {
        return (
            Level::Ok,
            "boot hook present and intact (the boot-verified misc-daemon)".to_string(),
        );
    }
    if !contains(misc, HOOK_MARKER) {
        return (
            Level::Fail,
            format!(
                "boot hook missing from {MISC_DAEMON} (sha256 {sha}): the daemon will not \
                 start at boot"
            ),
        );
    }
    match remove_hook(misc) {
        Ok(_) => (
            Level::Warn,
            format!(
                "boot hook present and exactly ours, but {MISC_DAEMON} (sha256 {sha}) is \
                 not the boot-verified script"
            ),
        ),
        Err(e) => (
            Level::Fail,
            format!("boot hook in {MISC_DAEMON} is not intact: {e}"),
        ),
    }
}

/// Extract the stock `./etc/init.d/misc-daemon` from a verified backup's
/// `root.tar` (host-side `tar`), so uninstall restores the TRUE stock script
/// regardless of the device's current (possibly hooked) state.
pub fn stock_misc_daemon(backup_dir: &Path) -> Result<Vec<u8>, String> {
    let tar = backup_dir.join("root.tar");
    // Open in Rust and feed the archive on stdin to `tar -xO -f -`: `-f -` forces
    // stdin (without it GNU tar honors $TAPE / a default tape device, not stdin),
    // and keeping the backup dir out of `-f` means a path containing `:` is not
    // treated as a remote `host:file` and a leading `-` is not parsed as an
    // option. `--` ends option parsing before the member name.
    // `orx backup` archives with `tar -C / -cf - .`, so members are `./etc/...`;
    // a backup made by another tool may store `etc/...`. Try both spellings of
    // the one member (never a wildcard), in that order.
    let extract = |member: &str| -> Result<std::process::Output, String> {
        let file =
            std::fs::File::open(&tar).map_err(|e| format!("cannot open {}: {e}", tar.display()))?;
        std::process::Command::new("tar")
            .args(["-xO", "-f", "-", "--", member])
            .stdin(std::process::Stdio::from(file))
            .stderr(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .output()
            .map_err(|e| format!("running tar on {}: {e}", tar.display()))
    };
    let mut out = extract("./etc/init.d/misc-daemon")?;
    if !out.status.success() {
        let alt = extract("etc/init.d/misc-daemon")?;
        if alt.status.success() {
            out = alt;
        }
    }
    if !out.status.success() {
        return Err(format!(
            "tar could not extract ./etc/init.d/misc-daemon (or etc/init.d/misc-daemon) from {}: {}",
            tar.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    // (`stock_of` validates the script on both branches.)
    // The backup may have been taken AFTER an install, in which case its
    // misc-daemon carries the hook. Restoring that would leave a dangling hook
    // once rayhunter_daemon is removed, so recover the stock script by stripping
    // our canonical hook exactly (T-OR-095). A hook that is not exactly ours is
    // refused: never guess at what the stock script was.
    stock_of(&out.stdout).map_err(|e| {
        format!(
            "misc-daemon in {} cannot be restored to stock ({e}); supply a stock backup",
            tar.display()
        )
    })
}

/// Build the uninstall plan: atomically restore the stock `misc-daemon` (bytes
/// from the backup), remove our files (leaving `/data/rayhunter-data`), reboot.
pub fn uninstall_plan(stock_misc_daemon: Vec<u8>) -> Vec<Step> {
    vec![
        Step::Put {
            desc: "restore stock misc-daemon (from backup)".into(),
            remote: MISC_DAEMON.into(),
            bytes: stock_misc_daemon,
            chmod: "755",
        },
        Step::Cmd {
            desc: "remove rayhunter init".into(),
            command: format!("rm -f {RAYHUNTER_INIT}"),
        },
        Step::Cmd {
            // Only the files install deploys, by name (T-OR-174).
            desc: "remove daemon and config".into(),
            command: format!("rm -f {DAEMON_REMOTE} {CONFIG_REMOTE}"),
        },
        Step::Cmd {
            // `rmdir`, never `rm -rf`: install deploys nothing into these, and
            // upstream's installer keeps its Wi-Fi client helpers (wpa_supplicant,
            // wpa_cli, iw) in bin/, so a directory that is not empty stays. A
            // symlink is left alone. The loop's status is 0 either way: a kept
            // directory is the intended outcome, not a failure. A non-empty dir
            // is reported as "kept non-empty"; an *empty* dir whose rmdir still
            // fails (read-only fs, no permission) is reported separately rather
            // than mislabelled as non-empty (T-OR-234).
            desc: "remove the install dirs if empty".into(),
            command: format!(
                "for d in {}; do if [ -d \"$d\" ] && [ ! -L \"$d\" ]; then \
                 if [ -n \"$(ls -A \"$d\" 2>/dev/null)\" ]; then echo \"kept non-empty $d\"; \
                 else rmdir \"$d\" 2>/dev/null || echo \"kept (rmdir failed) $d\"; fi; fi; done",
                INSTALL_DIRS.join(" ")
            ),
        },
        Step::Cmd {
            desc: "flush to flash".into(),
            command: "sync".into(),
        },
        Step::Cmd {
            desc: "reboot".into(),
            command: "reboot".into(),
        },
    ]
}

/// Available kibibytes parsed from a busybox `df -k <mount>`, validated to be a
/// well-formed df row FOR `mount` (fail closed otherwise). The row is
/// `Filesystem 1K-blocks Used Available Use% Mounted`; a long filesystem name may
/// wrap to its own line, so anchor from the END and check: all six columns are
/// present (the filesystem name included), last token == mount, Use% is
/// `<digits>%`, and the three size columns are plain decimal numbers. The mount
/// check also catches an unmounted `/data` that silently resolved to `/`.
pub fn parse_df_available_kb(df_output: &str, mount: &str) -> Option<u64> {
    let toks: Vec<&str> = df_output
        .lines()
        .skip(1) // header
        .flat_map(|l| l.split_whitespace())
        .collect();
    let n = toks.len();
    if n < 6 || toks[n - 1] != mount {
        return None;
    }
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !toks[n - 2].strip_suffix('%').is_some_and(digits) {
        return None;
    }
    let num = |s: &str| {
        Some(s)
            .filter(|s| digits(s))
            .and_then(|s| s.parse::<u64>().ok())
    };
    num(toks[n - 5])?; // 1K-blocks must be numeric
    num(toks[n - 4])?; // Used must be numeric
    num(toks[n - 3]) // Available
}

/// Bytes of headroom `/data` must have for the plan's writes landing there (each
/// staged full-size as `.orx-new` before the mv) plus an 8 MiB slack. Only `/data`
/// is preflighted: that is the #1192 failure mode (captures filling it), whereas
/// the `/etc/init.d` init scripts are a few KiB and a full rootfs simply fails
/// the atomic write. Uninstall writes nothing to `/data`, so it is not gated.
fn space_needs(steps: &[Step]) -> Option<(&'static str, u64)> {
    // `/data/` with the slash: a path on another mount such as `/data2/x` is
    // not on the partition being checked.
    let data: u64 = steps
        .iter()
        .filter_map(|s| match s {
            Step::Put { remote, bytes, .. } if remote.starts_with("/data/") => {
                Some(bytes.len() as u64)
            }
            _ => None,
        })
        .fold(0u64, u64::saturating_add);
    const SLACK: u64 = 8 * 1024 * 1024;
    (data > 0).then(|| ("/data", data.saturating_add(SLACK)))
}

/// Device shell output for an error message: untrusted, so control characters
/// (an ANSI escape could rewrite the terminal) and invisible/BiDi characters are
/// dropped, keeping only newline and tab, and the length is capped (with a
/// visible marker) so a runaway command cannot flood the terminal.
fn san_output(s: &str) -> String {
    const MAX: usize = 2000;
    let mut clean = s.trim().chars().filter(|&c| {
        c == '\n' || c == '\t' || (!c.is_control() && !crate::check::is_invisible_format(c))
    });
    let mut out: String = clean.by_ref().take(MAX).collect();
    if clean.next().is_some() {
        out.push_str("...");
    }
    out
}

/// Refuse the write if `mount` has less than `need` bytes free on the device.
fn check_free_space(shell: &mut dyn Shell, mount: &str, need: u64) -> Result<(), String> {
    let r = shell.run(&format!("df -k {mount}"))?;
    if r.status != 0 {
        return Err(format!(
            "df {mount} failed (status {}): {}",
            r.status,
            san_output(&r.output)
        ));
    }
    let avail_kb = parse_df_available_kb(&r.output, mount).ok_or_else(|| {
        format!(
            "could not parse free space for {mount}: {}",
            san_output(&r.output)
        )
    })?;
    let avail = avail_kb.saturating_mul(1024);
    if avail < need {
        return Err(format!(
            "{mount} has {} KiB free but the install needs {} KiB there -- free space first (#1192)",
            avail_kb,
            need.div_ceil(1024)
        ));
    }
    Ok(())
}

/// Validate every step's interpolated fields before anything touches the
/// device (including the free-space `df`): a `Put` remote must be a safe path
/// and its mode three or four octal digits.
fn validate_steps(steps: &[Step]) -> Result<(), String> {
    for s in steps {
        if let Step::Put { remote, chmod, .. } = s {
            if !safe_remote(remote) {
                return Err(format!("unsafe remote path in plan: {remote:?}"));
            }
            // execute is pub; defend the interpolated mode even though the
            // plans only ever pass "755"/"644"/"600".
            if !((3..=4).contains(&chmod.len())
                && chmod.bytes().all(|b| (b'0'..=b'7').contains(&b)))
            {
                return Err(format!("invalid chmod mode in plan: {chmod:?}"));
            }
        }
    }
    Ok(())
}

/// Whether an error from running `reboot` means the device dropped the link
/// AFTER the command was sent (the expected success: reboot never returns a
/// status). A failure to connect or to send the command is NOT success.
fn reboot_dropped_link(err: &str) -> bool {
    crate::transport::is_dropped_link(err)
}

/// Execute a plan. Enforces the backup gate first. With `apply = false` it prints
/// the plan and makes no device change. Each `Put` is atomic: send to
/// `<remote>.orx-new`, chmod it, then `mv` into place.
pub fn execute(
    shell: &mut dyn Shell,
    steps: &[Step],
    gate: impl FnOnce() -> Result<(), String>,
    apply: bool,
) -> Result<(), String> {
    gate().map_err(|e| format!("backup gate not satisfied, refusing to proceed: {e}"))?;
    validate_steps(steps)?;
    // Free-space preflight before any write (apply only): a full /data wedged the
    // daemon and the hotspot (#1192), and the atomic staging writes a full copy of
    // each file to `<path>.orx-new` before the mv.
    if apply && let Some((mount, need)) = space_needs(steps) {
        check_free_space(shell, mount, need)?;
    }
    for s in steps {
        if !apply {
            println!("  [dry-run] {}", s.describe());
            continue;
        }
        println!("  {}", s.describe());
        match s {
            Step::Put {
                remote,
                bytes,
                chmod,
                ..
            } => {
                // (remote and chmod were validated by validate_steps above.)
                let tmp = format!("{remote}.orx-new");
                // cleanup helper: a partial/failed write must never leave a stray
                // temp (a 16 MB daemon temp on /data can wedge the daemon+AP, #1192).
                // An `rm` needs seconds, not the long transfer timeout; every
                // cleanup is followed by returning the error, so the shorter
                // timeout never applies to a later transfer.
                let cleanup = |sh: &mut dyn Shell| {
                    sh.set_timeout(Duration::from_secs(30));
                    let _ = sh.run(&format!("rm -f {tmp}"));
                };
                if let Err(e) = shell.send_file(&tmp, bytes) {
                    cleanup(shell);
                    return Err(e);
                }
                match shell.run(&format!("chmod {chmod} {tmp}")) {
                    Ok(c) if c.status == 0 => {}
                    Ok(c) => {
                        cleanup(shell);
                        return Err(format!("chmod {chmod} {tmp} failed: {}", c.output.trim()));
                    }
                    Err(e) => {
                        cleanup(shell);
                        return Err(format!("chmod {chmod} {tmp}: {e}"));
                    }
                }
                match shell.run(&format!("mv -f {tmp} {remote}")) {
                    Ok(m) if m.status == 0 => {}
                    Ok(m) => {
                        cleanup(shell);
                        return Err(format!("mv {tmp} {remote} failed: {}", m.output.trim()));
                    }
                    Err(e) => {
                        cleanup(shell);
                        return Err(format!("mv {tmp} {remote}: {e}"));
                    }
                }
            }
            Step::Cmd { command, .. } => {
                if command.trim() == "reboot" {
                    // reboot drops the link without a clean close: a disconnect or
                    // read timeout AFTER the command was sent is the EXPECTED
                    // success. Bound it so orx cannot block for the long transfer
                    // timeout. A non-zero exit, or failing to connect or to send
                    // the command at all, is a failure (the device did not reboot).
                    shell.set_timeout(Duration::from_secs(10));
                    match shell.run("reboot") {
                        Ok(r) if r.status != 0 => {
                            return Err(format!(
                                "reboot returned status {}: {}",
                                r.status,
                                san_output(&r.output)
                            ));
                        }
                        Ok(_) => println!("  device rebooting"),
                        Err(e) if reboot_dropped_link(&e) => println!("  device rebooting"),
                        Err(e) => {
                            return Err(format!("reboot was not delivered to the device: {e}"));
                        }
                    }
                    continue;
                }
                let r = shell.run(command)?;
                if r.status != 0 {
                    return Err(format!(
                        "step failed (status {}): {} :: {}",
                        r.status,
                        command,
                        san_output(&r.output)
                    ));
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::transport::CmdResult;
    use crate::transport::fake::FakeShell;

    /// A FakeShell that answers `df -k` with ample free space on /data and /.
    fn shell_with_space() -> FakeShell {
        let mut sh = FakeShell::default();
        let mk = |avail_kb: u64, mount: &str| CmdResult {
            output: format!(
                "Filesystem 1K-blocks Used Available Use% Mounted on\nubi0:x 500000 1000 {avail_kb} 1% {mount}\n"
            ),
            status: 0,
        };
        sh.responses
            .insert("df -k /data".into(), mk(150_000, "/data"));
        sh
    }

    #[test]
    fn parse_df_available_handles_normal_and_wrapped() {
        let normal = "Filesystem 1K-blocks Used Available Use% Mounted on\nubi0:data 200000 50000 150000 25% /data\n";
        assert_eq!(parse_df_available_kb(normal, "/data"), Some(150000));
        // busybox wraps a long filesystem name onto its own line.
        let wrapped = "Filesystem 1K-blocks Used Available Use% Mounted on\nubi0:userdata-very-long-name\n 200000 50000 150000 25% /data\n";
        assert_eq!(parse_df_available_kb(wrapped, "/data"), Some(150000));
        assert_eq!(parse_df_available_kb("garbage", "/data"), None);
        // Mountpoint mismatch (e.g. /data unmounted, df fell back to /) -> None.
        assert_eq!(parse_df_available_kb(normal, "/"), None);
        // Malformed Use% or non-numeric column -> None (fail closed).
        let bad_pct = "H\nubi0:data 200000 50000 150000 25 /data\n";
        assert_eq!(parse_df_available_kb(bad_pct, "/data"), None);
        let bad_num = "H\nubi0:data X 50000 150000 25% /data\n";
        assert_eq!(parse_df_available_kb(bad_num, "/data"), None);
    }

    #[test]
    fn execute_refuses_on_insufficient_space() {
        let mut sh = FakeShell::default();
        sh.responses.insert(
            "df -k /data".into(),
            CmdResult {
                output: "Filesystem 1K-blocks Used Available Use% Mounted on\nubi0:x 200000 199000 1000 99% /data\n".into(),
                status: 0,
            },
        );
        let d = tmp();
        write_artifacts(&d);
        let err = execute(&mut sh, &plan(&d), || Ok(()), true).unwrap_err();
        assert!(err.contains("free") && err.contains("/data"), "got: {err}");
        assert!(sh.fs.is_empty()); // refused before any write
    }

    #[test]
    fn render_config_sets_device_once_in_root_before_sections() {
        let t = "# cat config.toml\nport = 8080\n# device = \"orbic\"\nui_level = 1\n[analyzers]\nx = true\n";
        let c = render_config(t);
        assert!(!c.contains("# cat config.toml"));
        assert_eq!(c.matches("device = \"orbic\"").count(), 1);
        // device must be BEFORE the [analyzers] section (root table).
        assert!(c.find("device = \"orbic\"").unwrap() < c.find("[analyzers]").unwrap());
        assert!(!c.contains("# device"));
    }

    #[test]
    fn render_config_inserts_before_section_when_absent() {
        let c = render_config("port = 8080\n[analyzers]\nx = true\n");
        assert_eq!(c.matches("device = \"orbic\"").count(), 1);
        assert!(c.find("device = \"orbic\"").unwrap() < c.find("[analyzers]").unwrap());
    }

    #[test]
    fn device_output_in_errors_is_sanitized() {
        let s = san_output("  ok\x1b[2J\u{9b}31m\u{202e}x\nline2\tz\r\n");
        assert_eq!(s, "ok[2J31mx\nline2\tz");
        let long = san_output(&"a".repeat(5000));
        assert!(long.ends_with("...") && long.len() == 2003);
    }

    #[test]
    fn check_init_script_rejects_bad_scripts() {
        assert!(check_init_script(b"#!/bin/sh\nexit 0\n", "x").is_ok());
        // A bare shebang has nothing to run at boot (agy PR #6).
        assert!(check_init_script(b"#!/bin/sh\n", "x").is_err());
        assert!(check_init_script(b"not a script", "x").is_err());
        // CRLF is reported as CRLF, not as a wrong shebang.
        let crlf = check_init_script(b"#!/bin/sh\r\nexit 0\r\n", "x").unwrap_err();
        assert!(crlf.contains("CRLF"), "{crlf}");
        assert!(check_init_script(b"", "x").is_err());
    }

    /// A minimal buffer that passes is_arm32_elf (header only; not runnable).
    fn fake_arm_elf() -> Vec<u8> {
        let mut b = vec![0u8; 2048];
        b[..4].copy_from_slice(b"\x7fELF");
        b[4] = 1; // ELFCLASS32
        b[5] = 1; // little-endian
        b[16] = 2; // e_type = ET_EXEC
        b[18] = 40; // EM_ARM (little end of e_machine)
        b
    }

    /// An ARM32 ELF whose section-header table has, optionally, a SHT_SYMTAB.
    fn elf_with_sections(with_symtab: bool) -> Vec<u8> {
        let mut b = fake_arm_elf();
        let shoff = 512usize;
        let shentsize = 40usize;
        let n = if with_symtab { 2 } else { 1 };
        b[0x20..0x24].copy_from_slice(&(shoff as u32).to_le_bytes()); // e_shoff
        b[0x2e..0x30].copy_from_slice(&(shentsize as u16).to_le_bytes()); // e_shentsize
        b[0x30..0x32].copy_from_slice(&(n as u16).to_le_bytes()); // e_shnum
        // Section 0: NULL (sh_type 0); section 1 (optional): SHT_SYMTAB (2).
        if with_symtab {
            let off = shoff + shentsize; // second header
            b[off + 4..off + 8].copy_from_slice(&2u32.to_le_bytes());
        }
        b
    }

    #[test]
    fn elf32_symbol_table_detection() {
        assert_eq!(elf32_symbol_table(&elf_with_sections(true)), Some(true));
        assert_eq!(elf32_symbol_table(&elf_with_sections(false)), Some(false));
        assert_eq!(elf32_symbol_table(&fake_arm_elf()), Some(false)); // no section headers
        // A section table pointing past EOF is corrupt -> None (caller fails closed).
        let mut trunc = elf_with_sections(true);
        trunc[0x20..0x24].copy_from_slice(&0x7fff_ffffu32.to_le_bytes()); // e_shoff past EOF
        assert_eq!(elf32_symbol_table(&trunc), None);
        assert!(daemon_is_unstripped(&trunc).is_err());
        // Too short to be a valid ELF32 we vet -> None (not Some(false)).
        assert_eq!(elf32_symbol_table(&[0u8; 20]), None);
        // e_shentsize != 40 -> None.
        let mut bad_ent = elf_with_sections(true);
        bad_ent[0x2e..0x30].copy_from_slice(&8u16.to_le_bytes());
        assert_eq!(elf32_symbol_table(&bad_ent), None);
        // A huge e_shnum pushing the table past EOF -> None, even though a
        // SHT_SYMTAB sits early (no partial scan / early accept).
        let mut big = elf_with_sections(true);
        big[0x30..0x32].copy_from_slice(&0xffffu16.to_le_bytes());
        assert_eq!(elf32_symbol_table(&big), None);
        // e_shoff == 0 but e_shnum != 0 is inconsistent -> None.
        let mut incons = fake_arm_elf();
        incons[0x30..0x32].copy_from_slice(&3u16.to_le_bytes());
        assert_eq!(elf32_symbol_table(&incons), None);
        // daemon_is_unstripped validates ELF identity itself: a non-ELF buffer
        // (e.g. all zero) is rejected, not read as a clean stripped release.
        assert!(daemon_is_unstripped(&[0u8; 2048]).is_err());
        assert_eq!(daemon_is_unstripped(&fake_arm_elf()), Ok(false));
        assert_eq!(daemon_is_unstripped(&elf_with_sections(true)), Ok(true));
    }

    #[test]
    fn verify_daemon_against_sums_cases() {
        let d = tmp();
        let daemon = d.join("rayhunter-daemon");
        std::fs::write(&daemon, [7u8; 2048]).unwrap();
        let bytes = [7u8; 2048];
        // No SHA256SUMS -> Ok(false) (cannot verify).
        assert_eq!(verify_daemon_against_sums(&daemon, &bytes), Ok(false));
        // Matching entry -> Ok(true), across the formats sha256sum / the release
        // workflow (`./` prefix) / binary mode (`*`) produce.
        let good = crate::sha256::hex(&[7u8; 2048]);
        for line in [
            format!("{good}  rayhunter-daemon\n"),   // build.sh text mode
            format!("{good}  ./rayhunter-daemon\n"), // release workflow (sha256sum -- ./*)
            format!("{good} *rayhunter-daemon\n"),   // binary mode
        ] {
            std::fs::write(d.join("SHA256SUMS"), &line).unwrap();
            assert_eq!(
                verify_daemon_against_sums(&daemon, &bytes),
                Ok(true),
                "line: {line:?}"
            );
        }
        // Wrong hash -> Err.
        std::fs::write(
            d.join("SHA256SUMS"),
            format!("{}  rayhunter-daemon\n", "0".repeat(64)),
        )
        .unwrap();
        assert!(verify_daemon_against_sums(&daemon, &bytes).is_err());
        // Present but daemon not listed -> Err.
        std::fs::write(d.join("SHA256SUMS"), format!("{good}  something-else\n")).unwrap();
        assert!(verify_daemon_against_sums(&daemon, &bytes).is_err());
        // A corrupt line with a multi-byte char straddling byte 64 must not panic
        // (fail-closed on file input); the valid line is still found.
        let junk = format!("{}\u{00e9}junk\n", "a".repeat(63)); // 'é' spans bytes 63-64
        std::fs::write(
            d.join("SHA256SUMS"),
            format!("{junk}{good}  rayhunter-daemon\n"),
        )
        .unwrap();
        assert_eq!(verify_daemon_against_sums(&daemon, &bytes), Ok(true));
        // Uppercase hex digest still matches (case-insensitive).
        std::fs::write(
            d.join("SHA256SUMS"),
            format!("{}  rayhunter-daemon\n", good.to_uppercase()),
        )
        .unwrap();
        assert_eq!(verify_daemon_against_sums(&daemon, &bytes), Ok(true));
        // Duplicate entries for the daemon -> ambiguous -> Err.
        std::fs::write(
            d.join("SHA256SUMS"),
            format!("{good}  rayhunter-daemon\n{good}  ./rayhunter-daemon\n"),
        )
        .unwrap();
        assert!(verify_daemon_against_sums(&daemon, &bytes).is_err());
        // A SHA-512 line (128 hex, no valid 2-char separator at byte 64) is not a match.
        std::fs::write(
            d.join("SHA256SUMS"),
            format!("{}  rayhunter-daemon\n", "a".repeat(128)),
        )
        .unwrap();
        assert!(verify_daemon_against_sums(&daemon, &bytes).is_err());
        // An entry under a different directory (not just a leading `./`) is for a
        // different file -> not a match -> Err.
        std::fs::write(
            d.join("SHA256SUMS"),
            format!("{good}  other/dir/rayhunter-daemon\n"),
        )
        .unwrap();
        assert!(verify_daemon_against_sums(&daemon, &bytes).is_err());
        // A broken-symlink SHA256SUMS must fail closed (not be treated as absent).
        #[cfg(unix)]
        {
            let link = d.join("SHA256SUMS");
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink(d.join("does-not-exist"), &link).unwrap();
            assert!(verify_daemon_against_sums(&daemon, &bytes).is_err());
            let _ = std::fs::remove_file(&link);
        }
    }

    fn write_artifacts(d: &Path) {
        std::fs::write(d.join("daemon"), fake_arm_elf()).unwrap();
        std::fs::write(
            d.join("rayhunter_daemon"),
            b"#!/bin/sh\n/data/rayhunter/rayhunter-daemon &\n",
        )
        .unwrap();
        std::fs::write(d.join("config.toml.in"), b"port = 8080\n").unwrap();
    }

    /// A synthetic stand-in for the RC400L's stock `/etc/init.d/misc-daemon` with
    /// the same structure and exact anchor bytes (the real script is not committed).
    pub(crate) fn sample_stock() -> Vec<u8> {
        b"#!/bin/sh\n\nset -e\n\ncase \"$1\" in\n  start)\n\
        \x20       if [ -f /etc/init.d/start_atfwd_daemon ]\n        then\n\
        \x20          /etc/init.d/start_atfwd_daemon start\n        fi\n\n\
        \x20       if [ -f /etc/init.d/start_stop_qti_ppp_le ]\n        then\n\
        \x20          /etc/init.d/start_stop_qti_ppp_le start\n        fi\n        ;;\n  stop)\n\
        \x20       if [ -f /etc/init.d/start_loc_launcher ]\n        then\n\
        \x20          /etc/init.d/start_loc_launcher stop\n        fi\n\n\
        \x20       if [ -f /etc/init.d/init_qcom_audio ]\n        then\n\
        \x20           /etc/init.d/init_qcom_audio stop\n        fi\n        ;;\nesac\n"
            .to_vec()
    }

    #[test]
    fn hook_insert_then_remove_round_trips_exactly() {
        let stock = sample_stock();
        let hooked = insert_hook(&stock).unwrap();
        // Every stock byte is preserved; exactly the two blocks are added.
        assert_eq!(
            hooked.len(),
            stock.len() + HOOK_START_BLOCK.len() + HOOK_STOP_BLOCK.len()
        );
        let text = String::from_utf8(hooked.clone()).unwrap();
        let start_at = text.find("rayhunter_daemon start").unwrap();
        let stop_at = text.find("rayhunter_daemon stop").unwrap();
        assert!(start_at > text.find("start_atfwd_daemon start").unwrap());
        assert!(start_at < text.find("start_stop_qti_ppp_le start").unwrap());
        assert!(stop_at > text.find("start_loc_launcher stop").unwrap());
        assert!(stop_at < text.find("init_qcom_audio stop").unwrap());
        assert_eq!(remove_hook(&hooked).unwrap(), stock);
    }

    #[test]
    fn insert_hook_refuses_hooked_unrecognised_and_ambiguous_scripts() {
        let stock = sample_stock();
        // Already hooked: never hook twice.
        let hooked = insert_hook(&stock).unwrap();
        assert!(
            insert_hook(&hooked)
                .unwrap_err()
                .contains("already references")
        );
        // Unrecognised firmware: no anchor -> refuse rather than guess.
        let bare = b"#!/bin/sh\ncase \"$1\" in start) ;; stop) ;; esac\n";
        assert!(
            insert_hook(bare)
                .unwrap_err()
                .contains("no start_atfwd_daemon")
        );
        // Duplicated anchor -> ambiguous -> refuse.
        let mut dup = stock.clone();
        dup.extend_from_slice(HOOK_START_ANCHOR);
        assert!(insert_hook(&dup).unwrap_err().contains("anchors"));
        // Out of order (stop case before start case) -> refuse.
        let swapped = [
            b"#!/bin/sh\n".as_slice(),
            HOOK_STOP_ANCHOR,
            HOOK_START_ANCHOR,
        ]
        .concat();
        assert!(insert_hook(&swapped).unwrap_err().contains("out of order"));
        // Anchors sharing a newline (the stop anchor's leading "\n" is the start
        // anchor's last byte): end offsets are ordered, but they overlap -> refuse.
        let overlapping = [
            b"#!/bin/sh".as_slice(),
            HOOK_START_ANCHOR,
            &HOOK_STOP_ANCHOR[1..],
        ]
        .concat();
        assert!(insert_hook(&overlapping).unwrap_err().contains("overlap"));
    }

    #[test]
    fn remove_hook_refuses_foreign_or_partial_hooks() {
        let stock = sample_stock();
        let hooked = insert_hook(&stock).unwrap();
        // Different indentation: not our hook.
        let foreign = String::from_utf8(hooked.clone())
            .unwrap()
            .replace(
                "           /etc/init.d/rayhunter_daemon start",
                "  /etc/init.d/rayhunter_daemon start",
            )
            .into_bytes();
        assert!(remove_hook(&foreign).is_err());
        // Only the start block present.
        let partial = String::from_utf8(stock.clone())
            .unwrap()
            .replacen(
                std::str::from_utf8(HOOK_START_ANCHOR).unwrap(),
                &format!(
                    "{}{}",
                    std::str::from_utf8(HOOK_START_ANCHOR).unwrap(),
                    std::str::from_utf8(HOOK_START_BLOCK).unwrap()
                ),
                1,
            )
            .into_bytes();
        assert!(remove_hook(&partial).is_err());
        // Start and stop blocks swapped: neither canonical pair is present.
        let start_block = std::str::from_utf8(HOOK_START_BLOCK).unwrap();
        let stop_block = std::str::from_utf8(HOOK_STOP_BLOCK).unwrap();
        let swapped = String::from_utf8(hooked.clone())
            .unwrap()
            .replacen(start_block, "@@START@@", 1)
            .replacen(stop_block, start_block, 1)
            .replacen("@@START@@", stop_block, 1)
            .into_bytes();
        assert_ne!(swapped, hooked);
        assert!(remove_hook(&swapped).is_err());
        // CRLF line endings: not a valid init script, never "stripped" to one.
        let crlf = String::from_utf8(hooked.clone())
            .unwrap()
            .replace('\n', "\r\n")
            .into_bytes();
        assert!(remove_hook(&crlf).is_err());
        // An extra rayhunter reference outside the canonical blocks.
        let mut extra = hooked.clone();
        extra.extend_from_slice(b"# rayhunter_daemon\n");
        assert!(
            remove_hook(&extra)
                .unwrap_err()
                .contains("outside the canonical hook")
        );
    }

    /// Golden check against the real RC400L scripts, which are not committed:
    /// `ORX_STOCK_MISC=<stock> ORX_HOOKED_MISC=<hooked> cargo test -- --ignored`.
    /// Proves the derived hook is byte-identical to the script the device boots.
    #[test]
    #[ignore]
    fn device_misc_daemon_golden_round_trip() {
        // Only runs when asked for (`--ignored`), so missing inputs are a failure,
        // never a silent pass.
        let s = std::env::var("ORX_STOCK_MISC").expect("set ORX_STOCK_MISC to the stock script");
        let h = std::env::var("ORX_HOOKED_MISC").expect("set ORX_HOOKED_MISC to the hooked script");
        let stock = std::fs::read(s).unwrap();
        let hooked = std::fs::read(h).unwrap();
        assert!(
            check_boot_verified_hook(&stock, &hooked, false) == Ok(HookVerification::BootVerified),
            "real scripts must pass the boot-verified gate"
        );
        assert_eq!(
            insert_hook(&stock).unwrap(),
            hooked,
            "insert_hook(stock) != device script"
        );
        assert_eq!(
            remove_hook(&hooked).unwrap(),
            stock,
            "remove_hook(device) != stock"
        );
        assert_eq!(stock_of(&hooked).unwrap(), stock);
    }

    #[test]
    fn stock_of_passes_stock_strips_canonical_and_refuses_foreign() {
        let stock = sample_stock();
        assert_eq!(stock_of(&stock).unwrap(), stock);
        assert_eq!(stock_of(&insert_hook(&stock).unwrap()).unwrap(), stock);
        assert!(stock_of(b"#!/bin/sh\n/etc/init.d/rayhunter_daemon start\n").is_err());
    }

    #[test]
    fn is_arm32_elf_accepts_arm_rejects_others() {
        assert!(is_arm32_elf(&fake_arm_elf()));
        assert!(!is_arm32_elf(&[0u8; 2048])); // no magic
        let mut x86 = fake_arm_elf();
        x86[18] = 0x3e; // EM_X86_64
        assert!(!is_arm32_elf(&x86));
        let mut be = fake_arm_elf();
        be[5] = 2; // big-endian
        assert!(!is_arm32_elf(&be));
    }

    #[test]
    fn check_init_script_rejects_nul_and_non_utf8() {
        assert!(check_init_script(b"#!/bin/sh\n\0bad", "x").is_err());
        assert!(check_init_script(b"#!/bin/sh\n\xff\xfe", "x").is_err());
        assert!(check_init_script(b"#!", "x").is_err()); // 2-byte
    }

    #[test]
    fn install_plan_rejects_wrong_arch_and_unrecognised_stock() {
        let d = tmp();
        write_artifacts(&d);
        // Wrong-arch daemon.
        std::fs::write(d.join("daemon"), [0u8; 2048]).unwrap();
        assert!(plan_res(&d).is_err());
        std::fs::write(d.join("daemon"), fake_arm_elf()).unwrap();
        // A stock misc-daemon from unrecognised firmware (no anchors): refuse
        // rather than overwrite it with a script built for other firmware.
        match install_plan(
            &d.join("daemon"),
            &d.join("rayhunter_daemon"),
            b"#!/bin/sh\nnohook\n",
            ConfigPlan::Write(&d.join("config.toml.in")),
            true,
        ) {
            Err(e) => assert!(e.contains("anchor")),
            Ok(_) => panic!("expected an error for an unrecognised stock misc-daemon"),
        }
    }

    #[test]
    fn install_plan_deploys_stock_plus_canonical_hook() {
        let d = tmp();
        write_artifacts(&d);
        let steps = plan(&d);
        let misc = steps
            .iter()
            .find_map(|s| match s {
                Step::Put { remote, bytes, .. } if remote == MISC_DAEMON => Some(bytes.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(misc, insert_hook(&sample_stock()).unwrap());
    }

    /// The synthetic stock script is not the boot-verified one, so these plans opt
    /// in with `allow_unverified_hook` (the gate itself is tested separately).
    fn plan_res(d: &Path) -> Result<Vec<Step>, String> {
        install_plan(
            &d.join("daemon"),
            &d.join("rayhunter_daemon"),
            &sample_stock(),
            ConfigPlan::Write(&d.join("config.toml.in")),
            true,
        )
    }

    #[test]
    fn install_refuses_a_hook_never_booted_unless_explicitly_allowed() {
        let d = tmp();
        write_artifacts(&d);
        match install_plan(
            &d.join("daemon"),
            &d.join("rayhunter_daemon"),
            &sample_stock(),
            ConfigPlan::Write(&d.join("config.toml.in")),
            false,
        ) {
            Err(e) => assert!(e.contains("boot-verified"), "{e}"),
            Ok(_) => panic!("an unverified stock script must be refused by default"),
        }
        let stock = sample_stock();
        let hooked = insert_hook(&stock).unwrap();
        assert!(check_boot_verified_hook(&stock, &hooked, false).is_err());
        let allowed = check_boot_verified_hook(&stock, &hooked, true).unwrap();
        assert!(matches!(allowed, HookVerification::Unverified { .. }));
        assert!(allowed.warning().unwrap().contains("spare units only"));
        assert_eq!(HookVerification::BootVerified.warning(), None);
    }

    fn plan(d: &Path) -> Vec<Step> {
        plan_res(d).unwrap()
    }

    #[test]
    fn install_plan_order_paths_and_validation() {
        let d = tmp();
        write_artifacts(&d);
        let steps = plan(&d);
        let descs: Vec<String> = steps.iter().map(|s| s.describe()).collect();
        assert!(descs[0].contains("mkdir -p /data/rayhunter"));
        assert!(descs.last().unwrap().contains("reboot"));
        assert!(
            descs
                .iter()
                .any(|x| x.contains("/data/rayhunter/rayhunter-daemon"))
        );
        assert!(descs.iter().any(|x| x.contains("/etc/init.d/misc-daemon")));
        // No device cp stash step.
        assert!(!descs.iter().any(|x| x.contains("misc-daemon.orig")));
        // A non-shebang init script is rejected.
        std::fs::write(d.join("rayhunter_daemon"), b"oops\n").unwrap();
        assert!(plan_res(&d).is_err());
    }

    #[test]
    fn execute_refuses_when_gate_fails() {
        let mut sh = FakeShell::default();
        let steps = uninstall_plan(b"#!/bin/sh\nmisc\n".to_vec());
        let err = execute(&mut sh, &steps, || Err("no backup".into()), true).unwrap_err();
        assert!(err.contains("backup gate not satisfied"));
        assert!(sh.fs.is_empty());
    }

    #[test]
    fn execute_dry_run_writes_nothing() {
        let mut sh = FakeShell::default();
        let d = tmp();
        write_artifacts(&d);
        execute(&mut sh, &plan(&d), || Ok(()), false).unwrap();
        assert!(sh.fs.is_empty());
    }

    #[test]
    fn execute_apply_deploys_atomically_and_verifies() {
        let mut sh = shell_with_space();
        let d = tmp();
        write_artifacts(&d);
        execute(&mut sh, &plan(&d), || Ok(()), true).unwrap();
        // Atomic Put stages to <remote>.orx-new then `mv`s; the FakeShell mv is a
        // run() no-op, so the staged temp is what persists -- assert on it.
        assert_eq!(
            sh.fs
                .get("/data/rayhunter/rayhunter-daemon.orx-new")
                .unwrap()
                .len(),
            2048
        );
        assert!(sh.fs.contains_key("/etc/init.d/misc-daemon.orx-new"));
        assert!(sh.fs.contains_key("/data/rayhunter/config.toml.orx-new"));
    }

    #[test]
    fn stock_misc_daemon_strips_canonical_hook_and_rejects_foreign() {
        let d = tmp();
        // Build a root.tar containing ./etc/init.d/misc-daemon via host tar.
        let make_tar = |body: &[u8]| {
            let root = d.join("tarroot");
            let p = root.join("etc/init.d");
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("misc-daemon"), body).unwrap();
            let status = std::process::Command::new("tar")
                .arg("-cf")
                .arg(d.join("root.tar"))
                .arg("-C")
                .arg(&root)
                .arg("./etc/init.d/misc-daemon")
                .status()
                .unwrap();
            assert!(status.success());
            let _ = std::fs::remove_dir_all(&root);
        };
        // Stock (unhooked) -> extracted as-is.
        make_tar(&sample_stock());
        assert_eq!(stock_misc_daemon(&d).unwrap(), sample_stock());
        // Taken after an install (canonical hook) -> the exact stock is recovered,
        // so a post-install backup is a valid rollback source.
        make_tar(&insert_hook(&sample_stock()).unwrap());
        assert_eq!(stock_misc_daemon(&d).unwrap(), sample_stock());
        // A foreign hook (not ours) -> rejected; never guess at a stock script.
        make_tar(b"#!/bin/sh\nstart() { /etc/init.d/rayhunter_daemon start; }\n");
        assert!(stock_misc_daemon(&d).unwrap_err().contains("hook"));
    }

    #[test]
    fn execute_apply_issues_expected_command_sequence() {
        let mut sh = shell_with_space();
        let d = tmp();
        write_artifacts(&d);
        execute(&mut sh, &plan(&d), || Ok(()), true).unwrap();
        // Ignoring the sha256sum verification calls, the ordered device commands.
        let seq: Vec<&String> = sh
            .cmds
            .iter()
            .filter(|c| !c.starts_with("sha256sum") && !c.starts_with("df "))
            .collect();
        assert!(seq[0].starts_with("mkdir -p /data/rayhunter"));
        assert!(
            seq.iter()
                .any(|c| c.starts_with("chmod 755 /data/rayhunter/rayhunter-daemon.orx-new"))
        );
        assert!(
            seq.iter()
                .any(|c| c.starts_with("mv -f /data/rayhunter/rayhunter-daemon.orx-new"))
        );
        assert_eq!(*seq[seq.len() - 2], "sync");
        assert_eq!(*seq[seq.len() - 1], "reboot");
    }

    #[test]
    fn execute_cleans_up_temp_on_failed_send_file() {
        let mut sh = shell_with_space();
        sh.drop_writes = true; // put drops data -> device sha256 mismatch -> send_file fails
        let d = tmp();
        write_artifacts(&d);
        assert!(execute(&mut sh, &plan(&d), || Ok(()), true).is_err());
        assert!(
            sh.cmds
                .iter()
                .any(|c| c.starts_with("rm -f ") && c.contains(".orx-new"))
        );
    }

    #[test]
    fn execute_rejects_unsafe_remote_and_bad_mode() {
        let mut bad_path = shell_with_space();
        let steps = vec![Step::Put {
            desc: "x".into(),
            remote: "/etc/init.d/misc-daemon; rm -rf /".into(),
            bytes: vec![0u8; 16],
            chmod: "755",
        }];
        assert!(execute(&mut bad_path, &steps, || Ok(()), true).is_err());
        assert!(bad_path.fs.is_empty());

        let mut bad_mode = shell_with_space();
        let steps = vec![Step::Put {
            desc: "x".into(),
            remote: "/data/rayhunter/x".into(),
            bytes: vec![0u8; 16],
            chmod: "7o5",
        }];
        assert!(execute(&mut bad_mode, &steps, || Ok(()), true).is_err());
    }

    #[test]
    fn uninstall_apply_restores_stock_and_removes_our_files() {
        // No df stub: uninstall writes nothing to /data, so it must not need
        // (or run) the free-space preflight at all.
        let mut sh = FakeShell::default();
        let steps = uninstall_plan(b"#!/bin/sh\nstock\n".to_vec());
        execute(&mut sh, &steps, || Ok(()), true).unwrap();
        assert!(sh.fs.contains_key("/etc/init.d/misc-daemon.orx-new"));
        assert!(!sh.cmds.iter().any(|c| c.starts_with("df ")));
        assert!(
            sh.cmds
                .iter()
                .any(|c| c.contains("rm -f /etc/init.d/rayhunter_daemon"))
        );
        assert!(sh.cmds.iter().any(|c| {
            c.contains("rm -f /data/rayhunter/rayhunter-daemon /data/rayhunter/config.toml")
        }));
        assert_eq!(sh.cmds.last().unwrap(), "reboot");
    }

    #[test]
    fn execute_fails_closed_when_df_fails_or_is_unparseable() {
        let d = tmp();
        write_artifacts(&d);
        let mut failed = FakeShell::default();
        failed.responses.insert(
            "df -k /data".into(),
            CmdResult {
                output: "df: /data: No such file or directory".into(),
                status: 1,
            },
        );
        let err = execute(&mut failed, &plan(&d), || Ok(()), true).unwrap_err();
        assert!(err.contains("df /data failed"), "{err}");
        assert!(failed.fs.is_empty());
        let mut garbled = FakeShell::default();
        garbled.responses.insert(
            "df -k /data".into(),
            CmdResult {
                output: "Filesystem 1K-blocks Used Available Use% Mounted on\n0 0 0% /data\n"
                    .into(),
                status: 0,
            },
        );
        let err = execute(&mut garbled, &plan(&d), || Ok(()), true).unwrap_err();
        assert!(err.contains("could not parse"), "{err}");
        assert!(garbled.fs.is_empty());
    }

    #[test]
    fn df_rows_need_every_column_and_data_prefix_is_exact() {
        // Five tokens: the filesystem column is missing.
        let five = "H\n200000 50000 150000 25% /data\n";
        assert_eq!(parse_df_available_kb(five, "/data"), None);
        let signed = "H\nubi0:data 200000 50000 +150000 25% /data\n";
        assert_eq!(parse_df_available_kb(signed, "/data"), None);
        let steps = vec![Step::Put {
            desc: "x".into(),
            remote: "/data2/x".into(),
            bytes: vec![0u8; 4096],
            chmod: "600",
        }];
        assert_eq!(space_needs(&steps), None, "/data2 is not /data");
    }

    #[test]
    fn unsafe_steps_are_refused_before_any_device_command() {
        let mut sh = shell_with_space();
        let steps = vec![Step::Put {
            desc: "x".into(),
            remote: "/data/x;reboot".into(),
            bytes: vec![0u8; 16],
            chmod: "600",
        }];
        assert!(execute(&mut sh, &steps, || Ok(()), true).is_err());
        assert!(sh.cmds.is_empty(), "not even df ran: {:?}", sh.cmds);
    }

    #[test]
    fn init_scripts_need_an_exact_sh_shebang_and_a_body() {
        assert!(check_init_script(b"#!/bin/sh\necho ok\n", "x").is_ok());
        assert!(check_init_script(b"#!/bin/sh -e\necho ok\n", "x").is_ok());
        assert!(check_init_script(b"#! /bin/sh\necho ok\n", "x").is_ok());
        assert!(check_init_script(b"#!/bin/sh\n\n", "x").is_err(), "no body");
        assert!(check_init_script(b"#!/bin/sh\n# only a comment\n", "x").is_err());
        assert!(check_init_script(b"#!/bin/shx\necho ok\n", "x").is_err());
        assert!(check_init_script(b"#!/usr/bin/sh-wrap\necho\n", "x").is_err());
    }

    #[test]
    fn sha256sums_separator_is_exact() {
        let d = tmp();
        let bytes = b"daemon-bytes";
        let sha = crate::sha256::hex(bytes);
        std::fs::write(d.join("daemon"), bytes).unwrap();
        // Three spaces: the name would start with a space -- a different file.
        std::fs::write(d.join("SHA256SUMS"), format!("{sha}   daemon\n")).unwrap();
        assert!(verify_daemon_against_sums(&d.join("daemon"), bytes).is_err());
        std::fs::write(d.join("SHA256SUMS"), format!("{sha}  daemon\n")).unwrap();
        assert_eq!(
            verify_daemon_against_sums(&d.join("daemon"), bytes),
            Ok(true)
        );
    }

    #[test]
    fn elf_section_table_bounds_and_extended_numbering() {
        // A section table that overlaps the ELF header is malformed.
        let mut b = elf_with_sections(false);
        b[0x20..0x24].copy_from_slice(&0x10u32.to_le_bytes());
        assert_eq!(elf32_symbol_table(&b), None);
        // Extended numbering: e_shnum == 0, the count lives in section 0's sh_size.
        let mut b = elf_with_sections(true);
        b[0x30..0x32].copy_from_slice(&0u16.to_le_bytes());
        b[512 + 0x14..512 + 0x18].copy_from_slice(&2u32.to_le_bytes());
        assert_eq!(elf32_symbol_table(&b), Some(true));
        // ... and a zero count there too is corrupt.
        b[512 + 0x14..512 + 0x18].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(elf32_symbol_table(&b), None);
    }

    #[test]
    fn plan_daemon_bytes_finds_the_pushed_daemon_only() {
        let d = tmp();
        write_artifacts(&d);
        let steps = plan(&d);
        assert_eq!(plan_daemon_bytes(&steps), Some(fake_arm_elf().as_slice()));
        assert_eq!(
            plan_daemon_bytes(&uninstall_plan(b"#!/bin/sh\nx\n".to_vec())),
            None
        );
    }

    #[test]
    fn a_wrong_hook_on_the_verified_stock_is_refused_even_when_allowed() {
        let stock = BOOT_VERIFIED_STOCK_MISC_SHA256.to_string();
        let wrong = "0".repeat(64);
        for allow in [false, true] {
            let e = check_hook_shas(stock.clone(), &wrong, allow).unwrap_err();
            assert!(e.contains("not the boot-verified hooked script"), "{e}");
        }
        assert_eq!(
            check_hook_shas(stock, BOOT_VERIFIED_HOOKED_MISC_SHA256, false),
            Ok(HookVerification::BootVerified)
        );
    }

    #[test]
    fn reboot_success_is_only_a_dropped_link_after_sending() {
        assert!(reboot_dropped_link("read: deadline exceeded before marker"));
        assert!(reboot_dropped_link(
            "read: Connection reset by peer (os error 104)"
        ));
        assert!(reboot_dropped_link("no end marker in device output"));
        assert!(!reboot_dropped_link(
            "connect 192.168.1.1:24: Connection refused"
        ));
        assert!(!reboot_dropped_link("write: Broken pipe (os error 32)"));
    }

    #[test]
    fn stock_misc_daemon_accepts_a_member_without_the_dot_prefix() {
        let d = tmp();
        let root = d.join("tarroot");
        std::fs::create_dir_all(root.join("etc/init.d")).unwrap();
        std::fs::write(root.join("etc/init.d/misc-daemon"), sample_stock()).unwrap();
        let ok = std::process::Command::new("tar")
            .arg("-cf")
            .arg(d.join("root.tar"))
            .arg("-C")
            .arg(&root)
            .arg("etc/init.d/misc-daemon")
            .status()
            .unwrap()
            .success();
        assert!(ok);
        assert_eq!(stock_misc_daemon(&d).unwrap(), sample_stock());
    }

    fn tmp() -> crate::testutil::TestDir {
        crate::testutil::TestDir::new("install")
    }

    // --- T-OR-173: keep the device config ---

    fn probe_reply(output: &str, status: i32) -> FakeShell {
        let mut sh = FakeShell::default();
        sh.responses.insert(
            CONFIG_PROBE.into(),
            CmdResult {
                output: output.into(),
                status,
            },
        );
        sh
    }

    #[test]
    fn the_device_config_probe_fails_closed() {
        assert_eq!(
            device_has_config(&mut probe_reply("CFG_PRESENT\n", 0)),
            Ok(true)
        );
        assert_eq!(
            device_has_config(&mut probe_reply("CFG_ABSENT", 0)),
            Ok(false)
        );
        for (out, status) in [
            ("CFG_LINK", 0),
            ("CFG_OTHER", 0),
            ("CFG_PRESENT", 1),
            ("", 0),
            ("sh: [: not found", 0),
            // A shell that echoes the command (which names every token) is not an
            // answer.
            (CONFIG_PROBE, 0),
            ("CFG_PRESENT\nCFG_ABSENT", 0),
        ] {
            assert!(
                device_has_config(&mut probe_reply(out, status)).is_err(),
                "{out:?} / {status}"
            );
        }
    }

    #[test]
    fn install_keeps_an_existing_config_unless_told_otherwise() {
        let (t, c) = (Path::new("template.toml"), Path::new("mine.toml"));
        let no_probe = || -> Result<bool, String> { panic!("must not probe the device") };
        assert_eq!(
            choose_config(Some(c), false, t, no_probe),
            Ok(ConfigPlan::Write(c))
        );
        assert_eq!(
            choose_config(None, true, t, no_probe),
            Ok(ConfigPlan::Write(t))
        );
        assert_eq!(
            choose_config(None, false, t, || Ok(true)),
            Ok(ConfigPlan::Keep)
        );
        assert_eq!(
            choose_config(None, false, t, || Ok(false)),
            Ok(ConfigPlan::Write(t))
        );
        let e = choose_config(None, false, t, || Err("connect refused".into())).unwrap_err();
        assert!(
            e.contains("refusing to install") && e.contains("connect refused"),
            "{e}"
        );
    }

    fn keep_plan(d: &Path) -> Vec<Step> {
        install_plan(
            &d.join("daemon"),
            &d.join("rayhunter_daemon"),
            &sample_stock(),
            ConfigPlan::Keep,
            true,
        )
        .unwrap()
    }

    #[test]
    fn a_kept_config_is_never_written_and_is_rechecked_first() {
        let d = tmp();
        write_artifacts(&d);
        // No template at all: keeping the config never reads one.
        std::fs::remove_file(d.join("config.toml.in")).unwrap();
        let steps = keep_plan(&d);
        assert!(
            !steps
                .iter()
                .any(|s| matches!(s, Step::Put { remote, .. } if remote == CONFIG_REMOTE)),
            "no config write"
        );
        assert!(
            steps[0]
                .describe()
                .contains("keep the device's existing config.toml")
        );
        let mut sh = shell_with_space();
        execute(&mut sh, &steps, || Ok(()), false).unwrap();
        assert!(
            sh.cmds.is_empty() && sh.fs.is_empty(),
            "a dry run sends nothing"
        );
        execute(&mut sh, &steps, || Ok(()), true).unwrap();
        let check = format!("[ -f {CONFIG_REMOTE} ] && [ ! -L {CONFIG_REMOTE} ]");
        let first = sh.cmds.iter().find(|c| !c.starts_with("df ")).unwrap();
        assert_eq!(*first, check, "re-checked before anything else");
        assert!(
            sh.fs
                .contains_key("/data/rayhunter/rayhunter-daemon.orx-new")
        );
        assert!(!sh.fs.contains_key("/data/rayhunter/config.toml.orx-new"));
        // Gone since the probe: the apply stops before any write.
        let mut gone = shell_with_space();
        gone.responses.insert(
            check,
            CmdResult {
                output: String::new(),
                status: 1,
            },
        );
        assert!(execute(&mut gone, &steps, || Ok(()), true).is_err());
        assert!(gone.fs.is_empty(), "nothing written");
    }

    #[test]
    fn a_written_config_still_says_device_orbic() {
        let d = tmp();
        write_artifacts(&d);
        std::fs::write(d.join("mine.toml"), "device = \"tplink\"\nport = 8080\n").unwrap();
        let steps = install_plan(
            &d.join("daemon"),
            &d.join("rayhunter_daemon"),
            &sample_stock(),
            ConfigPlan::Write(&d.join("mine.toml")),
            true,
        )
        .unwrap();
        let config = steps
            .iter()
            .find_map(|s| match s {
                Step::Put { remote, bytes, .. } if remote == CONFIG_REMOTE => Some(bytes.clone()),
                _ => None,
            })
            .expect("the config is written");
        let text = String::from_utf8(config).unwrap();
        assert!(
            text.contains("device = \"orbic\"") && !text.contains("tplink"),
            "{text}"
        );
    }

    // --- T-OR-174: uninstall removes only what install deployed ---

    #[test]
    fn uninstall_never_removes_a_directory_recursively() {
        let steps = uninstall_plan(b"#!/bin/sh\nstock\n".to_vec());
        for s in &steps {
            let d = s.describe();
            assert!(!d.contains("rm -rf") && !d.contains("rm -r "), "{d}");
        }
        // Every file install puts is removed (or restored) by name.
        let all: String = steps.iter().map(|s| s.describe() + "\n").collect();
        for f in [DAEMON_REMOTE, CONFIG_REMOTE, RAYHUNTER_INIT, MISC_DAEMON] {
            assert!(all.contains(f), "{f} not handled:\n{all}");
        }
    }

    #[test]
    fn uninstall_keeps_a_non_empty_install_dir() {
        // The rmdir step, run by the host /bin/sh against a scratch copy of the
        // layout: an empty dir goes, bin/ holding upstream's helpers stays, and
        // the step succeeds either way.
        let d = tmp();
        let root = d.join("rayhunter");
        std::fs::create_dir_all(root.join("scripts")).unwrap();
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::write(root.join("bin/wpa_cli"), b"helper").unwrap();
        let cmd = uninstall_plan(b"#!/bin/sh\nstock\n".to_vec())
            .iter()
            .find_map(|s| match s {
                Step::Cmd { command, .. } if command.contains("rmdir") => Some(command.clone()),
                _ => None,
            })
            .expect("an rmdir step");
        let local = cmd.replace("/data/rayhunter", &root.display().to_string());
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(&local)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert!(!root.join("scripts").exists(), "the empty dir is removed");
        assert_eq!(std::fs::read(root.join("bin/wpa_cli")).unwrap(), b"helper");
        // The non-empty bin/ is reported as non-empty, not as an rmdir failure.
        let msg = String::from_utf8_lossy(&out.stdout);
        assert!(
            msg.contains("kept non-empty"),
            "non-empty dir reported: {msg}"
        );
        assert!(
            !msg.contains("rmdir failed"),
            "empty dirs removed cleanly: {msg}"
        );
        // Run again: nothing left to remove is not an error either.
        let again = std::process::Command::new("sh")
            .arg("-c")
            .arg(&local)
            .status()
            .unwrap();
        assert!(again.success());
    }

    // --- T-OR-190: the installed hook as `orx check --shell` sees it ---

    #[test]
    fn hook_state_tells_missing_ours_and_foreign_apart() {
        use crate::check::Level;
        let stock = sample_stock();
        let (l, m) = hook_state(&stock);
        assert_eq!(l, Level::Fail);
        assert!(m.contains("missing"), "{m}");
        // Our exact hook on a stock script that is not the boot-verified one.
        let (l, m) = hook_state(&insert_hook(&stock).unwrap());
        assert_eq!(l, Level::Warn, "{m}");
        assert!(m.contains("not the boot-verified"), "{m}");
        let foreign = String::from_utf8(insert_hook(&stock).unwrap())
            .unwrap()
            .replace(
                "           /etc/init.d/rayhunter_daemon start",
                "  /etc/init.d/rayhunter_daemon start",
            );
        let (l, m) = hook_state(foreign.as_bytes());
        assert_eq!(l, Level::Fail);
        assert!(m.contains("not intact"), "{m}");
    }
}
