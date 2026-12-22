# Orbic RC400L EDL NAND write — hardened writer (2026-12-21, discriminating verification PENDING)

Dated supplement to [orbic-edl-nand-write-2026-12-21.md](orbic-edl-nand-write-2026-12-21.md) (the
Step-2 write-path proof). It records the **full hardened** `program_linout` built after PR #112
merged, which re-adds everything that was stripped back to the exact proven-minimal version to
satisfy that PR's review. The patch is `re/edl-nand-write/edl-streaming-direct-write-hardened.patch`
(alongside, not replacing, the proven-minimal `edl-streaming-direct-write.patch`).

## Verification status — PENDING (a discriminating run of the committed patch)

The Step-2 write path (minimal patch) is proven in the parent ref-doc. This hardened patch is the
intended production writer **once verified**, but it has **not** yet had a valid discriminating
on-device run, for two reasons raised in review:

- **Non-discriminating payload.** The earlier hardened runs wrote the *pristine* `scrub.bin`
  (`fa066df8…`) that SCRUB already held, so a matching read-back cannot distinguish
  "erased+reprogrammed identically" from "both erase and program silently failed, leaving flash
  unchanged" — the erase-to-`0xFF` argument is circular without actually reading `0xFF` back.
- **Pre-review code.** Those runs executed an earlier form (an `ORX_EDL_STATUS_OBSERVE`/`status_fatal`
  mode since removed), not the committed patch (which added the hot-loop `cw_or`/`cw_and`, the
  `try/finally` ECC re-assert, `FS_ERR=0x10110`, and the env-gated verbose/partial/allowed-blocks logic).

**The gate** (before T-OR-147 Step 3 precondition (a) may be marked satisfied): run the EXACT
committed patch on SCRUB in EDL with a **distinct marker image** and `ORX_EDL_STATUS_VERBOSE=1` —
write marker → read-back **== marker** (proves the flash actually changed) → restore pristine →
read-back **== pristine** → `edl reset` → cold-boot → `orx doctor`. Procedure:
`backups/edl-loaders/RUNBOOK-hardened-verify.md`. **Where the result goes:** this ref-doc is PENDING
only until that run; its PASSED results (marker SHA `822bfc0b…`, the raw `NAND_FLASH_STATUS` OR/AND,
cold-boot) are filled into THIS file **before** the PR merges — after merge `ref-docs/` is immutable,
so any later correction goes in a new dated supplement, never an edit here. The production path runs
the **same nominal erase/program sequence** as the proven minimal writer, but it adds materially new
bus activity (the `check_block` pre-scan, per-block `nand_post`, thousands of extra
`NAND_FLASH_STATUS` reads) and an **unverified `FS_ERR=0x10110` abort predicate** — all of which is
exactly what this run validates. `edl.py` forces its logger to `ERROR` outside debug, so the status/verbose
lines use `self.error` (prefixed "VERBOSE (not a failure)") / `self.printer` to stay visible.

## What the hardened version adds (over the merged minimal patch)

All of these were implemented, reverted to match "exactly what ran on `SCRUB`" for the merge, and are
now restored in the hardened writer:

1. **Bad-block PRE-SCAN** — `check_block()` on every target block **before any `block_erase`**, so a
   factory bad block aborts before any destructive op. `check_block()` returns `1`=bad / `0`=good;
   abort on `type(rc) is not int or rc != 0` (a non-int / `False` from a transport error fails closed,
   since Python's `False != 0` is `False`). The whole write (pre-scan + loop) is wrapped in
   `try/finally: nand_post()` so ECC-on config is re-asserted on any exit.
2. **Erase-status check** — after each `block_erase`, abort if `NAND_FLASH_STATUS & FS_ERR`.
3. **Per-block ECC re-assert** — `nand_post()` after each erase.
4. **`memwrite()`-return check** — abort if the buffer transfer reports failure; a non-int status read
   also aborts (`type(fs) is not int` — bool-safe, since `bool` subclasses `int`).
5. **Per-CODEWORD program-status check** — after **every** `NAND_EXEC_CMD` + `nandwait`, abort if
   `NAND_FLASH_STATUS & FS_ERR`. It must be per-codeword (not per-page): each `NAND_EXEC_CMD`
   overwrites the status, so a once-per-page check would lose the first 7 codewords' errors.

`FS_ERR = 0x10110` = `OP_ERR` (`0x10`) | `MPU_ERR` (`0x100`) | `DEVICE_STS_ERR` (`0x10000`, bit 16 =
the NAND die's ONFI program/erase FAIL bit, `0` on success). A non-zero low nibble (`fs & 0xF`) after
the op also aborts (controller still busy). Verbose mode OR-and-AND-accumulates every erase and
program status **separately** (`er_or`/`er_and`, `cw_or`/`cw_and`) so a good write's real value —
including stuck-low / active-low
bits and bits outside the mask — is visible for characterization; raw status is logged on any failure.

Kept from the minimal version (pure-Python, inert on a good write): empty-image reject, fail-closed
geometry check (`spp>0, ppb>0, ss==512, pagesize==ss*spp, OOBSIZE%spp==0, oob>=4, ss>4*(spp-1)`),
tightened `allowed` default `(126,129)`, `ss+oobsize` buffer, clamped progress; and in
`streaming_client`: bounded `rf.read`, `stat`-reject-before-read, non-positive-geometry reject,
non-empty `rpartitions` guard, and the `wl` disable. A truncated image now **fails closed**
(`self.error` + return) unless `ORX_EDL_ALLOW_PARTIAL=1` is set — stricter than the minimal patch's
warning.

## The gate (reproducible procedure — PENDING; run this to clear precondition (a))

1. Apply the EXACT committed hardened patch to a pristine `bkerler/edl` clone
   (@ `2ce7cf2d8e7767e0d7f1bba9b25905a5095f85c4`); verify the loader sha `8cd89982…`.
2. **Backup gate:** read `SCRUB` → assert 786432 B and pristine sha `fa066df8…`.
3. **Distinct-marker write + read-back (the discriminating step):** construct a full-partition marker
   distinct from the pristine bytes — reproducibly, e.g.
   `python3 -c "import sys;open('scrub.marker.bin','wb').write((b'ORX-EDL-MARKER!\n'*49152)[:786432])"`
   (786432 B, sha `822bfc0b…`) — write it with `ORX_EDL_STATUS_VERBOSE=1`; read back and assert
   `cmp == marker` — this proves the flash actually **changed**, not a silent no-op. An `FS_ERR`
   (`0x10110`) bit or a busy `fs & 0xF` still aborts (no fail-open). Record the raw erase/program
   OR/AND `NAND_FLASH_STATUS`; a clean write whose OR has no `FS_ERR` bit confirms the mask on this
   chip (narrow it if a bit shows).
4. **Restore + verify:** write the pristine image back; read back and assert `cmp == pristine`.
5. `edl reset` → cold-boot (`05c6:f626`) → `orx doctor` healthy.

The operator's convenience copies of the loader, marker and runbook live under `backups/edl-loaders/`
(gitignored — device/loader artifacts are not committed), but the marker is reproducible from the
one-liner above, so this procedure stands on its own from the repo. A `boot`-class write (Step 3) sets
the blast-radius guard via `ORX_EDL_ALLOWED_BLOCKS=START:END_EXCLUSIVE` (no source edit); SCRUB-only
by default. **Only after this passes** may T-OR-147 Step 3 precondition (a) be marked satisfied and the
parent docs (`docs/FIRMWARE-MODIFICATION.md`, etc.) updated from PENDING to proven.

Once verified, this writer is also the prerequisite for **T-OR-147 Step 3** (the spare-first
`boot`-class induce-failure → restore → cold-boot), which needs exactly these status/bad-block gates.
See [orbic-edl-nand-write-2026-12-21.md](orbic-edl-nand-write-2026-12-21.md).
