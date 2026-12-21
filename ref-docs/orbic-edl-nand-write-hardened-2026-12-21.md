# Orbic RC400L EDL NAND write — hardened writer (2026-12-21, PROVEN on-device)

Dated supplement to [orbic-edl-nand-write-2026-12-21.md](orbic-edl-nand-write-2026-12-21.md) (the
Step-2 write-path proof). It records the **full hardened** `program_linout` built after PR #112
merged, which re-adds everything that was stripped back to the exact proven-minimal version to
satisfy the PR review. The patch is `re/edl-nand-write/edl-streaming-direct-write-hardened.patch`
(alongside, not replacing, the proven-minimal `edl-streaming-direct-write.patch`).

## On-device verification — PASSED (2026-12-21, primary unit SCRUB)

Ran the gate below on the primary in EDL (`05c6:9008`), streaming loader `enprg_peek.bin`
(`8cd89982…`):

- **Backup gate:** read SCRUB → 786432 B, sha `fa066df870e979ff8884f0e8b63e334a10c3340eea232c97ffe4693648f0ef7b` (pristine).
- **Write + read-back:** full-partition write → read-back **byte-identical** (`cmp -s`), twice;
  completing the write with the per-op `NAND_FLASH_STATUS` abort active proves the **`0x110` mask
  never false-fires** on a good erase/program.
- **Restore + reset:** SCRUB left at pristine `fa066df8…`; `edl reset` → **cold-booted to normal
  `05c6:f626`**; `orx doctor`: stock UI + **Rayhunter 0.13.0** both reachable (healthy).

**On the payload identity (what "byte-identical" does and does not prove here).** The image written
in these runs was the pristine `scrub.bin` (`fa066df8…`), i.e. the content SCRUB already held, so the
matching read-back alone does not prove the flash *changed*. It is not vacuous: each block is
`block_erase`d to `0xFF` **before** the page program, so a read-back of `fa066df8…` after a full
erase/program cycle proves the reprogram actually ran (a no-op/skipped write would read `0xFF`, not
the image). The stronger distinct-content proof for this exact erase/program code path was already
done in Step 2 (PR #112), which wrote a **distinct marker image**, confirmed it read back, then
restored pristine. A future `ORX_EDL_STATUS_VERBOSE=1` run should write a distinct marker and record
its SHA here, and will also surface the full `NAND_FLASH_STATUS` (incl. bits 23:16 / `FS_DEVICE_STS_ERR`
`0x10000`, the die FAIL byte) via the OR-accumulator, not just the `0x110` mask.

**Honesty note on what exactly was run.** The on-device runs used an earlier form of this patch (an
`ORX_EDL_STATUS_OBSERVE`/`status_fatal` characterization mode). Code review then flagged that mode as
fail-open and not actually logging a good write's status, so the committed patch was changed to:
**always abort on a `0x110` bit** (no bypass — this is the exact control flow the proven write ran),
a `verbose` mode (`ORX_EDL_STATUS_VERBOSE=1`) that logs the raw status **unconditionally** and still
aborts, and a caller that **fails closed** on a truncated image. The production (non-verbose,
full-image) path is therefore control-flow-identical to the write proven above; the review-added
`verbose` logging and partial-image fail-closed branches are **inert on that path and were not
separately re-run on hardware** (owner decision 2026-12-21: keep the review improvements rather than
strip them back to the exact bytes last run). `edl.py` forces its logger to `ERROR` outside debug,
so all of these use `self.error`/`self.printer` to stay visible.

## What the hardened version adds (over the merged minimal patch)

All of these were implemented, reverted to match "exactly what ran on `SCRUB`" for the merge, and are
now restored in the hardened writer:

1. **Bad-block PRE-SCAN** — `check_block()` on every target block **before any `block_erase`**, so a
   factory bad block aborts before any destructive op (the minimal version's as-run per-block in-loop
   check could leave earlier blocks erased if a later block were bad). `check_block()` returns
   `1`=bad / `0`=good; abort on `!= 0`.
2. **Erase-status check** — after each `block_erase`, abort if `NAND_FLASH_STATUS & 0x110`.
3. **Per-block ECC re-assert** — `nand_post()` after each erase.
4. **`memwrite()`-return check** — abort if the buffer transfer reports failure.
5. **Per-CODEWORD program-status check** — after **every** `NAND_EXEC_CMD` + `nandwait`, abort if
   `NAND_FLASH_STATUS & 0x110`. It must be per-codeword (not per-page): each `NAND_EXEC_CMD`
   overwrites the status, so a once-per-page check would lose the first 7 codewords' errors.

`0x110` = `OP_ERR (0x10) | MPU_ERR (0x100)` — the `NAND_FLASH_STATUS` error mask bkerler/edl's own
`check_block` uses on this controller. Raw status is logged on any failure.

Kept from the minimal version (pure-Python, inert on a good write): empty-image reject, fail-closed
geometry check (`spp>0, ppb>0, ss==512, pagesize==ss*spp, OOBSIZE%spp==0, oob>=4, ss>4*(spp-1)`),
tightened `allowed` default `(126,129)`, `ss+oobsize` buffer, clamped progress; and in
`streaming_client`: bounded `rf.read`, `stat`-reject-before-read, non-positive-geometry reject,
non-empty `rpartitions` guard, and the `wl` disable. A truncated image now **fails closed**
(`self.error` + return) unless `ORX_EDL_ALLOW_PARTIAL=1` is set — stricter than the minimal patch's
warning.

## The gate (reproducible procedure — PASSED 2026-12-21, see results above)

1. Apply the hardened patch to a pristine `bkerler/edl` clone (@ `2ce7cf2d8e7767e0d7f1bba9b25905a5095f85c4`).
2. **Re-verify on `SCRUB` in EDL** exactly as Step 2 was proven (the fail-closed turnkey procedure in
   the parent ref-doc): write a full-partition image → read-back + `cmp -s` → restore the pristine
   original → `edl reset` → cold boot → `orx doctor` (device-health check).
3. On a **new** chip/partition, confirm the **`0x110` mask does not false-fire**: run with
   **`ORX_EDL_STATUS_VERBOSE=1`**, which logs the raw per-op `NAND_FLASH_STATUS` and the OR of all
   program-codeword statuses (a `0x110` bit still aborts — there is no fail-open). A clean full write
   whose OR has no `0x110` bit confirms the mask; if a `0x110` bit appears on a good write, narrow the
   mask to the truly-fatal bits. For a truncated image the writer fails closed unless
   `ORX_EDL_ALLOW_PARTIAL=1`. (On this unit's SCRUB the mask was already confirmed — the write
   completed with the abort active.)
4. Merge it as the production writer (superseding the minimal patch) and update the parent docs
   — **done** in the PR that landed this file; `docs/FIRMWARE-MODIFICATION.md` is the authoritative
   spec and documents `ORX_EDL_STATUS_VERBOSE` / `ORX_EDL_ALLOW_PARTIAL`.

Once verified, this writer is also the prerequisite for **T-OR-147 Step 3** (the spare-first
`boot`-class induce-failure → restore → cold-boot), which needs exactly these status/bad-block gates.
See [orbic-edl-nand-write-2026-12-21.md](orbic-edl-nand-write-2026-12-21.md).
