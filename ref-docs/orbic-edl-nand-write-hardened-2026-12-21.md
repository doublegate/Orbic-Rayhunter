# Orbic RC400L EDL NAND write — hardened writer (2026-12-21, PROVEN on-device)

Dated supplement to [orbic-edl-nand-write-2026-12-21.md](orbic-edl-nand-write-2026-12-21.md) (the
Step-2 write-path proof). It records the **full hardened** `program_linout` built after PR #112
merged, which re-adds everything that was stripped back to the exact proven-minimal version to
satisfy that PR's review. The patch is `re/edl-nand-write/edl-streaming-direct-write-hardened.patch`
(alongside, not replacing, the proven-minimal `edl-streaming-direct-write.patch`).

## Verification — PASSED on-device (2026-12-21, primary SCRUB, discriminating marker run)

The Step-2 write path (minimal patch) is proven in the parent ref-doc. This hardened patch's
**write mechanism** was then verified on-device. The on-device run executed patch sha256
`911b966a28127bc6e9ad3e7f39bbf5ec7921c49d64f3437d660fa299890ed4b9`; the patch as it now stands in the
repo (sha256 `7b1f2d23b80b7e008128d514e95ad95ee1c932d0788e808f99336d9f66d2c5bc`) has **byte-identical
executable code** and differs only in comments — the tested file carried a verification-status comment
block that has since been removed (this patch now asserts no verification status of its own; that lives
here). Verified on the primary in EDL (`05c6:9008`),
streaming loader `enprg_peek.bin` (`8cd89982…`), with a **distinct marker image** — the discriminating
test (an earlier run had written the pristine image back, which cannot prove the flash changed):

- **Backup gate:** read SCRUB → 786432 B, sha `fa066df870e979ff8884f0e8b63e334a10c3340eea232c97ffe4693648f0ef7b` (pristine).
- **Marker write** (`ORX_EDL_STATUS_VERBOSE=1`): wrote `scrub.marker.bin` (sha
  `822bfc0bc487da1c7b65d792e3e67deaa94d8314ebf36b8183990b9b638e0c5b`); read-back **== marker** —
  proving the flash actually **changed** from the pristine bytes (not a silent no-op).
- **Status characterization** (real values on a good write): erase `NAND_FLASH_STATUS=0x00E000A0`;
  program-codeword OR `0x00E070A0`, AND `0x00E000A0`. `& FS_ERR (0x10110)` = **0** on every op (so the
  mask — including the `0x10000` die-FAIL bit — does **not** false-fire and need not be narrowed); low
  nibble `fs & 0xF` = `0` (controller not busy). The high bits `0xE00000` (bits 21-23) are the device
  ready/write-enable status, normal on this chip.
- **Restore + verify:** wrote the pristine image back; read-back **== pristine** `fa066df8…`.
- **Reset:** `edl reset` → **cold-booted to normal `05c6:f626`**; `orx doctor`: stock UI + **Rayhunter
  0.13.0** both reachable (healthy).

So the committed patch's nominal erase/program sequence **and** its added bus activity (the
`check_block` pre-scan, per-block `nand_post`, per-op `NAND_FLASH_STATUS` reads) and `FS_ERR=0x10110`
abort predicate are all confirmed on-device. `edl.py` forces its logger to `ERROR` outside debug, so the status/verbose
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

## The gate (reproducible procedure — PASSED 2026-12-21; results above)

1. Apply the EXACT committed hardened patch to a pristine `bkerler/edl` clone
   (@ `2ce7cf2d8e7767e0d7f1bba9b25905a5095f85c4`); verify the loader sha `8cd89982…`.
2. **Backup gate:** read `SCRUB` → assert 786432 B and pristine sha `fa066df8…`.
3. **Distinct-marker write + read-back (the discriminating step):** construct a full-partition marker
   distinct from the pristine bytes — reproducibly, e.g.
   `python3 -c "open('scrub.marker.bin','wb').write(b'ORX-EDL-MARKER!\n'*49152)"` (16 B × 49152 = 786432 B)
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
by default. This gate **passed** on 2026-12-21 (results above), so precondition (a)'s **write
mechanism** is proven on-device. Two gaps in the "Known limitations" below remain open before a
`boot`-class write (bad-block *detection* unverified on this layout; active-high-only status checks),
so precondition (a) is not *fully* met for `boot` until those are closed and re-verified on the
Step-3 spare. The parent docs (`docs/FIRMWARE-MODIFICATION.md`, etc.) carry the same qualification.

Now verified, this writer is the prerequisite for **T-OR-147 Step 3** (the spare-first `boot`-class
induce-failure → restore → cold-boot), which needs exactly these status/bad-block gates.
See [orbic-edl-nand-write-2026-12-21.md](orbic-edl-nand-write-2026-12-21.md).

## Known limitations / deferred hardening (before a `boot`-class Step-3 write)

What the SCRUB marker run **did not** prove, and hardening deferred to the Step-3-spare cycle (which
re-verifies on-device anyway). Until then, the **mandatory whole-partition read-back + `cmp`** is the
real success oracle — it catches any write failure these gaps could miss:

- **`check_block` bad-block DETECTION is unverified on this layout.** SCRUB's 3 blocks are healthy, so
  the run proved no *false positive*, not that `check_block` *detects* a factory bad block on this
  4 KiB-page / 516-B-codeword NAND (the BBM may sit in the last codeword, and some vendors also mark
  page 1 / the last page). Verify the BBM offset/page coverage against the chip datasheet (or a known
  bad block) before relying on the pre-scan for a `boot` write.
- **Status checks are active-high only.** `FS_ERR=0x10110` + `fs & 0xF` would pass a zeroed read
  (`0x0`) or a write-protected die (WP_N bit 23 low). Characterization showed bit 23 is **high**
  (write-enabled) on this chip, so a future hardening should also require `fs & 0x800000` (and reject
  `fs == 0`). `nandwait()` can also exit early on a transient `False` read; patching it to fail closed
  on a non-`int` read would close the `block_erase` window.
- **`ORX_EDL_ALLOWED_BLOCKS` is containment + exact-start, not exact-length.** Requiring
  `(a0, a1) == (start_block, start_block + partition_length)` would also catch an oversized `END`
  typo. The `allowed` guard also uses `isinstance` (accepts `bool`) for direct Python callers (inert
  via the CLI, which parses `int`).
- **Register setters discard `memwrite()`/`__setattr__` returns.** A dropped `NAND_EXEC_CMD` could
  leave the previous codeword's passing status in place — which is exactly why the whole-partition
  read-back is mandatory, not optional.
- **`finally: nand_post()` runs even on a busy/unreadable abort.** A `fs & 0xF` busy-abort (or a
  non-`int` status read) returns `False`, and the `finally` then writes ECC/`NAND_DEV0_CFG*` config to
  a controller whose op may still be in flight. Not exercised in the proven run (`fs & 0xF` was `0`);
  it only triggers after an already-failed op, and the recovery path (restore pristine) reconfigures
  the controller. A Step-3-spare hardening should track busy/unreadable state and skip the `finally`
  `nand_post()` on those aborts (an executable change, so it re-runs the on-device gate).
