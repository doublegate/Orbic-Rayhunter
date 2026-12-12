# Lab validation (shielded CSS calibration rig)

Spec for the Phase 13 shielded lab that produces labeled attack/benign (positive/negative) data to
calibrate the detectors and train the ML layer (T-OR-155..158). Research + safety basis:
[../ref-docs/css-lab-validation-rig-2026-12-06.md](../ref-docs/css-lab-validation-rig-2026-12-06.md)
(with its [2026-12-07 errata](../ref-docs/css-lab-validation-rig-errata-2026-12-07.md)).

## Safety / legal (non-negotiable)

The base-station SDR transmits downlink and the Orbic UE (active test SIM) transmits uplink. The
**RC400L is a sealed hotspot with no external antenna port**, so its internal antenna radiates even in
an otherwise-conducted setup -- a purely conducted rig is not realizable as-is. The invariant is
therefore kept by **physical containment under a measured, calibrated leakage ceiling**, per
[ADR 0003](adr/0003-lab-rig-conducted-rf.md), honoring the standing "shielded box / cabled" allowance.

- **The whole radiating setup goes inside a certified RF-isolation enclosure (resolved in T-OR-155).**
  Both the SDR and the UE radiate, and a teardown "conducted tap" leaves the RC400L **opened** so its
  PCB/PA still radiate -- a bare tap is NOT containment. The enclosure (certified for shielding
  effectiveness **at every band the rig uses** -- the target LTE bands, plus the uplink and downlink
  bands of any optional 2G/3G equipment -- RF-filtered feedthroughs on every cable) houses both. A
  conducted tap is optional and, if used, adds **inline attenuation (30-60 dB) + a DC block** only to
  protect the MDM9207 front-end / SDR LNA; the tapped UE still sits in the enclosure.
- **Regulatory basis + in-situ leakage measurement -- resolved in T-OR-155 (ADR 0003 is `proposed`,
  not accepted).** A *measured* leakage ceiling is an **in-situ** measurement of the assembled
  enclosure (gasket, seams, feedthroughs) at the operating band/power/duty cycle; a datasheet S21 +
  paper link budget does not measure that. Doing it lawfully needs a **documented lawful
  authorization to transmit** (for example an **FCC Part 5 experimental license/STA**) that covers
  **both** the qualification measurement **and** routine lab operation. An **accredited RF test
  facility** may host the measurement, but accreditation is not itself an authorization to transmit;
  the lawful basis is reviewed and documented even there. A bare "closed-system, no-license"
  argument is NOT asserted as sufficient (and NOT an FCC Part 15 safe harbor -- §15.209 does not
  authorize intentional TX on the licensed cellular bands), and a leakage figure below an emission
  limit bounds leakage; it does not authorize transmission. **Ordering:** T-OR-155 first documents
  the authority and a **specialist-approved measurement procedure** (RF/regulatory expertise), then
  performs the initial characterization, and only then, once containment passes, permits routine lab
  operation; containment is reassessed whenever the approved setup changes. The in-situ measurement
  itself necessarily energizes a cellular-band source inside the enclosure; that is the **only**
  cellular-band emission allowed before the ceiling is verified, and only **under that documented
  authorization**, at the lowest level that resolves the ceiling. Outside that authorized
  measurement, never key the cellular rig or drive a signal generator at cellular frequencies into an
  unverified enclosure (an ISM proxy does not bound LTE-band leakage).
- **Every band, not only LTE.** Shielding and a measured ceiling at the LTE bands do not establish
  containment at other frequencies. The optional 2G/3G equipment (T-OR-140) stays **out of scope**
  until the documented authorization and the in-situ containment tests cover that actual equipment
  and the uplink and downlink bands it uses.
- **Per session** (after T-OR-155 establishes the basis) re-verify containment **INTEGRITY only** --
  enclosure sealed, feedthroughs / attenuators / DC-block / terminations intact. A leakage pass
  is a containment check, not TX authorization.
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
| 2G/3G base station (optional, for T-OR-140; out of scope until authorization and containment cover its bands) | YateBTS/OpenBTS, OpenBTS-UMTS |
| Core network | Open5GS |
| SDR | lab SDR (USRP / BladeRF / LimeSDR) coupled into the enclosure |
| UE under test | Orbic RC400L + test SIM, capturing DIAG as labeled QMDL |
| Enclosure + coupling | the whole radiating setup (SDR + opened/tapped UE) inside a certified RF-isolation enclosure at every band the rig uses, per ADR 0003; leakage ceiling established once by an in-situ measurement under a documented lawful authorization such as an FCC Part 5 license/STA (an accredited facility may host it but does not itself authorize TX; a paper link budget does NOT suffice), containment integrity re-verified each session; optional conducted tap adds inline atten + DC block for equipment protection |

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

For every **lab-applicable** off-by-default detector T-OR-157 records a measured **lab true-positive
rate** (NOT a false-positive boundary -- that is not a lab output) and a date in
[DETECTION-HEURISTICS.md](DETECTION-HEURISTICS.md), moving the detector to `lab-TP-only`. The
propagation/RSRP detectors (T-OR-133, and the RF side of T-OR-132/135) are **lab-not-applicable**: a
contained rig cannot produce their trigger, and no independently labeled field true positives exist
(the T-OR-167 soak supplies unlabeled traffic, so a false-positive rate only). They therefore have no
true-positive path in the current plan, never reach `calibrated`, stay off by default, and are used
only as corroborating inputs to the fused score (T-OR-139), as
[DETECTION-HEURISTICS.md](DETECTION-HEURISTICS.md) states.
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
gitignored and is **never committed or shared raw** -- it must be scrubbed (`orx scrub`, T-OR-091, not yet built: deferred to T-OR-145; until it exists nothing raw leaves the lab)
before any export, exactly like field captures. "Test SIM" does not make raw QMDL safe to share. Only
synthetic / public golden vectors (test PLMN 001/01, no real identifiers) are committed.

## Reproducibility

Record the exact base-station/core configs (version-pinned), the SIM allowlist, the SDR gain/freq,
and the vector-generation scripts so a calibration run is reproducible. Configs that contain no
secrets may be committed; anything with keys/IMSIs stays local.
