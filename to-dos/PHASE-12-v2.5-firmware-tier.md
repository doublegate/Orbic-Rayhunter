# Phase 12: Firmware / low-level tier (v2.5.0)

Goal: the firmware/low-level tier. **Every device write is gated on a verified full backup (T-OR-017)
and must have a documented, tested reversal; receive-only; `adb -s <serial>` only.** The high-risk
write-class work (kernel/boot/NV) is bring-up'd on a **spare RC400L unit** behind a proven EDL
write-restore path -- never the primary. Tickets T-OR-147..154 ([ROADMAP.md](../ROADMAP.md)). See
[docs/FIRMWARE-MODIFICATION.md](../docs/FIRMWARE-MODIFICATION.md),
[ref-docs/orbic-edl-write-restore-2026-12-06.md](../ref-docs/orbic-edl-write-restore-2026-12-06.md).

## Sprint 12.1: Safety prerequisites (v2.5.0, part 1) -- do first

- [ ] T-OR-147: **prove an EDL write-restore path on a spare unit.** First capture a restore-capable
      backup (per-UBI-volume images + a raw+OOB dump of the raw partitions T-OR-153 touches -- the
      logical `edl rl` dump lacks OOB and is not restorable alone). Validate a write-capable firehose
      loader for HWID 000480e1 with a non-destructive scratch write; then the **gating proof**: write a
      RAW partition back over the firehose and **cold-boot from a powered-off state** (the real
      T-OR-153 recovery), rehearsed on a non-critical raw region before any `boot`-class partition.
      **No full/blanket NAND erase** -- targeted per-partition only, never `mibib`/`sbl`/EFS/RF-cal.
      Author `docs/FIRMWARE-MODIFICATION.md`. **This GATES every high-risk write below.**
- [ ] T-OR-148: diagchar driver RE + DIAG-client contention check -- realizes T-OR-099; de-risks the
      capture-profile mask changes (T-OR-137) by confirming no stock DIAG consumer contends.

Acceptance: on a spare unit, a RAW `boot`-class partition is written back over EDL firehose from a
raw+OOB backup and the unit **cold-boots from a powered-off state**; `edl reset`/Sahara is confirmed
to recover from an aborted write; the restore procedure (per representation) is documented and
rehearsed; no step full-erases NAND or touches `mibib`/`sbl`/EFS/RF-cal; the diagchar contention
question is answered with on-device evidence.

## Sprint 12.2: Low/medium-risk firmware (v2.5.0, part 2) -- backup-gated, reversible

- [ ] T-OR-149: minimal boot hook replacing the whole-file `misc-daemon` overwrite (preserve the
      stock script; append only the Rayhunter start line) -- realizes T-OR-095. Uninstall restores
      `misc-daemon` byte-for-byte (verify `sha256sum` == stock backup).
- [ ] T-OR-150: permanent, reboot-persistent OTA suppression across an active SIM -- realizes T-OR-096
      (builds on the T-OR-018 `.orx-disabled` block). Tested over an extended period with an active SIM.
- [ ] T-OR-151: disable unneeded stock services one-at-a-time (`init_qcom_audio`, `start_loc_launcher`,
      FOTA web flow, unused QCMAP) with before/after RAM/CPU/battery and an explicit revert each --
      realizes T-OR-097. Keep the hotspot + modem + Rayhunter functional.
- [ ] T-OR-152: perf/battery/thermal (sysfs cpufreq governor, `lpm_levels`) + display/LED +
      keep-screen-on (upstream #916) -- realizes T-OR-075. sysfs-runtime tuning only (reversible by
      reboot); NO cmdline/`boot` reflash in this ticket.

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

- Backup-before-write hard gate (`orx backup` + `orx verify`); high-risk writes rehearse restore-first
  on a spare; `orx check` + daemon-SHA parity after each install; reversal tested for every change.
