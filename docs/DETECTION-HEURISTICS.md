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

Per-detector view (T-OR-129). DIAG sources: LTE RRC OTA is log code 0xB0C0 (it also carries
paging and the system information blocks); plain LTE NAS is 0xB0EC/0xB0ED (EMM) and 0xB0E2/0xB0E3
(ESM). "FP spot check" is the false-positive-side evidence from this project's unit (inactive
SIM): the 52 recordings pulled 2026-12-08 (567,729 messages) re-analyzed with every detector on.
It is not calibration (see Calibration below); every row is `uncalibrated`.

| Detector (config key) | Indicator | DIAG source | Severity | FP risk | FP spot check (52 recordings) |
|---|---|---|---|---|---|
| `imsi_requested` | NAS Identity Request for IMSI/IMEI in a suspicious sequence (new cell, request, no authentication, release) | NAS 0xB0EC/0xB0ED + RRC 0xB0C0 | High / Medium per sequence | medium (weak-signal spurious hits reported upstream, #543) | 0 warnings |
| `connection_redirect_2g_downgrade` | RRC Connection Release redirecting to GERAN | RRC 0xB0C0 | High (GERAN), else Informational | low | 0 warnings |
| `lte_sib6_and_7_downgrade` | SIB6/SIB7 giving 3G/2G higher reselection priority than LTE | RRC 0xB0C0 (BCCH) | Low-High per priority gap | medium | 0 warnings |
| `null_cipher` | RRC security mode or reconfiguration selecting EEA0 | RRC 0xB0C0 | High | low (emergency calls) | 0 warnings; no Security Mode traffic on this SIM |
| `nas_null_cipher` | NAS Security Mode Command selecting EEA0 | NAS 0xB0EC | High | low | 0 warnings; no Security Mode traffic |
| `incomplete_sib` | SIB1 scheduling without the full SIB chain | RRC 0xB0C0 (BCCH) | Informational | n/a (never warns) | -- |
| `nas_reject_identity` | EMM cause of every Attach/TAU/Service Reject: #9 identity-forcing, #10 implicit detach, #3/#6/#7/#12/#14/#35 downgrade/denial; other causes recorded (T-OR-052, T-OR-128); an Attach Reject after an attach by IMSI/IMEI with no Security Mode Command since is labelled pre-security (T-OR-171 first step, patch 0062) | NAS 0xB0EC | #9 Medium; #10 and downgrade/denial Low; others Informational; per-cause configurable | medium: cause-based; the security phase is known only for the pre-security Attach Reject label and unknown for other rejects (T-OR-171) | 0 warnings; 37 rejects recorded (#8 x27, #15 x5, #13 x4, #11 x1) |
| `auth_failure` | UE Authentication Failure #20/#21/#26; network Authentication Reject | NAS 0xB0EC/0xB0ED | #20 High, #21 Low, #26 Medium, reject High | low for failures; reject storms on an unprovisioned SIM until T-OR-109 | 0 warnings; **no trigger traffic** (no authentication on this SIM), so no FP evidence |
| `null_integrity` | NAS Security Mode Command selecting EIA0 | NAS 0xB0EC | High | low (emergency attach) | 0 warnings; **no trigger traffic** |
| `rrc_null_integrity` | RRC Security Mode Command or handover reconfiguration selecting EIA0 | RRC 0xB0C0 | High | low (emergency call) | 0 warnings; **no trigger traffic** |
| `identity_disclosure` | UE Identity Response with IMSI/IMEI; Attach Request using the IMSI as its EPS identity | NAS 0xB0ED, 0xB0EC (cipher choice), RRC 0xB0C0 (how an IMEI response was sent) | IMSI response Medium; IMEI response High in the clear or unknown, Medium integrity-only or null cipher (read from the copy), Informational encrypted (patches 0085/0086); a disclosure whose copy never arrives before the recording ends is reported at the end; IMSI attach Low | high on an inactive SIM (it never receives a GUTI); IMSI rules fire when roaming | inactive SIM: 37 Low (every attach). Active SIM: 119 IMEI responses, all encrypted (Informational), and 65 Low and 9 Medium from the IMSI rules, nearly all while roaming. On in the template since v2.4.6 |
| `imsi_paging` | Paging record addressing a UE by IMSI instead of S-TMSI | RRC 0xB0C0 (PCCH) | Medium | low (MME restoration is a benign cause) | 0 warnings over 16,450 paging records in one 34 h recording, all S-TMSI |
| `rat_downgrade` | MobilityFromEUTRACommand to GERAN/UTRA/CDMA2000; SIB8 advert | RRC 0xB0C0 | GERAN High, CDMA2000 Low, UTRA and SIB8 Informational | low in the US | 0 warnings (SIB8 adverts Informational, once per run) |
| `cell_consistency` | Same ECGI advertised with two tracking area codes in one recording; after a 5 min initial-search window, each new cell recorded once (T-OR-132, patch 0063); a SIB2 change without a new `systemInfoValueTag` (T-OR-134, patch 0067; the SIB2 is paired with the SIB1 within 2 s before it, not learned during the initial search, relearned after 3 h) | RRC 0xB0C0 (SIB1 and SIB2) | Low (TAC mismatch; SIB2 change); Informational (new cell) | low-medium (TAC re-homing); through v2.4.1 the SIB2 check had a false positive from a memory address in its fingerprint, which also hid a later real change on that cell (it fires once per cell); fixed in v2.4.2 (T-OR-224, patch 0077) | 57-recording baseline: 0 warnings, 11 new-cell records (reselections, re-scans). One SIB2 alert in the recordings pulled after the December 2026 trip, traced to T-OR-224 |
| `pre_security_ue_info` | RRC UEInformationRequest before the RRC Security Mode Command on a connection set up in the recording (T-OR-136, patch 0064) | RRC 0xB0C0 (DL-CCCH/DL-DCCH) | Medium | low (non-conformant network) | 0 warnings; **no trigger traffic** (the SIM never reaches a secured connection) |
| `propagation_fingerprint` | Serving-cell change to a cell at least 20 dB stronger than the previous serving level (T-OR-133, patch 0066) | ML1 0xB17F | Informational | high alone (moving next to a site) | 0 records over 57 recordings |
| `rach_timing_advance` | A successful random access whose response gives a timing advance of at most 1 (cell within about 160 m) from a serving cell measured at -70 dBm or stronger in the preceding 10 s (T-OR-135, patch 0069) | MAC 0xB062 (Msg2 timing advance), ML1 0xB17F | Informational | high alone (small cells, a site next to the unit) | 0 records over 89 recordings; their 66 RACH attempts had TA 3-67 (about 0.2-5.3 km) or no response |
| `identity_exposure_ratio` | Share of the recording's RRC connections that carried a Marlin-catalog LTE identity-exposing message (Identity Request; network Detach other than IMSI detach; Attach/TAU/Service Reject with a GUTI-deleting cause), >= 50% of the last 10-20 connections (T-OR-138, patch 0070) | RRC 0xB0C0 (Setup, Release), NAS 0xB0EC | Low, once | high on an inactive SIM (every attach refused); untested on a live network | 0 warnings over 89 recordings (none reaches 10 connections) |
| `catcher_score` | Within 10 min, each other detector's most severe event (Low 1, Medium 3, High 9, Informational 0) summed; warns at 4 from >= 2 detectors; Informational corroborators (`rach_timing_advance`, `propagation_fingerprint`) weigh 0 and never reach it (T-OR-139, patch 0071) | other analyzers' events | Medium | inherits the detectors'; untested on a live network | 0 warnings over 89 recordings with every detector on (74 single-detector Low warnings) |
| `legacy_rat_l3` | 2G/3G downlink: Ciphering Mode Command without ciphering, A5/2 or A5/1; MM/GMM Identity Request for IMSI/IMEI/IMEISV; LU Reject #2/3/6/11/12/13/15, GMM Attach/RAU Reject #3/6/7/8/11/12/13/15; Type-0 SMS; a DCCH message longer than one LAPDm frame is checked too, exported as DTAP (T-OR-140, patch 0073) | GSM RR 0x512F, UMTS NAS 0x713A | Medium (A5/0, A5/2); Low (others) | unknown: synthetic vectors only | not observable on the RC400L (LTE-only) |
| `no_nas_messages` | Five minutes of DIAG traffic with no NAS message | all (timer) | Low | high on a missing or inactive SIM | 9 Low, hence off in the template |
| `diagnostic_analyzer` | Identity-exposing message types (Marlin-derived list) | NAS + RRC | Informational | n/a (never warns) | -- |
| identity-exposure summary (`rayhunter-check`) | Per-recording count of identity-exposure events (T-OR-060) | derived | report only | n/a | -- |

### Planned v2.1.0-v2.3.0 (detection depth)

| Heuristic | Flags | Source | FP risk | Ticket |
|---|---|---|---|---|
| Reject-cause / bidding-down -- **LTE EMM cause part landed** (patch 0053, inside `nas_reject_identity`, see the table above); ESM causes and the forced frequency/band redirect are follow-ups | **LTE EMM/ESM reject causes only** + forced freq/band downgrade (per-cause severity). 2G/3G GMM/MM causes are **deferred to T-OR-140** (not in v2.1.0); there is **no 5G/NSA-release signal** on this LTE-only device (out of scope, not a detector) | NAS/RRC OTA | med; v2.1.0 alerts on cause only (security phase recorded as `unknown`) -- the pre/post-security split is deferred to v2.2.0 for **EMM rejects only** (needs T-OR-137's downlink 0xB0EA code paired with its decrypted 0xB0EC companion; SHT alone misclassifies, passive observer can't verify the NAS MAC; an unpaired-but-unverifiable reject stays `unknown` with cause-based severity; ESM rejects stay cause-only) | T-OR-128 (cause); T-OR-171 (v2.2.0 pre/post-security split) |
| Cell-identity consistency | ECGI/PCI/EARFCN/TAC churn; TAC-change-while-stationary | RRC/ML1 + GPS | med-high; corroborating | T-OR-132 |
| Anomalous propagation / RSRP | impossible power; post-reselection dominance | ML1 0xB17F/0xB180 (RSRP/RSRQ/RSSI and the TS 36.133 range checks since T-OR-130). Stationary baseline from the development unit's 52 recordings: serving RSRP -133 to -98.75 dBm (median -107.8), RSRQ median -11.1 dB; neighbours RSRP median -118.9 dBm; 13 serving PCIs on 9 EARFCNs | high alone; weighted | T-OR-133 |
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
