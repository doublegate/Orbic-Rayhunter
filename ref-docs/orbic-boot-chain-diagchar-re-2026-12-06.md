# Orbic RC400L — boot-chain (aboot) & diagchar driver RE, first pass (2026-12-06)

Read-only reverse engineering of `aboot` and the kernel (`boot`) from the T-OR-098 NAND dump
(`backups/2026-11-28-V1.5.0-nand-edl/`). Covers **T-OR-094** (boot chain: aboot, boot, kernel cmdline,
test-key signing) and **T-OR-099** (diagchar driver: ioctl conventions, mask sharing with other DIAG
clients) at the **string / structure level**. Items that require function-level decompilation are
marked **[decompile pending]** and are deferred to the IDA + Mythos session (Hopper's ARM analysis of
the stripped LK bootloader did not carve clean function boundaries around the verify path, and the
secure-boot-enforcement conclusion is security-critical enough that it must be read from a proper
decompile, not guessed from strings).

Dated research corpus — immutable. Corrections go in a new dated file. No device was touched; no
firmware is committed (images stay gitignored; this is analysis prose only).

> **Superseded in part:** the secure-boot hypothesis below ("fuse unblown suggests
> verify-but-not-enforce") was tested by decompilation and is **wrong**. See
> `orbic-aboot-secure-boot-enforcement-2026-12-06.md`: aboot's boot-image check is enforced,
> fail-closed and fuse-independent.

## T-OR-094 — boot chain

### aboot (`aboot.bin`, 1,310,720 B partition; 394,992 B ELF content)

- **Format:** 32-bit ARM ELF (`EI_CLASS=1`, `EI_DATA=1` little-endian, `e_machine=0x28`), single
  `PT_LOAD` RWE segment at **vaddr `0x82900000`** (`p_offset=0x10000`, `filesz=0x604f0`,
  `memsz=0x74e90`), `GNU_STACK` RWE. This is **Qualcomm's Little Kernel (LK) aboot** (APPSBL),
  loaded by SBL at `0x82900000`. Hopper reports 106 procedures.
- **Boot responsibilities confirmed by strings/structure:** parses the **GPT/MBR** (`GPT: Primary
  signature invalid …`, `MBR signature does not match.`), constructs the Linux **kernel cmdline**
  with `androidboot.*` keys (`androidboot.emmc=true`, `androidboot.serialno=`, `androidboot.mode=`,
  `androidboot.alarmboot=true`), and loads/validates the boot image before jump
  (`Tags addresses overlap with aboot addresses.`, `Fdt addresses overlap with aboot addresses.`).
- **Image authentication is present.** The format string
  `ERROR: Image Invalid! signature check failed! ret %d` (literal start vaddr **`0x82943e00`**) is
  referenced from **`0x8290df24`**, inside the procedure Hopper bounds as `sub_82900210`. Related
  secure-boot strings: `secure boot` (`0x82944e3e`), `Device is …` (`0x82945fbc`, the lock-state
  banner), `authentication` (`0x82958997`). So aboot **does** run an image-signature check on the
  boot/recovery image before booting it.
- **[decompile pending] The decisive questions** (all at/around `0x8290df24` / `sub_82900210`):
  1. Is the signature check **enforced** (fail-closed: a bad/absent signature halts boot) or is it
     gated by a **secure-boot fuse** such that an unfused/unlocked device logs the error but
     continues? The RC400L's EDL loader authenticated with the **fuse unblown** (`PK_HASH
     0xcc3153a8…`, per `docs/NAND-BACKUP.md`), which strongly suggests secure boot is **not** blown
     on this unit — meaning aboot likely verifies-but-does-not-enforce, i.e. a self-signed or
     test-key boot image may boot. **This must be confirmed from the decompile, not assumed.**
  2. Which key / cert chain is checked (OEM `PK_HASH` in fuses vs an embedded test key), and whether
     a `Device is unlocked` path skips verification.
  3. Whether `fastboot`/unlock or any cmdline path disables the check.
  This conclusion gates whether a custom/recovery boot image (T-OR-170, T-OR-153) can be booted
  without the carrier's signing key, so it is the single most important decompile target in v1.9.0.

### Kernel / boot image (`boot.bin`, 8,126,464 B)

- Android boot image (`ANDROID!`): header page_size 4096, `kernel_addr=0x80008000`,
  `tags_addr=0x81e00000`, **no ramdisk** (ramdisk_size 0 — the main rootfs is the `system` UBI, not
  an initramfs; cmdline carries `noinitrd`). Kernel payload: 4,589,856 B **zImage** (ARM, kernel
  >=3.17 <4.15), gzip-compressed body at offset `0x402F` decompressing to a 9,876,208 B vmlinux.
- Recovery image (`recovery.bin`, same 8,126,464 B size) carries cmdline
  `noinitrd rw console=ttyHSL0,115200,n8 androidboot.hardware=qcom ehci-hcd.park=3
  msm_rtb.filter=0x37 lpm_levels.sleep_disabled=1`.

## T-OR-099 — diagchar driver (DIAG client contention)

From the decompressed vmlinux (string/structure level):

- **Standard Qualcomm `diagchar`** char driver: `diagchar_open` / `diagchar_close` / `diagchar_write`,
  `diagchar cdev`, `diagchar class`, `diagchar_mutex`, with the usual mempool management
  (`cannot allocate %s mempool`, …). The `/dev/diag` node is created via the cdev+class (no literal
  path string).
- **DCI (Diag Consumer Interface) multi-client framework present:** `DCI Client Count`,
  `dci client tgid`, `DCI client token`, `dci client with pid`, `dci_connect` / `dci_disconnect`,
  and **per-client mask management** (`dci_clear_log_mask`, `dci_clear_event_mask`,
  `dci_ctrl_pkt`, `dci_apps_data`). DCI is explicitly designed for **multiple concurrent DIAG
  consumers**, each with its own registered log/event mask.
- **Implication for capture profiles (T-OR-137 / the v2.2.0 work):** because DIAG supports multiple
  clients through DCI with per-client masks, enabling additional log codes for rayhunter need not
  evict the stock clients (`mbimd`, `diagrebootapp`) — *if* rayhunter registers as a DCI client or
  the masks are additive. The legacy **memory-device logging mode** (which rayhunter/`DiagDevice`
  uses) is the contended case: it is a single-owner streaming mode, not DCI.
- **Concurrency model — RESOLVED from the matching public source** (Qualcomm `kernel/msm`
  `drivers/char/diag/`, commit `2f8dc97f87aee4a7680405f18233de9c6f65507c`, the msm-3.18 line this
  Linux 3.18.48 build tracks; cross-checked against this binary's `diagchar`/DCI strings):
  - **The legacy logging mode is a single, driver-wide, mutually-exclusive setting.**
    `diag_switch_logging(int requested_mode)` (diagchar_core.c:871) reads and writes the one global
    field `driver->logging_mode` (compare at :892, assign at :901), with explicit special-casing of
    the `MEMORY_DEVICE_MODE` ⇄ `USB_MODE` transition (:947-948). There is **no** per-client logging
    mode. So when a client switches to `MEMORY_DEVICE_MODE` (on-device file logging — the mode
    rayhunter's `DiagDevice` uses), it takes the apps-side DIAG stream away from any `USB_MODE`
    client (e.g. QXDM over USB) **driver-wide**. The mux-layer modes are `DIAG_USB_MODE=0`,
    `DIAG_MEMORY_DEVICE_MODE=1`, `DIAG_NO_LOGGING_MODE=2` (diag_mux.h:24-26).
  - **DCI clients coexist independently of the logging mode.** `struct diagchar_dev` carries DCI
    state (`dci_client_list`, `num_dci_client`, `dci_tag`) separate from `logging_mode`, and
    `DIAG_PROC_DCI` (1) is a distinct proc slot from `DIAG_PROC_MEMORY_DEVICE` (2). DCI consumers
    register their own per-client log/event masks (the binary's `dci_clear_log_mask` /
    `dci_clear_event_mask` / `DCI Client Count` confirm this), so adding DCI-based consumers does not
    evict the memory-device logger or each other.
  - **Implication for rayhunter + capture profiles (T-OR-137):** rayhunter can safely *own*
    `MEMORY_DEVICE_MODE` as long as nothing else needs apps-side USB diag at the same time (the stock
    `mbimd`/`diagrebootapp` do not stream apps DIAG to USB in normal operation). Enabling extra log
    codes within memory-device mode is a mask change on the single owned stream, not a second
    client, so it does **not** reintroduce contention. A would-be concurrent QXDM-over-USB capture
    **is** mutually exclusive with rayhunter and must be run via DCI or not at all.
  - **Not pinned:** the raw `DIAG_IOCTL_*` command numbers (they live in a uapi header path not
    located in this pass); not needed for the contention conclusion, and recoverable from the same
    source tree if a future ticket needs them.

## Method (reproducible)

- vaddr of a byte in aboot = `0x82900000 + (file_offset - 0x10000)` (single LOAD segment). Used to
  turn `grep -abo` string offsets into addresses for Hopper `xrefs`.
- Kernel: `binwalk` located the gzip payload at `0x402F`; `binwalk --extract` produced the vmlinux
  for string analysis. (`strings(1)` silently errors on the long scratchpad path — use `readelf -p`
  for ELF sections and `grep -a` on raw files.)
- Hopper 6.6.0 is the working REA provider for ARM32 here (IDA registered but its MCP process was not
  listening on `127.0.0.1:13337`; this Ghidra build auto-routes to a NativeAOT path for the target).

## Status

| Ticket | Read-only (this doc) | Needs IDA+Mythos decompile | Needs device |
|---|---|---|---|
| T-OR-094 boot chain | aboot format, cmdline, verify site located, secure-boot strings | **enforcement vs fuse-gated** verify logic (the gating question) | — |
| T-OR-099 diagchar | **done** — diagchar+DCI arch + concurrency model resolved from msm-3.18 source (global-exclusive logging mode; DCI coexists) | raw ioctl numbers only (not needed; in uapi header) | — |
| T-OR-170 (prereq) | done, negative: no stock restore path — see `orbic-t-or-170-recovery-drill-assessment-2026-12-06.md` (the restore-path note's primitive was withdrawn) | recovery OTA-signature enforcement | drill not run |
