# Phase 8: Detection depth I -- reject-cause / bidding-down + structural enablers (v2.1.0)

Goal: the highest-signal, parse-only detection gain (the Marlin reject-cause family) plus the two
structural refactors the later detection work depends on. All receive-only, parse-only; no device
writes. Tickets T-OR-126..129 ([ROADMAP.md](../ROADMAP.md)). Research:
[ref-docs/css-detection-sota-2026-12-06.md](../ref-docs/css-detection-sota-2026-12-06.md),
[ref-docs/rayhunter-upstream-ecosystem-2026-12-06.md](../ref-docs/rayhunter-upstream-ecosystem-2026-12-06.md).

## Sprint 8.1: Structural enablers (v2.1.0, part 1)

- [ ] T-OR-126: refactor the analysis result type so one message can yield >1 event per analyzer
      (upstream #1139). Preserves existing single-event analyzers. Prerequisite for T-OR-139 scoring.
- [ ] T-OR-127: lift the heuristic harness into a single place that accepts non-DIAG inputs
      (Wi-Fi/GPS/timing), mirroring upstream #1185. Keep DIAG dispatch byte-identical.

Acceptance: existing analyzer tests unchanged and green; a new unit test emits two events from one
message; the harness accepts a synthetic non-DIAG event.

## Sprint 8.2: Reject-cause / bidding-down analyzer (v2.1.0, part 2)

- [ ] T-OR-128: new analyzer that **parses and classifies** the full NAS/MM reject-cause catalog
      (Attach/TAU/Service/LAU/RAU/CM-Service/Auth reject, incl. the benign/operational causes
      #8/#11/#13/#15 **and** the attack-indicative ones), with pre- vs post-security gating and forced
      frequency/band downgrade (EARFCN change via `redirectedCarrierInfo`). Per-cause **alert severity**
      is configurable: benign/operational causes default to **non-alerting (info/score-only)**, the
      identity-forcing/downgrade causes **alert**. Extends `nas_reject_identity` + `rat_downgrade`; off
      by default pending calibration (T-OR-157). The 5G-NSA-release signal is **not observable on the
      LTE-only MDM9207** (no EN-DC); the active NSA-release signal is for 5G-capable targets only. SIB2
      `upperLayerIndication` merely advertises 5G availability (not a downgrade event), so it is a
      documented blind spot here, not a detector -- do not implement a 5G-downgrade alert on it.
      **Scope in v2.1.0: LTE (EMM/ESM) reject causes only.** The GMM/MM 2G/3G messages
      (LAU/RAU/CM-Service reject) require legacy decoding, which lands in **T-OR-140 (v2.3.0)** -- the
      2G/3G cause coverage is gated on it, not implemented here.
      **Pre- vs post-security determination uses NAS security-context STATE, not the NAS header
      alone:** the decrypted NAS log may drop the security-header type, and a Service Request can
      **reuse an existing NAS security context** (no new Security Mode Command in this connection), so
      per-connection "did an SMC occur here" is insufficient, but so is "a context exists": a plain,
      unprotected reject can still arrive during a reused context. The verdict must come from
      **per-message integrity evidence for that specific reject**, not merely from context
      establishment. Three states, from the reject's own NAS security-header type (SHT): **protected**
      = SHT indicates integrity protection AND the MAC verifies; **confirmed plain** = SHT present and
      indicates no integrity protection (plaintext/SHT=0); **unknown** = SHT/MAC not observable (the
      decrypted log dropped it, or the capture started mid-connection). An alert fires only on
      **confirmed plain** with an identity-forcing/attack cause; **unknown fails safe (no alert)**, and
      an SMC can fail so context-established never implies protected. Verification vectors: protected
      reject, confirmed-plain reject (fresh and during a reused context), failed-SMC, and a
      mid-connection (unknown) capture.
- [ ] T-OR-129: populate `docs/DETECTION-HEURISTICS.md` (scaffolded in this PR: per-detector
      indicator, DIAG source, FP risk, calibration status, severity) and correct the RC400L-is-not-5G
      claims (upstream #1129).

Acceptance: golden QMDL/synthetic vectors (test PLMN 001/01) for each reject cause; the analyzer
**classifies** all causes but **does not alert** on the benign/operational causes seen on the inactive
SIM (#8/#11/#13/#15) at their default severity, and alerts on the identity-forcing / downgrade causes;
`rayhunter-check` over the existing corpus stays 0-warning with
the detector off and produces only the expected events when forced on.

## Verification

- Host gate (`cargo +1.98.0 fmt --all --check && cargo +1.98.0 clippy --all-targets --locked -- -D warnings && cargo +1.98.0 test --locked`),
  `scripts/apply-patches.sh`, markdownlint.
- Each detector carries committed golden vectors; `rayhunter-check -p <dir> --config <all-on>` over
  `backups/2026-12-06-captures` shows no regression.
- On-device smoke after install: `:8080` up post-reboot, recording, `orx check` clean.
