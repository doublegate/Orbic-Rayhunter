# Lab validation (shielded CSS calibration rig)

Spec for the Phase 13 shielded lab that produces labeled true-positive/false-positive data to
calibrate the detectors and train the ML layer (T-OR-155..158). Research + safety basis:
[../ref-docs/css-lab-validation-rig-2026-12-06.md](../ref-docs/css-lab-validation-rig-2026-12-06.md).

## Safety / legal (non-negotiable)

The base-station SDR transmits downlink and the Orbic UE (active test SIM) transmits uplink. The
**RC400L is a sealed hotspot with no external antenna port**, so its internal antenna radiates even in
an otherwise-conducted setup -- a purely conducted rig is not realizable as-is. The invariant is
therefore kept by **physical containment under a measured, calibrated leakage ceiling**, per
[ADR 0003](adr/0003-lab-rig-conducted-rf.md), honoring the standing "shielded box / cabled" allowance.

- **UE coupling -- resolved in T-OR-155 before any active RF.** Either (a) a **conducted tap** if a
  teardown exposes an internal RF connector (u.FL) that can be cabled with the internal antenna
  disconnected/terminated -- **with mandatory inline RF attenuation (typically 30-60 dB, sized to the
  SDR TX power and the MDM9207 front-end max input) and a DC block** (direct SDR-TX-to-UE-antenna
  coupling can destroy the MDM9207 front-end or the SDR LNA) -- or (b) a **shielded RF-isolation
  enclosure** (anechoic box / TEM cell) housing the UE, with the base-station SDR cabled in. Neither
  is assumed to work until established and measured.
- **Calibrated absolute leakage ceiling, characterized FIRST without emitting on licensed spectrum.**
  Set an **absolute** limit (dBuV/m or dBm at a stated distance -- e.g. bounded by the **FCC Part 15**
  spurious limits outside the enclosure, never "below the instrument noise floor"). Establish that the
  shielding / cable-tap isolation holds the worst-case emission below it **at the session's operating
  band/power/duty cycle** -- but **do not key the cellular rig, and do not drive a signal generator
  into an unverified enclosure at cellular frequencies** (that is itself a licensed-spectrum emission
  if containment fails). Use one of exactly two: (i) a **certified chamber / passive-chain S21** spec
  **covering the target cellular bands** + link budget vs max TX power; or (ii) the measurement
  performed **only after the FCC Part 5 license/STA is in hand**. An ISM-band proxy is **not** an
  acceptable standalone gate (shielding is frequency-dependent/non-monotonic -- an ISM figure does not
  bound LTE-band leakage). Only then is the active cellular rig keyed. A leakage pass is a containment
  check, not TX authorization.
- **Test PLMN `001/01` -- an identity control, not containment.** Configure the lab eNB/core to the
  reserved test PLMN so the signal never advertises a real carrier's identity; this does not change
  frequencies or prevent interference -- containment + the measured ceiling do that.
- **Test SIMs only.** Base stations accept only our own programmed test SIMs; the allowlist governs
  attach, not emission.
- **Minimal power, no jamming.** Lowest level that drives the contained link.
- Device rules still apply (verified backup before any device change; `adb -s <serial>`).

## Rig components

| Role | Tool |
|---|---|
| LTE base station | srsRAN or OpenAirInterface |
| 2G/3G base station (optional, for T-OR-140) | YateBTS/OpenBTS, OpenBTS-UMTS |
| Core network | Open5GS |
| SDR | lab SDR (USRP / BladeRF / LimeSDR) on the conducted path |
| UE under test | Orbic RC400L + test SIM, capturing DIAG as labeled QMDL |
| UE coupling | conducted tap (if a teardown exposes an RF port) or a shielded RF-isolation enclosure, per ADR 0003; a calibrated absolute leakage ceiling is verified each session (the RC400L has no external antenna port) |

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

For every off-by-default detector T-OR-157 records a measured **lab true-positive rate** (NOT a
false-positive boundary -- that is not a lab output) and a date in
[DETECTION-HEURISTICS.md](DETECTION-HEURISTICS.md), moving the detector to `lab-TP-only`.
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
