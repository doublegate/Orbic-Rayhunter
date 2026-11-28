# Full raw NAND backup (EDL / firehose)

Status: **staged, read-only path validated; the on-device dump is not yet executed.**
This is the procedure behind **T-OR-098**. The file-level `tar` backup in
[BACKUP-AND-RECOVERY.md](BACKUP-AND-RECOVERY.md) remains the restore path for this project's
own writes; this document is the separate, bit-level/partition-image backup effort.

## Why not live `nanddump`

Raw `/dev/mtdN` reads over the running OS **deadlock** this device: a raw MTD read takes the
MTD per-chip lock (`nand_get_device`), which UBI's background thread holds during
wear-leveling/scrub, so the read blocks in uninterruptible D-state and needs a power-cycle
(measured 2026-11-23: mtd0 `sbl` read, then later partitions 0-byte'd or hung). mtd1-6
(mibib/efs2/dynamic_nv/efs2_bak/tz/rpm) return 0 bytes immediately -- they are modem-owned /
not apps-readable at runtime, not a `nanddump` flag problem. The fix is to read the NAND when
nothing else holds it: either detach UBI (live, OOB-exact, power-cycle risk) or read the NAND
controller directly from EDL (no OS running, logical/no-OOB). These are **two tracks**:

| Track | Reaches | Bit-exact + OOB? | Risk |
|---|---|---|---|
| EDL + firehose (this doc) | all 17 partitions incl. modem/secure | no (logical, ECC-corrected) | reboots to EDL; read verbs are safe |
| Live `ubidetach` + `nanddump --oob` | apps-readable partitions only | yes | power-cycle risk if rootfs detach races |
| Chip-off | everything incl. factory BBT | yes | physical |

EDL is the recommended first track: it reaches the partitions that 0-byte live and carries no
brick risk on read verbs.

## Viability on this unit (evidence)

- **EDL/Sahara is reachable.** The dumped SBL1 (`backups/<date>/nand/mtd00-sbl.img`) contains
  `sbl1_sahara.c` + "Sahara: Hello pkt sent" and `boot_dload.c`/`boot_dload_debug.c`, so SBL1
  speaks Sahara over `05c6:9008` once the download-mode cookie is set. (SBL1 also has
  `sbl1_efs_handle_cookies`, i.e. it can read a dload cookie from EFS -- but see the entry
  section: we deliberately do **not** use the EFS-cookie method, because it is a persistent write
  to an unbacked-up partition.)
- **Secure-boot fuse is almost certainly unblown**, so a Qualcomm-test-signed 9x07 firehose
  should authenticate: `aboot` is signed with Qualcomm's "General Use Test Key" and
  `/proc/cmdline` carries `fuse_flag=0`. **Confirm empirically** by reading the device `PK_HASH`
  during Sahara (printed by `edl`) -- a default/zero value means unblown.
- **The NAND chip is supported:** ID `0x2690ac98` = `QUECTEL_NAND_NM14FSK2LAXCL`, 512 MB,
  4096 B page, 256 B OOB, BCH 8-bit, QPIC/BAM controller -- already in `edl`'s `nand_config.py`.
- **The loader is geometry-agnostic.** `prog_nand_firehose_9x07.mbn` probes the NAND at runtime
  (`storageDeviceGetStorageInfo()`; `<configure>` validates `SECTOR_SIZE_IN_BYTES`/
  `PAGES_PER_BLOCK` against the real disk), so the EG25-sourced loader adapts to this chip.

**Caveat:** this exact path is UNTESTED on RC400L hardware (semi-novel). A sibling MDM9607 MiFi
reported the firehose hanging after Sahara (possible loader/HWID mismatch) -- if that happens,
power-cycle (nothing was written) and the device boots normally.

## Tooling

- `bkerler/edl` (cloned at `~/Code/GH_Clone-Projects/edl`; NAND support via `--memory=nand`,
  `qc_nand_extract.py`). Not published for Python 3.14; run it from a Python 3.11 venv.
- Loader: `prog_nand_firehose_9x07.mbn`, 128376 bytes, SHA-256
  `2e32df166a2d67facf500db19e1b741d11d1f183aa8decb2c944319da88a41b6`, from the public
  `Biktorgj/quectel_eg25_recovery` (also bundled in `CwithW/qdc507-firmware-recovery`).
  **Verify this hash before use.** The loader is Quectel/Qualcomm property; it is not
  redistributed in this repo.

## Prerequisite: USB access (one-time)

The EDL device (`05c6:9008`) enumerates as `root:root` under `/dev/bus/usb`, so `edl` needs
either root or a udev rule. Install once (needs root):

```sh
# /etc/udev/rules.d/51-edl.rules
SUBSYSTEM=="usb", ATTR{idVendor}=="05c6", ATTR{idProduct}=="9008", MODE="0660", GROUP="plugdev"
```

```sh
sudo install -m0644 51-edl.rules /etc/udev/rules.d/51-edl.rules
sudo udevadm control --reload-rules && sudo udevadm trigger
```

(Then the user must be in `plugdev`.) Without the rule, run each `edl` command under `sudo`.

## Procedure (read-only)

All commands below only read, and every EDL **entry** method here is likewise non-persistent.
**Never run `w` / `wl` / `wf` / `e` / `program` / `erase`**, and **never set the EFS dload
cookie** -- those are the only ways to write/brick.

1. **Enter EDL (no NAND write).** Easiest from the root shell (see BACKUP-AND-RECOVERY.md to open
   it): `reboot edl`, which sets a *volatile* restart reason (cleared on the next normal boot).
   If the device re-enumerates as `05c6:9008` (was `05c6:f626`), you are in EDL. If it boots
   normally instead, use the documented **hardware EDL test point** (XDA RC400L thread) -- also
   no NAND write. A wrong trigger just boots normally; low risk.
   **Do NOT use the EFS dload-cookie method** as a fallback: it is a persistent write to the
   modem `efs2` partition (which the `tar` backup cannot read, so it has no backup), and if the
   firehose then hangs after Sahara (a documented risk on this hardware) and SBL1 does not clear
   the cookie first, the device can be trapped in an EDL loop. It stays out of this read-only
   runbook until that clearing behavior is verified and a modem-partition backup exists.
2. **Confirm the loader authenticates + read the partition table (and `PK_HASH`):**
   `edl --loader=prog_nand_firehose_9x07.mbn --memory=nand printgpt`
3. **Dump every partition** to a gitignored directory (never on-device; never committed):
   `edl rl backups/<date>/nand-edl --memory=nand --genxml --loader=prog_nand_firehose_9x07.mbn`
   (or whole-flash: `edl rf backups/<date>/nand-edl/flash.bin --memory=nand --loader=...`).
4. **Hash and copy off-repo:** `sha256sum backups/<date>/nand-edl/* > .../SHA256SUMS`, then an
   encrypted off-repo copy as in BACKUP-AND-RECOVERY.md section 5.
5. **Exit EDL:** `edl reset` (or power-cycle); the device boots normally.

## What NOT to commit

The dumps contain IMEI/IMSI/ICCID/calibration (efs2, sec, dynamic_nv). They live only under the
gitignored `backups/` tree plus the encrypted off-repo copy -- never in git, never in a release.
