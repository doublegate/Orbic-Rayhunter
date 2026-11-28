# Orbic RC400L NAND image — reverse-engineering map (2026-11-28)

Built from the full read-only EDL/firehose dump of all 17 partitions (see `docs/NAND-BACKUP.md`).
Structure, versions, addresses and component names only — **no identifier or key values** (IMEI /
IMSI / ICCID / RF calibration / Wi-Fi keys / admin password live in `efs2` / `dynamic_nv` / `sec` /
`system` configs and are deliberately excluded). Source images stay gitignored in `backups/`.

## SoC / hardware (from the appended DTB in `boot`)

- Model `Qualcomm Technologies, Inc. MDM 9607 MTP`; compatible `qcom,mdm9607-mtp`, `qcom,mdm9607`,
  `qcom,mtp`. `qcom,board-id = <0x08 0x00>`. Single **ARM Cortex-A7**.
- Kernel **Linux 3.18.48** (`gcc 4.9.3`, `#1 PREEMPT Fri Nov 20 11:38:41 CST 2020`); drivers are
  built-in (no `/lib/modules/*.ko`). Build `ro.build.version.release=202011201125`,
  `ro.product.name=mdm9607-base`.
- Boot cmdline (base, from the bootimg): `noinitrd rw console=ttyHSL0,115200,n8
  androidboot.hardware=qcom ehci-hcd.park=3 msm_rtb.filter=0x37 lpm_levels.sleep_disabled=1
  earlycon=msm_hsl_uart,0x78b3000`; `root=ubi0:rootfs ubi.mtd=16` is appended from the DT.
- Key peripherals (DTB, 179 nodes) with addresses, cross-referenced to the bootloader RE:
  - `nand@7980000` / `msm_qpic@7980000` — QPIC NAND controller (chip `NM14F2KSLAXCL-3B`,
    `0x2690ac98`, 512 MB, 4096 B page, 256 B OOB, BCH8).
  - `msm-imem@8600000` — IMEM; `android_usb@086000c8` lives here (both referenced by SBL1
    `boot_dload`, e.g. the `TZDI` TrustZone-dump descriptor check at `0x8600748`).
  - `smem@87d00000` — shared memory; its reg range includes **`0x193d000`** = TCSR_BOOT_MISC_DETECT
    (SBL1 `boot_dload` reads/writes the dump cookie bit `0x10` at `0x193d100` here).
  - `usb@78d9000` — USB controller = the **`0x078D9000`** base aboot's forced-download check reads
    (EDL is USB-triggered, which is why that check lives in the USB block).
  - `spi@78b6000` (ST7735S 128x128 panel), `uart@78b1000`, `i2c@78b8000/78ba000`,
    `gpio@c000..c500`, `bam_dmux@4044000`, `usbbam@78c4000`, `ipc-spinlock@1905000`, `smp2p`.

## Partition layout (exact, from firehose `printgpt` + dumped file sizes)

17 partitions, contiguous, filling the chip exactly: total `0x20000000` = **512 MiB**
(536,870,912 B). (`du` reports ~513 MiB due to 4 KiB block rounding of 17 files + `SHA256SUMS`.)

| # | Name | Offset | Length (hex) | Length (B) |
|---|---|---|---|---|
| 0 | `sbl` | 0x00000000 | 0x0280000 | 2,621,440 |
| 1 | `mibib` | 0x00280000 | 0x0280000 | 2,621,440 |
| 2 | `efs2` | 0x00500000 | 0x0C00000 | 12,582,912 |
| 3 | `dynamic_nv` | 0x01100000 | 0x0140000 | 1,310,720 |
| 4 | `efs2_bak` | 0x01240000 | 0x0140000 | 1,310,720 |
| 5 | `tz` | 0x01380000 | 0x0240000 | 2,359,296 |
| 6 | `rpm` | 0x015C0000 | 0x00C0000 | 786,432 |
| 7 | `aboot` | 0x01680000 | 0x0140000 | 1,310,720 |
| 8 | `boot` | 0x017C0000 | 0x07C0000 | 8,126,464 |
| 9 | `scrub` | 0x01F80000 | 0x00C0000 | 786,432 |
| 10 | `modem` | 0x02040000 | 0x37C0000 | 58,458,112 |
| 11 | `misc` | 0x05800000 | 0x00C0000 | 786,432 |
| 12 | `recovery` | 0x058C0000 | 0x07C0000 | 8,126,464 |
| 13 | `usrdata` | 0x06080000 | 0x18C0000 | 25,952,256 |
| 14 | `recoveryfs` | 0x07940000 | 0x18C0000 | 25,952,256 |
| 15 | `sec` | 0x09200000 | 0x0080000 | 524,288 |
| 16 | `system` | 0x09280000 | 0x16D80000 | 383,254,528 |

## Boot chain (static partitions)

| Partition | Size | What it is | RE notes |
|---|---|---|---|
| `sbl` | 0x280000 | SBL1 (PBL-loaded, Thumb) | Sahara + dload built in (`sbl1_sahara.c`, "Sahara: Hello pkt sent", `boot_dload.c`). Enters EDL via USB/strap; dump cookie = bit `0x10` @ TCSR `0x193d100` (dump-disabled in production -> resets). |
| `mibib` | 0x280000 | MIBIB partition table | 17-partition layout (matches `/proc/mtd` + firehose `printgpt`). |
| `tz` | 0x240000 | TrustZone / QSEE (ARM ELF) | OEM-signed metadata (`MD_SIG_OEM_PUB_KEY_ID`, `SW_VERSION`); "APPS_MSA Secure status is not set" — secure-boot not enforced. Mediates the SCM dload call. |
| `rpm` | 0xC0000 | RPM firmware (ARM ELF) | `QC_IMAGE_VERSION_STRING=RPM.BF.2.1.1-00066`, `OEM_IMAGE_VERSION_STRING=ubuntu04`. Power/clock mgmt. |
| `aboot` | 0x140000 | LK bootloader / fastboot (ARM ELF) | `app/aboot/{aboot,fastboot}.c`; **signed with Qualcomm "General Use Test Key"** -> fuse unblown. Has a `"dload mode key sequence detected"` path that sets dload via a secure SCM call; fastboot (`oem unlock/lock/device-info`, `enable/disable-charger-screen`); display ref `SLT779`. Confirmed byte-identical via EDL dump and `/dev/mtdblock7`. |
| `boot`/`recovery` | 0x7C0000 | Android bootimg (gzip zImage + appended DTB, no ramdisk) | Linux 3.18.48; DTB above. Rootfs is UBI, not a ramdisk. |
| `scrub`/`misc`/`sec` | small | scratch / boot-mode flags / secure state | mostly sparse; `sec` holds secure-boot state (not dumped-interesting; fuse unblown per aboot). |

## Modem + filesystems (UBI partitions)

| Partition | Size | Content |
|---|---|---|
| `modem` | 0x37C0000 | UBI, single `modem` volume (~36 MB used) — Hexagon modem firmware / AMSS images, NV. |
| `system` | 0x16D80000 | UBI `rootfs` (ubi0) — the Linux userland (below). |
| `usrdata` | 0x18C0000 | UBI `usrfs` — device config / `/usrdata` (`mode.cfg`, QCMAP config, etc.). |
| `recoveryfs` | 0x18C0000 | UBI — recovery rootfs. |
| `efs2` | 0xC00000 | Modem EFS2 filesystem — **not detailed here (secrets: IMEI, RF calibration)**. |
| `efs2_bak` | 0x140000 | EFS2 backup — secrets, not detailed. |
| `dynamic_nv` | 0x140000 | Modem dynamic NV — secrets, not detailed. |

## Rootfs userland (`system` -> ubi0:rootfs)

- BusyBox `linuxrc` init; `/etc/rc*.d`, boot scripts incl. `RNDIS.sh`/`ECM.sh`/`DEBUG.sh` (charge-boot
  detection, T-OR-076), `cld-hostapd-wlan0/1.sh` (dual-band hostapd).
- Qualcomm connectivity/modem stack: `/usr/bin/{QCMAP_ConnectionManager, qmuxd, netmgrd,
  atfwd_daemon, diag_mdlog, subsystem_ramdump, port-bridge(?)}`. `atfwd_daemon` implements vendor
  `AT+SYSCMD` (runs a command as root over the AT channel — a known root vector).
- Web admin: **GoAhead** (`/etc/xml/goahead`), docroots `/WEBSERVER/www` + `/var/www/web`; QCMAP-based
  UI (`QCMAP*.html`). Rich `/action/*` API: device/battery/clients/dial status, LAN/firewall/DMZ/DNS/
  MAC-filter config, SMS (`DelMessagesByType`), profiles, `SetRemoteAccessCfg` (the port-24 root-shell
  exploit endpoint), and the **FOTA/OTA** flow (`FotaCheckNewVersion`, `FotaGetVersionInfo`,
  `FotaDownload`, `FotaGetDownloadStatus`, `FotaUpgrade`) — OTA is web-API-driven, no standalone daemon.

## Security posture (observed)

- Secure boot **not enforced**: aboot test-key signed, QSEE "APPS_MSA Secure status is not set",
  `/proc/cmdline fuse_flag=0`. Confirmed in practice — the generic EG25 9x07 firehose loader
  authenticates in EDL (Sahara `PK_HASH 0xcc3153a8...`).
- Root is reachable without physical access via the GoAhead `SetRemoteAccessCfg` command injection
  (opens the port-24 BusyBox shell) and via `atfwd_daemon` `AT+SYSCMD`. These are the project's
  install/backup paths; both are documented upstream (Rayhunter installer, DagShell).

### Web / root access-control (binary RE of `goahead`, `atfwd_daemon`, `qcmap_auth`)

- **Two web stacks.** GoAhead (`/usr/bin/goahead`, serves `/action` + `/goform`, docroot
  `/var/www`) and a QCMAP CGI (`WEBSERVER/www/cgi-bin/{qcmap_web_cgi,qcmap_auth}`).
- **GoAhead auth is enforced on `/action`.** `route.txt`: `route uri=/action handler=action
  auth=...`; `/action/login` + `/action/logout` are the only unauthenticated entries. Users and
  **MD5 password hashes** live in `auth.txt`; `goahead` has default-password generation
  (`set_gen_password`, "MD5 default password"), `/action/ModifyPassword`, `/action/EncodePassword`,
  and logs "Password for user %s failed to authenticate".
- **`SetRemoteAccessCfg` is an *authenticated* command-injection root vector**, not a pre-auth
  bypass. `goahead` imports `system` + `execve`; the remote-access handler toggles telnetd via
  `/etc/init.d/telnetd restart|stop` (config attr `telnet_en`), and the published exploit injects a
  shell fragment through a config value that reaches `system()`. It therefore **requires the admin
  credential** (which `scripts/orbic-open-shell.py` reads from the mode-600 secret file) -- it is a
  post-auth RCE, consistent with the project's install model.
- **`atfwd_daemon` `AT+SYSCMD` is a root command-exec backdoor.** The daemon runs as root, imports
  `system` + `popen`, and the `+SYSCMD` handler ("Goint into SYSCMD" -> "Goint into make system to
  %s") passes its AT argument straight to `system()`. No auth beyond access to the AT channel (not
  exposed in the stock `f626` RNDIS-only USB composition; reachable on `/dev/smd*` or a DIAG-enabled
  composition). It also implements `+CHIPID`/`+SER` provisioning (writes a per-device blob to
  `/usrdata/sec/chipid`).
- **QCMAP CGI auth** is session-based: `qcmap_auth` issues a 16-char token from `/dev/urandom` into
  `/data/www/session_token.txt`, tracks `/data/www/login_attempt` (lockout), user `admin`.
- **FOTA/OTA is dormant by default.** `fota_cfg.xml` has `autocheck/autodown/autoinstall=0` and
  **blank** `requesturl`/`reporturl`/`rskey`/`channel`/`brand`; there is no standalone FOTA daemon --
  updates are only driven on demand through the GoAhead `/action/Fota*` endpoints. (Bears on the
  T-OR-018 OTA-block posture: nothing phones home unless the web flow is invoked.)

## Not covered / deliberately excluded

- OOB / factory bad-block table (firehose returns ECC-corrected main area only).
- Secret VALUES (IMEI/IMSI/ICCID/calibration/Wi-Fi keys/admin password hash) — structure noted,
  values never printed or committed.
- Remaining deeper RE available on request: full QCMAP `/action` handler decompilation, the modem
  MBN component breakdown, and the EFS2 internal (NV-item) layout.
