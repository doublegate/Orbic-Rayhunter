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
- **[decompile pending] The exact T-OR-099 answers** — the `DIAG_IOCTL_*` numbers/conventions
  (`SWITCH_LOGGING`, `COMMAND_REG`, `DCI_*`), whether memory-device mode is exclusive, and how masks
  merge across clients — are **not** string literals; they need either the matching public Qualcomm
  **msm-3.18 kernel source** (`drivers/char/diag/`, which this kernel version tracks and which can be
  diffed against for the Orbic's deltas) or a decompile. The msm-source route is the cheaper and more
  reliable path and is recommended over decompiling the stripped vmlinux.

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
| T-OR-099 diagchar | diagchar+DCI multi-client arch, per-client masks | ioctl numbers / memory-device exclusivity (or use msm source) | — |
| T-OR-170 (prereq) | done — see `orbic-recovery-restore-path-2026-12-06.md` | recovery OTA-signature enforcement | drill: spare only |
