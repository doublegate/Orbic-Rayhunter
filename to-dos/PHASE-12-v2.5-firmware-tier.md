# Phase 12: Firmware / low-level tier (v2.5.0)

Goal: the firmware/low-level tier. **Every device write is gated on a verified full backup (T-OR-017)
and must have a documented, tested reversal; receive-only; `adb -s <serial>` only.** The high-risk
write-class work (custom **kernel/boot**) is bring-up'd on a **spare RC400L unit** behind a proven EDL
write-restore path -- never the primary. **NV/EFS2 writes are out of scope regardless of T-OR-147**
(boot/raw recovery is a different mechanism from NV restore); `aboot` is not a routine write target
(it is the recovery-entry path). Tickets T-OR-147..154 ([ROADMAP.md](../ROADMAP.md)). See
[docs/FIRMWARE-MODIFICATION.md](../docs/FIRMWARE-MODIFICATION.md),
[ref-docs/orbic-edl-write-restore-2026-12-06.md](../ref-docs/orbic-edl-write-restore-2026-12-06.md).

**Relationship to v1.9.0 (Phase 7) -- read first.** The low/medium-risk firmware (boot hook, OTA
suppression, service disable, diagchar contention check) is **first delivered in v1.9.0**
(T-OR-094..099), which precedes this release. To avoid a safety-gate bypass, the T-OR-147 EDL
write-restore proof is the gate for **every** device write of **raw-partition/boot/kernel** class
**anywhere, including v1.9.0** (NV/EFS2 writes are out of scope entirely, not gated) -- see the gate
note in [PHASE-7](PHASE-7-v1.7-v2.0-pipeline-firmware-release.md). v1.9.0 performs only reversible,
backup-gated, file/config-level writes and defers any true high-risk (raw-partition/boot/kernel)
write until T-OR-147 is proven. The Sprint 12.2 tickets below therefore **consolidate/harden the
v1.9.0 work under the now-proven restore and finalize anything v1.9.0 deferred** -- they do not
re-execute items v1.9.0 already completed (close those as done-in-v1.9.0). Sprint 12.3 is the net-new
high-risk tier.

## Sprint 12.1: Safety prerequisites (v2.5.0, part 1) -- do first

- [ ] T-OR-147: **prove an EDL write-restore path on a spare unit.** Capture a verified backup (the
      logical `edl rl` dump + per-UBI-volume `ubireader` images -- the payload-only form both primary
      restore paths consume). Validate a write-capable firehose loader for HWID 000480e1 with a
      non-destructive scratch write in default ECC mode (exercises the `program` verb; a read-back can
      mask a mis-written spare area, so this does **not** by itself prove ECC regeneration -- only the
      cold boot in the gating step does). Then the **gating proof**: first **induce a failure** --
      alter the target partition and confirm the spare no longer boots -- **then** write a RAW
      partition back over the firehose `program` (default ECC) from the payload-only dump and
      **cold-boot from a powered-off state** (the real T-OR-153 recovery). The earlier `scrub`
      write validates the write path only; it cannot demonstrate recovery, which only this induced
      `boot` drill does. **No
      full/blanket NAND erase** -- the writable target is `boot` (plus the verified non-critical
      `scrub` region, for the T-OR-147 loader-validation rehearsal only); never
      `mibib`/`sbl`/`tz`/`rpm`/`aboot`/EFS/RF-cal.
      Populate `docs/FIRMWARE-MODIFICATION.md` with the proven loader/verbs/geometry/hashes. **This
      GATES every high-risk write (here and in v1.9.0).**
- [ ] T-OR-148: **deeper** diagchar driver RE (beyond the read-only contention check, which is
      T-OR-099 in v1.9.0 and already gates T-OR-137) -- map the ioctl/log-mask interface for any
      capture-profile work that needs more than the stock client exposes. Optional; only if a profile
      requires it.

Acceptance: on a spare unit, after a **deliberately-induced boot failure** (altered partition content,
non-boot confirmed), a RAW `boot`-class partition is restored over the EDL firehose `program` (default
ECC) from the payload-only logical dump and the unit **cold-boots from that powered-off/non-booting
state**; `edl reset`/Sahara is confirmed to recover from an aborted write; the restore
procedure is documented and rehearsed; no step full-erases NAND or touches
`mibib`/`sbl`/`tz`/`rpm`/`aboot`/EFS/RF-cal.

## Sprint 12.2: Low/medium-risk firmware (v2.5.0, part 2) -- backup-gated, reversible, spare-first

> The rootfs/init writes here (T-OR-149/150/151) are **spare-unit-first** (rehearse on a spare,
> confirm boot + `:24`/ADB before the primary). For the **primary**, a novel boot-affecting init edit
> has no verified unbrick route: T-OR-170 closed negative in v1.9.0 (stock recovery cannot restore
> rootfs), on-device cannot rewrite a mounted rootfs, and the EDL UBI-rootfs route (T-OR-147 +
> `ubinize`) is unproven. **T-OR-194 is the drill that proves it, and its pass is what clears the
> primary gate** (pass criteria: erase counters and bad blocks handled, cold boot from the
> non-booting state, and a complete-tree comparison with the backup -- see
> [docs/FIRMWARE-MODIFICATION.md](../docs/FIRMWARE-MODIFICATION.md)). Until it passes, such writes
> stay spare-only and the fallback is not relied on.

T-OR-095/096 shipped in v1.9.0 and T-OR-097's inventory did too; T-OR-149..151 carry only the
**remaining, net-new** scope, so no deliverable is tracked under two IDs:

- [ ] T-OR-194: prove the EDL UBI-rootfs recovery route on a spare, after T-OR-147: induce a
      rootfs/init failure, restore the UBI-backed rootfs over EDL from a `ubinize` image, and pass the
      criteria in `docs/FIRMWARE-MODIFICATION.md` (erase counters and bad blocks handled, cold boot
      from the non-booting state, complete-tree comparison with the backup). Its pass clears the
      primary for novel boot-affecting writes in T-OR-149..151.
- [ ] T-OR-149: extend the T-OR-095 boot hook to firmware builds other than `ORB400L_V1.2.0_BVZRT`
      (each new build boot-verified on a spare and added to the `check_boot_verified_hook` SHA list).
      Uninstall still restores `misc-daemon` byte-for-byte (verify `sha256sum` == stock backup).
- [ ] T-OR-150: the active-SIM part of OTA suppression that T-OR-096 could not test (built-in SIM
      inactive): reboot-persistent suppression held over an extended period with an active SIM.
- [ ] T-OR-151: the service **disables** deferred from T-OR-097 (whose inventory shipped in v1.9.0):
      disable unneeded stock services one-at-a-time (`init_qcom_audio`, `start_loc_launcher`, FOTA web
      flow, unused QCMAP) with before/after RAM/CPU/battery and an explicit revert each. Keep the
      hotspot + modem + Rayhunter functional.
- [ ] T-OR-152: perf/battery/thermal (sysfs cpufreq governor, `lpm_levels`) + display/LED +
      keep-screen-on (upstream #916) -- the firmware-side perf/thermal follow-up to the v1.5.0 UI work
      (T-OR-075). sysfs-runtime tuning only (reversible by reboot); NO cmdline/`boot` reflash here.

Acceptance: each change preceded by a verified full backup; each has a measured before/after and a
tested revert; `orx check` + on-device daemon-SHA parity after each install; the device still serves
the hotspot and records.

## Sprint 12.3: High-risk firmware (v2.5.0, part 3) -- SPARE UNIT, behind T-OR-147

- [ ] T-OR-153: **HIGH RISK.** Custom kernel module or boot-image tweak (rebuilt 3.18.48 + bootimg
      repack; test-key/unsigned boot on the unblown fuse). On a spare unit only, behind T-OR-147.
      Document the exact flash + restore procedure; do not touch the primary until proven.
- [ ] T-OR-154: NV/EFS2 **read-only** enumeration for capture-fidelity context (structure only, never
      secret values; no NV writes -- an NV write can soft-brick the modem and the restore is unproven).

Acceptance: T-OR-153 is demonstrated on a spare unit with a successful restore; the primary is never
exposed to an unproven write; NV work is strictly read-only.

## Verification

- Backup-before-write hard gate (`orx backup` + `orx verify`); **every T-OR-153 raw/boot write also
  requires a verified EDL dump of the exact partition(s) being written** (the T-OR-098 path -- the
  fs-archive gate alone is insufficient for raw/boot writes, per
  [docs/FIRMWARE-MODIFICATION.md](../docs/FIRMWARE-MODIFICATION.md)); high-risk writes rehearse
  restore-first on a spare; `orx check` + daemon-SHA parity after each install; reversal tested for
  every change.
