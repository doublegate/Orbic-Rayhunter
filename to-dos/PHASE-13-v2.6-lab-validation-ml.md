# Phase 13: Lab validation rig + ML + true-positive calibration (v2.6.0)

Goal: the shielded lab rig produces the labeled true-positive/false-positive corpus that unlocks
honest detector claims and the ML fusion layer, and finally calibrates the off-by-default detectors
(realizes T-OR-061). **The rig must be STRICTLY CONDUCTED and non-radiating** -- base-station SDR and
UE coupled over coaxial cable + fixed attenuators into matched terminations, no antennas, no OTA
radiation -- so it emits nothing into licensed spectrum and the "never transmit on licensed spectrum"
invariant genuinely holds. An over-the-air variant is **prohibited by ADR 0003**
([../docs/adr/0003-lab-rig-conducted-rf.md](../docs/adr/0003-lab-rig-conducted-rf.md)); adopting one
would require a **future ADR superseding 0003** (regulatory basis + numeric leakage ceiling). Test
PLMN `001/01` + test-SIMs only.
Tickets T-OR-155..159 ([ROADMAP.md](../ROADMAP.md)).
See [docs/LAB-VALIDATION.md](../docs/LAB-VALIDATION.md),
[ref-docs/css-lab-validation-rig-2026-12-06.md](../ref-docs/css-lab-validation-rig-2026-12-06.md).

## Sprint 13.1: Build the rig + corpus (v2.6.0, part 1)

- [ ] T-OR-155: build the shielded rig -- srsRAN / OpenAirInterface (LTE), optionally YateBTS/OpenBTS
      (2G/3G), Open5GS core; **conducted coaxial path + attenuators into matched terminations
      (non-radiating)**; base stations configured so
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
      -- completes the **true-positive-calibration half of T-OR-061** against the labeled lab corpus.
      Set severities; state a measured TP rate per detector against known attacks (not a guess). The
      **real-carrier false-positive baseline** that T-OR-061 also needs comes from the active-SIM field
      soak (T-OR-167), NOT the lab -- promote a detector to on-by-default only once BOTH the lab TP
      rate and the field FP baseline justify it.
- [ ] T-OR-158: ML / graph anomaly fusion (offline/companion host tool; message-transition graph or
      sequence model over the NAS/RRC features) trained on the lab corpus. **Split train vs eval by
      capture/session (never packets/windows from one capture across the split)**; report accuracy +
      FPR on a session-disjoint held-out set. Not on-device (armv7 single-core); runs in the host
      pipeline (Phase 11).
- [ ] T-OR-159: Wi-Fi OUI heuristic (upstream #1185) if the RC400L exposes `nl80211` scan; match
      BSSIDs against known IMSI-catcher vendor OUIs. Corroborating-only. Verify scan support first.

Acceptance: each detector's `docs/DETECTION-HEURISTICS.md` row gains a measured TP rate + FP boundary
and a calibration date; the ML layer reports accuracy + FPR on a held-out split; on-by-default
promotions are justified by the numbers.

## Verification

- Rig is conducted/non-radiating (no OTA emission); test-SIM allowlist enforced; any OTA variant only
  under a future ADR superseding 0003, with its numeric leakage ceiling.
- Calibration reproducible from the committed (synthetic/public-vector) corpus; captured real test-SIM
  QMDL stays gitignored. ML training data provenance documented.
