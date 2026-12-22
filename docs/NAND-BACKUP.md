# Full logical NAND partition backup (EDL / firehose)

> **Update 2026-12-22:** `boot` has been restored from this image set with QFirehose and cold-booted;
> no other partition has. The images of `modem`, `TZ`, `efs2_bak` and
> `system` appear to skip bad blocks and must
> not be written back whole. For restores, [EDL-NAND-RECOVERY.md](EDL-NAND-RECOVERY.md) supersedes the
> statements below.

Status: **ACHIEVED on hardware 2026-11-28.** A complete, read-only **logical** image of all 17 NAND
partitions (ECC-corrected main-area data, no OOB; see "What this gives" below) was taken from the
reference RC400L via EDL + firehose, hashed, and cross-checked against an independent read for
`aboot`. This is the procedure behind **T-OR-098**. The file-level `tar` backup in
[BACKUP-AND-RECOVERY.md](BACKUP-AND-RECOVERY.md) remains the restore path for this project's own
writes; this document is the separate partition-image backup. Restoring from it is unproven
(T-OR-147).

## Result (reference unit)

- **EDL entry (no soldering):** with the device on, hold the **Reset** pinhole, then also press
  and hold **Power** (both ~10 s). The device re-enumerates `05c6:f626` -> **`05c6:9008`**
  (Qualcomm QDL/EDL). This is the sibling-Moxee combo (Rayhunter #993); **confirmed working on the
  RC400L here** (previously only documented for the Moxee).
- **Loader authenticates.** The public EG25 `prog_nand_firehose_9x07.mbn` (SHA-256
  `2e32df166a2d67facf500db19e1b741d11d1f183aa8decb2c944319da88a41b6`) uploads and runs. Sahara
  reports `MSM_ID 0x000480e1`,
  `PK_HASH 0xcc3153a80293939b...` (matches the documented genuine-Orbic hash), CPU MDM9207. The
  secure-boot fuse is unblown (aboot is test-key signed), so the generic 9x07 loader is accepted
  -- settling the prior "no loader confirmed working" open question (#993).
- **Chip:** firehose reports `NM14F2KSLAXCL-3B`, `total_blocks 2048`, `block_size 262144`,
  `page_size 4096` (512 MiB; matches the dmesg `0x2690ac98` / edl `nand_config`).
- **Dump:** all 17 partitions read, sizes matching the MIBIB table exactly (`sbl` 0x280000 ..
  `system` 0x16D80000), total `0x20000000` = **512 MiB** (536,870,912 B; contiguous, filling the
  chip), into a gitignored directory with `SHA256SUMS`. `du -sh` prints `513M` only because it
  rounds 512 MiB plus a few KiB (`SHA256SUMS` and the directory entry) up to the next MiB; every
  partition is a whole number of 256 KiB blocks, so file-block rounding adds nothing.
- **Integrity cross-check:** the EDL-dumped `aboot.bin` is byte-identical
  (`e3565e6c...`) to an independently pulled copy via `/dev/mtdblock7` -- two separate read paths
  agree.
- **Clean exit:** `edl reset` returns the device to a normal boot; the daemon resumes recording.

## Tooling

- `bkerler/edl` at commit `2ce7cf2d8e7767e0d7f1bba9b25905a5095f85c4` (the clone used on
  2026-11-28), run from a Python 3.11 venv (it was not installable on 3.14). One import in its
  `seriallib.py` failed and was fixed locally; the exact edit was not recorded, so expect to repeat
  that fix (or use a later commit where it is fixed) and record the commit and any local diff
  beside the backup.
- Loader `prog_nand_firehose_9x07.mbn` from the public `Biktorgj/quectel_eg25_recovery` (also in
  `CwithW/qdc507-firmware-recovery`). Quectel property, not redistributed in this repo; keep it
  outside the repository (the commands below assume it is in the current directory, so run them
  from where you keep it; `*.mbn` is also gitignored as a backstop).
  **Verify the full digest before use** -- the fuse is unblown, so Sahara will run *any* loader
  with raw NAND write/erase access on a device with no software unbrick path:

  ```sh
  echo '2e32df166a2d67facf500db19e1b741d11d1f183aa8decb2c944319da88a41b6  prog_nand_firehose_9x07.mbn' | sha256sum -c
  ```

## Prerequisite: USB access (one-time)

EDL (`05c6:9008`) enumerates `root:root`, so `edl` needs root or a udev rule:

```sh
# /etc/udev/rules.d/51-edl.rules
SUBSYSTEM=="usb", ATTR{idVendor}=="05c6", ATTR{idProduct}=="9008", MODE="0660", TAG+="uaccess"
```

```sh
sudo install -m0644 51-edl.rules /etc/udev/rules.d/51-edl.rules
sudo udevadm control --reload-rules && sudo udevadm trigger   # grants the logged-in seat user access
```

`TAG+="uaccess"` works on systemd distributions without a `plugdev` group (Fedora, Arch); on a
distribution that uses `plugdev`, `GROUP="plugdev"` with your user in that group also works.

## Procedure (read-only)

Every command here only reads. **Never run `program` / `erase` / `firmwarewrite` / `poke` / the
`w*`/`e*` verbs**, and never write a dload cookie to NAND -- those are the only brick vectors.

1. **Enter EDL** with the button combo above; confirm `lsusb` shows `05c6:9008`.
2. **Confirm the loader + read the partition table:**
   `edl --loader=prog_nand_firehose_9x07.mbn --memory=nand printgpt`
3. **Dump every partition** to a private, gitignored directory (never on-device, never committed).
   Create it first with owner-only access, since the images hold identifiers and secrets:
   `umask 077 && mkdir -p backups/<date>-nand-edl`, then
   `edl --loader=prog_nand_firehose_9x07.mbn --memory=nand rl backups/<date>-nand-edl`
   **Do NOT pass `--genxml`** -- it crashes on NAND in this edl
   (`'nand_partition' object has no attribute 'generate_rawprogram'`); `rl` without it works.
   For a single partition: `edl ... --memory=nand r <name> <out.bin>`.
4. **Check the dump is complete:** there must be 17 `.bin` files, each the size the `printgpt`
   table gives for its partition, and together `0x20000000` bytes (536,870,912); a missing or
   short file means the dump failed, so repeat it before relying on the set.
5. **Hash + off-repo copy:** `cd backups/<date>-nand-edl && sha256sum *.bin > SHA256SUMS`, then
   an encrypted off-repo copy as in [BACKUP-AND-RECOVERY.md](BACKUP-AND-RECOVERY.md) section 5.
6. **Exit EDL:** `edl --memory=nand reset` (pass `--memory=nand` as in the reads; the first reset
   may print a sector-size config error but still resets); the device boots normally.

## What this gives, and what it does not

EDL firehose returns **logical, ECC-corrected main-area** data per partition -- a **read-only
logical partition-image set**. It is **not** bit-exact: it omits raw spare/OOB bytes and the
factory bad-block table, so it is a backup-and-offline-RE asset, **not a verified restore image**.
**No write/restore has been tested** (and `edl`'s NAND write path is unexercised here), so treat
the restore path as unproven on this no-software-unbrick device. A bit-exact-with-OOB image would
need live `ubidetach` + `nanddump --oob` (power-cycle risk) or chip-off. For this project's actual
purpose -- a full partition-image backup plus offline RE of the bootloaders, modem, TZ, kernel and
rootfs -- the firehose image set is sufficient. Non-UBI static partitions (e.g. `aboot`) also read
cleanly live via `/dev/mtdblockN` without the raw-NAND hang.

The offline RE of this image set is in
[../ref-docs/orbic-nand-image-re-2026-11-28.md](../ref-docs/orbic-nand-image-re-2026-11-28.md)
(read with its [2026-12-07 errata](../ref-docs/orbic-nand-image-re-errata-2026-12-07.md)).

## What NOT to commit

The images contain IMEI/IMSI/ICCID/RF-calibration and secrets (`efs2`, `dynamic_nv`, `sec`,
`system`/`usrdata` configs). They live only under the gitignored `backups/` tree plus the
encrypted off-repo copy -- never in git, never in a release.
