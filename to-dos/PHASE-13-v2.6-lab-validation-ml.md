# Phase 13: Lab validation rig + ML + true-positive calibration (v2.6.0)

Goal: the shielded lab rig produces the labeled true-positive/false-positive corpus that unlocks
honest detector claims and the ML fusion layer, and finally calibrates the off-by-default detectors
(realizes T-OR-061). **The rig EMITS RF (SDR downlink + active-SIM UE uplink) and must be fully
contained -- conducted/coaxial path preferred, else a Faraday box with RF-filtered feedthroughs,
a measured leakage ceiling verified before each session, and test PLMN `001/01` + test-SIMs only.**
It is NOT "receive-only" -- that rule governs operational use, not this contained lab.
Tickets T-OR-155..159 ([ROADMAP.md](../ROADMAP.md)).
See [docs/LAB-VALIDATION.md](../docs/LAB-VALIDATION.md),
[ref-docs/css-lab-validation-rig-2026-12-06.md](../ref-docs/css-lab-validation-rig-2026-12-06.md).

## Sprint 13.1: Build the rig + corpus (v2.6.0, part 1)

- [ ] T-OR-155: build the shielded rig -- srsRAN / OpenAirInterface (LTE), optionally YateBTS/OpenBTS
      (2G/3G), Open5GS core; a Faraday enclosure or fully cabled path; base stations configured so
      **only our own programmed test SIMs attach**; minimal power, no jamming. Author
      `docs/LAB-VALIDATION.md` (setup + safety + ethics + reproducibility).
- [ ] T-OR-156: generate the graded attacker-level (0-4: naive -> fully cloned -> reshaping) +
      multi-step-attack (DoS, downgrade, battery-drain, location-leak) test corpus; map each vector to
      the detector(s) it should trip; capture the Orbic's DIAG as labeled QMDL.

Acceptance: the rig is sealed and verified to emit nothing outside it; a stray device cannot attach
(test-SIM allowlist); the corpus is labeled and reproducible; an overshadow vector is included to
measure the detectors' honest blind spot.

## Sprint 13.2: Calibration + ML (v2.6.0, part 2)

- [ ] T-OR-157: true-positive calibration of every off-by-default detector against the labeled corpus
      -- realizes T-OR-061. Set severities; state a true-positive rate + false-positive boundary per
      detector (not a guess); promote detectors to on-by-default where the measured FP rate justifies it.
- [ ] T-OR-158: ML / graph anomaly fusion (offline/companion host tool; message-transition graph or
      sequence model over the NAS/RRC features) trained on the lab corpus. Not on-device (armv7
      single-core); runs in the host pipeline (Phase 11).
- [ ] T-OR-159: Wi-Fi OUI heuristic (upstream #1185) if the RC400L exposes `nl80211` scan; match
      BSSIDs against known IMSI-catcher vendor OUIs. Corroborating-only. Verify scan support first.

Acceptance: each detector's `docs/DETECTION-HEURISTICS.md` row gains a measured TP rate + FP boundary
and a calibration date; the ML layer reports accuracy + FPR on a held-out split; on-by-default
promotions are justified by the numbers.

## Verification

- Lab emissions contained (shielded/cabled, measured); test-SIM allowlist enforced.
- Calibration reproducible from the committed (synthetic/public-vector) corpus; captured real test-SIM
  QMDL stays gitignored. ML training data provenance documented.
