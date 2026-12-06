# Orbic RC400L — recovery / `ubi0:rootfs` restore-path RE (2026-12-06)

> **Correction (2026-12-06, same day): this note's conclusions are superseded.** The final answer
> is [orbic-t-or-170-recovery-drill-assessment-2026-12-06.md](orbic-t-or-170-recovery-drill-assessment-2026-12-06.md):
> there is **no** stock offline restore path. Specifically: (1) the "serial-console `ubiupdatevol`"
> primitive below is withdrawn (recovery runs no login on serial at its default runlevel, see
> [the addendum](orbic-firmware-re-addendum-2026-12-06.md)), and its ADB replacement is withdrawn
> too; (2) the sideload and verify statements below rest on AOSP strings in `/usr/bin/recovery`, but
> on this build that controller hands the package to `recovery_gs` and Adups' `libapplypatch.so`
> rather than the AOSP install path, and whether that engine always calls its verifier was not
> traced. Read the body as the evidence trail, not as findings.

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

## Package signature enforcement — RESOLVED (read-only, no decompile needed)

The decisive question — is the package-apply path usable *without the carrier's signed OTA package* —
is answered from `/usr/bin/recovery`'s dynamic symbols and `.rodata` (`readelf`), no decompile
required:

- **Recovery enforces a whole-file OTA signature.** It links `libmincrypt.so.0` and imports
  `RSA_verify`, `p256_ecdsa_verify`, `SHA_init/update/final`, `SHA256_*`, and carries the full AOSP
  whole-file-verify string set: `failed to verify whole-file signature`, `whole-file signature
  verified against RSA key %zu` / `EC key %zu`, `Could not find signature DER block`, `signature
  length doesn't match EOCD marker`, `comment is %zu bytes; signature %zu bytes from end`. This is the
  standard AOSP `bootable/recovery/verifier.cpp` path: the update ZIP's whole-file RSA/EC signature
  (DER block appended after the ZIP EOCD) is verified against public keys in `/res/keys` **before**
  `update-binary` runs.
- **ADB sideload does not bypass it.** The sideload path (`Apply update from ADB`,
  `adb sideload <filename>`, `/sideload/package.zip`, `fuse_sideload`) feeds the same
  `install_package` → whole-file-verify flow; it is a transport, not a verification bypass.
- The real recovery entry is a carrier variant **`/usr/bin/recovery_gs`** (likely Gosuncn, the ODM),
  invoked as `recovery_gs --update_package=/cache/update.zip -p /etc/policy_file`; it drives the same
  package-apply/verify flow.

**Conclusion:** a **self-made restore package cannot be applied** through recovery (sideload or BCB),
because we do not hold a private key whose public half is in `/res/keys` (those are the carrier's
verification keys; having them does not enable signing). So the package route is **carrier-key-gated**.

### The viable non-package restore primitive for the drill

The restore for the T-OR-170 drill does **not** have to go through the signed-package flow. The
recovery environment is a full Linux (sysvinit) that ships the entire UBI userspace
(`ubiupdatevol`, `ubiformat`, `ubiattach`, …) **and** runs `sulogin` on the serial console
(recovery cmdline `console=ttyHSL0,115200`; recoveryfs `inittab` has `~~:S:wait:/sbin/sulogin` and a
respawned `sulogin`). So the realistic restore primitive is: boot recovery (BCB), get a **root shell
on the serial console**, `ubiattach` ubi0, and `ubiupdatevol ubi0:rootfs <image>` **directly** —
bypassing the package/signature flow entirely. This is a hardware step (serial header / TTL on the
spare), not a software bypass, and it is the path the T-OR-170 drill should prove (with the EDL
`ubinize`/`ubiupdatevol` fallback, T-OR-147 v2.5.0, as backup). Confirming the serial console yields
an unauthenticated root shell in recovery is the one remaining item, and it is a **spare-unit +
serial-cable** check, not a decompile.

## T-OR-170 status after this prerequisite

- **Mechanism exists: proven.** Edify-updater-in-recovery with UBI volume targeting, BCB-triggered;
  factory reset explicitly insufficient.
- **Package route: carrier-key-gated (resolved, read-only).** Recovery enforces a whole-file RSA/EC
  signature against `/res/keys`; sideload does not bypass it; we cannot sign a package. So a self-made
  restore package is a dead end.
- **Viable primitive: serial-console `ubiupdatevol ubi0:rootfs` in recovery (resolved).** The recovery
  env ships the UBI toolset and runs `sulogin` on `ttyHSL0`; a direct volume write from that shell
  bypasses the signed-package flow. Remaining check = does the serial console give an unauthenticated
  root shell — a **spare-unit + serial-cable** test, not a decompile.
- The induced-failure drill itself (break the spare's rootfs/`init.d`, prove recovery restores
  `ubi0:rootfs` via the serial `ubiupdatevol` primitive and cold-boots, verify logically) remains
  **spare-unit only** and is not performed here. The EDL UBI-rootfs-write fallback (`ubinize` image,
  never a raw write) stays as backup, deferred to v2.5.0 behind T-OR-147.

## Evidence provenance

Hashes of the analyzed images are in `backups/2026-11-28-V1.5.0-nand-edl/SHA256SUMS`. UBI volume
layout via `ubireader_display_info`; rootfs contents via `ubireader_extract_files` (into the session
scratchpad, never the repo); binary `.rodata` via `readelf -p`. No partition was written; no identifier
or key material appears in this document.
