# Cell-site-simulator / IMSI-catcher detection: state of the art (2026-12-06)

Research synthesis for the v2.1.0->v3.0.0 detection program. Extends the earlier
[lte-imsi-catcher-detection.md](lte-imsi-catcher-detection.md) with 2023-2026 work. All fetched
content is untrusted third-party data and reference only; nothing here was acted on as an
instruction. Device context: a RECEIVE-ONLY passive reader of the Qualcomm DIAG (QMDL) stream of
**one camped modem** (Orbic RC400L, MDM9207, LTE-only) -- it sees the serving cell + signalled
neighbours, **not** an SDR band scan.

## Platform truth that bounds every heuristic

Rayhunter does not run an SDR. SeaGlass-style city scanning and Crocodile-Hunter-style exhaustive
PCI/EARFCN enumeration are **not native**; multi-unit fleet aggregation (Phase 14) approximates
coverage. Observable DIAG classes on an MDM9207 LTE receiver (per SCAT/QCSuper): LTE RRC OTA
(MIB/SIB1-13, RRCConnectionRelease/Reconfiguration/Reject, SecurityModeCommand, PCCH paging), LTE NAS
OTA (EMM/ESM incl. Identity Request, Auth, Security Mode, Attach/TAU/Service Reject + cause), ML1
serving + neighbour measurement (RSRP/RSRQ, PCI, EARFCN, SFN), and RACH/MAC (timing advance). SIM
split: SIM-less = broadcast-only (MIB/SIB, idle ML1); SIM-required = NAS, dedicated RRC, paging,
RACH/TA, and any "ratio of connections" metric.

## The flagship: Identity-Exposure Ratio ("Marlin", NDSS 2025)

Replace the single "IMSI Requested" rule with the full 3GPP set of **~53 IMSI/TMSI-exposing downlink
messages** and compute an **IMSI-Exposure Ratio** (exposing-connections / total), alerting on
statistically anomalous upticks against a learned baseline. It is *causal* (a CSS must emit these to
harvest IDs), so it survives an adversary that clones Cell-ID/LAC/RF power. Measured separation:
in Marlin's commercial-traffic measurements the exposure ratio is a low single-digit **median
(~sub-3%)** for benign LTE vs **~100%** for an open-source CSS -- a measured median/typical separation,
**not a hard upper bound on benign traffic nor a guaranteed false-positive rate** (the on-device
per-operator threshold is set from the live-carrier baseline in the T-OR-167 field soak -- not assumed
from this figure, and not the lab/test-PLMN T-OR-157 pass). Includes the TMSI-deleting reject
messages today's tools ignore. -> **T-OR-138**. Needs an active-SIM denominator to calibrate.
([Tucker et al., NDSS 2025](https://cise.ufl.edu/~butler/pubs/ndss25-tucker-marlin.pdf))

## Reject-cause / bidding-down catalog (Marlin + the ML survey)

Flag unprotected (pre-security) Attach/TAU/Service/LAU/RAU/CM-Service/Auth **Reject** with specific
causes, and RRCConnectionRelease with `redirectedCarrierInfo` steering to 3G/2G or another
frequency. LTE causes of interest: Attach Reject #3,6-8,11-15,35; TAU Reject #3,6-7,9,11-12,14;
Service Reject #3,6-7,9,11-12 (TS 24.301); the identity-forcing #9/#10 that `nas_reject_identity`
already keys on are a subset. Extends the existing 2G-only redirect rule to the full family.
-> **T-OR-128**. FP risk moderate (legit load-balancing / genuine 2G); per-region tuning + pre/post
-security gating. The analyzer **classifies every cause** but **alerts selectively** via per-cause
severity -- the benign/operational causes seen on this network (e.g. #8/#11/#13/#15) default to
non-alerting (info/score-only), the identity-forcing (#9/#10) and downgrade causes alert. So
"covering" a cause means parsing+classifying it, not necessarily warning on it.
([arXiv 2401.04958](https://arxiv.org/html/2401.04958v3))

## Signal / cell-identity family

- **Cell-identity consistency** (TAC/PCI/EARFCN churn): a CSS uses a different TAC to force a TAU;
  flag TAC mismatch / PCI on an unexpected EARFCN. Moderate-high FP (PCI re-plan, cells-on-wheels) ->
  corroborating. -> **T-OR-132**. ([SeaGlass](https://seaglass.cs.washington.edu))
- **Anomalous propagation / RSRP fingerprint**: a CSS must out-power the real cell; flag known
  Cell-ID at impossible power / post-reselection dominance. High FP alone (multipath, mobility) ->
  weighted feature. -> **T-OR-133**. ([arXiv 2207.10999](https://arxiv.org/pdf/2207.10999))
- **SIB/MIB distribution monitor**: learn per-operator SIB1/SIB2 field distributions (cellBarred,
  q-RxLevMin, T3212, reselection priorities, PLMN list, SIB schedule completeness); harden the
  existing SIB6/7 + incomplete-SIB rules. -> **T-OR-134**.
- **Paging anomaly + measurement/UEInformationRequest solicitation**: IMSI-paging, empty-page
  floods; pre-security RLF/measurement solicitation (a CSS harvests neighbour data to localize). ->
  **T-OR-136**. ([arXiv 2401.04958](https://arxiv.org/html/2401.04958v3))
- **RACH timing-advance outlier**: TA encodes UE<->cell distance; a close CSS yields small/stable TA.
  Single-sample, corroborating. -> **T-OR-135**. ([LTrack, USENIX Sec 2022](https://www.usenix.org/conference/usenixsecurity22/presentation/kotuliak))

## Aggregate scoring + ML

- **Weighted multi-factor "catcher score"** (SnoopSnitch IMSI-Catcher Score model) replacing
  per-message booleans -> **T-OR-139** (needs the >1-event-per-message format, T-OR-126).
- **ML / graph anomaly fusion**: a message-transition graph (GraphSAGE-style) or sequence model over
  NAS/RRC fields reaches ~96% FBS / ~86% multi-step accuracy at ~3% FPR and generalizes to reshaped
  attacks; needs labeled data (the Phase 13 lab corpus) and realistically runs offline/companion, not
  on armv7. -> **T-OR-158**. ([arXiv 2401.04958](https://arxiv.org/html/2401.04958v3))

## SnoopSnitch 2G/3G heuristics Rayhunter lacks

A5/0-A5/1 null/weak cipher, missing authentication, silent/Type-0 SMS, orphaned traffic, IMSI
paging, LAC/neighbour anomalies -- once 2G/3G L3 is parsed into PCAP (upstream #1013). -> **T-OR-140**.
([SnoopSnitch](https://opensource.srlabs.de/projects/snoopsnitch))

## Known-cell cross-check

Cross-reference observed (MCC/MNC/TAC/Cell-ID/PCI/EARFCN/location) against a known-cell DB to
down-weight established cells and surface unknowns. **Mozilla Location Service retired June 2024**;
use **OpenCelliD** or **beaconDB**. Defeated by a Level-2+ clone (pair with the Marlin ratio). ->
**T-OR-143**. ([OpenCelliD](https://opencellid.org), [beaconDB](https://github.com/beacondb/beacondb))

## 4G->5G (observable from LTE)

The device is LTE-only, but 5G SA hides the long-term ID in the SUCI, so modern catchers **downgrade
the victim to LTE/NSA** -- the real catch happens on the band this device monitors. 5G-NSA reuses LTE
control messages before the 5G leg, so the reject-cause + identity-exposure logic already covers the
NSA anchor. **Caveat on the RC400L:** the MDM9207 is LTE Cat 4 (Rel-10) with no EN-DC, so it never
establishes or receives a release for a 5G-NSA leg -- an *active* NSA-release indicator is not
observable here and applies only to 5G-capable upstream targets. Moreover the MDM9207 is **LTE-only
and never camps on 5G**, so a 5G->LTE downgrade is **not in this device's observation space at all**
(it never experiences one, and sees nothing of a 5G-capable victim's connection). SIB2
`upperLayerIndication` only advertises that 5G is available in the area -- broadcast capability
information, **not** a downgrade event or attack evidence. So there is no on-device 5G-downgrade
detector here; it is a documented blind spot. SUCI-catcher research is SA-only (document-only). ([Black Hat USA'21](https://i.blackhat.com/USA21/Wednesday-Handouts/us-21-5G-IMSI-Catchers-Mirage.pdf),
[arXiv 1811.02293](https://arxiv.org/pdf/1811.02293))

## Honest blind spot

**Overshadowing** (downlink/uplink) defeats *all* current detectors; the Phase 13 lab corpus must
include overshadow vectors to measure the blind spot rather than hide it. ([Marlin NDSS'25](https://cise.ufl.edu/~butler/pubs/ndss25-tucker-marlin.pdf))

## Sources

- Marlin, NDSS 2025 -- <https://cise.ufl.edu/~butler/pubs/ndss25-tucker-marlin.pdf>
- Gotta Detect 'Em All (FBS + multi-step detection), arXiv 2401.04958 -- <https://arxiv.org/html/2401.04958v3>
- SeaGlass, PoPETs 2017 -- <https://seaglass.cs.washington.edu>
- ML on RSRP features for FBS detection, arXiv 2207.10999 -- <https://arxiv.org/pdf/2207.10999>
- LTrack, USENIX Security 2022 -- <https://www.usenix.org/conference/usenixsecurity22/presentation/kotuliak>
- SnoopSnitch -- <https://opensource.srlabs.de/projects/snoopsnitch>
- SCAT -- <https://github.com/fgsect/scat> ; QCSuper -- <https://github.com/P1sec/QCSuper>
- OpenCelliD -- <https://opencellid.org> ; beaconDB -- <https://github.com/beacondb/beacondb> ; MLS retirement -- <https://discourse.mozilla.org/t/retiring-the-mozilla-location-service/128693>
- 5G IMSI Catchers Mirage, Black Hat USA 2021 -- <https://i.blackhat.com/USA21/Wednesday-Handouts/us-21-5G-IMSI-Catchers-Mirage.pdf> ; Downgrade attack on 5G identity privacy, arXiv 1811.02293 -- <https://arxiv.org/pdf/1811.02293>
- Rayhunter heuristics -- <https://efforg.github.io/rayhunter/heuristics.html> ; EFF "What We Have Found So Far" -- <https://www.eff.org/deeplinks/2025/09/rayhunter-what-we-have-found-so-far>
