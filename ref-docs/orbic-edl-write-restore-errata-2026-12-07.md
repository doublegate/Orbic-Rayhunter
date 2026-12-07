# Errata — orbic-edl-write-restore-2026-12-06 (2026-12-07)

Dated corrections to [`orbic-edl-write-restore-2026-12-06.md`](orbic-edl-write-restore-2026-12-06.md),
raised in the PR #63 review and not fixed before that file merged. Per the `ref-docs/` immutability
rule the original is left intact; this supplement adds to or supersedes the parts named below. The
normative restore gate lives in [`docs/FIRMWARE-MODIFICATION.md`](../docs/FIRMWARE-MODIFICATION.md)
(T-OR-147).

## Erratum 1 — factory bad blocks in the logical dump (extends original lines 33-37)

The original notes that the logical `edl rl --memory=nand` dump carries no OOB, so factory bad-block
markers are lost and a restore must rely on the controller's bad-block table (BBT). It does not say
**how the read handled a bad block inside a partition**, which decides whether the dump can be
written back safely:

- If the read **skipped** a bad block, the image is shorter than the partition and every later
  eraseblock is already shifted relative to its physical position.
- If the read **padded** a bad block (with `0xFF` or `0x00`), the image is full length, but an
  ECC-regenerating `program` that also skips the bad block would write the padding into the next
  good block and shift every later eraseblock by one block.

Either way a mismatch between how the read and the write treat bad blocks silently corrupts the
partition. Add to T-OR-147, before any write: for each partition in the backup, compare the image
size with the partition size from the partition table (blocks x block size); record whether the
partition contains any factory bad block (from the BBT or the `edl` log); and, for a partition that
does, confirm on the spare that the read and the `program` write skip it identically before relying
on that image. The `boot` and `scrub` targets of the drill are checked first.

## Erratum 2 — duplicated phrase (supersedes original lines 107-108)

"Write-class work stays on a spare first -- still on a spare first; the primary is never the first
target." should read: "Write-class work stays on a spare first; the primary is never the first
target." No change of meaning.

## Erratum 3 — the `scrub` rehearsal is not a recovery proof (supersedes original lines 101-102)

The original says to "Rehearse on the `scrub` partition ... first; only then a `boot`-class
partition, with the restore verified by read-back + SHA and a successful cold boot", which reads as
if the `scrub` rehearsal were part of the recovery gate. It is not: nothing boots from `scrub`, so a
scratch write there validates the write path only (loader, verb, ECC mode, read-back + SHA) and
cannot demonstrate recovery from a non-booting device. Keep the scratch validation in step 2; the
recovery gate is the induced-failure `boot` drill alone, verified by a cold boot from the
non-booting state. The same applies to any UBI-rootfs restore: a UBI-formatted (`ubinize`) image
does not make the firehose writer UBI-aware, so that route needs its own spare-unit drill
(T-OR-194 in [`ROADMAP.md`](../ROADMAP.md); criteria in
[`docs/FIRMWARE-MODIFICATION.md`](../docs/FIRMWARE-MODIFICATION.md)).
