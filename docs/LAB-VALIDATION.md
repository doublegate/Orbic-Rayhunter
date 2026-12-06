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
- **Measured leakage ceiling (absolute, not "noise floor").** Set an explicit **absolute** limit --
  a field-strength / received-power threshold at the operating band, at a stated distance, safely below
  the regulatory/interference level -- measured with a **calibrated** spectrum analyzer or SDR with a
  known antenna/cable gain. "Below the instrument's noise floor" is NOT a ceiling: a weak instrument
  hides emissions that still interfere. Verify before each session; no session runs until leakage is
  confirmed below the absolute limit.
- **Test PLMN only -- an identity control, not a containment control.** Configure the lab eNB/core to
  **test PLMN `001/01`** so the signal never advertises a real carrier's identity (important for the
  "Level-2+ cloned" vectors). This does **not** change the frequencies used or prevent interference if
  RF escapes -- physical containment (above) is what prevents that.
- **Test SIMs only.** Base stations accept only our own programmed test SIMs; a stray device cannot
  attach. The Orbic under test carries a test SIM. **The allowlist governs attach, not emission** -- it
  does not stop an outside device from *receiving* a leaked downlink or beginning registration, so it
  is not a containment control. Containment is the coax/feedthrough + the measured leakage ceiling
  above, verified independently (and signed off) before each session.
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
Detectors are promoted to on-by-default only where the measured FP rate justifies it. **Lab TP
calibration is only half of T-OR-061:** it establishes the true-positive side against known attacks;
the real-world **false-positive baseline on live carrier traffic** comes from the active-SIM field
soak (T-OR-167), not the lab. T-OR-157 completes the TP-calibration half and records it; the FP
baseline is tracked separately.

The labeled corpus also trains the offline ML / graph fusion layer (T-OR-158). **Split train vs eval
by capture/session (never by packet or sliding window from the same capture)** -- mixing windows of
one capture across the split inflates accuracy and deflates the FPR. Report accuracy + FPR on a
session-disjoint held-out set.

## Prerequisite: a working benign attach

The RC400L's lab attach is **unverified** (prior notes record a lab attach failure, and the built-in
SIM is inactive). Before any calibration is meaningful, demonstrate a **benign test-SIM attach that
completes authentication + security-mode** on the rig; without a usable benign connection there is no
true-positive path to calibrate. Treat this as the gate for T-OR-156/157.

## Data handling

Raw lab QMDL **does contain the test-SIM's identifiers** (IMSI/IMEI of the test SIM/UE). It stays
gitignored and is **never committed or shared raw** -- it must be scrubbed (`orx scrub`, T-OR-091)
before any export, exactly like field captures. "Test SIM" does not make raw QMDL safe to share. Only
synthetic / public golden vectors (test PLMN 001/01, no real identifiers) are committed.

## Reproducibility

Record the exact base-station/core configs (version-pinned), the SIM allowlist, the SDR gain/freq,
and the vector-generation scripts so a calibration run is reproducible. Configs that contain no
secrets may be committed; anything with keys/IMSIs stays local.
