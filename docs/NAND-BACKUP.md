# Full raw NAND backup (EDL / firehose)

Status: **ACHIEVED on hardware 2026-11-28.** A complete, read-only image of all 17 NAND
partitions was taken from the reference RC400L via EDL + firehose and verified. This is the
procedure behind **T-OR-098**. The file-level `tar` backup in
[BACKUP-AND-RECOVERY.md](BACKUP-AND-RECOVERY.md) remains the restore path for this project's own
writes; this document is the separate bit-level/partition-image backup, now proven.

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
  `page_size 4096` (512 MB; matches the dmesg `0x2690ac98` / edl `nand_config`).
- **Dump:** all 17 partitions read, sizes matching the MIBIB table exactly (`sbl` 0x280000 ..
  `system` 0x16D80000), total `0x20000000` = **512 MiB** (536,870,912 B; contiguous, filling the
  chip -- `du` shows ~513 MiB from block rounding), into a gitignored directory with `SHA256SUMS`.
- **Integrity cross-check:** the EDL-dumped `aboot.bin` is byte-identical
  (`e3565e6c...`) to an independently pulled copy via `/dev/mtdblock7` -- two separate read paths
  agree.
- **Clean exit:** `edl reset` returns the device to a normal boot; the daemon resumes recording.

## Tooling

- `bkerler/edl` (cloned at `~/Code/GH_Clone-Projects/edl`), run from a Python 3.11 venv (not
  published for 3.14; one upstream `seriallib.py` import bug patched locally).
- Loader `prog_nand_firehose_9x07.mbn` from the public `Biktorgj/quectel_eg25_recovery` (also in
  `CwithW/qdc507-firmware-recovery`). Quectel property, not redistributed in this repo.
  **Verify the full digest before use** -- the fuse is unblown, so Sahara will run *any* loader
  with raw NAND write/erase access on a device with no software unbrick path:

  ```sh
  echo '2e32df166a2d67facf500db19e1b741d11d1f183aa8decb2c944319da88a41b6  prog_nand_firehose_9x07.mbn' | sha256sum -c
  ```

## Prerequisite: USB access (one-time)

EDL (`05c6:9008`) enumerates `root:root`, so `edl` needs root or a udev rule:

```sh
# /etc/udev/rules.d/51-edl.rules
SUBSYSTEM=="usb", ATTR{idVendor}=="05c6", ATTR{idProduct}=="9008", MODE="0660", GROUP="plugdev"
```

```sh
sudo install -m0644 51-edl.rules /etc/udev/rules.d/51-edl.rules
sudo udevadm control --reload-rules && sudo udevadm trigger   # user must be in plugdev
```

## Procedure (read-only)

Every command here only reads. **Never run `program` / `erase` / `firmwarewrite` / `poke` / the
`w*`/`e*` verbs**, and never write a dload cookie to NAND -- those are the only brick vectors.

1. **Enter EDL** with the button combo above; confirm `lsusb` shows `05c6:9008`.
2. **Confirm the loader + read the partition table:**
   `edl --loader=prog_nand_firehose_9x07.mbn --memory=nand printgpt`
3. **Dump every partition** to a gitignored directory (never on-device, never committed):
   `edl --loader=prog_nand_firehose_9x07.mbn --memory=nand rl backups/<date>-nand-edl`
   **Do NOT pass `--genxml`** -- it crashes on NAND in this edl
   (`'nand_partition' object has no attribute 'generate_rawprogram'`); `rl` without it works.
   For a single partition: `edl ... --memory=nand r <name> <out.bin>`.
4. **Hash + off-repo copy:** `cd backups/<date>-nand-edl && sha256sum *.bin > SHA256SUMS`, then an encrypted off-repo copy as
   in BACKUP-AND-RECOVERY.md section 5.
5. **Exit EDL:** `edl reset` (the first reset may print a sector-size config error but still
   resets); the device boots normally.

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

## What NOT to commit

The images contain IMEI/IMSI/ICCID/RF-calibration and secrets (`efs2`, `dynamic_nv`, `sec`,
`system`/`usrdata` configs). They live only under the gitignored `backups/` tree plus the
encrypted off-repo copy -- never in git, never in a release.
