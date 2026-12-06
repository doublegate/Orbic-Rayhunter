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

## The restore problem (dump representation vs restore method)

The flash is NAND with UBI volumes (`system`->`ubi0:rootfs`, `modem`, `usrdata`, `recoveryfs`) plus
raw partitions. The method that restores a partition depends on the **representation** of the backup,
and the existing EDL dumps are the wrong representation for either clean path -- this is the crux of
the "no proven unbrick path" risk, not an afterthought:

- **What `edl rl --memory=nand` produced (T-OR-098) is ECC-corrected logical partition data with no
  OOB.** The firehose read applies BCH8 ECC and strips the spare/OOB area (bad-block markers and the
  raw-NAND metadata live in OOB). It is **not** a UBI volume-content image, and **not** a bit-exact
  raw-NAND image -- so it is not directly restorable by either method below.
- **UBI volumes** are restored with `ubiupdatevol`, which needs a **UBI volume image** (the logical
  contents of one volume, e.g. extracted with `ubireader`), **not** the ECC-corrected partition dump
  of the whole `system` MTD partition. Raw-writing a partition image over a UBI device destroys erase
  counters and bad-block management and corrupts the volume.
- **Raw partitions** (`sbl`, `tz`, `rpm`, `aboot`, `boot`, `mibib`) need `flash_erase` + `nandwrite`
  (OOB/BCH8-aware), or a write-capable firehose `program` that regenerates valid ECC/OOB -- which
  needs a **raw image with OOB**, not the logical dump.
- **`dd` onto `/dev/mtdblockN`** (e.g. aboot patching) is documented on XDA but known-dangerous; not a
  restore strategy.

**Implication:** before ANY write-class work, T-OR-147 must FIRST establish a restore-capable backup
in the right representation -- per-UBI-volume images for the UBI partitions, and a raw+OOB dump (or a
confirmed firehose `program` that regenerates ECC) for the raw partitions T-OR-153 will touch. A
logical/no-OOB dump alone does not prove restorability.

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

The protocol must prove the SPECIFIC recovery the High-risk tier depends on: writing a RAW partition
(the `boot`/kernel class) back and cold-booting from a powered-off / non-booting state over EDL. An
on-device `ubiupdatevol` of a UBI volume does NOT prove that path. **No step performs a full or
blanket NAND erase** -- a full erase would wipe `mibib`/`sbl`/`tz`/`rpm` and the EFS/RF-calibration
partitions and permanently brick even a spare. All writes are targeted, per-partition, and never touch
`mibib`/`sbl`/EFS/RF-cal.

1. Full verified backup of the spare **in restore-capable form**: per-UBI-volume images (`ubireader`)
   for the UBI partitions, and a **raw+OOB** dump for the raw partitions T-OR-153 will touch (not only
   the logical `edl rl` dump, which lacks OOB).
2. Non-destructive scratch write: write the small `scrub` partition over the firehose `program` verb;
   verify read-back == written bytes (proves the write loader + geometry + ECC/OOB handling).
3. **EDL raw-partition write + cold-boot drill (the gating proof):** with the spare powered off /
   forced into EDL, write a RAW partition back over the firehose from the raw+OOB backup and confirm
   it boots from that state. Rehearse on a non-critical raw region first; only then on a `boot`-class
   partition, with that exact partition's restore verified by read-back + SHA and a successful cold boot.
4. Confirm `edl reset` / Sahara recovers after an ABORTED/failed write session (not only after a read).
5. Only after 1-4 succeed on the spare is any write-class ticket (T-OR-153, NV) allowed -- still on a
   spare first; the primary is never the first target.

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
