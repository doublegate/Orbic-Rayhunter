# Shielded CSS lab validation rig (2026-12-06)

Research toward **Phase 13** (T-OR-155..158): a shielded, SIM-gated lab that generates *known*
cell-site-simulator signals to **calibrate the detectors' true-positive rate and false-positive
boundary** and to produce labeled training data for the ML layer. This is NOT an operational CSS.
Untrusted third-party data, reference only.

## Non-negotiable safety / legal frame

- **Strictly CONDUCTED, non-radiating rig (required).** The base-station SDR and the Orbic UE are
  coupled over **coaxial cable with fixed attenuators into matched terminations** -- no antennas, no
  over-the-air radiation. A conducted closed loop does **not emit into licensed spectrum**, so the
  project's "never transmit on licensed spectrum" invariant is **genuinely unchanged** (not carved
  out). This is how the published datasets (Marlin NDSS'25, the FBS/MSAD survey) were built.
- **Any over-the-air variant is OUT OF SCOPE here and requires a dedicated ADR** (regulatory basis --
  e.g. an experimental license, or a verified non-radiating shielded enclosure -- **plus** a concrete
  numeric leakage ceiling in dBm or dBuV/m at a stated distance, measured with a calibrated
  instrument). It is not authorized by this planning doc. See `docs/adr/0003-lab-rig-conducted-rf.md`.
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
- **SDR:** a lab SDR (e.g. USRP/BladeRF/LimeSDR) on the conducted path.
- **Coupling:** coaxial cable + fixed attenuators into matched terminations -- non-radiating. (An OTA
  shielded enclosure is only permissible under the ADR above, with its numeric leakage ceiling.)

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
