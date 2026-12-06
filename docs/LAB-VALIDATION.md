# Lab validation (shielded CSS calibration rig)

Spec for the Phase 13 shielded lab that produces labeled true-positive/false-positive data to
calibrate the detectors and train the ML layer (T-OR-155..158). Research + safety basis:
[../ref-docs/css-lab-validation-rig-2026-12-06.md](../ref-docs/css-lab-validation-rig-2026-12-06.md).

## Safety / legal (non-negotiable)

This rig **emits RF** -- the SDR base station transmits downlink and the Orbic UE (active test SIM)
transmits uplink (RACH/NAS). It is **not** "receive-only"; the project's receive-only rule governs
*operational* use, not this lab. The emission must be **fully contained**:

- **Containment, strongest first.** Prefer a **conducted/coaxial path** (SDR <-> UE over cable with
  fixed attenuators, no over-the-air radiation). If an over-the-air Faraday enclosure is used, every
  cable leaving it (USB, power, Ethernet) MUST pass through an **RF-filtered bulkhead feedthrough** --
  an unfiltered cable exiting a Faraday box radiates as an antenna and defeats the shield.
- **Measured leakage ceiling.** Define an explicit leakage threshold (e.g. emission at the operating
  band measured outside the enclosure at the noise floor) and **verify it with a spectrum analyzer /
  SDR before each session**. No session runs until leakage is confirmed below the ceiling.
- **Test PLMN only.** The lab eNB/core is configured to **test PLMN `001/01`** (not any real carrier
  MCC/MNC), especially for "Level-2+ cloned" vectors that otherwise mimic a real carrier's parameters
  and would cause licensed-spectrum interference if they leaked.
- **Test SIMs only.** Base stations accept only our own programmed test SIMs; a stray device cannot
  attach. The Orbic under test carries a test SIM.
- **Minimal power, no jamming.** Lowest power that lets the controlled UE camp; narrow to the band
  under test.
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
