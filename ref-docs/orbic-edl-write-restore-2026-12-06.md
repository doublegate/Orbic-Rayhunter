# Orbic RC400L EDL / firehose write-restore research (2026-12-06)

Research toward **T-OR-147** (prove a write-capable restore path on a spare unit), the gating
milestone for the high-risk firmware tier (custom kernel/boot/NV). Untrusted third-party data,
reference only. Builds on the proven read-only EDL backup
([orbic-nand-image-re-2026-11-28.md](orbic-nand-image-re-2026-11-28.md), T-OR-098).

## What is proven (read) vs unproven (write)

- **Proven (read-only, 2026-11-28):** EDL reached via the Reset+Power hardware combo (no soldering);
  `prog_nand_firehose_9x07.mbn` authenticates on the unblown fuse (Sahara `PK_HASH 0xcc3153a8...`,
  `HWID 000480e1`); `edl rl --memory=nand` dumped all 17 partitions (512 MiB); `aboot` byte-identical
  to `/dev/mtdblock7`; `edl reset` restored normal boot. Images are logical/no-OOB.
- **UNPROVEN (write):** no NAND write over EDL has ever been performed on this device. No confirmed
  working write loader. **"No software unbrick path" is the project's top risk** -- the only recovery
  asset today is the file-level + raw backup, and restoring raw images needs either a working on-device
  Linux or a write-capable EDL loader we do not have.

## The restore problem (UBI vs raw)

The flash is NAND with UBI volumes (`system`->`ubi0:rootfs`, `modem`, `usrdata`, `recoveryfs`). This
constrains restore:

- **UBI volumes must be restored with `ubiupdatevol`**, not raw `dd`/`nandwrite` of the backup image:
  raw-writing a UBI image destroys erase counters and bad-block management and corrupts the volume.
  The logical backup is a volume-content image, adequate for `ubiupdatevol` on a correctly-formatted
  UBI device, not for a bit-exact raw NAND restore.
- **Raw partitions** (`sbl`, `tz`, `rpm`, `aboot`, `boot`, `mibib`) need `flash_erase` + `nandwrite`
  (OOB/BCH8-aware) on-device, or a write-capable firehose path over EDL.
- **`dd` onto `/dev/mtdblockN`** (e.g. aboot patching) is documented on XDA but flagged
  known-dangerous; not a restore strategy.

## Candidate write paths to validate (on a SPARE unit)

1. **Write-capable firehose loader for `HWID 000480e1`.** The read loader (`prog_nand_firehose_9x07`)
   authenticated; determine whether it (or a sibling `prog_*firehose*9x07*` from a 9x07 package)
   supports the `program`/`erase` firehose verbs for this NAND geometry (4096 B page, 256 B OOB,
   BCH8). Validate with a **non-destructive scratch write** first (e.g. the small `scrub` 768K
   partition), verify read-back, before anything load-bearing.
2. **On-device restore via the rootshell** (no EDL): with a booting device, `ubiupdatevol` for UBI
   volumes and `flash_erase`+`nandwrite` for raw partitions from the backup files pushed over `:24` /
   `:8081`. This is the primary restore path when the device still boots; EDL is the last resort when
   it does not.
3. **`edl reset` / Sahara dload** recovery behaviour already observed (returns to normal boot after a
   read session) -- confirm it also recovers after an aborted/failed write session.

## Rehearsal protocol for T-OR-147 (spare unit)

1. Full verified EDL + file-level backup of the spare (as T-OR-098).
2. Non-destructive write to a scratch region; verify read-back == written bytes.
3. Deliberate restore drill: corrupt a non-critical UBI volume on the spare, restore it via
   `ubiupdatevol` from backup, confirm normal boot + hotspot + Rayhunter.
4. Only after 1-3 succeed on the spare is any write-class ticket (T-OR-153, NV writes) allowed -- and
   still on a spare first.

## Hard rules

- Spare units only for first writes (3 spares available). The primary is never the first target of an
  unproven write.
- Every write preceded by a verified full backup; every change has a tested reversal.
- Never blow the fuse; never write a signed-boot config that could lock out the test-key boot path.
- Document the exact loader, verbs, and geometry that work, with hashes, in
  [docs/FIRMWARE-MODIFICATION.md](../docs/FIRMWARE-MODIFICATION.md).

## Sources / tools

- bkerler `edl` -- <https://github.com/bkerler/edl> ; MTD/UBI userspace (`ubiupdatevol`,
  `flash_erase`, `nandwrite`) -- <http://www.linux-mtd.infradead.org/doc/ubi.html>
- Qualcomm 9x07 firehose/Sahara background (SCAT/QCSuper device notes); XDA aboot-patching threads
  (treated as danger references, not procedures).
- Device facts: [orbic-nand-image-re-2026-11-28.md](orbic-nand-image-re-2026-11-28.md),
  [orbic-nand-deep-re-2026-11-28.md](orbic-nand-deep-re-2026-11-28.md),
  [orbic-firmware-v1.2.0.md](orbic-firmware-v1.2.0.md).
