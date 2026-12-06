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
      #8/#11/#13/#15 **and** the attack-indicative ones), with **best-effort** pre- vs post-security
      classification (see the passive-observer limits below -- high-confidence gating is deferred to
      v2.2.0) and forced frequency/band downgrade (EARFCN change via `redirectedCarrierInfo`). Per-cause **alert severity**
      is configurable: benign/operational causes default to **non-alerting (info/score-only)**, the
      identity-forcing/downgrade causes **alert**. Extends `nas_reject_identity` + `rat_downgrade`; off
      by default pending calibration (T-OR-157). The 5G-NSA-release signal is **not observable on the
      LTE-only MDM9207** (no EN-DC); the active NSA-release signal is for 5G-capable targets only. SIB2
      `upperLayerIndication` merely advertises 5G availability (not a downgrade event), so it is a
      documented blind spot here, not a detector -- do not implement a 5G-downgrade alert on it.
      **Scope in v2.1.0: LTE (EMM/ESM) reject causes only.** The GMM/MM 2G/3G messages
      (LAU/RAU/CM-Service reject) require legacy decoding, which lands in **T-OR-140 (v2.3.0)** -- the
      2G/3G cause coverage is gated on it, not implemented here.
      **Pre- vs post-security gating -- what a passive observer can and cannot do.** Rayhunter is a
      passive DIAG observer; it has **no `K_NASint`** and therefore **cannot cryptographically verify a
      NAS MAC** -- "protected" must never be defined as "the MAC verifies". What it can use is the
      reject's **NAS security-header type (SHT)** as logged plus the connection sequence. Classify into
      three states and **fail safe**: **plain** = SHT indicates no integrity protection (plaintext/
      SHT=0); **protected-indicated** = SHT indicates integrity protection (taken at face value, not
      MAC-verified); **unknown** = SHT not observable (the decrypted log dropped it, or the capture
      started mid-connection). An alert fires only on a **plain** reject with an identity-forcing/attack
      cause; **unknown and protected-indicated do not alert**.
      **Confidence + release ordering:** a reliable plain-vs-protected split needs the DIAG
      security-log codes (`0xB0EC` plain vs `0xB0EA`/`0xB0EB` protected), which are enabled by
      **T-OR-137 in v2.2.0 -- after this ticket**. So in **v2.1.0 the security classification is
      best-effort / low-confidence** (SHT-as-logged only, never suppressing a real cause), and the
      **high-confidence gating is deferred to v2.2.0** once those codes are available. Verification
      vectors: plain reject, protected-indicated reject, and a mid-connection (unknown) capture.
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
