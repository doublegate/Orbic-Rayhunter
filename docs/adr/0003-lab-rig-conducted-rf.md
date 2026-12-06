# ADR 0003: the Phase 13 lab validation rig is strictly conducted (non-radiating)

**Status:** accepted (2026-12-06)

## Context

Phase 13 (v2.6.0, T-OR-155..158) calibrates the off-by-default detectors against *known* cell-site
-simulator signals from an SDR base station (srsRAN/OAI/Open5GS) with the Orbic as the UE on a test
SIM. Generating those signals means the base-station SDR transmits downlink and the UE transmits
uplink on cellular bands.

This collides with the project's hard invariant: **never transmit on licensed spectrum; the project
is receive-only.** An over-the-air rig -- even inside a Faraday enclosure -- still radiates on
licensed bands and relies on the shield as the only thing between the test and licensed-spectrum
interference; a cable leaving an imperfect enclosure radiates as an antenna, and "below the
instrument noise floor" is a measurement limit, not a safe emission ceiling. Claiming the invariant is
"unchanged" while permitting an OTA base station is a contradiction.

## Decision

The Phase 13 rig is **strictly conducted and non-radiating**: the base-station SDR and the UE are
coupled over **coaxial cable with fixed attenuators into matched terminations** -- no antennas, no
over-the-air radiation. A conducted closed loop emits nothing into licensed spectrum, so the
receive-only / no-licensed-TX invariant is kept intact rather than carved out.

An **over-the-air** rig (shielded enclosure with radiating elements) is **out of scope** and may be
adopted only under a **future ADR that supersedes this one**, which must state:

- the **regulatory basis** -- an experimental/STA license for the bands used, or an independently
  verified non-radiating shielded enclosure with RF-filtered bulkhead feedthroughs on every cable; and
- a concrete **absolute numeric leakage ceiling** (dBm or dBuV/m at a stated distance), measured with
  a **calibrated** instrument of known antenna/cable gain, verified before each session.

## Consequences

- **Easier/safer:** no licensed-spectrum emission, no license needed, no reliance on shield integrity;
  the project's hard invariant stays literally true. Calibration (T-OR-157) and ML training (T-OR-158)
  proceed on the conducted corpus.
- **Harder/given up:** a conducted path cannot exercise true multi-cell over-the-air propagation,
  antenna/beam effects, or realistic path loss; those remain untested until (and unless) a future ADR
  authorizes an OTA rig. For the detectors in scope (reject-cause, identity-exposure, SIB, paging,
  RACH-TA on a controlled single serving cell) the conducted path is sufficient.
- Test PLMN `001/01` and the test-SIM allowlist remain **identity** controls, not containment; the
  conducted path is the containment.

Supersedes nothing; see [0001](0001-overlay-submodule.md), [0002](0002-gpl-licensing.md).
