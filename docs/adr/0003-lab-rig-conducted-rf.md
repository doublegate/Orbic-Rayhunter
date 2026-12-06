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

- **UE coupling (resolve in T-OR-155 before any active RF):** either
  - (a) a **conducted** tap, *if* a teardown establishes an internal RF connector (e.g. u.FL) that can
    be cabled to the SDR with the internal antenna disconnected/terminated. Cabling alone does **not**
    prove containment -- cables and connectors radiate -- so a conducted tap is only accepted once it
    passes the same measured leakage ceiling below; or
  - (b) a **shielded RF-isolation enclosure** (anechoic box / TEM cell) housing the UE, with the
    base-station SDR coupled by cable into the enclosure. This matches the user's standing allowance
    of a "shielded box / cabled setup".
- **In both cases:** a **calibrated absolute leakage ceiling** (a field-strength / spurious-emission
  limit in dBuV/m or dBm at a stated distance -- e.g. bounded by the **FCC Part 15 spurious-emission
  limits** for the environment outside the enclosure -- never "below the instrument noise floor"). The
  lab eNB uses **test PLMN 001/01** and a test-SIM allowlist (identity controls, not containment). A
  leakage pass is a **containment check, not legal authorization to transmit**: a separate **regulatory
  basis** is stated and required (an **FCC Part 5 experimental/STA license** for the bands used, or an
  independently certified non-radiating enclosure).
- **Characterize containment FIRST, without keying the cellular rig.** Do NOT transmit on cellular
  bands to find out whether the rig leaks. Measure the enclosure's shielding effectiveness / the
  cable-tap isolation at the operating bands with a **calibrated signal generator + spectrum analyzer
  (or VNA)**, or use a **manufacturer-certified chamber spec plus a link-budget bound against the max
  SDR/UE TX power**, to establish that the attenuation holds the worst-case emission below the ceiling
  at the session's band/power/duty-cycle. Only once that instrument-based bound is established is the
  active cellular base station / UE keyed.
- **No active-SIM lab RF runs until** the chosen coupling is established and its leakage verified below
  the ceiling at operating conditions. This is a gate on T-OR-155/156/157.

## Consequences

- **Honest and realizable:** acknowledges the sealed device's internal antenna instead of assuming it
  away; the invariant is kept by containment + measurement, which is independently checkable.
- **Harder:** requires either a teardown + antenna-port work or a shielded enclosure + a calibrated
  measurement setup and a regulatory basis before any active RF -- a real prerequisite, not a given.
- **Given up:** the earlier "strictly conducted, no measurement needed" framing (it was not realizable
  on this device). An unshielded over-the-air rig with no ceiling remains prohibited.
- Test PLMN `001/01` and the test-SIM allowlist stay **identity** controls; containment + the measured
  ceiling are what keep emissions off licensed spectrum.

Supersedes nothing; see [0001](0001-overlay-submodule.md), [0002](0002-gpl-licensing.md).
