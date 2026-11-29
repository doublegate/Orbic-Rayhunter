# Orbic RC400L capture analysis (2026-11-28)

Offline re-analysis of the full set of on-device recordings after the v1.6.0 install, to validate
the T-OR-124 analyzer fix on real traffic, re-baseline the detector false-positive rate (including
the off-by-default detectors), and characterize the DIAG signal composition for future analyzer
work. **Aggregate counts and message-type names only** -- no IMSI/IMEI/GUTI/cell identifiers; the
QMDL/ndjson captures themselves stay in the gitignored `backups/` tree and are never committed.

## Setup

- **Captures:** all 10 recordings pulled with `orx pull-logs` (9 completed under the v1.5.0 daemon,
  1 under v1.6.0), 82,365 DIAG messages total.
- **Analyzer:** the v1.6.0 patched `rayhunter-check` (series 0001-0032), run per file with
  `--show-skipped` and again with `--config` on a copy of `device/config/config.orbic.toml` that
  forces the three off-by-default detectors on.
- **Device context:** the built-in Verizon SIM is **not activated**, so this is broadcast + rejected
  -attach traffic only (see the firmware/NAS notes). The detectors are exercised on the
  false-positive side; true-positive calibration still needs an active SIM (T-OR-061).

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
| 1795919699 (v1.6.0) | 8,044 | 0 | 0 |
| **Total** | **82,365** | **0** | **0** |

## Findings

### 1. T-OR-124 validated on real traffic

The device-generated ndjson (written by the **v1.5.0** daemon, before patch 0032) carried exactly
**8 `UnsupportedGsmtapType(LteMacFramed)` skips** -- one in each of the 8 older captures that
contained a complete RACH attempt. Re-analysis with the **v1.6.0** analyzer shows **0 skips** across
all 82,365 messages. The confirm-and-ignore fix (patch 0032) demonstrably removes the LTE-MAC
unsupported-skip inflation on production data, while `--pcapify` still emits the frames.

The scope matches the ticket's "negligible rate" rationale for confirm-and-ignore over decoding:
the GSMTAP composition across all 10 captures (from `tshark` over the pcapify output) is

| GSMTAP type | osmocom id | Count (corpus) |
|---|---|--:|
| LTE RRC | 0x0d (13) | 8,116 |
| LTE NAS | 0x12 (18) | 18 |
| LTE MAC-framed | 0x0f (15) | 9 |
| **Total GSMTAP frames** | | **8,143** |

The 9 MAC-framed frames are exactly the LteMacFramed messages (one per capture that saw a complete
RACH); 8 of them were the unsupported-skips under v1.5.0 and the 9th is from the v1.6.0 capture.

-- i.e. ~1 complete RACH attempt per capture.

### 2. Detector false-positive baseline is clean, including off-by-default detectors

**0 warnings across 82,365 messages** with the default analyzers, and still **0** with
`nas_reject_identity`, `auth_failure`, and `null_integrity` all forced on. Why there is no
false positive is itself informative: every attach in the set is rejected at **EMM cause #7
(EPSServicesAndNonEPSServicesNotAllowed)** -- 9 such Attach Rejects across the captures -- which
happens **before** authentication or the NAS security-mode command. So:

- `auth_failure` (keys on Auth-Reject / failure #20/#21/#26) never sees an authentication exchange.
- `null_integrity` (EIA0 in the NAS security-mode command) never sees an SMC.
- `nas_reject_identity` (keys on the identity-forcing causes #9/#10) correctly ignores cause #7.

This is a genuine negative result (these detectors do not fire on the inactive-SIM reject pattern),
**but** the exact scenarios they guard against do not occur in pre-auth-reject traffic. True
false-positive calibration of these three still requires an active SIM that completes
authentication and the security-mode command (T-OR-061).

Consistent with this, **no authentication or identity-request NAS messages occurred** in the
corpus: the only NAS activity (18 LTE NAS GSMTAP frames) is the attach exchange and the 9 EMM
cause-#7 Attach Rejects. (An earlier word-grep that appeared to find "authentication" and
"Identity Request" references was matching the enabled-analyzer *descriptions* in each ndjson
header, not actual messages -- a reminder that analyzer metadata is not traffic.)

### 3. Signal composition points at the next data source

Of the 82,365 DIAG messages, **8,143 (~9.9%)** become GSMTAP frames that the analyzers consume
(8,116 RRC -- overwhelmingly broadcast SIBs/paging -- 18 NAS, 9 MAC-framed, per the table in
section 1). The other **~90%** are DIAG logs that are not converted to an RRC/NAS information
element: the physical-layer stream the device retains under `capture_profile = "full"` -- ML1
serving/neighbor measurements (0xB17F/0xB180), non-RACH MAC, LL1 timing, and other log codes --
which the pipeline drops as a non-analyzer message. (This is a GSMTAP-vs-not split from `tshark`,
not a per-log-code histogram; a precise ML1/MAC breakdown would need a log-type count, not done
here.) The LTE-MAC RACH timing-advance data that a TA-outlier analyzer (T-OR-117) would consume is
therefore **already present** in these captures; the DIAG-layer MAC decoder exists, and only the
GSMTAP->information-element step is missing (T-OR-124's deferred decode half). If T-OR-117 is built,
this capture set already provides test data for it; T-OR-058 (signal/PCI/TA plumbing) is the
prerequisite.

## Bottom line

No IMSI-catcher signal was found, as expected on an inactive SIM. The detector stack is clean on
82k messages of real broadcast + rejected-attach traffic, the T-OR-124 fix is confirmed in
production, and the untapped ML1/MAC physical-layer stream is the clear next data source for
T-OR-117 / T-OR-058. True-positive and off-by-default-detector calibration remain gated on an active
SIM (T-OR-061).
