# Firmware modification policy (low-level tier)

Spec and safety policy for the Phase 12 firmware/low-level tier (T-OR-147..154). The device is a
Qualcomm MDM9207 (unblown secure-boot fuse) running Linux 3.18.48 on UBI-over-NAND; device facts in
[DEVICE-PROFILE.md](DEVICE-PROFILE.md) and the RE corpus. Restore research:
[../ref-docs/orbic-edl-write-restore-2026-12-06.md](../ref-docs/orbic-edl-write-restore-2026-12-06.md).

> **EDL NAND recovery (2026-12-22, T-OR-239):** boot-class partitions
> (`SBL`/`MIBIB`/`aboot`/`boot`/`recovery`) use **8-bit BCH** ECC; the streaming direct writer emits
> **4-bit** and bricks them. Restore over EDL only with **QFirehose + the firehose programmer**, which
> is proven on `boot`. Procedure and limits: [EDL-NAND-RECOVERY.md](EDL-NAND-RECOVERY.md).

## Hard rules (every firmware change)

1. **Verified full backup first** (`orx backup` + `orx verify`, T-OR-017) -- no device write without
   it. `orx backup` covers the **filesystem archive**; a partition/boot/kernel-class write (T-OR-153)
   additionally requires a verified **full logical EDL backup, all 17 partitions** (T-OR-098 path),
   which `scripts/edl-restore.sh` enforces -- the fs-archive gate alone is insufficient for those. See
   [BACKUP-AND-RECOVERY.md](BACKUP-AND-RECOVERY.md), [NAND-BACKUP.md](NAND-BACKUP.md).
2. **Every change is reversible** with a documented, tested reversal. Uninstall restores stock files
   byte-for-byte (verify `sha256sum` == stock backup). **Exception -- the proving drills on expendable
   spares:** T-OR-147 Step 3 intentionally breaks `boot` on a spare (the T-OR-170 rootfs drill was
   not run: it had no restore path)
   *before* the restore path is proven, and Step 2 notes a `scrub` read-back can mask bad ECC/OOB --
   so a drill that fails **can permanently brick that spare**. This is accepted *only* because it runs
   on an expendable spare (3 exist), never the primary.
3. **Receive-only**; `adb -s <serial>` only; never blow the fuse; never write a signed-boot config
   that could lock out the test-key boot path.
4. **Spare-unit-first for write-class changes.** 3 spare RC400L units exist; the primary is never the
   first target of an unproven write.

## Risk tiers

**Low (config / daemon / read-only; no partition write)** -- normal install path:

- Detector-targeted DIAG capture profiles (T-OR-137), measurement/MAC plumbing (T-OR-130/131/135),
  perf sysfs tuning + display/LED (T-OR-152, runtime-reversible), NV/EFS2 **read-only** enumeration
  (T-OR-154), diagchar RE (T-OR-148).

**Medium (rootfs / init / service writes)** -- backup-gated + per-change reversal + measurement, AND
**spare-unit-first** (Hard Rule 4): rehearse on a spare and confirm it still boots with `:24`/ADB
reachable **before** the primary. **Recovery caveat (honest):** an init/rootfs edit that breaks boot
has **no proven offline unbrick path** today -- on-device restore cannot rewrite the mounted
`rootfs`/`system`, T-OR-147 proves only raw-`boot` recovery (not the UBI-backed rootfs), and stock
recovery **cannot** restore the rootfs (T-OR-170, below). So a **novel, boot-affecting**
Medium-tier change is done **on a spare only**, never the primary, until an offline repair path is
proven: the **EDL UBI-rootfs-write route, v2.5.0 behind T-OR-147** (spare-backup + a UBI-aware
`ubinize` image, never a raw write -- see the target allowlist below), which is unproven until its
own spare-unit drill passes (T-OR-194, criteria under "Restore paths" below).

**T-OR-170 outcome (v1.9.0): stock recovery cannot restore rootfs.** Its prerequisite inspection
found no usable mechanism, so the destructive drill was not run
([../ref-docs/orbic-t-or-170-recovery-drill-assessment-2026-12-06.md](../ref-docs/orbic-t-or-170-recovery-drill-assessment-2026-12-06.md)).
Once init is broken, recovery cannot be entered: aboot has no recovery key, and entry needs either a
running kernel or a raw `misc` write. Even when entered, recovery only installs a carrier-signed
`/cache/update.zip` and reboots itself within seconds, with no shell. **So the EDL fallback
(T-OR-147, v2.5.0, plus the UBI-rootfs drill T-OR-194) is the only offline repair path identified
so far, and novel Medium-tier writes stay spare-only until it is proven.** One question remains open: whether aboot's fastboot
mode permits `flash`/`erase` on this locked unit (only the `oem unlock` permission was traced). It
is not a planned route; it would also be reachable only when the boot image fails to load.

**Carve-out (narrow):** the gate does **not** block the **existing shipped install/upgrade flow** --
`orx install --apply` / `orx uninstall` as it ships today, i.e. the **`misc-daemon` bytes that were
first installed as upstream's whole-file overwrite and are now derived by the T-OR-095 hook** (same
bytes; see below) -- which is spare-tested, boot-verified, and **byte-for-byte reversible on a booting
device** (uninstall restores the stock files, SHA-checked). This carve-out is **only** those exact
bytes. It does **NOT** exempt any novel init/rootfs edit whose boot effect is not yet validated
-- those remain gated as below.

What the carve-out turns on is the **bytes the device receives**, not how the host computes them.
The **T-OR-095 minimal boot hook** (v1.9.0) changes only the host side: `orx install` now builds
`misc-daemon` as the backup's stock script plus two inserted blocks (`insert_hook`) instead of
copying upstream's whole file. On `ORB400L_V1.2.0_BVZRT` the result is **byte-identical** to the
whole-file overwrite, so its boot effect is the carve-out's. That is enforced, not assumed: before
writing, `orx install` checks that the backup's stock script has the boot-verified SHA-256
(`8f9bb4ce...`) and that the derived script has the boot-verified hooked SHA-256 (`dc8a6e99...`,
identical to upstream's copy), and refuses otherwise (`check_boot_verified_hook`). The env-gated
golden test checks the same against the real scripts. It was applied and boot-verified on
2026-12-06, with every deployed file hash-identical before and after reboot. Any other firmware
yields bytes never booted on hardware: install refuses them unless `--allow-unverified-hook` is
passed, which is for the spare-first rehearsal only.

- Extending the boot hook to other firmware builds and consolidating it under the proven restore
  (T-OR-149; the ORB400L case shipped as T-OR-095), permanent OTA
  suppression (T-OR-150), disabling stock services one-at-a-time with before/after RAM/CPU/battery
  (T-OR-151). Each: backup -> change on a spare -> measure -> verify revert + boot + shell; keep
  hotspot + modem + Rayhunter up; primary only after the offline-recovery prerequisite above.

**High (kernel / `boot` writes)** -- **gated behind T-OR-147 and done on a spare unit** (`aboot` is
not a routine target -- it is the recovery-entry path; NV/EFS2 writes are out of scope regardless of
T-OR-147, see below):

- Custom kernel module / boot-image tweak (T-OR-153). **The boot-image route is closed:** aboot
  checks the boot image's signature unconditionally (`target_use_signed_kernel()` returns a constant
  true, with no fuse query), halts with "Device is tampered" on a mismatch, and the device record is
  locked with no software unlock. The unblown fuse does not change that stage. A rebuilt or repacked
  `boot`/`recovery` image will not boot unless signed with the CodeAurora "Android LK" key, whose
  private half is not known to be available
  ([../ref-docs/orbic-aboot-secure-boot-enforcement-2026-12-06.md](../ref-docs/orbic-aboot-secure-boot-enforcement-2026-12-06.md)).
  **Never write a modified `boot` or `recovery` partition** as a change to the device. The one
  exception is the T-OR-147 failure drill on a spare, which deliberately writes altered `boot`
  content to prove the restore and then restores the backed-up image. **The kernel-module route is
  open:** the
  kernel is built with `CONFIG_MODULES=y` and no `CONFIG_MODULE_SIG`, so a module built against this
  exact 3.18.48 configuration (embedded `IKCFG`) can be loaded from the root filesystem without
  touching the signed image
  ([../ref-docs/orbic-firmware-re-addendum-2026-12-06.md](../ref-docs/orbic-firmware-re-addendum-2026-12-06.md)). Any NV/EFS2 **write** is
  **out of scope regardless of T-OR-147**: T-OR-147 proves raw-partition/boot recovery over the
  firehose, a *different* mechanism from NV/EFS2 restore (log-structured, wear-levelled, holds RF
  calibration). Boot recovery does not establish NV recovery, so NV writes stay prohibited until a
  separate NV-restore path is independently proven; T-OR-154 is read-only.

## The gating milestone: T-OR-147 (EDL write-restore proof)

**Status (2026-12-21): Step 2 (the write path) is PROVEN.** A direct, ECC-regenerating NAND write
over EDL now round-trips **byte-identically** on this device -- two distinct 768K images were written
to the unused `scrub` partition and read back verbatim (SHA-verified), then `scrub` was restored to its
pristine original and the unit cold-booted to normal service. (The exact MIBIB partition name is
`SCRUB`, uppercase, and the `edl.py` streaming client matches it case-sensitively; docs use lowercase
`scrub` in prose.) It uses the HWID-matched **streaming**
loader (`…_enprg_peek.bin`, not firehose) plus a **direct block program** that drives the NAND
controller directly, block-bounded, with no partition-table operation. Full record + exact loader,
verbs, geometry and hashes: [../ref-docs/orbic-edl-nand-write-2026-12-21.md](../ref-docs/orbic-edl-nand-write-2026-12-21.md).

**Update (2026-12-21): the full hardened writer is on-device-PROVEN (discriminating marker run).**
The hardened `program_linout` -- bad-block pre-scan before any erase, per-codeword `NAND_FLASH_STATUS`
OP_ERR/MPU_ERR/DEVICE_STS_ERR (`FS_ERR=0x10110`) + busy (`fs & 0xF`) checks, erase-status and
`memwrite()`-return aborts, per-block ECC re-assert -- had its write mechanism verified by running the
committed patch's executable code (the tested file differed only in a since-removed status comment)
on the primary's `scrub` with a **distinct marker image**: the marker (`822bfc0b…`) read back
byte-identical (proving the flash actually **changed** from the pristine bytes, not a silent no-op),
then `scrub` was restored to pristine `fa066df8…` and the unit cold-booted healthy. Verbose
characterization: erase `NAND_FLASH_STATUS=0x00E000A0`, program OR `0x00E070A0` — `& FS_ERR` = 0 on
every op, so the mask (incl. the `0x10000` die-FAIL bit) does not false-fire. It is the **production
writer**; this satisfies precondition (a)'s **write mechanism**, with two gaps still open before a
`boot`-class write (bad-block *detection* unverified on this layout, and the mandatory read-back
oracle — see precondition (a) and the ref-doc "Known limitations"). Patch:
`re/edl-nand-write/edl-streaming-direct-write-hardened.patch`; full record:
[../ref-docs/orbic-edl-nand-write-hardened-2026-12-21.md](../ref-docs/orbic-edl-nand-write-hardened-2026-12-21.md).

**Operating the hardened `w` command (environment variables).** The writer always aborts on an
`FS_ERR` = `0x10110` `NAND_FLASH_STATUS` bit — OP_ERR (`0x10`) | MPU_ERR (`0x100`) | DEVICE_STS_ERR
(`0x10000`, the NAND die's ONFI program/erase FAIL bit), and also on a busy controller (`fs & 0xF`
non-zero after the op) — there is no fail-open path. Three opt-in env vars tune only logging /
acceptance / blast-radius, never the abort. The two booleans are parsed strictly as `0`/`1` (any other
value is rejected); `ORX_EDL_ALLOWED_BLOCKS` takes `START:END_EXCLUSIVE`:

- `ORX_EDL_STATUS_VERBOSE=1` — log the raw per-erase `NAND_FLASH_STATUS` and the OR **and** AND of all
  erase+program statuses (OR shows any-set bits incl. `FS_ERR`; AND shows stuck-low/active-low bits),
  for characterizing a new chip/partition. A set `FS_ERR` bit still aborts.
- `ORX_EDL_ALLOW_PARTIAL=1` — allow an image smaller than the partition (trailing blocks stay
  unerased). **Off by default the writer fails closed** on a truncated image, since a partial write
  leaves stale blocks and no whole-partition read-back can match.
- `ORX_EDL_ALLOWED_BLOCKS=START:END_EXCLUSIVE` — set the blast-radius guard to that exact block range
  (e.g. `95:126` for `boot`); unset, it stays SCRUB-only (`126:129`). Set deliberately per run for a
  `boot`-class write; it is **replaced**, never widened.

**Step 3 (induce a `boot`-class failure -> restore -> cold-boot) remains.** It is **spare-first**:
the induce-failure/restore/cold-boot must be rehearsed to success on a spare, and only then -- per the
owner decision in the blockquote below, at an explicit gate -- repeated on the primary; it is never
the first target of this unproven write. So the "no confirmed software unbrick path" caveat now
narrows to that step. (Root cause of the long block: not the device, but the **firehose write path**
-- the firehose loaders' NAND-program/ECC config is wrong for this chip, and bkerler/edl's firehose
`program` (and its high-level streaming write) code is incomplete; driving the streaming loader's
low-level controller interface directly, qtools-`qwdirect`-style, writes correctly.)

The existing T-OR-098 dump is ECC-corrected logical partition data with no OOB -- which
**is** the correct input for the two primary restore paths (for raw partitions, the **streaming-loader
direct block program** proven in Step 2 -- **NOT** the firehose `program`, which silently mis-commits
on this chip; `ubireader` -> `ubiupdatevol` for UBI volumes). The dump representation was never the
gap, and as of Step 2 the write verb is no longer unexercised; the **remaining gap is Step 3's
cold-boot proof** that the controller-regenerated ECC/OOB on a restored `boot` partition matches what
SBL/`aboot` expect at boot (a self-consistent ECC-on read-back does not establish that). See
[../ref-docs/orbic-edl-write-restore-2026-12-06.md](../ref-docs/orbic-edl-write-restore-2026-12-06.md).
> **Owner decision (2026-12-21):** the induce-failure/restore drill will ultimately be run on the
> **primary** unit, not only a spare -- the owner accepts the brick risk to validate the path on the
> production device. This does **not** relax the method: the restore path must be **proven first**
> (the scratch-write of step 2, then a full induce-failure -> EDL restore -> cold-boot rehearsal on a
> **spare**, steps 1-3 below) before the failure is induced on the primary, and execution stops for
> explicit go-ahead at the gate immediately before the primary's boot is broken. If the restore
> cannot be proven on the spare, the primary induce-failure is not attempted. The spare steps below
> therefore remain mandatory as the proof; the change is only that the proven drill is then repeated
> on the primary.

T-OR-147 (on a spare unit, as the proof; see the owner decision above) must:

1. Capture a verified backup of the spare: the logical `edl rl` dump + per-UBI-volume images
   (`ubireader`). These payload-only images are what the primary restore paths consume. For each
   partition, compare the image size with the partition size from the partition table and record
   whether it contains a factory bad block (a skipped-vs-padded mismatch shifts every later
   eraseblock; see the
   [2026-12-07 errata](../ref-docs/orbic-edl-write-restore-errata-2026-12-07.md)). **Note:** the
   committed `program_linout` **aborts** on a factory bad block (it does not skip), so a target
   partition that contains one is not writable by it until the hardened version (Step 3 precondition)
   adds bad-block-skip handling verified against the read side.
2. Validate the write path with a scratch write to the verified-unused `scrub` partition. **DONE,
   2026-12-21** (on the primary's `scrub`, per the owner decision): the firehose `program` path is a
   dead end on this chip (silent mis-commit via bkerler/edl); the working path is the **streaming**
   loader + the direct block program (`re/edl-nand-write/edl-streaming-direct-write.patch`;
   [../ref-docs/orbic-edl-nand-write-2026-12-21.md](../ref-docs/orbic-edl-nand-write-2026-12-21.md)).
   A read-back byte-match is **necessary but not sufficient** -- here it was confirmed with two
   distinct images and a restore to the pristine original, but the ECC-enabled read can still mask a
   mis-written spare area, so the cold boot in step 3 remains the real proof that ECC is regenerated
   correctly.
3. > **SUPERSEDED 2026-12-22 -- do not follow this step.** It was run on the primary and bricked
   > `boot`: the streaming writer it relies on, hardened or not, writes 4-bit parity. Recovery is
   > [EDL-NAND-RECOVERY.md](EDL-NAND-RECOVERY.md). No procedure for writing *altered* `boot` content
   > (including the induced failure below) is approved: `edl-restore.sh` writes only images from a
   > verified backup. The text below is kept for the record.

   **Gating proof** -- the specific recovery the High tier depends on: with the spare powered off /
   forced into EDL, write a RAW `boot`-class partition back over the **streaming-loader direct block
   program** (NOT the firehose `program`, which mis-commits on this chip) and **cold-boot from that
   non-booting state**.
   **Hard preconditions -- ALL required before any `boot`-class write (the committed minimal
   `program_linout`, proven only on the unused `SCRUB`, must NOT be used to write `boot`):**
   (a) the **hardened** `program_linout` -- full bad-block **pre-scan** before erasing, per-codeword
   `NAND_FLASH_STATUS` **OP_ERR/MPU_ERR/DEVICE_STS_ERR** checks, `memwrite()`-return and erase-status
   aborts -- added **and itself re-verified on-device** (on `SCRUB`) exactly as Step 2 was proven
   (distinct marker image). **The write mechanism is SATISFIED (2026-12-21, see the status block
   above):** the committed hardened patch passed the discriminating marker run on `SCRUB` (marker read
   back verbatim → restored pristine → cold-booted healthy; `FS_ERR` never fired). Use
   `edl-streaming-direct-write-hardened.patch` (never the minimal patch) for a `boot`-class write.
   **BUT two gaps remain open for a `boot`-class write (see the ref-doc "Known limitations"):** (i)
   bad-block **DETECTION** is **unverified on hardware**. The pre-scan in the version run on 2026-12-21
   never read the flash; it was replaced on 2026-12-22 by `block_is_bad()`, tested only in simulation
   (see [EDL-NAND-RECOVERY.md](EDL-NAND-RECOVERY.md)). Prove it on a known bad block **before** trusting
   it on a `boot` range — an undetected factory bad block would be erased and programmed across; and (ii) the status checks are
   active-high only (a `0x0` or write-protected read can pass), so a **mandatory whole-partition
   read-back + `cmp`** after the write is the real success oracle and is required, not optional.
   And (b) the target unit's own `boot` block range read from **its** MIBIB (do not assume this unit's
   blocks 95-125), set via **`ORX_EDL_ALLOWED_BLOCKS=START:END_EXCLUSIVE`** (e.g. `95:126`) — the `w`
   command forwards it to `program_linout` as `allowed`, so no source edit is needed — **replaced**,
   never widened. Also: the bad-block **pre-scan aborts** (does not skip) on any **detected** factory
   bad block (detection itself unverified on this layout, per (i)), so a spare whose `boot` MIBIB range
   contains one cannot be written by this patch as-is (it would need skip handling verified against the
   read side first). Then the recovery
  must succeed over pure EDL **without relying on a running on-device OS or tools** (that is the whole
  point: T-OR-153 can leave the device unable to boot Linux). **The drill must first INDUCE the
  failure** -- write altered content to the target partition and confirm the device no longer boots --
  **then restore from backup and confirm it recovers**; restoring identical bytes to an
  already-healthy spare and seeing it boot proves nothing. The Step-2 `scrub` write (the only
   non-boot writable target) validates the **write path only** -- read-back + SHA of a scratch
   region that nothing boots from -- and cannot demonstrate recovery from a non-booting device; the
   recovery gate is this induced-failure `boot` drill alone, verified by a successful cold boot.
   Also confirm
   `edl reset`/Sahara recovers from an aborted write.

**No full or blanket NAND erase at any point** -- a full erase would wipe `mibib`/`sbl`/`tz`/`rpm` and
the EFS/RF-calibration partitions and permanently brick even a spare. All writes are targeted and
per-partition. **Writable targets are limited to the `boot` (kernel/ramdisk) partition** (plus the
**verified-unused, backed-up `scrub` partition on a spare during T-OR-147's scratch rehearsal only** --
not a production target); **`aboot`, `mibib`, `sbl`, `tz`, `rpm`, EFS and the RF-calibration partitions
are never written** by the routine flow (`tz`/`rpm`/`sbl` are secure-boot-chain critical; `sbl` (with the boot ROM) owns the EDL/Sahara entry the restore depends
on, and **`aboot`** (LK) owns fastboot, stock-recovery entry and kernel boot -- corrupting either
removes a recovery route). An `aboot` write, if ever needed, is a separate explicitly-gated exercise,
not part of this tier. The UBI `system`/rootfs partition is **not** a partition-level (EDL)
modification target either (file-level rootfs/init edits are the Medium tier above); the only
partition-level write
to it contemplated anywhere is a **recovery** restore -- stock recovery was ruled out (T-OR-170,
v1.9.0), which leaves the v2.5.0 T-OR-147-gated EDL write of a **UBI-aware `ubinize` image** (never a raw
partition image, which would corrupt the UBI erase counters / BBT). A UBI-formatted image does not
make the EDL writer UBI-aware, so this route is **unproven** until its own spare-unit drill
(T-OR-194) passes. An on-device `ubiupdatevol` of a
UBI volume is useful but does **not** by itself satisfy the T-OR-147 gate -- that gate is the
raw-`boot`-partition EDL write + cold boot.

**No High-tier write-class ticket proceeds until T-OR-147 succeeds on a spare**, and High-tier work
stays on spares until proven. Document the exact loader, verbs, geometry (4096 B page, 256 B OOB,
BCH8) and hashes here as they are established.

## Restore paths (in order of preference)

1. **On-device** (device still boots), for a **non-mounted** target only: `ubiupdatevol` /
   `flash_erase`+`nandwrite` from backup over the `:24` shell. A **mounted** volume (the live
   `rootfs`/`system`) cannot be rewritten in place from the running system.
2. **EDL firehose write** of a **raw partition** (device does not boot): requires the validated write
   loader from T-OR-147 -- which proves recovery of a **raw `boot`-class partition only**. Restoring
   the **UBI-backed `system`/rootfs** over EDL is a *different* operation (UBI volume semantics, not a
   raw-partition write) and is **not** established by T-OR-147; it needs its own separate validation
   before being relied on.
3. **Stock recovery** (`recovery`/`recoveryfs` partitions) -- **not a repair path on the RC400L**
   (T-OR-170, closed negative, v1.9.0): it cannot be entered once init is broken, and when entered
   it only installs a carrier-signed `/cache/update.zip` and reboots, with no shell
   ([../ref-docs/orbic-t-or-170-recovery-drill-assessment-2026-12-06.md](../ref-docs/orbic-t-or-170-recovery-drill-assessment-2026-12-06.md)).
   The EDL UBI-rootfs-write route is the separate **v2.5.0, T-OR-147-gated** item (spare-backup + a
   UBI-aware `ubinize` image, never a raw write); until it is proven, boot-affecting rootfs/init
   changes are spare-only.

**Pass criteria for the EDL UBI-rootfs route (T-OR-194, spare only).** A UBI-formatted image does
not make the firehose writer UBI-aware, so the route counts as proven only when a separate
induced-failure drill on a spare shows all of: (a) the write preserves UBI erase counters and handles
the partition's factory bad blocks the same way the backup read did (attach succeeds with no UBI
errors in `dmesg`); (b) the spare cold-boots from the non-booting state; (c) the **complete**
restored rootfs matches the backup -- every path, every regular file's SHA-256, every symlink target,
and owner/group/mode, with nested mounts (`/data`, `/usrdata`, `/cache`, tmpfs) excluded identically
on both sides. Key-file hashes alone are not enough: a missing file or a wrong init symlink can still
boot and record. **Effect on the primary gate:** a T-OR-194 pass is what clears the primary for
novel boot-affecting rootfs/init writes (T-OR-170 closed negative, so it can no longer do so); until
then those writes stay spare-only and the fallback is not relied on as a recovery route.

## NV/EFS2 read surface (T-OR-154, read-only)

T-OR-154 is a **read-only** enumeration for capture-fidelity context. No NV/EFS2 **value** is read
or logged, and **no NV/EFS2 write is in scope** regardless of the EDL cluster -- boot/raw recovery
(T-OR-147) is a different mechanism from NV/EFS2 restore (log-structured, wear-levelled, holding RF
calibration), so it must be proven separately before any NV write could even be considered.

- **Where it lives.** The modem-side NAND partitions hold EFS2, the NV store and the RF-calibration
  data; the authoritative 17-partition map is in
  [../ref-docs/orbic-nand-image-re-2026-11-28.md](../ref-docs/orbic-nand-image-re-2026-11-28.md)
  (T-OR-098). The read-only EDL dump already captured these partitions; this release does not read
  or publish any of their contents as values (and the project never commits NV/EFS2/RF-cal bytes).
- **Capture fidelity is controlled at runtime, not via NV.** What the daemon captures is set by the
  DIAG log-code subscription (`capture_profile`, applied as a runtime log mask at daemon start), not
  by any NV item. The daemon never changes an NV item to widen capture, so there is no NV state to
  restore and no NV value the tool depends on. This is the honest bound on "capture-fidelity
  context": the lever is the runtime mask, and NV is observed context only.
- **Live per-item enumeration is deferred.** A read-only EFS2 directory listing (names/metadata, no
  values) over DIAG via SCAT/QCSuper is technically possible, but it contends with the recording
  daemon's single DIAG logging mode (T-OR-099), so it is not run against a live, recording primary;
  it is a future offline-or-paused-capture exercise, not a v2.5.0 deliverable.
