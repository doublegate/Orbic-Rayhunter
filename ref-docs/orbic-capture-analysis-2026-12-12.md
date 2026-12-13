# Orbic capture analysis, 2026-12-12

This file is dated and immutable; corrections go in a new dated file.

**Scope:** the 17 recordings on the unit that the 2026-12-08 and 2026-12-10 analyses did not cover.
They span 2026-12-12 00:51 to about 16:15 EST (when they were pulled): the T-OR-200 investigation, the four unexplained reboots
(T-OR-201), the v2.0.0 release-candidate run and soak, the v2.0.0 install, and the unplug test.

- **Size:** 132,983 messages.
- **Analysers:** `rayhunter-check` built from the v2.1.0 series (patches 0001-0054 as merged in
  `main` 63ef5fc), with every detector on; then from the v2.2.0 series on top (0055-0063 of branch
  `feat/v2.2.0-sprint-9.1-ml1-mac` at 126556f, applied with three-way merges), with its detectors
  on as well.
- **Device state:** `ORB400L_V1.2.0_BVZRT`, with the SIM inactive (every attach is rejected with
  EMM #8).
- **Copies:** the captures are in `backups/2026-12-12-recordings-new/` (gitignored) and in
  `backups/2026-12-12-purge-pull/`, which also holds every other recording the unit had.
  Nothing here is committed.

## Detector output

There were 12 Low warnings, the same in both analyser builds, from two detectors that the device
template keeps off:

- `identity_disclosure`: "Attach Request used the IMSI ... instead of a GUTI". This fires once per
  boot (8 times). It is expected: an inactive SIM has no GUTI, so every attach is by IMSI.
- `no_nas_messages`: "No NAS messages seen in 5 minutes". This fired 4 times while the unit camped
  idle.

Re-running the same build over the 52-recording 2026-12-08 corpus gives the same picture: 37 and 9
of those warnings, and no other warning. The "0 warnings" in the earlier analyses counted only the
detectors the template turns on. Nothing here points to a cell-site simulator.

The Informational records were:

- 8 Attach Rejects, all EMM #8 and all labelled pre-security (T-OR-171).
- 9 SIB8 CDMA2000 interworking records.
- 17 `cell_consistency` new-camped-cell records (v2.2.0).
- 1 `propagation_fingerprint` record (v2.2.0): the serving cell changed to one about 22 dB
  stronger, 7 minutes after a boot.

## Findings

1. **The boot clock can be days stale, and recording names follow it.** After the 01:02 reboot
   (the user's power cycle, which followed a crash reboot), the system clock started at 12-09 00:08
   EST.
   - **Where that time came from:** the stock `bootmisc.sh` sets the clock from `/etc/timestamp`
     when the hardware RTC is older. `save-rtc.sh` rewrites that file only on an orderly halt or
     reboot, and the last orderly one was the 12-09 re-soak install.
   - **What it did to the recordings:** the daemon named three recordings 1796792926, 1796793149
     and 1796793293 (12-09 00:08-00:14). Their packets carry 1980-01-06 DIAG times until the modem
     had time, then 12-12 06:23 UTC.
   - **The manifest shows the jump:** entry 1796793293 has `start_time` 12-09 00:14:53 and
     `last_message_time` 12-12 01:26:29.
   - **Consequences:**
     - recordings sort, and are retained or expired, by a wrong start time;
     - every time-window heuristic sees a multi-day forward step;
     - a reboot leaves no recording in the expected place, which is why the T-OR-201 timing check
       first found "no recording" for that boot.
   - Ticketed as **T-OR-207**.
2. **A recording-name collision would truncate an older recording.**
   - **How names are made:** a recording is named after its start time in seconds, and
     `QmdlStore::new_entry` opens its files with `File::create`, which truncates an existing file.
   - **How close it came:** the stale-clock names above landed 13, 84 and 16 seconds from the real
     12-09 re-soak recordings (1796792939, 1796793065, 1796793277).
   - **What a collision does:** a replayed clock, or two daemon starts in the same second, would
     wipe the older capture and leave two manifest entries with one name.
   - **The fix:** create the files exclusively, and pick a fresh name on a clash. It is an
     `[UPSTREAM]` candidate, ticketed as **T-OR-206**.
3. **The signal decides the storage rate and the cell churn.**
   - **Release-candidate soak (08:38-12:29):** RSRP -116 to -118 dBm, RSRQ -15 to -17. That is the
     weakest of any soak so far, and below the ~-107 dBm knee found in the 72 h re-soak analysis earlier on 2026-12-12
     (`docs/PERFORMANCE.md`; below it the modem logs neighbour cells heavily).
   - **What the weak signal produced:** raw DIAG grew at 0.86 MB/h, 2.7x the 72 h re-soak average
     of 0.315 MB/h. Neighbour logs (0xB180) ran at 2,000-3,900/h. `cell_consistency` recorded 17
     reselections in about 8 hours, against 11 in the whole 52-recording corpus.
   - **After the unit was repositioned (14:18):** RSRP -103 dBm, RSRQ -10, 0xB180 at 0/h, and raw
     growth 0.33 MB/h.
   - **Consequences:**
     - the PERFORMANCE storage horizon must be quoted for weak signal (about 2.7x the
       average-signal rate);
     - `cell_consistency` and `propagation_fingerprint` need per-signal-level baselines before they
       can warn (T-OR-134 learned distributions, T-OR-061);
     - the one propagation record (a 22 dB-stronger cell after a boot) shows that post-boot
       reselection out of a weak first cell is a false-positive pattern.
4. **No new reject causes, and no new message types.** Every Attach Reject was #8. The log-code mix
   matches 2026-12-08: ML1 serving and neighbour logs (0xB17F/0xB180) make up 50-65% of the bytes,
   followed by RRC OTA (0xB0C0).

## Device housekeeping

The 71 completed recordings were deleted from the unit with
`orx purge --apply --pulled backups/2026-12-12-purge-pull` (71 deleted, 0 failed; the active
recording was kept). Free space on `/data` went from 160 to 184 MiB.
