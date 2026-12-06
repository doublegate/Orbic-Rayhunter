# Orbic RC400L — recovery / `ubi0:rootfs` restore-path RE (2026-12-06)

Read-only reverse engineering of the `recovery` and `recoveryfs` partitions from the T-OR-098 NAND
dump (`backups/2026-11-28-V1.5.0-nand-edl/`, logical/no-OOB firehose images). **This is the read-only
prerequisite for T-OR-170** (establish & test an offline rootfs/init recovery path on a spare): it
proves a stock `ubi0:rootfs` restore mechanism exists and characterizes it, *before* any destructive
drill. No device was touched; no firmware is committed (images stay gitignored, analysis prose only).

Dated research corpus — immutable. Corrections go in a new dated file.

## Partitions examined

| Image | `file(1)` | Role |
|---|---|---|
| `recovery.bin` (8,126,464 B) | Android bootimg, kernel, page size 4096 | Recovery kernel + ramdisk. cmdline: `noinitrd rw console=ttyHSL0,115200,n8 androidboot.hardware=qcom ehci-hcd.park=3 msm_rtb.filter=0x37 lpm_levels.sleep_disabled=1` |
| `recoveryfs.bin` (25,952,256 B) | UBI image, version 1 | Recovery root filesystem. Single UBI volume `rootfs` (LEB 253,952). |
| `system.bin` (383,254,528 B) | UBI image, version 1 | Main NAND `system` partition = **ubi0**. UBI volumes: **`rootfs`**, **`usrfs`**, **`cachefs`**. |

So the restore target `ubi0:rootfs` is a real, named UBI volume inside the `system` partition, and the
recovery environment is a self-contained Linux (sysvinit) rootfs with the tooling to rewrite it.

## The restore mechanism (how a rootfs restore happens on stock)

The recovery `rootfs` (extracted with `ubireader_extract_files`) ships:

- **Full UBI userspace**: `ubiattach`, `ubidetach`, `ubiformat`, `ubimkvol`, `ubirmvol`, `ubirsvol`,
  `ubiupdatevol`, `ubirename`, `ubinize`, `ubinfo`, `ubiblock`, `ubicrc32` (`/usr/sbin/`).
- **`/usr/bin/recovery`** — the recovery controller (stripped ARM ELF, 91,988 B).
- **`/usr/bin/updater`** — the OTA package applier (stripped ARM ELF, 133,004 B).
- **`/etc/init.d/find_recovery_partitions.sh`** — dynamically locates NAND partitions in `/proc/mtd`
  and `ubiattach`es each to a `/dev/ubiN`, writing a detected-volume fstab to
  `/res/recovery_volume_detected`. (Carrier customization dated 2019-11-16 adds `usrdata` handling.)
- Standard sysvinit (`/etc/inittab`, runlevel 5 default) plus `mbimd`/`diagrebootapp`.

`/usr/bin/recovery` (`.rodata` evidence) is a classic Android-style recovery: it consults the
**BCB (bootloader control block) `command`** (written to the `misc` partition, which is how a normal
boot hands control to recovery), reads an `update.zip`, extracts its `META-INF/.../update-binary` to
`/tmp/update_binary`, logs to `/tmp/recovery.log` + `/tmp/last_install`, and uses `/res/updating` /
`/res/recovery_volume_detected` as state. It also has a `wipe_cache` path.

`/usr/bin/updater` (`.rodata` evidence) is the standard **edify** `update-binary` interpreter. Its
command set includes `mount`/`unmount`, `format`, `write_raw_image`, `package_extract_file`,
`package_extract_dir`, `apply_patch` / `apply_patch_check` / `apply_patch_space`, `run_program`,
`symlink`, `show_progress`, and ~32 `mtd` references (the MTD partition map). The `%s() expects N
args` diagnostics and `wipe_cache` / `enable_reboot` builtins are the canonical edify set.

**Conclusion — the stock restore path for `ubi0:rootfs`:** boot into recovery (via a BCB `command`
written to `misc`, then reboot) → `find_recovery_partitions.sh` `ubiattach`es the UBI devices →
`/usr/bin/recovery` runs the package's edify `updater-script`, which `format`s and rewrites the
`rootfs` volume via edify `format` / `write_raw_image` / `run_program`(→`ubiupdatevol`/`ubiformat`)
primitives. This is a **volume-level** write (UBI re-lays-out LEBs on write), so any verification of a
restore must be logical/per-file (`ubireader` + per-file hashes), **not** a raw-partition SHA —
matching T-OR-170's stated pass criteria. A **factory reset** path wipes `usrdata`/`cachefs` only and
does **not** rewrite `rootfs`, so it does not satisfy the T-OR-170 recovery proof (also as stated).

## The open question for the deep decompile (gates the actual drill)

Whether this path is usable *without the carrier's signed OTA package* depends on **what
`/usr/bin/recovery` enforces on the update package**: Android recovery normally verifies the ZIP's
whole-file signature against a key in `/res/keys` (or equivalent) before running `update-binary`. That
signature-verification logic is the decisive unknown and requires decompiling `/usr/bin/recovery`
(stripped ARM ELF) — the Mythos + IDA deep-RE step. Three outcomes to resolve there:

1. **Signature enforced, carrier key only** → a self-made restore package will be rejected; the drill
   needs either a genuine stock OTA image or the EDL `ubiupdatevol`/`ubinize` fallback (T-OR-147,
   deferred to v2.5.0), and until a path passes, Medium-tier rootfs/init writes stay spare-only.
2. **Signature enforced but a test/debug key or the recovery public key is present on-device** → a
   package signed with it is accepted.
3. **Signature check absent or bypassable (e.g. a side-load path, or `misc` BCB + a raw
   `ubiupdatevol` from an adb/telnet recovery shell)** → a restore package can be built and applied.

Also to confirm in the decompile: whether recovery exposes an interactive shell (adb/telnet) from
which `ubiupdatevol ubi0:rootfs <image>` can be run directly, bypassing the edify/package flow
entirely — the simplest restore primitive if reachable.

## T-OR-170 status after this prerequisite

- **Mechanism exists: proven.** Edify-updater-in-recovery with UBI volume targeting, BCB-triggered;
  factory reset explicitly insufficient.
- **Mechanism usable by us: open**, pending the `/usr/bin/recovery` signature-enforcement decompile.
- The induced-failure drill itself (break the spare's rootfs/`init.d`, prove stock recovery restores
  `ubi0:rootfs` and cold-boots, verify logically) remains **spare-unit only** and is not performed
  here. If the signature path blocks a self-made package, the EDL UBI-rootfs-write fallback defers to
  v2.5.0 behind T-OR-147 (`ubinize` image, never a raw write).

## Evidence provenance

Hashes of the analyzed images are in `backups/2026-11-28-V1.5.0-nand-edl/SHA256SUMS`. UBI volume
layout via `ubireader_display_info`; rootfs contents via `ubireader_extract_files` (into the session
scratchpad, never the repo); binary `.rodata` via `readelf -p`. No partition was written; no identifier
or key material appears in this document.
