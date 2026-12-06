# Lab validation (shielded CSS calibration rig)

Spec for the Phase 13 shielded lab that produces labeled true-positive/false-positive data to
calibrate the detectors and train the ML layer (T-OR-155..158). Research + safety basis:
[../ref-docs/css-lab-validation-rig-2026-12-06.md](../ref-docs/css-lab-validation-rig-2026-12-06.md).

## Safety / legal (non-negotiable)

- **Receive-only into a sealed enclosure.** All RF-emitting equipment is inside a Faraday enclosure
  or on a fully cabled, attenuated path; verify leakage is below noise before each session. Nothing
  reaches licensed spectrum. This is a validation rig, **not** an operational CSS.
- **Test SIMs only.** Base stations accept only our own programmed test SIMs; a stray device cannot
  attach. The Orbic under test carries a test SIM.
- **Minimal power, no jamming.** Frequency/power chosen only so the controlled test UE camps.
- Device rules still apply (verified backup before any device change; `adb -s <serial>`).

## Rig components

| Role | Tool |
|---|---|
| LTE base station | srsRAN or OpenAirInterface |
| 2G/3G base station (optional, for T-OR-140) | YateBTS/OpenBTS, OpenBTS-UMTS |
| Core network | Open5GS |
| SDR | lab SDR (USRP / BladeRF / LimeSDR) inside the enclosure |
| UE under test | Orbic RC400L + test SIM, capturing DIAG as labeled QMDL |
| Enclosure | Faraday box or cabled/attenuated path (leakage-verified) |

## Test corpus (T-OR-156)

- **Attacker levels 0-4**: naive high-power -> fully cloned (Cell-ID/MCC-MNC/TAC/PCI/SFN/TA) ->
  reshaping/out-of-sequence.
- **Multi-step attacks**: DoS, downgrade/bidding-down, battery-drain (IMSI paging), location-leak
  (RLF/measurement solicitation).
- **Identity-exposure vectors** driving the Marlin ratio toward the ~100% signature.
- **Overshadow vectors** to measure the honest blind spot.

Each vector is labeled and mapped to the detector(s) it should trip (see
[DETECTION-HEURISTICS.md](DETECTION-HEURISTICS.md)).

## Calibration output (T-OR-157)

For every off-by-default detector: a measured true-positive rate and false-positive boundary, a
severity, and a calibration date recorded in [DETECTION-HEURISTICS.md](DETECTION-HEURISTICS.md).
Detectors are promoted to on-by-default only where the measured FP rate justifies it. The labeled
corpus also trains the offline ML / graph fusion layer (T-OR-158), reported with accuracy + FPR on a
held-out split.

## Data handling

Real test-SIM QMDL captured in the lab stays gitignored (`backups/`); test-SIM identifiers are never
recorded. Only synthetic / public golden vectors (test PLMN 001/01) are committed.

## Reproducibility

Record the exact base-station/core configs (version-pinned), the SIM allowlist, the SDR gain/freq,
and the vector-generation scripts so a calibration run is reproducible. Configs that contain no
secrets may be committed; anything with keys/IMSIs stays local.
