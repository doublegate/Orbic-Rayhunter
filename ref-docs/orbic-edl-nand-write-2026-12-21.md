# Orbic RC400L EDL NAND write — write path proven (T-OR-147 Step 2, 2026-12-21)

Outcome of the T-OR-147 write-path investigation on the **primary** unit (owner-authorized
SCRUB-only safe-write-test; see [FIRMWARE-MODIFICATION.md](../docs/FIRMWARE-MODIFICATION.md) owner
decision). **A working EDL NAND write-restore now exists for this device** — the direct write
round-trips byte-identically (the controller regenerates ECC). *Caveat (Step 3): a self-consistent
ECC-on read does not by itself prove the exact OOB/ECC layout SBL/`aboot` expect — the cold boot
after a `boot`-partition restore is the final proof.*
Builds on the read-only backup ([orbic-edl-write-restore-2026-12-06.md](orbic-edl-write-restore-2026-12-06.md),
T-OR-098) and supersedes-by-extension that doc's open "no confirmed write loader" item. Untrusted
third-party tooling/data; reference only.

## Result

- Wrote two distinct 768K images to the unused `SCRUB` partition over EDL and read each back
  **byte-identical** (SHA-verified): a marker image
  (`61683b4095d4a7a6486a55a93bd15c2866e1abcc024f6ee6f0549bbe72f48fff`) and the pristine original
  (`fa066df870e979ff8884f0e8b63e334a10c3340eea232c97ffe4693648f0ef7b`). The controller regenerates
  the ECC and the ECC-enabled read pipeline returns the written bytes verbatim. (A self-consistent
  ECC-on read does not by itself prove the OOB/ECC layout SBL/`aboot` expect — that is the Step-3
  cold-boot caveat.)
- `SCRUB` was restored to its exact factory-original content at the end; the unit cold-booted to
  normal service. `aboot`/`boot` verified byte-identical to backup throughout — never touched.
- **T-OR-147 Step 2 (write-path validation) PASSES.** Step 3 (induce boot failure + restore +
  cold-boot) remains; it writes a `boot`-class partition and is **spare-first** -- rehearsed to
  success on a spare, then (per the 2026-12-21 owner decision, at an explicit gate) repeated on the
  primary; never the first target of this unproven write.

## Root cause (what was actually wrong)

Not the device/hardware (it writes correctly via the streaming loader's low-level controller path)
— **the firehose write path**: the firehose loaders' NAND-program/ECC config is wrong for this chip,
*and* bkerler/edl's firehose (and its high-level streaming) write code is incomplete:

- **Firehose write is broken for this chip.** Both the generic `prog_nand_firehose_9x07.mbn`
  (`2e32df166a2d67facf500db19e1b741d11d1f183aa8decb2c944319da88a41b6`, 128376 B) and the HWID-matched
  factory `…_fhprg_9x07.mbn` (`5bfdaffeac9d308f02da146cf04e671e157ccfaf20875d4b702697cc0a3b3a31`,
  132016 B)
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
Reference block map (blocks, from MIBIB): `mibib`=10–19, `aboot`=90–94, `boot`=95–125 (31 blocks),
`SCRUB`=126–128. `aboot`, `boot` and `SCRUB` are contiguous (no blocks between `boot` and `SCRUB`).

## The write method (direct block program)

Implemented as `Streaming.program_linout(start_block, data, allowed=(126,129))` and wired into the
`w` command, in **`re/edl-nand-write/edl-streaming-direct-write.patch`** (against `<edl-repo>` =
`bkerler/edl` @ commit `2ce7cf2d8e7767e0d7f1bba9b25905a5095f85c4`; `git apply`-clean, re-syncable —
the clone is kept pristine).
Ported from qtools `qwdirect` `w_linout` mode (logical/no-OOB input, controller regenerates ECC):

1. **Guard:** refuse any target outside the `allowed` block range — default `(126,129)` = SCRUB's
   exact blocks `126..128` (end-exclusive `129`), so a resolution bug can never reach
   `boot`/`aboot`/`mibib`. A different partition (e.g. the spare-first `boot` drill) must pass an
   explicit range.
2. Pure-Python fail-closed geometry check (512-B sectors, 516-B Linux codewords), then `nand_post`
   (ECC on: `ECC_CFG & ~1`, `CFG1 & ~1`).
3. Per block: the as-run **per-block in-loop `check_block`** (abort on a bad block), then
   `block_erase`. Per page: `nand_reset` → `set_address(block,page)` → `NAND_FLASH_CMD = 0x39`
   (PRG_PAGE_ALL, ECC computed by controller) → for each of 8 codewords:
   `memwrite(NAND_FLASH_BUFFER, ss+oobsize = 544 B)` → `NAND_EXEC_CMD=1` → `nandwait`.
4. Page→codeword split (the Qualcomm "Linux" layout): the 4096-B page is fed as **7×516 + 1×484**
   from the logical image; each codeword buffer is 512+32 (data+OOB), 0xFF-padded, controller adds ECC.
5. **Success is confirmed ONLY by the caller's read-back + SHA** (below). The committed patch is the
   Step-2-proven path: it does **not** read `NAND_FLASH_STATUS`, does **not** check `memwrite()`'s
   return, and uses the per-block in-loop bad-block check. REQUIRED Step-3-spare hardening (add AND
   re-verify on a spare before any `boot`-class write): a full bad-block **pre-scan** before erasing
   (and confirm `check_block` returns an explicit `False` for a good block); an erase-status check
   after each `block_erase`; per-codeword OP_ERR + MPU_ERR (`0x100`) with the raw status logged; a
   `memwrite()`-return check; and re-asserting ECC config per block.

### Turnkey procedure (on a unit in EDL, `05c6:9008`)

```bash
set -euo pipefail        # bash: fail closed -- abort if any command below fails (incl. the asserts)
EDL=<edl-repo>           # a fresh bkerler/edl clone at 2ce7cf2d8e7767e0d7f1bba9b25905a5095f85c4
LOADER=<enprg_peek.bin>  # (patch NOT yet applied)
IMAGE=<image>            # must be exactly SCRUB's size (786432 B) -- see step 2
SIZE=786432

# edl.py does NOT reliably exit non-zero when a streaming read/write fails, so every step
# below ASSERTS (size / cmp) rather than eyeballing printed hashes.

# 0. Pin the clone commit, require a clean worktree, apply the patch, verify the loader.
test "$(git -C "$EDL" rev-parse HEAD)" = 2ce7cf2d8e7767e0d7f1bba9b25905a5095f85c4
git -C "$EDL" diff --quiet && git -C "$EDL" diff --cached --quiet   # worktree must be clean
git -C "$EDL" apply <repo>/re/edl-nand-write/edl-streaming-direct-write.patch
echo "8cd89982f77721021572d05aad0d9b1c5e822e8c8f4828abc5aaeb23fa4f5fcd  $LOADER" | sha256sum -c -

# 1. MANDATORY backup gate -- read SCRUB to a FRESH file and ASSERT its size.
test ! -e scrub.pre.bin                       # refuse to reuse a stale backup
python3 "$EDL/edl.py" r SCRUB scrub.pre.bin --loader="$LOADER" --memory=nand
test "$(stat -c%s scrub.pre.bin)" -eq "$SIZE" # backup must be the full partition
sha256sum scrub.pre.bin                       # record; this is the undo image

# 2. Write. IMAGE must be the full partition size for the step-3 whole-partition compare.
test "$(stat -c%s "$IMAGE")" -eq "$SIZE"
python3 "$EDL/edl.py" w SCRUB "$IMAGE" --loader="$LOADER" --memory=nand

# 3. MANDATORY read-back verify -- the definitive success proof; ASSERT byte-equality.
rm -f scrub.post.bin
python3 "$EDL/edl.py" r SCRUB scrub.post.bin --loader="$LOADER" --memory=nand
cmp -s scrub.post.bin "$IMAGE"                # non-zero (aborts) on ANY mismatch

# 4. Restore/undo (ONLY if needed) -- separate, with its OWN read-back assert before reset.
python3 "$EDL/edl.py" w SCRUB scrub.pre.bin --loader="$LOADER" --memory=nand
rm -f scrub.restore.bin
python3 "$EDL/edl.py" r SCRUB scrub.restore.bin --loader="$LOADER" --memory=nand
cmp -s scrub.restore.bin scrub.pre.bin        # restore must match the backup

python3 "$EDL/edl.py" reset --loader="$LOADER"   # -> normal boot
```

`w <PART> <image>` resolves the partition's block range and programs only those blocks. The guard in
`program_linout` refuses anything outside blocks **126–128** (SCRUB). A `boot`-class write
(T-OR-147 Step 3) is **NOT supported by this committed minimal patch and must not be attempted with
it** (it is proven only on `SCRUB`). It requires, first, the **hardened** `program_linout` (the
Step-3 hardening listed above) added and re-verified on-device; then the `allowed` range **replaced**
with the **target unit's own `boot` block range read from its MIBIB** (never hardcode a range, and
never merely widen the SCRUB default). Step 3 is spare-first: the induce-failure/restore/cold-boot is
rehearsed to success on a spare, and only then (per the 2026-12-21 owner decision, at an explicit
gate) repeated on the primary. See `docs/FIRMWARE-MODIFICATION.md` for the authoritative gate.
If `<image>` is smaller than the partition, trailing blocks are left unerased and the step-3
whole-partition SHA will not match -- use a full-partition-sized image. **Always** keep step 1's
backup and confirm step 3 before trusting the write.

## Remaining: T-OR-147 Step 3 (spare-first; owner-gated primary)

Write path is proven on the unused `SCRUB`. The gating proof still required before the high-risk tier
(T-OR-153): induce a boot failure on a `boot`-class partition, then restore it over this same direct
write and confirm a cold boot. It is **rehearsed to success on a spare first** (it can brick the unit
it runs on); per the 2026-12-21 owner decision the proven drill is then repeated on the primary at an
explicit gate. A `SCRUB` read-back match is necessary-but-not-sufficient; the real proof is a cold
boot after a boot-partition restore.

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
