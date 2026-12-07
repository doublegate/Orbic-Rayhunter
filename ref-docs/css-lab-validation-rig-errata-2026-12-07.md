# Errata — css-lab-validation-rig-2026-12-06 (2026-12-07)

Dated corrections to [`css-lab-validation-rig-2026-12-06.md`](css-lab-validation-rig-2026-12-06.md),
raised in the PR #63 review and not fixed before that file merged. Per the `ref-docs/` immutability
rule the original is left intact; this supplement supersedes the parts named below. The normative
rules live in [`docs/LAB-VALIDATION.md`](../docs/LAB-VALIDATION.md) and
[ADR 0003](../docs/adr/0003-lab-rig-conducted-rf.md); where this corpus and those disagree, the
spec wins.

## Erratum 1 — leakage-ceiling measurement vs "do not key" (supersedes original lines 19-28)

The original requires the absolute leakage ceiling to be "characterized FIRST without keying the
cellular rig", as an **in-situ** measurement of the assembled enclosure "at operating conditions",
and in the same bullet says "Do not key the cellular rig or drive a signal generator into an
unverified enclosure at cellular frequencies". Read literally the rule cannot be satisfied: an
in-situ measurement at the LTE operating bands **requires** energizing a cellular-band source inside
the not-yet-verified enclosure.

Corrected rule:

- The in-situ leakage measurement is the **only** cellular-band emission allowed into a not-yet-
  verified enclosure, and only **under the FCC Part 5 license/STA or at the accredited RF test
  facility** that T-OR-155 establishes, at the lowest level that resolves the ceiling.
- Outside that authorized measurement, the prohibition stands unchanged: never key the cellular rig
  or drive a signal generator at cellular frequencies into an unverified enclosure. An ISM-band proxy
  still does not bound LTE-band leakage, and §15.209 is still only a numeric bound, not a licensing
  safe harbor.
- "Characterized FIRST" means before the rig is keyed for any calibration work, not "without any
  cellular-band emission at all".

## Erratum 2 — Marlin `<3%` figure (supersedes original lines 62-63)

The original calls the `<3%` IMSI-Exposure Ratio "the benign baseline" and "the clean TP/FP
separation Marlin measured". Both overstate it. The figure is a **median/typical** exposure ratio
from Marlin's commercial-traffic measurements (see
[`css-detection-sota-2026-12-06.md`](css-detection-sota-2026-12-06.md) lines 27-28), not a
false-positive bound for this device or region, and the lab rig produces **true-positive** evidence
only. The false-positive baseline for T-OR-138 comes from the live-carrier T-OR-167 soak, as the
original's own "What it unlocks" section and `docs/DETECTION-HEURISTICS.md` already state.

## Erratum 3 — "passive-chain S21" (clarifies original line 25)

The original's "datasheet S21 + paper link budget" refers to the insertion loss of a passive
conducted chain. For the certified RF-isolation enclosure the relevant datasheet figure is its
**shielding effectiveness (SE)**, and that rating is for the empty enclosure: it does not hold once
USB (ADB/DIAG) and SDR host/power cables cross the bulkhead. Either way the conclusion is unchanged
— no datasheet figure substitutes for the in-situ measurement of the assembled enclosure with its
populated feedthroughs.
