# ADR 0003: the Phase 13 lab rig contains RF; the exact method is resolved in T-OR-155

**Status:** proposed (2026-12-06) -- **not accepted.** The exact containment, in-situ leakage
measurement, and regulatory basis are determined in T-OR-155 with RF/regulatory expertise before any
active RF; this ADR is promoted to `accepted` only then.

## Context

Phase 13 (v2.6.0, T-OR-155..158) calibrates the off-by-default detectors against *known*
cell-site-simulator signals from an SDR base station (srsRAN/OAI/Open5GS) with the Orbic as the UE on
a test SIM. That means the SDR transmits downlink and the UE transmits uplink on cellular bands --
colliding with the project's hard invariant: **never transmit on licensed spectrum; receive-only in
operation.** The **RC400L is a sealed hotspot with no external antenna port**, and opening it for a
conducted tap still leaves its PCB/PA radiating, so "pure conduction" is not realizable.

## Decision (principle; execution detail deferred to T-OR-155)

The no-licensed-TX invariant is preserved by **containing all emission** and operating on a **lawful
basis**:

1. The **entire radiating setup** (SDR + the opened/tapped UE) sits inside a **certified RF-isolation
   enclosure** qualified at **every band the rig uses** (the target LTE bands, plus the uplink and
   downlink bands of any optional 2G/3G equipment, which stays out of scope until authorization and
   containment cover those bands); a conducted tap, if used, is optional equipment protection
   *inside* the enclosure, never a substitute for it.
2. The emission is authorized on a **documented lawful basis** -- for example an **FCC Part 5
   experimental license / STA** -- covering both the qualification measurement and routine lab
   operation, reviewed by an RF/regulatory specialist. An **accredited RF test facility** may host
   the measurement, but accreditation is not an authorization to transmit, and a leakage figure below
   an emission limit bounds leakage without authorizing transmission. A bare "closed-system,
   no-license" argument is **not** asserted here, and FCC Part 15 §15.209 is **not** a safe harbor
   for intentional cellular-band transmission.
3. **Ordering:** documented authority and a specialist-approved procedure come first; then the
   in-situ leakage is verified below an absolute ceiling; routine lab operation stays blocked until
   that containment check passes, and containment is reassessed whenever the approved setup changes.
4. The lab eNB uses **test PLMN 001/01** + a test-SIM allowlist (identity controls, **not**
   containment).

**T-OR-155 resolves the exact enclosure spec, the in-situ measurement method, the numeric ceiling, and
the regulatory basis -- with RF/regulatory expertise -- BEFORE any active RF. No active-SIM lab RF runs
until then.** This ADR deliberately does not prescribe those specifics (they are execution detail that
depends on the chosen hardware and legal path).

## Consequences

- **Honest:** states the safety invariant and the hard prerequisite (certified enclosure + lawful
  basis + verified in-situ leakage) without asserting a specific, possibly-wrong RF/legal method.
- **Harder:** a real prerequisite before any active RF -- a certified enclosure and a documented
  authorization to transmit (an accredited facility can host the measurement but is not that
  authorization), established in T-OR-155.
- **Given up:** the earlier attempts to specify the method in the plan (conducted-only, paper/passive
  S21 sufficiency, Part 15 safe harbor) -- all unsound or premature.

Supersedes nothing; see [0001](0001-overlay-submodule.md), [0002](0002-gpl-licensing.md).
