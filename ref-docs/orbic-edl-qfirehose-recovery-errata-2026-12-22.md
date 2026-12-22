# Errata: EDL QFirehose recovery record (2026-12-22)

Corrects [orbic-edl-qfirehose-recovery-2026-12-22.md](orbic-edl-qfirehose-recovery-2026-12-22.md),
which is immutable. Found the same day by re-reading the session log and checking the captures offline.

- **"The ECC-on read afterwards failed" is not a result about the raw write.** The command stopped at
  `Couldn't detect partition: SCRUB` and read nothing. `SCRUB` also held scrambled data from an earlier
  buggy write: none of the 1536 codewords in the capture taken just before the write passes its parity
  check. Raw restore is untested, not failed.
- **The parity can be checked offline.** It is BCH-8 over 516 data bytes, `data * x^104 mod g(x)`,
  GF(2^13) with primitive polynomial `0x201b`, most significant bit first. The final 17-partition capture
  has no uncorrectable codeword. All-zero codewords pass trivially, so this does not show that the
  zero-reading blocks of `modem` and `system` are good.
- **`TZ` and `efs2_bak` have no skipped blocks.** After ECC correction their raw captures equal the
  2026-11-28 logical images. Only `modem` and `system` have blocks that read as all zeros.
- **The bad-block pre-scan of the streaming writers did nothing**: `check_block()` sets
  `NAND_FLASH_EXEC`, which bkerler/edl does not map to a register. This also applies to
  [orbic-edl-nand-write-hardened-2026-12-21.md](orbic-edl-nand-write-hardened-2026-12-21.md) and
  [orbic-edl-nand-write-2026-12-21.md](orbic-edl-nand-write-2026-12-21.md). The hardened patch was fixed
  after those runs, so its current scan differs from the code that ran on the device.

Current spec: [../docs/EDL-NAND-RECOVERY.md](../docs/EDL-NAND-RECOVERY.md).
