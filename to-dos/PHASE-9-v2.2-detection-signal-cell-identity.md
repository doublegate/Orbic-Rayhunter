# Phase 9: Detection depth II -- signal / cell-identity / measurement (v2.2.0)

Goal: adopt the upstream measurement-parsing branches and build the heuristics they unlock. Realizes
the long-pending follow-ups T-OR-117 (RACH TA) and T-OR-118 (cell consistency), extending the
T-OR-058 measurement plumbing (done) to neighbour cells.
Parse-only; the one device-touching item (T-OR-137) is config-only. Tickets T-OR-130..137 + T-OR-171
([ROADMAP.md](../ROADMAP.md)).

## Sprint 9.1: Capture profiles + measurement / MAC parsing (v2.2.0, part 1)

- [ ] T-OR-137 (`forensic` profile done, patch 0065; on-device confirmation open): detector-targeted DIAG capture profiles (forensic/rach/measurement) enabling
      0xB0C1/0xB0C2/0xB0EA/0xB0EB/0xB061/**0xB062**/0xB167/0xB168, plugging into the existing
      `capture_profile` config + configurable `DiagDevice` log set (T-OR-067, patch 0024). Config-only
      (low-risk). **Gated on the read-only diagchar-contention check T-OR-099 (v1.9.0, Phase 7).**
      **Enabled FIRST in this phase** because Sprint 9.2's heuristics (T-OR-135: 0xB167/0xB168/0xB062)
      and T-OR-171 (0xB0EA, paired with 0xB0EC) consume these codes. T-OR-130 does **not** depend on
      this profile: its ML1 `0xB17F`/`0xB180` are already captured by the default `full` profile and
      dropped only by `signalling` (patch 0024), so T-OR-130 requires `capture_profile = "full"`.
- [x] T-OR-130: adopt/rebase upstream `fix-81-2` -- serving + neighbour RSRP/RSRQ/PCI/EARFCN via ML1
      0xB17F/0xB180, modularizing `lib/diag`. Feeds the `Ml1Measurement`/`report_measurement` trait
      already landed by T-OR-058 (patch 0018, done), extending it to serving + neighbour cells.
      **Done (patches 0059, 0060):** `fix-81-2` was already in upstream (v0.12.0+); RSRQ/RSSI
      and reporting-range checks added (the neighbour and container count bounds shipped earlier
      in patch 0048, T-OR-197), and the latest serving/neighbour cells shown in `/api/system-stats` and the web System Information panel.
- [x] T-OR-131: adopt upstream `fix-457` -- LTE MAC DL/UL parsing into GSMTAP/PCAP (foxhunting data).
      **Done (patch 0061):** transport blocks decoded per SCAT's layouts and exported as framed
      MAC-LTE in `--pcapify` and the daemon's pcap download; the analyzer path is unchanged.

Acceptance: the T-OR-137 capture profiles enable 0xB0C1/0xB0C2/0xB0EA/0xB0EB/0xB061/0xB062/0xB167/
0xB168 on-device (verify packet versions) with **no contention with any stock DIAG client** (per the
read-only T-OR-099 check, v1.9.0) and **measured storage growth** (config-only change);
RSRP/RSRQ/PCI/EARFCN for serving + neighbours surface in the measurement stream and the web
System-Stats panel; MAC frames appear in `--pcapify` output; `rayhunter-check` re-analysis of the
existing corpus is reproducible.

## Sprint 9.2: Signal / cell-identity heuristics (v2.2.0, part 2)

- [ ] T-OR-132: cell-identity consistency monitor (ECGI/PCI/EARFCN/TAC churn; TAC-change-while-
      stationary using GPS when available) -- realizes T-OR-118. Corroborating-weight; per-region tuning.
- [x] T-OR-133 (patch 0066, `propagation_fingerprint`): anomalous-propagation / RSRP fingerprint (impossible power; post-reselection
      dominance). Corroborating-weight only (RF swings from mobility/multipath = high FP alone).
- [ ] T-OR-134 (SIB2-without-value-tag check done, patch 0067; learned distributions open): SIB/MIB distribution monitor -- learn per-operator SIB1/SIB2 field distributions and
      flag outliers; harden the existing SIB6/7 + incomplete-SIB rules.
- [x] T-OR-135 (patch 0069, `rach_timing_advance`, v2.3.0): RACH timing-advance outlier -- realizes
      T-OR-117's TA part (upstream #756). `0xB062` (default profile) already carries the Msg2 timing
      advance; single-sample, corroborating-only, off by default. Calibrated without an active SIM:
      the refused attaches still run random access (66 attempts, TA 3-67, 0 records).
- [ ] T-OR-136 (UEInformationRequest part done, patch 0064; paging rate and LPP open): paging anomaly + pre-security measurement/UEInformationRequest-solicitation flags.

Acceptance: each heuristic ships golden vectors and is off-by-default pending T-OR-157; documented in
`docs/DETECTION-HEURISTICS.md` with its FP risk and the data it consumes; 0 new warnings on the
inactive-SIM corpus.

## Sprint 9.3: Pre/post-security reject gating (v2.2.0, part 3)

- [ ] T-OR-171: **pre- vs post-security reject-cause gating** -- the v2.2.0 completion of T-OR-128
      (deferred from v2.1.0). EMM rejects are network-to-UE, so only the **downlink** security-protected
      code `0xB0EA` (`LOG_LTE_NAS_EMM_SEC_OTA_IN`, enabled by T-OR-137) is relevant; `0xB0EB` is the
      uplink (UE-to-network) direction and cannot carry an EMM reject, so it plays no part here.
      Qualcomm emits `0xB0EC` with `SHT=0` both for a genuinely plain message and for the decrypted
      inner PDU of a protected `0xB0EA` message, and for a ciphered (`SHT=2`) `0xB0EA` the cause is
      readable **only** in that companion `0xB0EC`. So the classification is by **pairing**, not by
      log code alone: a `0xB0EC` reject that is the companion of a `0xB0EA` frame (adjacent in time,
      inner PDU matching) is **protected**; a `0xB0EC` reject with no paired `0xB0EA` **while the
      T-OR-137 profile is active and `0xB0EA` frames are being received** is **plain**; anything
      else (profile off, a missing or ambiguous candidate record, more than one candidate) is
      **unknown** and keeps the v2.1.0 cause-based severity -- an unrelated or missing record must
      never change a reject's alert. The paired `0xB0EC` must never also raise the plain-reject
      alert. **Scope: EMM rejects only.** `0xB0EA`/`0xB0EB` are the EMM security-protected codes;
      ESM rejects (`0xB0E2`, with the protected ESM codes unvalidated on this modem) keep the
      cause-only alerts of T-OR-128 and record phase `unknown`, unless their inputs are separately
      validated under a new ticket. **Prerequisites:** (1) confirm on-device that this modem actually
      emits `0xB0EA` for downlink EMM (packet version included) before the gate depends on it;
      (2) add a `0xB0EA` decoder and deliver the pairing result to the analyzer as per-message
      metadata -- the analysis harness today parses only the plain NAS codes
      (`0xB0E2`/`0xB0E3`/`0xB0EC`/`0xB0ED`), so capturing more packets alone gives the analyzer
      nothing. The pairing rule (window, match key) is confirmed against real T-OR-137 captures
      first. Gate/weight the reject-cause alerts on that classification. Golden vectors from the
      T-OR-137 capture profile.

Acceptance: golden vectors (test PLMN 001/01) show a `0xB0EA` + companion `0xB0EC` reject pair
classified **protected** (one event, no plain-reject alert from the companion), including a ciphered
(`SHT=2`) `0xB0EA` whose cause is read from the companion, and an unpaired `0xB0EC` reject classified
**plain**, with no misclassification from the security-header type alone; a reject with a missing
candidate, an ambiguous candidate (two `0xB0EA` frames in the window) and one captured with the
profile off are each classified **unknown** and keep their cause-based severity; an ESM reject keeps
its cause-only alert with phase `unknown`; the `0xB0EA` decoder and the per-message metadata path are
exercised end to end through `rayhunter-check`; the reject-cause alerts are gated/weighted on that
classification; off-by-default pending T-OR-157; documented in `docs/DETECTION-HEURISTICS.md`.

## Review follow-ups (open)

- [ ] T-OR-212: the non-blocking detector suggestions from the PR #83 review (pending-attach
      clearing, forward clock step and the grace windows, connection reset on re-establishment,
      `forensic` codes on the status screens, MAC/cell code paths).

## Owner requests (v2.2.0)

- [x] T-OR-209 (patch 0068): the web UI header shows the installed version (`vX.Y.Z`) beside the
      logo; `scripts/build.sh` bakes it in, the release process bumps it before the RC build.

## Carried over from Phase 8 (tracked in its plan)

These open tickets are scheduled for v2.2.0 but their detail lives in
[PHASE-8-v2.1-detection-reject-cause.md](PHASE-8-v2.1-detection-reject-cause.md); they are listed here
so they are not missed when v2.2.0 closes.

- [ ] T-OR-200: screen stuck white after a daemon restart while the screen is dark.
- [ ] T-OR-201: unexplained reboots (a modem crash or kernel panic is the lead).
- [ ] T-OR-202: ESM reject causes.
- [ ] T-OR-203: intra-LTE frequency redirect anomaly.
- [ ] T-OR-204: unnamed EMM cause numbers (pycrate-rs).
- [ ] T-OR-205: `nas_reject_identity` v1 polish from the PR #80 review.

## Capture input (2026-12-10)

From `ref-docs/orbic-capture-analysis-2026-12-10.md` (the v1.10.0 install and re-soak
recordings). Each point is also noted on its ROADMAP row.

- [x] Re-check the corpus with the Sprint 9.1 checker: 0 parse errors, 0 skips, 0 malformed MAC
      frames, all ML1 records V5, neighbour reports 1-3 cells.
- [x] T-OR-171: try the sequence rule first (done, patch 0062: by IMSI/IMEI attach only; all 43 corpus rejects labelled pre-security) ("no SMC since the attach this recording saw" =
      pre-security). It covers every corpus reject without `0xB0EA`.
- [ ] T-OR-128/136: add the boot #13/#15/#15 retry burst across TAs as a benign synthetic vector.
- [x] T-OR-132: grace window over the first-attach/cell-search phase (done, patch 0063: 5 min, ECGI key) (minutes); key cells on
      (EARFCN, PCI) or the ECGI (the serving PCI is reused on a second carrier).
- [ ] T-OR-132/134: read `freqBandIndicator-v9e0` / `multiBandInfoList-v9e0` (the band-66 cell
      signals 64).
- [ ] T-OR-137: size profiles across serving-RSRP regimes. In idle, `0xB063` duplicates
      RRC paging and `0xB17F` is 49-58% of bytes.

## Verification

- Host gate + `apply-patches` + markdownlint per release.
- On-device: install, confirm the new codes appear in a short capture, `orx check` clean, re-analysis
  reproducible. True-positive calibration of T-OR-132, T-OR-134..136 and T-OR-171 is deferred to
  Phase 13 (active SIM / lab); T-OR-133 and the RF side of T-OR-132/135 are lab-not-applicable (see
  `to-dos/PHASE-13-v2.6-lab-validation-ml.md`).
