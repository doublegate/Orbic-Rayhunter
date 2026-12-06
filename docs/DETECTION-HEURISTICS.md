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
are marked `[SIM-cal]`. Every detector ships **off by default until calibrated** (T-OR-157) unless
noted; promotion to on-by-default is justified by a measured false-positive rate.

## Status legend

- **Shipped**: landed in the patch series (v1.2.x detector suite).
- **Planned vX.Y.0 (T-OR-NNN)**: scheduled; see [../ROADMAP.md](../ROADMAP.md).
- **Calibration**: `FP-only` (validated against inactive-SIM corpus) or `TP+FP` (lab-calibrated, with
  a stated rate) once Phase 13 completes.

## Catalog

### Shipped (v1.2.x; off by default pending calibration)

| Heuristic | Flags | DIAG source | FP risk | Status |
|---|---|---|---|---|
| `imsi_requested` | Identity Request for IMSI/IMEI in a suspicious sequence | NAS OTA | low-med (home-PLMN filter) | shipped, on |
| `nas_reject_identity` | Attach/TAU Reject with identity-forcing cause #9/#10 (pre-security) | NAS OTA | med (MME restart, GUTI mismatch) | shipped, off; `[SIM-cal]` |
| `auth_failure` | Auth Reject / failure #20/#21/#26 | NAS OTA | med (SQN resync, unprovisioned SIM) | shipped, off; `[SIM-cal]` |
| `null_integrity` / `rrc_null_integrity` | EIA0 in NAS/AS Security Mode | NAS/RRC OTA | med (legit emergency calls) | shipped, off; `[SIM-cal]` |
| `connection_redirect_2g_downgrade`, `lte_sib6_and_7_downgrade` | 2G redirect / SIB6-7 2G-priority | RRC OTA | med (genuine 2G) | shipped, on |
| `null_cipher` / `nas_null_cipher`, `incomplete_sib` | EEA0 / truncated SIB schedule | RRC/NAS OTA | low-med | shipped, on |

### Planned v2.1.0-v2.3.0 (detection depth)

| Heuristic | Flags | Source | FP risk | Ticket |
|---|---|---|---|---|
| Reject-cause / bidding-down | full NAS/MM reject-cause catalog + forced freq/band downgrade + NSA-release | NAS/RRC OTA | med; pre/post-security gated | T-OR-128 |
| Cell-identity consistency | ECGI/PCI/EARFCN/TAC churn; TAC-change-while-stationary | RRC/ML1 + GPS | med-high; corroborating | T-OR-132 |
| Anomalous propagation / RSRP | impossible power; post-reselection dominance | ML1 0xB17F/0xB180 | high alone; weighted | T-OR-133 |
| SIB/MIB distribution | per-operator SIB1/SIB2 outliers | RRC OTA | med; needs baseline period | T-OR-134 |
| RACH timing-advance outlier | small/implausible TA to a distant cell | MAC 0xB167/0xB168/0xB062 | high alone; corroborating | T-OR-135 `[SIM-cal]` |
| Paging / measurement solicitation | IMSI-paging, empty-page floods, pre-security RLF/measurement solicitation | RRC OTA | med-high | T-OR-136 `[SIM-cal]` |
| Identity-Exposure Ratio (Marlin) | exposing-connections / total vs learned baseline | NAS/RRC OTA | low for the ratio | T-OR-138 `[SIM-cal]` |
| Weighted "catcher score" | fuse all per-connection features into one score | derived | model-dependent | T-OR-139 |
| 2G/3G (SnoopSnitch-class) | A5/0-A5/1, missing auth, silent SMS, orphaned traffic, IMSI paging | 2G/3G L3 | med | T-OR-140 `[SIM-cal]` |

### Planned v2.4.0+ (platform-fed) and v2.6.0 (ML)

Known-cell cross-check (T-OR-143, vs OpenCelliD/beaconDB), GPS-tagged consistency (T-OR-144), the ML
/ graph anomaly fusion layer (T-OR-158, offline/companion), and the Wi-Fi OUI corroborator
(T-OR-159). See [CELL-DATABASE.md](CELL-DATABASE.md) and [LAB-VALIDATION.md](LAB-VALIDATION.md).

## Calibration

True-positive rates and false-positive boundaries are set in Phase 13 against the shielded-lab
labeled corpus (T-OR-156/157); until then every new detector is off by default and documented here
as `FP-only`. Overshadowing defeats all current detectors and is tracked as a known blind spot
([SECURITY-MODEL.md](SECURITY-MODEL.md)).
