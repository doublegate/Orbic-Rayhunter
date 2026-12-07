# Phase 13: Lab validation rig + ML + true-positive calibration (v2.6.0)

Goal: the shielded lab rig produces the labeled attack/benign (positive/negative) corpus that unlocks
honest detector claims and the ML fusion layer, and finally calibrates the off-by-default detectors
(realizes T-OR-061). **The RC400L is a sealed hotspot with no external antenna port**, so its internal
antenna radiates even in an otherwise-conducted setup -- a purely conducted rig is not realizable
as-is. Per [ADR 0003](../docs/adr/0003-lab-rig-conducted-rf.md) the invariant is kept by **physical
containment under a calibrated absolute leakage ceiling**: the whole radiating setup (SDR + the
opened/tapped UE, whose PCB/PA radiate) sits inside a **certified RF-isolation enclosure** at every
band the rig uses, resolved in T-OR-155 **before any active RF**. The measured leakage ceiling is an
**in-situ** measurement of the assembled enclosure at operating conditions, done under a
**documented lawful authorization** (for example an FCC Part 5 license/STA) covering the measurement
and routine operation -- an accredited RF test facility may host it, but accreditation does not
authorize transmission -- a datasheet S21 + paper link budget
does NOT suffice, and there is NO Part 15 safe harbor for cellular-band TX (ADR 0003 is `proposed`
until T-OR-155 settles the basis). Once established, **containment integrity is re-verified each session** (not a
radiated measurement). Test PLMN `001/01` + test-SIMs only (identity controls, not containment).
Tickets T-OR-155..159 ([ROADMAP.md](../ROADMAP.md)).
See [docs/LAB-VALIDATION.md](../docs/LAB-VALIDATION.md),
[ref-docs/css-lab-validation-rig-2026-12-06.md](../ref-docs/css-lab-validation-rig-2026-12-06.md).

## Sprint 13.1: Build the rig + corpus (v2.6.0, part 1)

- [ ] T-OR-155: build the rig -- srsRAN / OpenAirInterface (LTE), optionally YateBTS/OpenBTS (2G/3G;
      **out of scope until the documented authorization and the containment tests cover that
      equipment's actual uplink and downlink bands**), Open5GS core. **First document the authority
      and a specialist-approved procedure, then set up containment (ADR 0003):** the whole radiating
      setup (SDR + the opened/tapped UE, whose PCB/PA radiate) inside a **certified RF-isolation
      enclosure** at every band the rig uses -- a conducted tap is optional, inside the enclosure, for
      equipment protection only (not a substitute for it); establish the **calibrated absolute leakage
      ceiling** by an in-situ measurement under that documented authorization (for example an FCC
      Part 5 license/STA; an accredited facility may host it but is not the authorization; a paper
      link budget does NOT suffice; ADR 0003) before any routine lab operation. Base
      stations configured so **only our own programmed test SIMs attach**; minimal power, no jamming.
      Populate `docs/LAB-VALIDATION.md` (setup + safety + ethics + reproducibility).
- [ ] T-OR-156: generate the graded attacker-level (0-4: naive -> fully cloned -> reshaping) +
      multi-step-attack (DoS, downgrade, battery-drain, location-leak) test corpus; map each vector to
      the detector(s) it should trip; capture the Orbic's DIAG as labeled QMDL.

Acceptance: the documented lawful authorization (covering the qualification measurement and routine
operation) and the specialist-approved measurement procedure are recorded **before** the initial
characterization; the whole radiating setup is inside a certified RF-isolation enclosure qualified at
every band the rig uses (conducted tap, if used, is inside it with inline attenuation + DC block) and
the **absolute leakage ceiling is characterized FIRST, before the rig is keyed for any calibration
work** -- an **in-situ** measurement of the assembled enclosure at operating conditions, done under
that authorization (an accredited facility may host it; accreditation is not authorization to
transmit) (a datasheet S21 + paper link budget does NOT suffice; an ISM proxy
does NOT bound LTE-band leakage; Part 15 §15.209 is NOT a safe harbor for cellular-band TX -- ADR 0003,
`proposed`). That measurement is the only cellular-band emission permitted into a not-yet-verified
enclosure, and only under that authorization; **outside it, never drive a signal
generator (or the rig) into an unverified enclosure at cellular frequencies**, not an idle check, not
merely "sealed". Resolved in T-OR-155 before the cellular rig is keyed; a stray device cannot attach
(test-SIM allowlist); the corpus is
labeled and reproducible; an overshadow vector is included to
measure the detectors' honest blind spot.

## Sprint 13.2: Calibration + ML (v2.6.0, part 2)

- [ ] T-OR-157: true-positive calibration of every off-by-default detector against the labeled corpus
      -- completes the **true-positive-calibration half of T-OR-061** against the labeled lab corpus.
      Set severities; state a measured TP rate per detector against known attacks (not a guess). The
      **real-carrier false-positive baseline** that T-OR-061 also needs comes from the active-SIM field
      soak (T-OR-167), NOT the lab -- promote a detector to on-by-default only once BOTH the lab TP
      rate and the field FP baseline justify it. **Scope caveat:** a contained rig has no realistic
      path loss / multipath, so the **propagation/RSRP-dependent detectors (T-OR-133, and the RF side
      of T-OR-132/135) cannot be true-positive-calibrated in the lab**, and unlabeled field captures
      give only a false-positive rate, not a TP rate; mark them lab-not-applicable and keep them
      corroborating-only inside T-OR-139 (never promoted standalone) unless a controlled TP method
      (programmable attenuation / channel emulation inside the enclosure) is added later.
- [ ] T-OR-158: ML / graph anomaly fusion (offline/companion host tool; message-transition graph or
      sequence model over the NAS/RRC features) trained on the lab corpus. **Split train vs eval by
      capture/session (never packets/windows from one capture across the split)**; report accuracy +
      FPR on a session-disjoint held-out set. Not on-device (armv7 single-core); runs in the host
      pipeline (Phase 11).
- [ ] T-OR-159: Wi-Fi OUI heuristic (upstream #1185) if the RC400L exposes `nl80211` scan; match
      BSSIDs against known IMSI-catcher vendor OUIs. Corroborating-only. Verify scan support first.

Acceptance: each **lab-applicable** detector's `docs/DETECTION-HEURISTICS.md` row records the measured
**lab TP rate** + coverage + date and moves to `lab-TP-only`. The propagation/RSRP detectors (T-OR-133,
and the RF side of T-OR-132/135) are **excluded** -- a contained rig cannot produce their trigger, so
they are marked lab-not-applicable and stay corroborating-only (field captures give FP, not TP,
evidence), not part of this acceptance. The ML
layer reports accuracy + FPR on a session-disjoint held-out split. The **false-positive boundary and the on-by-default / `calibrated` decisions are
DEFERRED** -- they need the live-carrier FP baseline from the T-OR-167 soak, which is not part of
Phase 13. Phase 13 does not promote any detector to on-by-default.

## Verification

- Rig is contained per ADR 0003 (whole radiating setup inside a certified RF-isolation enclosure
  qualified at every band used; any conducted tap is inside it) with a calibrated absolute leakage
  ceiling verified before routine lab operation; test-SIM allowlist enforced; the documented lawful
  authorization recorded before the first measurement.
- Calibration reproducible from the committed (synthetic/public-vector) corpus; captured real test-SIM
  QMDL stays gitignored. ML training data provenance documented.
