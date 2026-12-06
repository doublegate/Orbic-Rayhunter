# Orbic RC400L capture analysis (2026-12-06)

Offline re-analysis of the full set of on-device recordings after the **v1.7.0** install, extending
the earlier [2026-11-28 capture analysis](orbic-capture-analysis-2026-11-28.md). The corpus has
grown to **12 recordings / 181,599 DIAG messages** (was 10 / 82,365): the recording that was still
in progress on 2026-11-28 completed at ~74k messages, plus two new recordings (one under v1.6.0,
one the v1.7.0 boot recording). This note records what the larger corpus adds; the headline is that
the clean detector baseline holds at 2.2x the scale and the NAS reject-cause mix is now visibly
diverse. **Aggregate counts and message-type names only** -- no IMSI/IMEI/GUTI/cell identifiers; the
QMDL/ndjson/pcapng captures stay in the gitignored `backups/` tree and are never committed.

## Setup

- **Captures:** all 12 recordings pulled with `orx pull-logs` (11 completed, 1 in progress),
  181,599 DIAG messages total.
- **Analyzer:** the v1.7.0 `rayhunter-check` (series 0001-0033), run per file twice -- once with the
  default analyzers (`--show-skipped`) and once with `--config` on a copy of
  `device/config/config.orbic.toml` that forces the three off-by-default detectors
  (`nas_reject_identity`, `auth_failure`, `null_integrity`) **on**. GSMTAP composition from `tshark`
  over the `--pcapify` output.
- **Device context:** the built-in Verizon SIM is still **not activated**, so this remains
  broadcast and rejected-attach traffic only. True-positive calibration still needs an active SIM
  (T-OR-061).

| Capture | Messages | Warnings | Skipped |
|---|--:|--:|--:|
| 1795876523 | 7,620 | 0 | 0 |
| 1795882234 | 9,130 | 0 | 0 |
| 1795887809 | 1,406 | 0 | 0 |
| 1795888212 | 16,355 | 0 | 0 |
| 1795900281 | 20,923 | 0 | 0 |
| 1795906023 | 208 | 0 | 0 |
| 1795906165 | 2,017 | 0 | 0 |
| 1795907622 | 168 | 0 | 0 |
| 1795907939 | 16,494 | 0 | 0 |
| 1795919699 | 74,256 | 0 | 0 |
| 1796516168 | 29,732 | 0 | 0 |
| 1796532872 (v1.7.0) | 3,290 | 0 | 0 |
| **Total** | **181,599** | **0** | **0** |

## Findings

### 1. The clean baseline holds at 2.2x scale, on the v1.7.0 analyzer

**0 warnings and 0 skipped across all 181,599 messages** with the default analyzers, **and still
0 warnings with the three off-by-default detectors (`nas_reject_identity`, `auth_failure`,
`null_integrity`) forced on** via `--config` (see Setup). The T-OR-124 confirm-and-ignore fix still
holds on the larger corpus: **0 `UnsupportedGsmtapType(LteMacFramed)` skips**. The v1.7.0 release
(API authentication, T-OR-081) changed only the daemon's HTTP surface, not the analyzers, so the
detector behaviour is unchanged -- this run confirms that on production data rather than assuming it.

### 2. NAS reject-cause diversity -- a broader negative test for `nas_reject_identity`

The 2026-11-28 corpus showed a single reject cause. The larger corpus shows the inactive SIM drawing
**four distinct EMM reject causes**. Their relative frequency, as EMM-cause-field occurrences from
`tshark`:

| EMM cause | Meaning | Relative frequency |
|---|---|--:|
| #8 | EPS and non-EPS services not allowed | dominant (~59%) |
| #15 | No suitable cells in tracking area | ~24% |
| #13 | Roaming not allowed in this tracking area | ~12% |
| #11 | PLMN not allowed | ~6% |

These are **`tshark` cause-field occurrences, not a per-frame reject count**: the EMM cause is
dissected in both the dedicated LTE-NAS GSMTAP frame and the RRC-wrapped copy of the same message,
so the raw occurrence total (34) is roughly double the number of distinct Attach Rejects -- hence
the relative frequencies above rather than absolute per-reject counts. Reconciliation with the
earlier note: the dominant cause is **#8** (`tshark`-confirmed, "EPS and non-EPS services not
allowed"); the 2026-11-28 note recorded that same cause as "#7" -- a one-off numbering slip for the
identical description, not a different cause.

The useful result: **none of these four causes are the identity-forcing causes #9/#10** that
`nas_reject_identity` (T-OR-052) keys on, and with that detector (plus `auth_failure` and
`null_integrity`) **forced on, the run still produced 0 warnings** (section 1). So this is an
empirical negative test, not just an argument from the cause numbers -- the detector stays silent
across the realistic spread of inactive-SIM rejects, not merely one pattern. The three remain OFF by
default pending true-positive calibration (T-OR-061).

### 3. The RACH / signalling data pool grew -- more T-OR-117 test data

GSMTAP composition across the 12 captures (`tshark` over the pcapify output):

| GSMTAP type | osmocom id | Count (corpus) | 2026-11-28 |
|---|---|--:|--:|
| LTE RRC | 0x0d (13) | 14,131 | 8,116 |
| LTE NAS | 0x12 (18) | 34 | 18 |
| LTE MAC-framed | 0x0f (15) | 17 | 9 |
| **Total GSMTAP frames** | | **14,182** | 8,143 |

The **17 LTE-MAC-framed frames are 17 complete RACH attempts** (was 9). The LTE-MAC RACH
timing-advance data a TA-outlier analyzer (T-OR-117) would consume is therefore present in nearly
double the volume, all already captured in `backups/2026-12-06-captures/`. The DIAG-layer MAC decoder
exists; only the GSMTAP->information-element step is missing (T-OR-124's deferred decode half), with
T-OR-058 (signal/PCI/TA plumbing) the prerequisite. RRC (overwhelmingly broadcast SIBs/paging) is
still ~7.8% of DIAG messages; the other ~92% are the ML1/MAC physical-layer stream under
`capture_profile = "full"`.

### 4. Still no authentication / identity / security-mode NAS -- T-OR-061 remains the gate

As in the earlier corpus, there are **zero** Authentication Request, Identity Request, or NAS
Security Mode Command messages anywhere in the 181,599 messages: every attach is rejected before the
network authenticates. This silences the three off-by-default detectors for two distinct reasons:
`auth_failure` (#20/#21/#26) and `null_integrity` (EIA0 in the SMC) are **authentication/
security-mode-phase** detectors that never see their trigger because the network never authenticates;
`nas_reject_identity` is a **pre-security** detector that fires on an Attach Reject with the
identity-forcing causes **#9/#10** (no auth required) -- it stays silent simply because the observed
rejects are #8/#15/#13/#11, not #9/#10. None can be **true-positive**-calibrated here: `auth_failure`/
`null_integrity` need an attach that reaches authentication + the security-mode command, and
`nas_reject_identity` needs an actual #9/#10 reject -- both require an active SIM / lab CSS (T-OR-061).

## Bottom line

No IMSI-catcher signal, as expected on an inactive SIM. The detector stack is clean on 181k messages
of real broadcast + rejected-attach traffic on the v1.7.0 build -- now exercised against four
distinct reject causes rather than one, which is a broader false-positive negative test for
`nas_reject_identity`. The ML1/MAC physical-layer pool (now 17 complete RACH attempts) is the clear
next data source for T-OR-117 / T-OR-058, and true-positive / off-by-default-detector calibration
remains gated on an active SIM (T-OR-061). See the prior
[2026-11-28 note](orbic-capture-analysis-2026-11-28.md) for the baseline this extends.
