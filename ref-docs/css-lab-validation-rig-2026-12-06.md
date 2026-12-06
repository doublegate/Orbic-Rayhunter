# Shielded CSS lab validation rig (2026-12-06)

Research toward **Phase 13** (T-OR-155..158): a shielded, SIM-gated lab that generates *known*
cell-site-simulator signals to **calibrate the detectors' true-positive rate and false-positive
boundary** and to produce labeled training data for the ML layer. This is NOT an operational CSS.
Untrusted third-party data, reference only.

## Non-negotiable safety / legal frame

- **Receive-only into a sealed enclosure.** Everything RF-emitting lives inside a **Faraday
  enclosure or a fully cabled** path; nothing enters or leaves. This is how the published datasets
  (Marlin NDSS'25, the FBS/MSAD survey) were built -- explicitly "to prevent loss of control over
  nearby people."
- **Test SIMs only.** The SDR base stations are configured so **only our own programmed test SIMs
  can attach**; a stray device cannot connect even if it detects the cell. The Orbic runs with a
  **test SIM** inside the box -- this is the `[SIM]` calibration path for every SIM-gated heuristic.
- **No aggressive RF:** no jamming, minimal power, frequency chosen only so the controlled test UE
  camps. Contained within shielding -> no licensed-spectrum emission. Project rule unchanged: never
  transmit on licensed spectrum.

## The rig

- **Base stations:** srsRAN / OpenAirInterface (LTE), optionally YateBTS/OpenBTS (2G) and
  OpenBTS-UMTS (3G) to exercise the 2G/3G heuristics (T-OR-140).
- **Core:** Open5GS (the standard controlled-CSS core).
- **UE:** the Orbic RC400L with a test SIM, capturing DIAG as labeled QMDL.
- **SDR:** a lab SDR (e.g. USRP/BladeRF/LimeSDR) inside the enclosure.
- **Enclosure:** Faraday box or cabled attenuated path; verify leakage is below noise before use.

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

- **T-OR-157:** a stated true-positive rate + false-positive boundary per detector, replacing today's
  FP-side-only validation; promote detectors to on-by-default where the numbers justify it. Realizes
  the long-blocked T-OR-061 (which was gated on an active SIM / real malicious signal).
- **T-OR-158:** labeled data to train the offline ML / graph fusion layer with a reported accuracy +
  FPR on a held-out split.

## Data handling

- Real test-SIM QMDL captured in the lab stays gitignored (`backups/`); only synthetic/public test
  vectors (test PLMN 001/01) are committed as golden vectors. Test-SIM identifiers are never recorded.

## Sources

- Marlin, NDSS 2025 (ethics §IV, controlled-CSS method) -- <https://cise.ufl.edu/~butler/pubs/ndss25-tucker-marlin.pdf>
- Gotta Detect 'Em All (attacker levels, 21 multi-step attacks, POWDER + srsRAN/OAI/Open5GS),
  arXiv 2401.04958 -- <https://arxiv.org/html/2401.04958v3>
- srsRAN -- <https://www.srsran.com> ; OpenAirInterface -- <https://openairinterface.org> ;
  Open5GS -- <https://open5gs.org>
