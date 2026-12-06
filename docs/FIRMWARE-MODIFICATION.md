# Firmware modification policy (low-level tier)

Spec and safety policy for the Phase 12 firmware/low-level tier (T-OR-147..154). The device is a
Qualcomm MDM9207 (unblown secure-boot fuse) running Linux 3.18.48 on UBI-over-NAND; device facts in
[DEVICE-PROFILE.md](DEVICE-PROFILE.md) and the RE corpus. Restore research:
[../ref-docs/orbic-edl-write-restore-2026-12-06.md](../ref-docs/orbic-edl-write-restore-2026-12-06.md).

## Hard rules (every firmware change)

1. **Verified full backup first** (`orx backup` + `orx verify`, T-OR-017) -- no device write without
   it. See [BACKUP-AND-RECOVERY.md](BACKUP-AND-RECOVERY.md), [NAND-BACKUP.md](NAND-BACKUP.md).
2. **Every change is reversible** with a documented, tested reversal. Uninstall restores stock files
   byte-for-byte (verify `sha256sum` == stock backup).
3. **Receive-only**; `adb -s <serial>` only; never blow the fuse; never write a signed-boot config
   that could lock out the test-key boot path.
4. **Spare-unit-first for write-class changes.** 3 spare RC400L units exist; the primary is never the
   first target of an unproven write.

## Risk tiers

**Low (config / daemon / read-only; no partition write)** -- normal install path:

- Detector-targeted DIAG capture profiles (T-OR-137), measurement/MAC plumbing (T-OR-130/131/135),
  perf sysfs tuning + display/LED (T-OR-152, runtime-reversible), NV/EFS2 **read-only** enumeration
  (T-OR-154), diagchar RE (T-OR-148).

**Medium (rootfs / init / service writes; backup-gated + per-change reversal + measurement)**:

- Minimal boot hook replacing the whole-file `misc-daemon` overwrite (T-OR-149), permanent OTA
  suppression (T-OR-150), disabling stock services one-at-a-time with before/after RAM/CPU/battery
  (T-OR-151). Each: backup -> change -> measure -> verify revert; keep hotspot + modem + Rayhunter up.

**High (kernel / aboot / NV writes)** -- **gated behind T-OR-147 and done on a spare unit**:

- Custom kernel module / boot-image tweak (T-OR-153). Requires a rebuilt 3.18.48 + bootimg repack;
  the unblown fuse *may* boot a test-key/unsigned image (untested). Any NV/EFS2 **write** is high-risk
  (log-structured FS, can soft-brick the modem, restore unproven) and is **out of scope** until the
  write-restore path is proven.

## The gating milestone: T-OR-147 (EDL write-restore proof)

No NAND write over EDL has ever been proven on this device, and there is **no confirmed software
unbrick path**. T-OR-147 (on a spare unit) must:

1. Take a full verified backup of the spare.
2. Validate a write-capable firehose loader for HWID 000480e1 with a non-destructive scratch write
   (read-back verified).
3. Rehearse a real restore: corrupt a non-critical UBI volume, restore via `ubiupdatevol`
   (UBI volumes) / `flash_erase`+`nandwrite` (raw partitions) from backup, confirm normal boot +
   hotspot + Rayhunter.

**No High-tier write-class ticket proceeds until T-OR-147 succeeds on a spare**, and High-tier work
stays on spares until proven. Document the exact loader, verbs, geometry (4096 B page, 256 B OOB,
BCH8) and hashes here as they are established.

## Restore paths (in order of preference)

1. **On-device** (device still boots): `ubiupdatevol` / `flash_erase`+`nandwrite` from backup over
   the `:24` shell -- the primary restore route.
2. **EDL firehose write** (device does not boot): last resort; requires the validated write loader
   from T-OR-147.
3. **Stock recovery** (`recovery`/`recoveryfs` partitions) where applicable.
