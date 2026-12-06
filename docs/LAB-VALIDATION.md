# Lab validation (shielded CSS calibration rig)

Spec for the Phase 13 shielded lab that produces labeled true-positive/false-positive data to
calibrate the detectors and train the ML layer (T-OR-155..158). Research + safety basis:
[../ref-docs/css-lab-validation-rig-2026-12-06.md](../ref-docs/css-lab-validation-rig-2026-12-06.md).

## Safety / legal (non-negotiable)

The base-station SDR transmits downlink and the Orbic UE (active test SIM) transmits uplink, so the rig
**must be strictly conducted and non-radiating** -- the project's "never transmit on licensed spectrum"
invariant is kept by emitting nothing OTA, not by carving the rule out.

- **Conducted, non-radiating path (required).** Couple the base-station SDR and the UE over **coaxial
  cable with fixed attenuators into matched terminations** -- no antennas, no over-the-air radiation.
  A conducted closed loop radiates nothing into licensed spectrum, so the receive-only / no-licensed-TX
  invariant genuinely holds.
- **Over-the-air is PROHIBITED by ADR 0003.** [ADR 0003](adr/0003-lab-rig-conducted-rf.md) mandates
  the conducted path and puts any OTA/shielded-enclosure rig out of scope. Adopting OTA would require a
  **future ADR that supersedes 0003**, stating the regulatory basis (experimental license, or a
  verified non-radiating enclosure) **and** a concrete **absolute** numeric leakage ceiling (dBm or
  dBuV/m at a stated distance, measured with a
  calibrated instrument -- never "below the instrument noise floor", which hides interfering
  emissions). This planning doc does not authorize an OTA rig.
- **Test PLMN `001/01` -- an identity control, not a containment control.** Configure the lab eNB/core
  to the reserved test PLMN so the signal never advertises a real carrier's identity. This does not
  change frequencies or prevent interference -- containment (conducted path) does that.
- **Test SIMs only.** Base stations accept only our own programmed test SIMs. The allowlist governs
  attach, not emission; containment is the conducted path, not the allowlist.
- **Minimal power, no jamming.** Lowest level that drives the conducted link.
- Device rules still apply (verified backup before any device change; `adb -s <serial>`).

## Rig components

| Role | Tool |
|---|---|
| LTE base station | srsRAN or OpenAirInterface |
| 2G/3G base station (optional, for T-OR-140) | YateBTS/OpenBTS, OpenBTS-UMTS |
| Core network | Open5GS |
| SDR | lab SDR (USRP / BladeRF / LimeSDR) on the conducted path |
| UE under test | Orbic RC400L + test SIM, capturing DIAG as labeled QMDL |
| Coupling | coaxial cable + fixed attenuators into matched terminations (non-radiating); OTA prohibited by ADR 0003 (needs a future superseding ADR) |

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
Detectors are promoted to on-by-default only once **both** the lab true-positive rate (T-OR-157) AND
the live-carrier false-positive baseline (T-OR-167) justify it -- a measured FP rate alone is not
sufficient, and the lab provides only the TP half. **Lab TP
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
