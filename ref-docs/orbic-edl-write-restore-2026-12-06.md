# Orbic RC400L EDL / firehose write-restore research (2026-12-06)

Research toward **T-OR-147** (prove a write-capable restore path on a spare unit), the gating
milestone for the high-risk firmware tier (custom kernel/boot writes, T-OR-153). **NV/EFS2 writes are
NOT in scope and are not unlocked by T-OR-147** -- boot/raw recovery is a different mechanism from NV
restore and needs its own separate proof. Untrusted third-party data, reference only. Builds on the proven read-only EDL backup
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
raw partitions. The method that restores a partition depends on the **representation** of the backup.
The existing logical/no-OOB `edl rl` dump **is** the right representation for both primary paths; the
"no proven unbrick path" risk is **not** a wrong-dump problem but an **unexercised-write-verb** problem
(the firehose `program` has never been run on this device):

- **What `edl rl --memory=nand` produced (T-OR-098) is ECC-corrected logical partition data with no
  OOB.** The firehose read applies BCH8 ECC and strips the spare/OOB area (bad-block markers and the
  raw-NAND metadata live in OOB). This is a **payload-only** image -- exactly what the ECC-regenerating
  write paths below consume; for UBI it is the input `ubireader` extracts per-volume images from (a
  whole-partition image is **not** fed to `ubiupdatevol` directly). It is not a bit-exact raw+OOB image
  (only the ECC-disabled `--raw --oob` path would need that). **Bad-block mapping is also lost:** the
  factory bad-block markers live in OOB, so a restore must rely on the NAND controller's bad-block
  table to skip factory-bad blocks (an ECC-regenerating firehose `program`/`nandwrite` honours the BBT;
  a raw `--raw --oob` write would have to preserve/rebuild the BBT itself) -- verify the BBT is intact
  as part of T-OR-147, as a mis-handled bad block corrupts the write.
- **UBI volumes** are restored with `ubiupdatevol`, which takes a **UBI volume image** -- the logical
  contents of one volume, extracted by `ubireader` **from the logical ECC-corrected partition dump**
  of the `system` MTD partition (not from a raw+OOB image). Raw-writing a whole-partition image over a
  UBI device destroys erase counters and bad-block management and corrupts the volume.
- **Raw partitions** (`sbl`, `tz`, `rpm`, `aboot`, `boot`, `mibib`) are restored by an **ECC-
  regenerating writer** -- a firehose `program` in default ECC mode (`SECTOR_SIZE_IN_BYTES=4096`) or
  on-device `nandwrite` in default ECC mode. These take a **payload-only (no-OOB)** image and let the
  NAND controller compute the BCH8 ECC into the spare area, so the **logical/no-OOB `edl rl` dump is
  the correct input**. A raw+OOB image is the WRONG input here: feeding 4352 B/page into an
  ECC-regenerating writer shifts every page by the 256 B OOB and corrupts the flash.
- **Raw-with-OOB writes** (`nandwrite --raw --oob`, ECC disabled) are the only path that consumes a
  raw+OOB image; they are fragile (you supply ECC + bad-block handling yourself, and they break across
  bad blocks) and are NOT the primary restore path.
- **`dd` onto `/dev/mtdblockN`** (e.g. aboot patching) is documented on XDA but known-dangerous; not a
  restore strategy.

**Implication:** the existing logical/no-OOB `edl rl` dump (T-OR-098) **is** the right representation
for both primary paths -- an ECC-regenerating firehose `program`/`nandwrite` for raw partitions, and
`ubireader` -> `ubiupdatevol` for UBI volumes (both consume payload-only logical data, never OOB). So
T-OR-147 does not need a different dump representation; what it must PROVE is that the firehose
`program` verb works for this geometry (4096 B page, BCH8), regenerates valid ECC, and yields a
partition that cold-boots -- the step never exercised on this device.

## Candidate write paths to validate (on a SPARE unit)

1. **Write-capable firehose loader for `HWID 000480e1`.** The read loader (`prog_nand_firehose_9x07`)
   authenticated; determine whether it (or a sibling `prog_*firehose*9x07*` from a 9x07 package)
   supports the `program`/`erase` firehose verbs for this NAND geometry (4096 B page, 256 B OOB,
   BCH8). Validate with a **non-destructive scratch write** first (e.g. the small `scrub` 768K
   partition), verify read-back, before anything load-bearing.
2. **On-device restore via the rootshell** (no EDL), **for a non-mounted target only**: with a booting
   device, `ubiupdatevol` for UBI volumes and `flash_erase`+`nandwrite` for raw partitions from the
   backup files pushed over `:24` / `:8081`. **It cannot rewrite the live mounted `ubi0:rootfs`/`system`
   in place** -- restoring the active rootfs needs stock recovery (T-OR-170) or the EDL path, from a
   non-running-rootfs context. This is the primary route for non-mounted targets when the device boots;
   EDL is the last resort when it does not.
3. **`edl reset` / Sahara dload** recovery behaviour already observed (returns to normal boot after a
   read session) -- confirm it also recovers after an aborted/failed write session.

## Rehearsal protocol for T-OR-147 (spare unit)

The protocol must prove the SPECIFIC recovery the High-risk tier depends on: writing a RAW partition
(the `boot`/kernel class) back and cold-booting from a powered-off / non-booting state over EDL. An
on-device `ubiupdatevol` of a UBI volume does NOT prove that path. **No step performs a full or
blanket NAND erase** -- a full erase would wipe `mibib`/`sbl`/`tz`/`rpm` and the EFS/RF-calibration
partitions and permanently brick even a spare. All writes are targeted, per-partition (the writable
target is `boot`), and never touch `mibib`/`sbl`/`tz`/`rpm`/`aboot`/EFS/RF-cal (`aboot` is the
recovery-entry path).

1. Full verified backup of the spare: the logical `edl rl` dump (T-OR-098 form) + per-UBI-volume
   images via `ubireader` for the UBI partitions -- these payload-only images are what the primary
   restore paths consume. (A raw+OOB dump is optional, only for the ECC-disabled fallback.)
2. Scratch write: first **confirm the `scrub` partition is genuinely unused scratch** (inspect the
   partition table / its current contents) before writing it. Write it over the firehose `program`
   verb in default ECC mode. A read-back byte-match is **necessary but not sufficient** -- a read via
   the ECC-enabled pipeline returns ECC-corrected data and can mask a mis-written spare area; so also
   inspect the OOB via a raw read where possible. The real proof that ECC was regenerated correctly is
   the successful **cold boot** in step 3, not the read-back alone.
3. **EDL raw-partition write + cold-boot drill (the gating proof):** the drill must prove recovery of
   a BROKEN device, so first **induce** the failure -- write altered content to the target partition
   and confirm the spare no longer boots -- **then**, with it powered off / in EDL, restore the
   partition over the firehose `program` (default ECC) from the payload-only logical dump and confirm
   it cold-boots. (Restoring identical bytes to an already-healthy spare and seeing it boot proves
   nothing.) Rehearse on the `scrub` partition (the only non-boot writable target) first; only then a `boot`-class partition, with the
   restore verified by read-back + SHA and a successful cold boot.
4. Confirm `edl reset` / Sahara recovers after an ABORTED/failed write session (not only after a read).
5. Only after 1-4 succeed on the spare is the **raw-partition/boot** write-class ticket (T-OR-153)
   allowed. **NV/EFS2 writes stay out of scope regardless** -- boot/raw recovery is a different
   mechanism from NV restore, which needs its own separately-proven path (T-OR-154 is read-only).
   Write-class work stays on a spare first -- still on a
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
