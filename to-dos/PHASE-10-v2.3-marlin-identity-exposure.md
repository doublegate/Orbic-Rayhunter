# Phase 10: Marlin Identity-Exposure engine + scoring + 2G/3G (v2.3.0)

Goal: the state-of-the-art flagship detector (Identity-Exposure Ratio, Marlin NDSS'25), a weighted
multi-factor score that supersedes per-message booleans, and 2G/3G coverage. Tickets T-OR-138..140
([ROADMAP.md](../ROADMAP.md)). The ratio's denominator needs an active SIM to calibrate (Phase 13).

## Sprint 10.1: Identity-Exposure ratio + scoring (v2.3.0, part 1)

- [ ] T-OR-138 (fixed-threshold v1 done, patch 0070, `identity_exposure_ratio`; learned baseline open):
      Identity-Exposing-Message ratio engine -- computing exposing-connections / total with
      a learned per-operator baseline; alert on statistically anomalous upticks. The causal SOTA signal
      (Marlin's benign LTE median is low single-digit %, a measured typical not an FP bound; open-source
      CSS ~100%). **Scope to what this device observes:** the full 53-message catalog spans 2G/3G/4G,
      but the RC400L live-decodes **LTE only** -- so v2.3.0 implements the **LTE (EMM/RRC) subset**
      live, and the 2G/3G messages apply only when 2G/3G decoding exists (T-OR-140, conditional) or to
      offline analysis of captures that already contain them.
- [x] T-OR-139 (patch 0071, `catcher_score`; fuses alongside the per-message detectors): weighted
      multi-factor "catcher score" fusing the per-connection features from all
      detectors (reject-cause, cell-identity, RSRP, SIB, paging, identity-exposure) into one score,
      replacing per-message booleans. Needs the >1-event-per-message format (T-OR-126).

Acceptance: ratio + score computed over the stored corpus reproducibly; golden vectors for the **LTE
(EMM/RRC) subset** of the catalog (the 2G/3G message vectors are tied to T-OR-140, Sprint 10.2, not
Sprint 10.1); score weights documented in `docs/DETECTION-HEURISTICS.md`; the engine degrades
gracefully without an active-SIM denominator (reports "insufficient connections to baseline").

## Sprint 10.2: 2G/3G coverage (v2.3.0, part 2)

- [ ] T-OR-140 (PCAP export and the cipher/identity/reject/Type-0 checks done, patches 0072-0073,
      `legacy_rat_l3`; missing auth, orphaned traffic and 2G IMSI paging open): 2G/3G L3 ->
      GSMTAP/PCAP (upstream #1013; stop silently dropping) + SnoopSnitch-class 2G/3G heuristics where observable on this modem: A5/0-A5/1 null/weak cipher, missing
      authentication, silent/Type-0 SMS, orphaned traffic, IMSI paging. Confirm 2G/3G is reachable in
      the device's DIAG stream before committing the heuristics.

Acceptance: 2G/3G frames appear in PCAP; each heuristic has golden vectors; off-by-default pending
calibration; documented. If the device cannot observe 2G/3G, record that and scope to the PCAP
encapsulation only.

## Notes for v2.3.0

These detectors are built to ship off by default and untested on a live network (owner decision,
2026-12-13): the unit's SIM is not activated and its modem is LTE-only. Their thresholds and
weights are in `docs/DETECTION-HEURISTICS.md` and `docs/CONFIGURATION.md`; the current state of
the release is in [PROJECT-STATUS.md](../PROJECT-STATUS.md).

## Review follow-ups (open)

- [ ] T-OR-213: the non-blocking detector suggestions from the PR #85 review (setup retries in the
      ratio, 24.007 header edge cases, a cached observer flag, per-detector catcher-score weights so
      the corroborating Informational detectors count).

## Verification

- Host gate + `apply-patches` + markdownlint. Re-analysis reproducible. On-device smoke.
- Flagged for Phase 13: the ratio denominator and the 2G/3G cipher/auth heuristics are
  true-positive-calibrated only with an active SIM / lab CSS (T-OR-157).
