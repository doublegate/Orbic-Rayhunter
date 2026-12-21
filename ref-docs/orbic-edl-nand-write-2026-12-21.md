# Orbic RC400L EDL NAND write — SOLVED (2026-12-21)

Outcome of the T-OR-147 write-path investigation on the **primary** unit (owner-authorized
SCRUB-only safe-write-test; see [FIRMWARE-MODIFICATION.md](../docs/FIRMWARE-MODIFICATION.md) owner
decision). **A working, verified, ECC-correct EDL NAND write-restore now exists for this device.**
Builds on the read-only backup ([orbic-edl-write-restore-2026-12-06.md](orbic-edl-write-restore-2026-12-06.md),
T-OR-098) and supersedes-by-extension that doc's open "no confirmed write loader" item. Untrusted
third-party tooling/data; reference only.

## Result

- Wrote two distinct 768K images to the unused `SCRUB` partition over EDL and read each back
  **byte-identical** (SHA-verified): a marker image (`61683b40…`) and the pristine original
  (`fa066df8…`). ECC is regenerated correctly by the NAND controller (verified through the
  ECC-enabled read pipeline).
- `SCRUB` was restored to its exact factory-original content at the end; the unit cold-booted to
  normal service. `aboot`/`boot` verified byte-identical to backup throughout — never touched.
- **T-OR-147 Step 2 (write-path validation) PASSES.** Step 3 (induce boot failure + restore +
  cold-boot) remains, and is **spare-only** (Hard Rule 4): it writes a `boot`-class partition.

## Root cause (what was actually wrong)

Not the loader, not the device — **the EDL client's NAND write code (bkerler/edl)**:

- **Firehose write is broken for this chip.** Both the generic `prog_nand_firehose_9x07.mbn`
  (`2e32df16…`, 128376 B) and the HWID-matched factory `…_fhprg_9x07.mbn` (`5bfdaffe…`, 132016 B)
  authenticate and **read** correctly, but `program` **ACKs success while committing nothing usable**
  (write marker absent even from a raw, ECC-disabled read; the ECC-on read returns deterministic
  garbage with spurious UBI headers). Identical failure on both loaders ⇒ the firehose loader's
  NAND-program config is wrong for this chip and the firehose client can't drive it. Matches
  bkerler/edl issue #522 ("MDM9207 Write failed to NAND", `HANDLE_PROGRAM_FAILURE`).
- **bkerler/edl's high-level *streaming* write is also unfinished.** With the streaming loader it
  reads correctly but the `w` path (a) sends an **empty** partition table (`send_ptable` rejection),
  and (b) even fixed, its `send_section_header` write-enable requires sending a partition table that
  invokes the loader's **repartition/erase** path — unsafe (can corrupt `mibib`).

The fix is to **bypass the client's partition-table/section-header write entirely** and drive the
loader's low-level NAND-controller interface directly (the `enprg_peek` loader exposes memory
peek/poke), erasing and programming **specific blocks by number** — the qtools `qwdirect` approach.

## The loader that works (streaming)

`000480e100000000_cc3153a80293939b_enprg_peek.bin` — HWID-matched **streaming/NAND-programmer**
loader (the `_peek` variant enables memory peek/poke).

- Source: `bkerler/Loaders` → `qualcomm/patched/mdm9x07/`
- sha256 `8cd89982f77721021572d05aad0d9b1c5e822e8c8f4828abc5aaeb23fa4f5fcd`, 97176 B, git blob `828ebbdd…`
- Authenticates on the unblown fuse (Sahara `PK_HASH 0xcc3153a8…`, `HWID 000480e1`, CPU `MDM9207`),
  uploads via Sahara, then runs the **streaming/`nandprg`** protocol (HELLO v3), not firehose.

Not committed (third-party binary); fetch by the path+sha above. The firehose loaders are kept only
for **reads** (the T-OR-098 backup path).

## Chip / ECC config (reported by the streaming loader — the detail firehose never exposed)

| Field | Value |
|---|---|
| Flash | Toshiba `KSLCMBL2VA2M2A`, 512 MiB, 8-bit (vendor 0x98, image_id 0xAC) |
| NAND controller base | `0x079b0000` (QPIC) |
| Page | 4096 B (8 sectors) |
| Sector (codeword) | 516 B (512 data + 4) |
| Block | 64 pages = 262144 B; 2048 blocks total |
| OOB | 256 B/page (32 B/sector) |
| ECC | BCH, 8-bit |
| Bad-block marker | spare + 6 |

`SCRUB` = partition offset `0x1F80000` = **block 126**, length `0xC0000` = **3 blocks (126–128)**.
Note: the streaming partition table stores offset/length in **blocks**, not bytes.
Reference block map: `mibib`=10, `aboot`=90, `boot`=95, `SCRUB`=126.

## The write method (direct block program)

Implemented as `Streaming.program_linout(start_block, data, allowed=(120,130))` and wired into the
`w` command, in **`re/edl-nand-write/edl-streaming-direct-write.patch`** (against the
`~/Code/GH_Clone-Projects/edl` clone; `git apply`-clean, re-syncable — the clone is kept pristine).
Ported from qtools `qwdirect` `w_linout` mode (logical/no-OOB input, controller regenerates ECC):

1. ECC on (`NAND_DEV0_ECC_CFG & ~1`, `CFG1 & ~1`; `nand_post`).
2. Per block (bounded to the `allowed` range — a hard guard so a resolution bug can never address
   `boot`/`aboot`/`mibib`): `check_block` (bad-block skip) → `block_erase`.
3. Per page: `nand_reset` → `set_address(block,page)` → `NAND_FLASH_CMD = 0x39` (PRG_PAGE_ALL,
   ECC computed by controller) → for each of 8 codewords: `memwrite(NAND_FLASH_BUFFER, 544 B)` →
   `NAND_EXEC_CMD=1` → `nandwait`.
4. Page→codeword split (the Qualcomm "Linux" layout): the 4096-B page is fed as **7×516 + 1×484**
   from the logical image; each codeword buffer is 512+32 (data+OOB), 0xFF-padded, controller adds ECC.

### Turnkey procedure (on a unit in EDL, `05c6:9008`)

```sh
git -C ~/Code/GH_Clone-Projects/edl apply <repo>/re/edl-nand-write/edl-streaming-direct-write.patch
python3 ~/Code/GH_Clone-Projects/edl/edl.py w SCRUB <image> \
    --loader=<enprg_peek.bin> --memory=nand          # direct, block-bounded write
python3 .../edl.py r SCRUB <out> --loader=<enprg_peek.bin> --memory=nand  # read-back verify
python3 .../edl.py reset --loader=<enprg_peek.bin>   # -> normal boot
```

`w <PART> <image>` resolves the partition's block range and programs only those blocks. The guard in
`program_linout` currently refuses anything outside blocks 120–129 (SCRUB). A `boot`-class write
(T-OR-147 Step 3) must **deliberately widen the guard** to include block 95 — a spare-only change.

## Remaining: T-OR-147 Step 3 (spare-only)

Write path is proven on the unused `SCRUB`. The gating proof still required before the high-risk tier
(T-OR-153): induce a boot failure on a `boot`-class partition, then restore it over this same direct
write and confirm a cold boot — on a **spare** (it can brick the unit it runs on). A `SCRUB` read-back
match is necessary-but-not-sufficient; the real proof is a cold boot after a boot-partition restore.

## Hard rules carried forward

- Spare-first for any `boot`/partition write; the primary is never the first target of an unproven
  write-class change. This session's primary work was the **SCRUB-only** safe-write-test (owner
  decision) and left the partition pristine.
- Verified full backup before any write; never blow the fuse; never touch
  `mibib`/`sbl`/`tz`/`rpm`/`aboot`/EFS/RF-cal.
- `[UPSTREAM]`-class fix: the `program_linout` direct-write is a candidate contribution to bkerler/edl
  (issue #522); submission is the human's step (AI policy).

## Sources / tools

- Working method ported from forth32 `qtools` `qwdirect.c` (`w_linout`) —
  <https://github.com/forth32/qtools>. qtools binaries themselves are **incompatible** with this
  device's entry (no 9x07 loader; they need DIAG `/dev/ttyUSB0`, not Sahara `9008`).
- bkerler/edl (streaming primitives patched) — <https://github.com/bkerler/edl>, issue #522.
- bkerler/Loaders — <https://github.com/bkerler/Loaders> (`enprg_peek` streaming loader, HWID-matched).
- XDA "Resetting Verizon Orbic Speed RC400L firmware flash" (same HWID/chip; confirms device identity).
