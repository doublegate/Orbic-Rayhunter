# ADR 0003: the Phase 13 lab rig contains RF under a measured leakage ceiling (the RC400L has no antenna port)

**Status:** accepted (2026-12-06)

## Context

Phase 13 (v2.6.0, T-OR-155..158) calibrates the off-by-default detectors against *known* cell-site
-simulator signals from an SDR base station (srsRAN/OAI/Open5GS) with the Orbic as the UE on a test
SIM. Generating those signals means the base-station SDR transmits downlink and the UE transmits
uplink on cellular bands -- which collides with the project's hard invariant: **never transmit on
licensed spectrum; the project is receive-only in operation.**

A purely **conducted** rig would avoid radiating. But the **RC400L is a sealed hotspot with no exposed
external antenna connector**: you cannot simply cable it into the SDR, and its **internal antenna
radiates uplink** whether or not the base-station side is conducted. So "strictly conducted,
non-radiating" is not physically realizable for this UE as-is, and a rig that assumes it would still
emit on licensed spectrum from the UE's internal antenna.

## Decision

The rig maintains the no-licensed-TX invariant by **physical containment with a measured, calibrated
leakage ceiling**, under a stated regulatory basis -- not by assuming pure conduction. Concretely:

- **The entire radiating setup goes inside a certified RF-isolation enclosure.** Both the base-station
  SDR **and** the UE radiate; and because a teardown "conducted tap" leaves the RC400L **opened** (its
  PCB/PA radiate even with the antenna disconnected), a bare conducted tap does **not** provide
  containment. So the enclosure -- a chamber / shielded box certified for shielding effectiveness **at
  the target LTE bands**, with RF-filtered bulkhead feedthroughs on every cable -- houses the whole
  setup. A conducted tap (internal u.FL to the SDR) is optional and, if used, adds **inline attenuation
  (30-60 dB) + a DC block** purely to protect the MDM9207 front-end / SDR LNA (an equipment measure,
  not a containment measure); the tapped UE still sits inside the enclosure.
- **Exactly one regulatory basis, stated identically in every doc:**
  - (i) **Closed, non-radiating system** -- the certified enclosure's shielding effectiveness at the
    target bands + a **link budget against max SDR/UE TX power** shows the emission is **contained**
    (does not radiate into the environment), so the setup operates as closed RF plumbing rather than an
    over-the-air transmitter. This is a one-time paper/passive characterization done **without emitting
    on cellular bands**. **This is NOT an FCC Part 15 safe harbor** -- §15.209 does not authorize
    intentional transmission on the licensed cellular bands (Parts 22/24/27) or restricted bands
    (§15.205); it only bounds the acceptable *leakage* measurement. **Whether the closed-system basis
    is legally sufficient (vs. still requiring a license) is a regulatory question resolved in T-OR-155
    with the FCC/counsel BEFORE any active RF.** OR
  - (ii) **FCC Part 5 experimental license / STA** for the bands used -- the unambiguous basis, which
    authorizes a radiated cellular-band measurement of the leakage ceiling.
- **Per session** re-verify **containment INTEGRITY** only -- enclosure sealed, feedthroughs /
  attenuators / DC-block / terminations intact, test PLMN `001/01` + test-SIM allowlist set -- **not** a
  per-session radiated cellular emission measurement (which option (i) forbids and option (ii) merely
  permits under the license). Never key the cellular rig, and never drive a signal generator at
  cellular frequencies into an unverified enclosure (an ISM-band proxy does not bound LTE-band leakage,
  shielding being frequency-dependent). The exact enclosure spec, link budget, and (if used) license
  path are resolved in **T-OR-155** before any active RF.
- **No active-SIM lab RF runs until** the chosen coupling is established and its leakage verified below
  the ceiling at operating conditions. This is a gate on T-OR-155/156/157.

## Consequences

- **Honest and realizable:** acknowledges the sealed device's internal antenna instead of assuming it
  away; the invariant is kept by containment + measurement, which is independently checkable.
- **Harder:** requires a certified RF-isolation enclosure around the whole radiating setup (plus,
  optionally, a teardown conducted tap inside it for equipment protection) and a stated regulatory
  basis before any active RF -- a real prerequisite, not a given.
- **Given up:** the earlier "strictly conducted, no measurement needed" framing (it was not realizable
  on this device). An unshielded over-the-air rig with no ceiling remains prohibited.
- Test PLMN `001/01` and the test-SIM allowlist stay **identity** controls; containment + the measured
  ceiling are what keep emissions off licensed spectrum.

Supersedes nothing; see [0001](0001-overlay-submodule.md), [0002](0002-gpl-licensing.md).
