# Detection heuristics

The project's catalog of cell-site-simulator / IMSI-catcher detection heuristics: what each flags,
the DIAG data it consumes, its false-positive risk, calibration status, and default severity. This
is the docs-as-spec surface for the detector suite; it is updated in the same change as any analyzer.
Research basis: [../ref-docs/css-detection-sota-2026-12-06.md](../ref-docs/css-detection-sota-2026-12-06.md).

## Scope and limits (read first)

Rayhunter reads the Qualcomm DIAG stream of **one camped modem** -- the serving cell + signalled
neighbours, not an SDR band scan. The RC400L is **LTE-only (MDM9207), not 5G** (see
[DEVICE-PROFILE.md](DEVICE-PROFILE.md)). Detectors needing a connection denominator, NAS, paging,
RACH, or true-positive calibration require an **active SIM** (or the Phase 13 lab test SIM); those
are marked `[SIM-cal]`. Every detector's **code default** (the daemon's built-in config) stays
**off until `calibrated`** (lab TP rate via T-OR-157 AND the live-carrier FP baseline via T-OR-167 --
see the three-state model below). **Exception, v1.10.0 (T-OR-180):** the project's Orbic config
template turns seven detectors on (`nas_reject_identity`, `auth_failure`, `null_integrity`,
`rrc_null_integrity`, `imsi_paging`, `rat_downgrade`, `cell_consistency`). They are still
`uncalibrated`. The basis is narrower: 0 warnings across all 25 inactive-SIM recordings, plus the
argument that each fires only on a message that is anomalous in itself. Three of the seven
(`auth_failure`, `null_integrity`, `rrc_null_integrity`) never saw their trigger traffic in those
recordings and have no false-positive evidence at all. [CONFIGURATION.md](CONFIGURATION.md) gives the
per-detector caveats.

## Status legend

- **Shipped**: landed in the patch series (v1.2.x detector suite).
- **Planned vX.Y.0 (T-OR-NNN)**: scheduled; see [../ROADMAP.md](../ROADMAP.md).
- **Calibration** has three states: **`uncalibrated`** (default for a new detector; no measured rates
  yet) -> **`lab-TP-only`** (a lab true-positive rate against the known-attack corpus exists, T-OR-157
  Phase 13, but the live false-positive baseline does not yet) -> **`calibrated`** (also has a
  **live-carrier false-positive baseline** from the active-SIM soak, T-OR-167). "Validated against the
  inactive-SIM corpus" is only a no-false-positive-here spot check, **not** FP calibration. A detector
  becomes on in the daemon's **code default** **only when `calibrated`** -- both the lab TP rate and
  the live FP baseline must justify it; `lab-TP-only` is never sufficient. The TP source is the lab
  corpus only: the lab-not-applicable detectors (T-OR-133, the RF side of T-OR-132/135) have no TP
  source in the current plan (the T-OR-167 soak supplies unlabeled traffic, hence an FP rate but no
  labeled positives), so they cannot leave `uncalibrated` and stay corroborating-only (see
  Calibration below). The v1.10.0 template
  exception above is a deployment choice for this project's units, recorded as such, not a
  calibration claim.

## Catalog

### Shipped (v1.2.x)

The shipped v1.2.x suite -- which analyzers exist, their exact names, and each one's **default
on/off state** -- is specified authoritatively in [ANALYZERS.md](ANALYZERS.md); it is not duplicated
here to avoid drift. In brief: the upstream-inherited detectors (`imsi_requested`, 2G-downgrade,
null-cipher, incomplete-SIB) are **on by default**; the project's added NAS/RRC detectors
(`nas_reject_identity`, `auth_failure`, `null_integrity`/`rrc_null_integrity`, `imsi_paging`,
`rat_downgrade`, `cell_consistency` T-OR-059) are **off in the daemon's code defaults** pending true-positive
calibration (T-OR-061/157), but **on in the project's Orbic template since v1.10.0** (T-OR-180, see
above), and several are `[SIM-cal]` (need an active SIM / lab CSS to calibrate). `identity_exposure` (T-OR-060)
is an **informational per-connection summary**, not an off-by-default alerting detector. See
`ANALYZERS.md` for exact names/defaults and `PROJECT-STATUS.md` for the current landed set; the
calibration catalog (severities, TP/FP) is **pending Phase 13** (T-OR-157).

### Planned v2.1.0-v2.3.0 (detection depth)

| Heuristic | Flags | Source | FP risk | Ticket |
|---|---|---|---|---|
| Reject-cause / bidding-down | **LTE EMM/ESM reject causes only** + forced freq/band downgrade (per-cause severity). 2G/3G GMM/MM causes are **deferred to T-OR-140** (not in v2.1.0); there is **no 5G/NSA-release signal** on this LTE-only device (out of scope, not a detector) | NAS/RRC OTA | med; v2.1.0 alerts on cause only (security phase recorded as `unknown`) -- the pre/post-security split is deferred to v2.2.0 for **EMM rejects only** (needs T-OR-137's downlink 0xB0EA code paired with its decrypted 0xB0EC companion; SHT alone misclassifies, passive observer can't verify the NAS MAC; an unpaired-but-unverifiable reject stays `unknown` with cause-based severity; ESM rejects stay cause-only) | T-OR-128 (cause); T-OR-171 (v2.2.0 pre/post-security split) |
| Cell-identity consistency | ECGI/PCI/EARFCN/TAC churn; TAC-change-while-stationary | RRC/ML1 + GPS | med-high; corroborating | T-OR-132 |
| Anomalous propagation / RSRP | impossible power; post-reselection dominance | ML1 0xB17F/0xB180 | high alone; weighted | T-OR-133 |
| SIB/MIB distribution | per-operator SIB1/SIB2 outliers | RRC OTA | med; needs baseline period | T-OR-134 |
| RACH timing-advance outlier | small/implausible TA to a distant cell | MAC 0xB167/0xB168/0xB062 | high alone; corroborating | T-OR-135 `[SIM-cal]` |
| Paging / measurement solicitation | IMSI-paging, empty-page floods, pre-security RLF/measurement solicitation | RRC OTA | med-high | T-OR-136 `[SIM-cal]` |
| Identity-Exposure Ratio (Marlin) | exposing-connections / total vs learned baseline | NAS/RRC OTA | low once `calibrated` (lab TP T-OR-157 + live FP baseline T-OR-167); the Marlin sub-3% median is a measured typical, not an assumed FP bound | T-OR-138 `[SIM-cal]` |
| Weighted "catcher score" | fuse all per-connection features into one score | derived | model-dependent | T-OR-139 |
| 2G/3G (SnoopSnitch-class) | A5/0-A5/1, missing auth, silent SMS, orphaned traffic, IMSI paging | 2G/3G L3 | med | T-OR-140 `[SIM-cal]` |

### Planned v2.4.0+ (platform-fed) and v2.6.0 (ML)

Known-cell cross-check (T-OR-143, vs OpenCelliD/beaconDB), GPS-tagged consistency (T-OR-144), the ML
/ graph anomaly fusion layer (T-OR-158, offline/companion), and the Wi-Fi OUI corroborator
(T-OR-159). See [CELL-DATABASE.md](CELL-DATABASE.md) and [LAB-VALIDATION.md](LAB-VALIDATION.md).

## Calibration

Per the three-state model above: **lab true-positive rates** are measured in Phase 13 against the
shielded-lab labeled corpus (T-OR-156/157), moving a detector from `uncalibrated` to `lab-TP-only`;
the **false-positive boundary** is NOT a lab output -- it comes from the live-carrier FP baseline in
the T-OR-167 field soak, which moves a detector to `calibrated`. Until `calibrated`, every detector
stays off in the daemon's code defaults (there is no `FP-only` state); the v1.10.0 Orbic template
exception is described under Scope and limits. Propagation/RSRP detectors (T-OR-133, the RF side
of 132/135) cannot be lab-calibrated, and unlabeled live-carrier captures yield only a
false-positive rate, never a true-positive rate; so they have no TP-calibration path in the current
plan and stay **corroborating-only** inside the fused score (T-OR-139), never promoted standalone,
unless a controlled TP method (for example programmable attenuation or channel emulation inside the
enclosure) is added later (see [LAB-VALIDATION.md](LAB-VALIDATION.md)). Overshadowing defeats all current detectors and is tracked as
a known blind spot ([SECURITY-MODEL.md](SECURITY-MODEL.md)).
