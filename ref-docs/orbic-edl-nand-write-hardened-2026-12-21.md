# Orbic RC400L EDL NAND write — hardened writer (2026-12-21, PROVEN on-device)

Dated supplement to [orbic-edl-nand-write-2026-12-21.md](orbic-edl-nand-write-2026-12-21.md) (the
Step-2 write-path proof). It records the **full hardened** `program_linout` built after PR #112
merged, which re-adds everything that was stripped back to the exact proven-minimal version to
satisfy the PR review. Lives on branch `feat/edl-nand-write-hardened`, file
`re/edl-nand-write/edl-streaming-direct-write-hardened.patch` (alongside, not replacing, the merged
proven-minimal `edl-streaming-direct-write.patch`).

## On-device verification — PASSED (2026-12-21, primary unit SCRUB)

Ran the gate below on the primary in EDL (`05c6:9008`) against the **exact committed hardened patch**
(branch `feat/edl-nand-write-hardened`), streaming loader `enprg_peek.bin` (`8cd89982…`) — so the
code proven here is byte-for-byte the code that would merge, not a pre-fix variant:

- **Backup gate:** read SCRUB → 786432 B, sha `fa066df870e979ff8884f0e8b63e334a10c3340eea232c97ffe4693648f0ef7b` (pristine).
- **Observe write** (`ORX_EDL_STATUS_OBSERVE=1`, `status_fatal=False`): full-partition write →
  read-back **byte-identical** (`cmp -s`); **no `NAND_FLASH_STATUS` error bits logged** on the good write.
- **Fatal-path write** (production default, no env var): full-partition write → read-back
  **byte-identical**; completing on the fatal path directly proves the **`0x110` mask never
  false-fires** on a good erase/program.
- **Restore + reset:** SCRUB left at pristine `fa066df8…`; `edl reset` → **cold-booted to normal
  `05c6:f626`**; `orx doctor`: stock UI + **Rayhunter 0.13.0** both reachable (healthy).

Note: `edl.py` forces its logger to `ERROR` outside debug mode, so the status log uses `self.error`
and the observe advisory uses `self.printer` to stay visible. This was verified in the run above —
the `ORX_EDL_STATUS_OBSERVE` advisory printed — so the logging change is itself on-device-confirmed,
not an untested edit.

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
`streaming_client`: bounded `rf.read`, `stat`-reject-before-read, non-empty `rpartitions` guard,
partial-image warning, and the `wl` disable.

## The gate (reproducible procedure — PASSED 2026-12-21, see results above)

1. Apply the hardened patch to a pristine `bkerler/edl` clone (@ `2ce7cf2d8e7767e0d7f1bba9b25905a5095f85c4`).
2. **Re-verify on `SCRUB` in EDL** exactly as Step 2 was proven (the fail-closed turnkey procedure in
   the parent ref-doc): write a full-partition image → read-back + `cmp -s` → restore the pristine
   original → `edl reset` → cold boot → `orx check`.
3. Confirm the **`0x110` status mask does not false-fail** a good erase/program. Do the FIRST write
   with **`ORX_EDL_STATUS_OBSERVE=1`** (the `w` command then passes `status_fatal=False` to
   `program_linout`): the raw `NAND_FLASH_STATUS` is logged after every erase/codeword but a set bit
   does **not** abort, so a known-good full write reveals this chip's real post-op status. If any
   logged value has a `0x110` bit set on that good write, narrow the mask to the truly-fatal bits
   before trusting it. Then re-run WITHOUT the env var (fatal) and confirm a clean write + `cmp -s`.
4. Only then merge it as the production writer (superseding the minimal patch) and update the parent
   docs/`docs/FIRMWARE-MODIFICATION.md`.

Once verified, this writer is also the prerequisite for **T-OR-147 Step 3** (the spare-first
`boot`-class induce-failure → restore → cold-boot), which needs exactly these status/bad-block gates.
See [orbic-edl-nand-write-2026-12-21.md](orbic-edl-nand-write-2026-12-21.md).
