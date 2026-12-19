# Install

Procedure for v1.0.0: Orbic-Rayhunter's build of Rayhunter on an Orbic RC400L running
`ORB400L_V1.2.0_BVZRT`. Until v1.0.0 is released, use the upstream release and the
[official Orbic guide](https://efforg.github.io/rayhunter/orbic.html); this document is the
specification the `orx` subcommands implement (T-OR-032..T-OR-039, [ROADMAP.md](../ROADMAP.md)).
Where an `orx` subcommand does not exist yet, the manual equivalent is given and marked with the
ticket that automates it.

Read [ref-docs/legal-and-ethics.md](../ref-docs/legal-and-ethics.md) first. Rayhunter is
receive-only; captures contain your IMSI and location history. Outside the US, consult a local
attorney before running it.

## Overview

| Step | What | Writes to device? |
|---|---|---|
| 1 | Preflight with `orx doctor` | no |
| 2 | Backup gate | no (shell only) |
| 3 | Install upstream with the network installer (primary) | yes |
| 3b | USB installer fallback (warnings apply) | yes |
| 4 | `orx install` of our `dist/` build | yes |
| 5 | Verify | no |
| 6 | Uninstall / restore | yes |

## Requirements

- Linux host. The upstream installer also runs on macOS and Windows, but the bricked-device
  reports concentrate on Windows with the USB installer
  ([ref-docs/community-installs.md](../ref-docs/community-installs.md) section 3).
- The upstream release asset `rayhunter-v0.13.0-linux-x64.zip` and its `.sha256`, not the
  "Source code" archive ([ref-docs/rayhunter-install-orbic.md](../ref-docs/rayhunter-install-orbic.md)
  section 2).
- This project's release assets: `orx`, `rayhunter-daemon`, `rootshell`, `SHA256SUMS`, or a local
  build per [BUILD.md](BUILD.md).
- The web admin password. On Verizon units it is the 2.4 GHz Wi-Fi password shown in the device
  menu ([ref-docs/rayhunter-install-orbic.md](../ref-docs/rayhunter-install-orbic.md) section 3.1).
- A verified backup ([BACKUP-AND-RECOVERY.md](BACKUP-AND-RECOVERY.md)).
- OTA updates blocked ([BACKUP-AND-RECOVERY.md](BACKUP-AND-RECOVERY.md), OTA blocking).

Handle the admin password without leaving it in shell history:

```sh
read -rs ORX_ADMIN_PW     # bash; fish: read -s ORX_ADMIN_PW
```

## 1. Preflight

```sh
orx doctor                # or: cargo run -p orx-cli -- doctor
```

Expected on a stock unit (measured 2026-11-22, [DEVICE-PROFILE.md](DEVICE-PROFILE.md)):

```text
usb:        <port> 05c6:f626 MDM9207-MTP serial=<redacted> mode=normal ...
stock ui:   192.168.1.1:80 reachable
rayhunter:  192.168.1.1:8080 not running / not installed
```

Stop if the mode is not `normal`, if the stock UI is unreachable, or if the firmware string is not
`ORB400L_V1.2.0_BVZRT`. Other firmware builds are out of scope; record the string for any attempt.

Preflight checks that `orx install` enforces (T-OR-021, T-OR-036):

- [ ] Verified backup present: `orx verify --dir <backup-dir>` (T-OR-035) re-hashes every
      archive against `MANIFEST.txt` and requires rootfs `/` to be `ok`/`ok-live` with a matching
      SHA-256 (manual: `sha256sum -c` against the manifest hashes in the backup directory).
- [ ] Stock `/etc/init.d/misc-daemon` backed up byte for byte. Since v1.9.0 (T-OR-095) install
      no longer copies `upstream/dist/scripts/misc-daemon` over it: it inserts the hook into the
      backed-up stock script, so no stock step can be lost, and it refuses any stock script whose
      hash is not the boot-verified one (see below).
- [ ] Free space on `/data` recorded (`df -h /data` in the shell). Full `/data` has wedged the
      daemon and the hotspot (#1192).
- [ ] OTA block verified.
- [ ] Wi-Fi client mode will stay off (`wifi_enabled = false`): on V1.2.0 it left the AP and web
      UI unreachable in one report (#1033).

## 2. Backup gate

```sh
orx backup --out <dir>    # T-OR-034 (v0.6.0): archive every writable filesystem
orx verify --dir <dir>    # T-OR-035 (v0.7.0): re-hash the archives; the backup gate
```

Every write command (`orx install`, `orx uninstall` and `orx harden --apply`) refuses to run unless
`verify::gate()` passes for the backup directory: a single rootfs `/` entry, every entry in state
`ok`/`ok-live`, and every archive (`root.tar`, `data.tar`, ...) present with the size and SHA-256
the manifest records. `orx verify --dir` reports that gate
plus a per-filesystem result (`ok` / `MISSING` / `not a regular file` / `too small` / `size
mismatch` / `SHA-256 mismatch` / `no size=/sha256= in manifest` / `read error`), and exits
non-zero if any entry fails or the gate is not satisfied. Exit codes: `0` verified, `1`
verification/gate failure, `2` usage or an unreadable/malformed MANIFEST.txt.

`orx backup`/`orx verify` automate this from v0.6.0/v0.7.0; the equivalent manual procedure is
[BACKUP-AND-RECOVERY.md](BACKUP-AND-RECOVERY.md) steps 1-7. Do not continue until the
verification gate (step 4 there, or `orx verify --dir`) passes.

## 3. Install upstream with the network installer (primary)

The default upstream installer `installer orbic` is network-based: it logs in to the stock web
admin (`/goform/GetLoginInfo`, `/goform/login`), uses the command injection in
`/action/SetRemoteAccessCfg` to start a BusyBox `nc` shell on port 24, transfers files with
`nc` on port 8081 verified by `md5sum`, writes the files below and reboots. It never uses USB or
ADB and does not install `/bin/rootshell`
([ref-docs/rayhunter-install-orbic.md](../ref-docs/rayhunter-install-orbic.md) section 3).

```sh
sha256sum -c rayhunter-v0.13.0-linux-x64.zip.sha256
unzip rayhunter-v0.13.0-linux-x64.zip && cd rayhunter-v0.13.0-linux-x64
./installer orbic --admin-password "$ORX_ADMIN_PW"
```

Connect the host to the Orbic by its Wi-Fi AP or by USB tethering; `http://192.168.1.1` must
load the admin page. Whether the installer completes over the RNDIS link alone on Linux is TBD
(on-device); "No session cookie received" was reported with USB-only links on macOS and Windows
(#966, #955).

What it changes on the device:

| Path | Change |
|---|---|
| `/` (`/dev/ubi0_0`) | remounted read-write |
| `/data/rayhunter-data/` | created (real data directory) |
| `/data/rayhunter` | symlink to `/data/rayhunter-data` |
| `/data/rayhunter/rayhunter-daemon` | daemon binary |
| `/data/rayhunter/config.toml` | written from the template only if absent (`--reset-config` overwrites) |
| `/data/rayhunter/bin/` | `wpa_supplicant`, `wpa_cli`, `iw` if not already on the device |
| `/etc/init.d/rayhunter_daemon` | new init script |
| `/etc/init.d/misc-daemon` | **stock file overwritten** with upstream's copy (boot hook) |

No public report covers the current installer on V1.2.0 specifically; it worked on 1.2.6 and
1.3.0 reports, and the 1.2.8 failure at the telnet stage is still open (#901)
([ref-docs/community-installs.md](../ref-docs/community-installs.md) sections 2, 6). Known errors
and fixes:

| Symptom | Action |
|---|---|
| `Login failed with retcode: 201` | wrong admin password |
| `Failed to get login info ... tcp connect error` | host is not on the Orbic network |
| `connection closed before message completed` | retry; reboot the Orbic; try another Wi-Fi adapter (#643, #901) |
| `"exit code 0" not found` | partial prior install or the remount step returning 1 (#693); inspect over `util orbic-shell` before retrying |
| `background nc writer failed ... timed out` | transfer interrupted or low space on `/data` (#946, #955) |

Record the full installer output and the firmware string in the install log (T-OR-022).

## 3b. USB installer fallback (warnings)

Use `installer orbic-usb` only if the network installer is shown not to work on this unit and the
backup is verified. Upstream warns it can brick devices, especially on Windows.

- It sends a USB vendor request that reboots the device into `05c6:f601` (ADB + DIAG + AT,
  RNDIS off), pushes `rootshell` to `/bin/rootshell` and makes it setuid root through
  `AT+SYSCMD` handled by `atfwd_daemon`, then installs the same file set
  ([ref-docs/rayhunter-install-orbic.md](../ref-docs/rayhunter-install-orbic.md) section 4).
- It can leave USB tethering disabled; tethering state lives in `/usrdata/mode.cfg` (`9` restores
  RNDIS plus ADB, `3` disables) ([ref-docs/rayhunter-install-orbic.md](../ref-docs/rayhunter-install-orbic.md)
  section 6).
- Windows with Zadig-replaced drivers has bricked units (USB networking lost)
  ([ref-docs/orbic-firmware-v1.2.0.md](../ref-docs/orbic-firmware-v1.2.0.md) section 6). Use a
  Linux host and a known-good data cable.
- On V1.2.0 stock ADB may be absent (#228, #130).
- A setuid root shell is a standing local privilege-escalation path; see
  [SECURITY-MODEL.md](SECURITY-MODEL.md) and T-OR-083.

```sh
./installer orbic-usb
```

If this path was used, the uninstall in step 6 must also remove `/bin/rootshell` and restore
`/usrdata/mode.cfg` from the backup.

## 4. Install our build with `orx install`

```sh
orx install --dir <backup-dir>           # T-OR-036 (v0.8.0): DRY RUN -- prints the plan
orx install --dir <backup-dir> --apply   # execute: writes to the device and reboots
# --dist defaults to build/rayhunter/dist; --daemon to dist/rayhunter-daemon
# --config <toml> writes that file as the device config; --reset-config writes the template
```

`orx install` is **dry-run by default** (it prints the exact step plan and changes nothing) and
**refuses unless `verify::gate()` passes** for `--dir` (a verified rootfs backup -- the rollback).

**The device config is kept (T-OR-173, v2.5.0).** Unless `--config` or `--reset-config` decides
it, install asks the device over the `:24` shell whether `/data/rayhunter/config.toml` exists --
in a dry run too, so even a dry run needs the shell open -- and says what it will do:

| Device / flags | Config step |
|---|---|
| has `config.toml`, no flag | **kept untouched** (`config: keeping the device's existing config.toml`) |
| no `config.toml`, no flag | the template `device/config/config.orbic.toml` is written |
| `--config <toml>` | that file is written (no probe) |
| `--reset-config` | the template is written over any existing config (no probe) |

`--config` and `--reset-config` together are a usage error. If the probe cannot tell (the shell is
closed, the probe output is not recognised, or the path is a symlink or not a regular file), install
**refuses** rather than guess. A kept config is re-checked as the first step of `--apply`: if it has
gone or been replaced by a symlink since the probe, the apply stops before writing anything.
Whatever file is written has `device = "orbic"` set in its root table.

With `--apply` it, in order:

1. Re-checks a kept config (as above), then `mkdir -p /data/rayhunter/scripts /data/rayhunter/bin`.
2. Deploys, each **atomically** (send to `<path>.orx-new`, which the device re-hashes to confirm
   the transfer, then `chmod` and `mv` into place -- so a dropped connection never leaves a
   half-written or non-executable file, and `mv`-over-a-running-binary avoids `ETXTBSY`):
   - `dist/rayhunter-daemon` -> `/data/rayhunter/rayhunter-daemon` (0755);
   - only when a config is written (see the table above): our hardened `config.toml` (from
     `device/config/config.orbic.toml`, **relative to the current directory**, or the `--config`
     file; `device = "orbic"` is enforced) -> `/data/rayhunter/config.toml` (**0600**, owner-only,
     since it holds secrets -- T-OR-087; the daemon also re-tightens it to 0600 on load). Values and
     reasons: [CONFIGURATION.md](CONFIGURATION.md);
   - `rayhunter_daemon` -> `/etc/init.d/rayhunter_daemon` (0755);
   - the stock `misc-daemon` from the verified backup with the boot hook inserted (T-OR-095) ->
     `/etc/init.d/misc-daemon` (0755), last before reboot. The hook is two self-guarding blocks
     placed after unique anchors; every stock byte is kept, and on this firmware the result is
     byte-identical to the hooked script upstream's installer ships.

   Each transfer streams over a one-shot device-side `nc -l` listener on TCP 8081 (the data path is
   socket -> file, no shell pipe): the control shell on TCP 24 drops bytes on a bulk `cat >` write,
   so this is required for a lossless binary transfer. The device re-hashes each file before the `mv`.
   Before any write (on `--apply`), install checks free space on `/data` via `df` and refuses if
   it lacks room for the daemon + config plus an 8 MiB slack (a full `/data` wedged the daemon and
   the hotspot, #1192); the `df` row is validated against the mountpoint before it is trusted.
3. Runs `sync`, then reboots.

The daemon binary and both init scripts are validated before any write: the daemon must be a
32-bit little-endian ARM ELF, the init scripts must have a `#!/bin/sh` shebang with no CRLF/NUL and
valid UTF-8, the `rayhunter_daemon` init must reference `/data/rayhunter/rayhunter-daemon`, and the
stock `misc-daemon` must contain each hook anchor exactly once, at the start of a line and in
order. Those checks are textual: they do not prove the anchors sit in the shell branches that run at
boot. The guarantee comes from a hash gate instead: install writes the hooked script only when the
backup's stock script has the boot-verified `ORB400L_V1.2.0_BVZRT` SHA-256 (`8f9bb4ce...`) and the
derived script has the boot-verified hooked SHA-256 (`dc8a6e99...`). Any other firmware is refused
unless `--allow-unverified-hook` is passed, which is for rehearsal on a spare unit only (see
[FIRMWARE-MODIFICATION.md](FIRMWARE-MODIFICATION.md)). The daemon is also verified against a
`SHA256SUMS` beside it; a corrupted, swapped, or **missing** `SHA256SUMS` is refused (pass
`--allow-unverified` to install without it), and an unstripped (devel) daemon is refused unless
`--allow-unstripped` -- so a stale ~16 MB debug build cannot be pushed where the ~6 MB firmware
release was meant. These checks run on the exact bytes that will be pushed. The backup -- not a
`.prev` copy -- is the rollback; `orx uninstall` (section 6)
uses it. A re-install keeps the device's `config.toml` (settings changed in the web UI and a
hand-added `[api_auth]` survive); pass `--reset-config` to start again from the template (see
[CONFIGURATION.md](CONFIGURATION.md)). On a stock unit, run upstream's `installer orbic` (step 3)
first if you prefer, then `orx install --apply` to replace its build with ours; the config that
upstream's installer wrote is then kept, so use `--reset-config` (or `--config`) to install ours.

## 5. Post-install health check

This is the ON-DEVICE health check after an install -- distinct from `orx verify --dir`, which
checks a backup's integrity (section 2).

```sh
orx check [--ip <addr>]   # T-OR-037 (v1.0.4)
```

`orx check` is read-only. It queries the daemon's `:8080` API for the rayhunter version, OS/arch,
disk/memory/battery and recording status, and probes ports: the daemon port (`:8080`) should be
open, while the root shell (`:24`) and installer transfer port (`:8081`) should be closed on a
settled device. It prints an `[ok]/[warn]/[fail]` line per item and exits non-zero on any failure.

With `--shell` (T-OR-190, v2.5.0), `orx check` also runs two checks that need the `:24` root shell:

```sh
orx check --shell [--sums <path>]   # --sums defaults to dist/SHA256SUMS
```

- **Installed daemon hash:** the device's `sha256sum /data/rayhunter/rayhunter-daemon` against the
  `rayhunter-daemon` entry of `SHA256SUMS` (a different build installed is a failure).
- **Boot hook:** the exact bytes of `/etc/init.d/misc-daemon`. `[ok]` only for the boot-verified
  hooked script; `[warn]` for our exact hook on a stock script that was never booted with it
  (`--allow-unverified-hook`); `[fail]` when the hook is missing (the daemon would not start at
  boot) or is not exactly ours.

`orx check` never opens or closes the shell. If `:24` is closed, both checks are reported as
`[fail] ... skipped` and the exit is non-zero, because they were asked for. With `--shell` an open
`:24` is a `[warn]` (close it when done) instead of a `[fail]`. Unreadable output from either
command fails closed. `--sums` without `--shell` is a usage error.

For the shell-side security posture (setuid `/bin/rootshell`, a stale `:8081` installer listener,
and the carrier OTA block state), use `orx harden` over the `:24` root shell (T-OR-083, T-OR-086).
It does not assess `:24` itself (it runs over it) — `:24`'s closed-state is `orx check`'s job over
TCP. It fails closed, and `--apply --backup-dir <verified-backup>` clears a setuid rootshell (gated
on the backup, refusing a symlink). See [STOCK-HARDENING.md](STOCK-HARDENING.md).

For an at-a-glance operational snapshot rather than a pass/fail gate, use `orx status` (T-OR-079):

```sh
orx status [--ip <addr>]
```

It reads the daemon API and prints the running version, the current recording (size and the number
of warnings on it), the enabled detectors and `capture_profile`, the retention caps, storage and
battery -- a quick "what is it doing right now" view. It does not probe ports and does not judge
health (use `orx check` for that), but it exits `1` when it cannot build the snapshot (the daemon API
is unreachable, returns an error, or answers with something it cannot parse), `0` otherwise.

Checks it does NOT cover yet (manual equivalents in parentheses) -- these need the `:24` root shell,
which is not reboot-persistent:

- [x] Daemon hash equals `dist/SHA256SUMS`: `orx check --shell` (T-OR-190), with the shell open.
- [ ] The build identifier from T-OR-028 is reported.
- [ ] After a reboot the daemon starts without intervention and a new recording appears.
- [ ] The stock hotspot still works: a client joins the AP and `http://192.168.1.1/` loads.

A green line alone does not prove capture: it also appears without an active SIM (#875). The full
smoke list is in [TESTING.md](TESTING.md).

## 6. Uninstall and restore

```sh
orx uninstall --dir <backup-dir>           # T-OR-039 (v0.8.0): DRY RUN
orx uninstall --dir <backup-dir> --apply   # execute
```

`orx uninstall` needs the root shell on TCP 24, which is **not reboot-persistent** on this unit, so
it is absent after an install reboot -- re-establish it first (the Phase 1 method). `orx uninstall`
is **dry-run by default** and **backup-gated** like install. With `--apply` it
restores the **true stock** `/etc/init.d/misc-daemon` -- extracted from the verified backup's
`root.tar` (piped to `tar -xO -f -`), NOT copied from the device, because the device may already carry the
hooked script -- atomically (`<path>.orx-new` -> `chmod 755` -> `mv`), then removes, by name, the
files install deploys -- `/etc/init.d/rayhunter_daemon` and
`/data/rayhunter/{rayhunter-daemon,config.toml}` -- and `rmdir`s the `/data/rayhunter/{scripts,bin}`
directories it creates, leaving the recordings, and reboots. A directory that is not empty stays
(T-OR-174, v2.5.0): upstream's installer keeps its Wi-Fi client helpers (`wpa_supplicant`,
`wpa_cli`, `iw`) in `bin/`, and install never deploys anything there, so uninstall never removes a
directory recursively. The device's `config.toml` is removed even when install kept it (it holds
the daemon's secrets); keep your own copy if you will reinstall. A backup taken
*after* an install works too (T-OR-095): its hooked `misc-daemon` is reduced to stock by removing
exactly our two hook blocks, and a hook that is not exactly ours is refused.

Upstream has no automated uninstaller, and its manual routine leaves the real data directory and
the overwritten `misc-daemon` behind
([ref-docs/rayhunter-install-orbic.md](../ref-docs/rayhunter-install-orbic.md) section 6). Full
manual procedure:

1. Pull any recordings you want to keep (`orx pull-logs`, T-OR-038, or `/api/zip/{name}` from the
   web UI).
2. Open a shell: `./installer util orbic-shell --admin-password "$ORX_ADMIN_PW"`.
3. Stop the daemon: `/etc/init.d/rayhunter_daemon stop`.
4. Remount the root filesystem read-write: `mount -o remount,rw /dev/ubi0_0 /`.
5. Restore the stock `misc-daemon` from a backup taken **before** any install (a later backup holds
   the hooked script; for that case use `orx uninstall`, which removes exactly the hook). Transfer
   the backed-up file to `/etc/init.d/misc-daemon.tmp` with a checksum check, confirm
   `sha256sum /etc/init.d/misc-daemon.tmp` is the stock value (on `ORB400L_V1.2.0_BVZRT`:
   `8f9bb4ce79eb878af49b366af2f784a44127736a62cce7992e4ab1c8fe3f1cf9`) and that
   `grep -c rayhunter_daemon /etc/init.d/misc-daemon.tmp` prints `0`, then
   `chmod 755 /etc/init.d/misc-daemon.tmp && mv /etc/init.d/misc-daemon.tmp /etc/init.d/misc-daemon`
   (mode first, so the boot script is never in place without its execute bit).
6. Remove Rayhunter: `rm -rf /data/rayhunter /data/rayhunter-data /etc/init.d/rayhunter_daemon`.
7. USB-installer path only: `rm -f /bin/rootshell` and restore `/usrdata/mode.cfg` from the
   backup (upstream's instruction is `echo 3 > /usrdata/mode.cfg`; the backed-up value is
   authoritative).
8. Any OTA block or other change from this project stays in place unless you reverse it
   deliberately with its recorded procedure.
9. `reboot`.

Verify the restore:

- [ ] `sha256sum /etc/init.d/misc-daemon` equals the stock value (not a hooked one), and the
      script no longer mentions `rayhunter_daemon`.
- [ ] `ls /data/rayhunter /data/rayhunter-data /etc/init.d/rayhunter_daemon` reports all absent.
- [ ] `orx doctor` shows the stock UI reachable and Rayhunter not running.
- [ ] Hotspot, USB tethering and the device menu behave as before the install.

This rehearsal is T-OR-024 and is repeated for every release that changes the install path
([RELEASE-PROCESS.md](RELEASE-PROCESS.md)).

## 7. Pull recordings off the device

```sh
orx pull-logs --to <dir> [--ip <addr>]   # T-OR-038 (v1.0.3)
```

`orx pull-logs` downloads every recording from the daemon's `:8080` API to a host directory
(unauthenticated by default; if `[api_auth]` is set, export `ORX_API_PASSWORD_FILE`/`ORX_API_PASSWORD`
first — see [CONFIGURATION.md](CONFIGURATION.md)): the raw QMDL (`/api/qmdl/{name}`) and,
best-effort, the analysis report
(`/api/analysis-report/{name}`, NDJSON). It writes `PULL-MANIFEST.txt` (SHA-256 of each file) and a
`.orx-pull-state` file recording each recording's manifest size, so a re-run **skips completed
recordings that have not changed** and only re-pulls the live one. Each download is streamed to disk
(bounded), and device-supplied recording names are validated before use in a path or URL.

Completion is read from the manifest's `entries` (finished) vs `current_entry` (live) position, not
from `stop_reason` -- the v0.13.0 daemon leaves `stop_reason` null on finished entries too. The
reported `qmdl_size_bytes` is the on-device compressed size and differs from the decompressed bytes
downloaded, which is why the skip check compares the manifest size across runs rather than file
lengths.

It also saves the daemon's current log (`GET /api/log`, which serves
`/data/rayhunter/rayhunter.log`) as `rayhunter-log-<UTC YYYYMMDDTHHMMSSZ>.log` (T-OR-192, v2.5.0;
see [HOST-PIPELINE.md](HOST-PIPELINE.md)); the previous run's `rayhunter.log.1` is only reachable
over the `:24` shell, which pull-logs never opens.

Device captures contain real identifiers; treat a pull directory as sensitive and keep it off the
repo (see [SECURITY-MODEL.md](SECURITY-MODEL.md)).

## 8. Purge recordings from the device

```sh
orx purge [--apply (--pulled <dir> | --force)] [--ip <addr>]   # T-OR-040 (v1.0.5)
```

`orx purge` deletes COMPLETED recordings from the device (`POST /api/delete-recording/{name}`) and
never the active recording. It is dry-run by default: it lists the recordings that would be deleted
and reminds you to pull them first. To delete, add `--apply` with a safety gate: `--pulled <dir>` deletes only recordings verified
present in that `orx pull-logs` directory (SHA-256 matched against its `PULL-MANIFEST.txt`, and its
`.orx-pull-state` recording the pull at the recording's current size, so a recording pulled while
it was still active, or whose size changed since, is skipped), or `--force` to delete without
keeping a local copy. A `--pulled` directory missing either file, or whose `.orx-pull-state` or
`PULL-MANIFEST.txt` has a malformed line, is refused; a `<name>.ndjson` listed in the manifest must
also match its hash. Every local copy is verified before anything is deleted: if one cannot be
read, the run stops with "nothing was deleted". Copies are read without following symlinks.
`--apply` on its own is refused; it always needs exactly one of `--pulled <dir>` or `--force`.

Captures hold real identifiers (IMSI/IMEI/ICCID), so pull anything you want to keep with
`orx pull-logs --to <dir>` before purging. If the daemon is in debug mode it refuses deletes with a
`403`; `orx purge` reports that explicitly. Disk-pressure retention policies (by age, size or count)
are a planned follow-up (T-OR-188). Recordings the daemon has flagged with warnings get no extra
protection from `orx purge` until then (the on-device retention of T-OR-065 is separate).

## 9. Rescue a wedged device

```sh
orx rescue [--ip <addr>]   # T-OR-041 (v1.0.6), read-only
```

When the daemon's `:8080` API is unresponsive (for example `/data` filled up), `orx rescue` works
over the `:24` root shell instead. It is **read-only**: it reports free space on `/data` and the
stored recordings (oldest first, with sizes; any other entries in the store are summarized as
"N other entries not shown"), and fails closed if `/data` is not mounted, the store is missing, or
the store's resolved path (`readlink -f`, following the standard `/data/rayhunter` ->
`/data/rayhunter-data` symlink) is not a directory under `/data/`. It does not delete
anything (deletion is T-OR-189).

The `:24` root shell is not reboot-persistent. Re-open it before using `orx rescue`. The
secret-safe way reads the password from a mode-600 file, never argv (default
`~/.claude-secrets/orbic-admin.txt`). Set `$ORBIC_PASSWORD_FILE` (or pass `--password-file PATH`)
to use another location; the file must be a regular file owned by you, mode 600:

```sh
scripts/orbic-open-shell.py
```

The upstream equivalent puts the password in the host process list:

```sh
./upstream/target/release/installer util orbic-start-telnet --admin-password "$(cat ~/.claude-secrets/orbic-admin.txt)"
```

### Freeing space and recovering

**Prefer `orx purge` whenever the daemon's `:8080` API is reachable** — it deletes recordings
through the daemon, which keeps `manifest.toml` consistent. Use the manual steps below only when the
API is genuinely down and `orx purge` cannot run.

> **Warning — last resort, and the deleted recordings are gone for good.** This procedure deletes
> capture data to free space; that data is unrecoverable (that is the point), so only delete
> recordings you have accepted losing. The daemon records each capture in `manifest.toml`; deleting
> a `.qmdl.gz` by hand leaves a dangling manifest entry whose Rayhunter v0.13.0 startup tolerance is
> **unverified**. So the one thing you CAN undo — the daemon's bookkeeping — is backed up first
> (step 1), and a safe tooled version that reconciles the manifest is the deferred `orx rescue
> --apply` (T-OR-189).

Over the `:24` shell, in this order:

```sh
# 1. STOP the daemon FIRST (unlinking files it holds open frees nothing until it
#    exits, and risks corrupting an active write); confirm it is gone; and back
#    up the manifest so its bookkeeping can be restored if startup fails. The
#    manifest lives INSIDE the store (/data/rayhunter/qmdl/manifest.toml); copy
#    it to tmpfs (/var/volatile is RAM, independent of the full /data) and VERIFY
#    the copy is non-empty before deleting -- a copy onto the full /data could be
#    a 0-byte ENOSPC file that would wipe the manifest if later restored:
/etc/init.d/rayhunter_daemon stop; ps | grep '[r]ayhunter-daemon'
cp /data/rayhunter/qmdl/manifest.toml /var/volatile/manifest.toml.bak && \
  test -s /var/volatile/manifest.toml.bak && echo "manifest backed up" || \
  echo "BACKUP FAILED -- do not delete anything"
# 2. Only if the backup succeeded: delete the OLDEST recordings' file sets (keep
#    the newest you care about). Each recording is three files in the store:
rm -f -- /data/rayhunter/qmdl/<ts>.qmdl.gz /data/rayhunter/qmdl/<ts>.ndjson /data/rayhunter/qmdl/<ts>-gps.ndjson
# 3. Restart the daemon:
/etc/init.d/rayhunter_daemon restart
```

Then verify recovery with `orx check` (expect the daemon reachable again). **If it does not come
back**, the likely cause is a dangling manifest entry: `manifest.toml` still lists a `[[entries]]`
block for a recording whose files you just deleted. Restoring the `.bak` does **not** fix this --
the backup was taken *before* the delete, so it contains the very same dangling entry. The `.bak` is
the undo for a *botched hand-edit* of the manifest, not for the dangling entry itself. To remove the
dangling entry, edit `/data/rayhunter/qmdl/manifest.toml` and delete the `[[entries]]` block whose
`name` matches each `<ts>` you removed (then restart); if that hand-edit goes wrong, restore the
pre-edit state with `cp /var/volatile/manifest.toml.bak /data/rayhunter/qmdl/manifest.toml`. Consult
the upstream project if unsure. (Note: `/var/volatile` is cleared on reboot, so restore before
rebooting.)

Finally **close the `:24` shell** to restore the hardened posture, and VERIFY it closed:

```sh
# in the :24 shell, kill its listener (and any spawned handler). busybox may
# lack pkill or match its own command line, and its xargs may lack -r, so
# collect the matching PIDs (unquoted, so each is a separate kill argument) and
# kill them only when the list is non-empty:
pids=$(ps | awk '/[n]c -ll -p 24/ {print $1}'); if [ -n "$pids" ]; then kill $pids; fi
```

Then confirm from the host that it is gone — `orx check` must report `root shell port 24 closed`
(a `[fail] ... is OPEN` means the listener is still up; kill it by PID over the shell and re-check).
