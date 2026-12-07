# Errata — orbic-capture-analysis-2026-11-28 (2026-12-07)

Dated corrections to [`orbic-capture-analysis-2026-11-28.md`](orbic-capture-analysis-2026-11-28.md),
raised in the PR #58 review and not fixed before that file merged. Per the `ref-docs/` immutability
rule the original is left intact; this supplement narrows the parts named below. The measured counts
(82,365 messages, 8,143 GSMTAP frames, 8 `LteMacFramed` skips under v1.5.0 and 0 under v1.6.0,
0 warnings) are unchanged.

## Erratum 1 — "the TA data is already present" (narrows original section 3, lines 84-95)

The original infers that the ~90% of DIAG messages not converted to GSMTAP are ML1 measurements,
non-RACH MAC and LL1 timing, and concludes that the RACH timing-advance data T-OR-117 needs is
"therefore already present". As the same paragraph admits, only a GSMTAP-versus-not split was run,
not a per-log-code histogram. So the composition of that ~90% is an expectation from the enabled log
codes, not a measurement, and the 9 MAC-framed frames show that RACH attempts were logged, not that
they carry a Random Access Response with a timing-advance command. Read section 3 as: the captures
probably contain usable ML1/MAC data, and a per-log-code count (and a check of the MAC frames for a
RAR) is needed before treating this set as T-OR-117 test data.

## Erratum 2 — "negligible rate" (qualifies original lines 44-57)

About one complete RACH attempt per capture is what an **inactive SIM** produces: the attach is
refused (EMM cause #7) and the modem stops trying for the session. With an active SIM, idle/connected
transitions and handovers would produce many more RACH attempts and LTE-MAC frames. The rate
supports confirm-and-ignore for this unit's current traffic only; revisit it on active-SIM data, as
section 2 already says for detector calibration.

## Erratum 3 — capture identifiers and reproducibility (original lines 10-31)

- The capture table names recordings by their Unix-epoch file names, which disclose exact recording
  start times. They are not device or subscriber identifiers, but later analyses use opaque labels
  (`capture-01`, ...) unless the time itself matters.
- The original describes the runs but does not record the exact commands. The re-analysis is
  reproduced with the patched `rayhunter-check` (series 0001-0032) as
  `rayhunter-check --show-skipped -p <file>`, and again with `--config <copy of
  device/config/config.orbic.toml with the three off-by-default detectors set true>`; the GSMTAP
  table comes from `tshark` over the `--pcapify` output of each file.

## Erratum 4 — formatting (original lines 16-17 and 56-57)

"rejected -attach" on lines 16-17 is a line-wrap artifact for "rejected-attach". The dangling
paragraph "-- i.e. ~1 complete RACH attempt per capture." on line 57 belongs to the sentence above
it. "See the firmware/NAS notes" on line 17 names no file; the inactive-SIM behaviour it points to
is described in [`running-without-active-service-2026-11-23.md`](running-without-active-service-2026-11-23.md)
and [`docs/DEVICE-PROFILE.md`](../docs/DEVICE-PROFILE.md).
