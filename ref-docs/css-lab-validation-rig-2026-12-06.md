# Shielded CSS lab validation rig (2026-12-06)

Research toward **Phase 13** (T-OR-155..158): a shielded, SIM-gated lab that generates *known*
cell-site-simulator signals to measure the detectors' **lab true-positive rate** and to produce
labeled training data for the ML layer. The lab does **not** produce a false-positive boundary or any
on-by-default decision -- the live-carrier false-positive baseline comes from the T-OR-167 field soak
(see `docs/DETECTION-HEURISTICS.md` for the uncalibrated -> lab-TP-only -> calibrated model). This is
NOT an operational CSS. Untrusted third-party data, reference only.

## Non-negotiable safety / legal frame

- **Contained under a measured leakage ceiling (per ADR 0003).** The **RC400L is a sealed hotspot
  with no external antenna port**, and opening it for a conducted tap still leaves the PCB/PA
  radiating -- so a bare tap is not containment. The **whole radiating setup (SDR + the opened/tapped
  UE) sits inside a certified RF-isolation enclosure** at the target LTE bands
  (`docs/adr/0003-lab-rig-conducted-rf.md`); a conducted tap is optional, inside the enclosure, for
  equipment protection only. Resolved in T-OR-155 before any active RF. This is how the published
  datasets (Marlin NDSS'25, the FBS/MSAD survey) were built.
- **Calibrated absolute leakage ceiling + regulatory basis (required), characterized FIRST without
  keying the cellular rig.** Define an **absolute** ceiling (dBm or dBuV/m at a stated distance --
  referencing the FCC Part 15 §15.209 radiated limits only as the **numeric measurement bound, NOT a
  licensing safe harbor**; never "below the instrument noise floor"). Establish that containment holds
  the worst-case emission below it. The ceiling is an **in-situ** measurement of the assembled
  enclosure (gasket, seams, feedthroughs) at operating conditions, done lawfully under an **FCC Part 5
  license/STA or an accredited RF test facility** -- a datasheet S21 + paper link budget does NOT
  measure in-situ leakage, and there is NO FCC Part 15 safe harbor for cellular-band TX (§15.209 bounds
  only the numeric leakage, not licensing). Do not key the cellular rig or drive a signal generator
  into an unverified enclosure at cellular frequencies; an ISM proxy does not bound LTE-band leakage.
  The exact basis + method are resolved in T-OR-155 (ADR 0003, `proposed`) before any active RF. A
  conducted tap additionally needs **inline RF attenuation (30-60 dB) + a DC block** to protect the
  MDM9207 front-end / SDR LNA. See `docs/adr/0003-lab-rig-conducted-rf.md`.
- **Test PLMN `001/01` only.** The lab eNB/core uses the reserved test PLMN, never a real carrier
  MCC/MNC -- critical for the "Level-2+ cloned" vectors that mimic real carrier parameters.
- **Test SIMs only.** The base stations accept **only our own programmed test SIMs**; a stray device
  cannot connect even if it detects the cell. The Orbic runs a **test SIM** -- the `[SIM]` calibration
  path for every SIM-gated heuristic.
- **No aggressive RF:** no jamming, lowest power that lets the controlled UE camp, narrow to the band
  under test.

## The rig

- **Base stations:** srsRAN / OpenAirInterface (LTE), optionally YateBTS/OpenBTS (2G) and
  OpenBTS-UMTS (3G) to exercise the 2G/3G heuristics (T-OR-140).
- **Core:** Open5GS (the standard controlled-CSS core).
- **UE:** the Orbic RC400L with a test SIM, capturing DIAG as labeled QMDL.
- **SDR:** a lab SDR (e.g. USRP/BladeRF/LimeSDR) feeding the base-station side.
- **Enclosure + coupling:** the whole radiating setup (SDR + the opened/tapped RC400L, whose PCB/PA
  radiate) inside a **certified RF-isolation enclosure** at the target LTE bands (ADR 0003); a
  conducted tap is optional and adds inline atten + DC block for equipment protection only (not
  containment). Leakage ceiling established once by an **in-situ measurement under an FCC Part 5
  license/STA or an accredited RF test facility** (a datasheet S21 + paper link budget does NOT
  suffice; ADR 0003); containment integrity re-verified each session -- a bare tap does not suffice because the
  opened hotspot radiates.

## Test vectors the rig produces (mapped to detectors)

- **Attacker levels 0-4:** naive high-power catcher -> fully **cloned** (Cell-ID/MCC-MNC/TAC/PCI/SFN/
  TA parroted) -> **reshaping / out-of-sequence** adversary. Calibrates how far each heuristic holds
  as the adversary improves (identity-ratio and reject-cause survive cloning; cell-ID/RF do not).
- **~21 multi-step attacks:** DoS, downgrade/bidding-down, battery-drain (IMSI paging), location-leak
  (RLF/measurement solicitation) -> exercise T-OR-128/132/134/136/138.
- **Identity-exposure vectors** driving the IMSI-Exposure Ratio toward the ~100% open-source-CSS
  signature vs the <3% benign baseline -> T-OR-138 (the clean TP/FP separation Marlin measured).
- **Overshadow (downlink/uplink) vectors** -- the stealth technique that defeats *all* current
  detectors -- to measure the detectors' honest blind spot, not hide it.

## What it unlocks

- **T-OR-157:** a stated **lab true-positive rate** per lab-applicable detector (moving it to
  `lab-TP-only`) -- NOT a false-positive boundary, and NOT an on-by-default promotion. The false-positive
  baseline and the default-on decision come from the T-OR-167 live-carrier soak; T-OR-157 completes the
  TP half of the long-blocked T-OR-061.
- **T-OR-158:** labeled data to train the offline ML / graph fusion layer with a reported accuracy +
  FPR on a held-out split.

## Data handling

- Raw lab QMDL **does contain the test SIM/UE identifiers** (IMSI/IMEI of the programmed test SIM); it
  stays gitignored and is **scrubbed before any share**, exactly like field captures -- a test SIM does
  not make raw QMDL safe to distribute. Only synthetic/public vectors (test PLMN 001/01, no real
  identifiers) are committed as golden vectors.

## Sources

- Marlin, NDSS 2025 (ethics §IV, controlled-CSS method) -- <https://cise.ufl.edu/~butler/pubs/ndss25-tucker-marlin.pdf>
- Gotta Detect 'Em All (attacker levels, 21 multi-step attacks, POWDER + srsRAN/OAI/Open5GS),
  arXiv 2401.04958 -- <https://arxiv.org/html/2401.04958v3>
- srsRAN -- <https://www.srsran.com> ; OpenAirInterface -- <https://openairinterface.org> ;
  Open5GS -- <https://open5gs.org>
