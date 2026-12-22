# backups/

Local-only destination for device backups (partition dumps, `/data` archives, stock config).
Everything in this directory except this README is gitignored: dumps contain proprietary
firmware and device identifiers (IMEI, MAC addresses, carrier provisioning) and must never be
committed or uploaded.

Keep a second copy off this machine. Procedure and verification:
[docs/BACKUP-AND-RECOVERY.md](../docs/BACKUP-AND-RECOVERY.md).

## Notable local-only contents (all gitignored)

- `edl-loaders/` — EDL loaders + the QFirehose tool used for NAND recovery. Signed/non-open
  binaries, kept here (never committed); provenance + SHA256 + build recipe are in the repo at
  [`re/edl-nand-write/QFIREHOSE-AND-LOADERS.md`](../re/edl-nand-write/QFIREHOSE-AND-LOADERS.md).
- `<date>-nand-rawoob/` — **experimental** raw capture of every partition (data + BCH parity, ECC
  off, 4352 B/page) from `scripts/edl-backup-oob.sh`. It cannot be restored from yet; see
  [`docs/EDL-NAND-RECOVERY.md`](../docs/EDL-NAND-RECOVERY.md).
- `<date>-V*-nand-edl/` — logical (no-OOB) per-partition images, the restore source for
  `scripts/edl-restore.sh`.
