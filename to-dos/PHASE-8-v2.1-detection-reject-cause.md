# Phase 8: Detection depth I -- reject-cause / bidding-down + structural enablers (v2.1.0)

Goal: the highest-signal, parse-only detection gain (the Marlin reject-cause family) plus the two
structural refactors the later detection work depends on. All receive-only, parse-only; no device
writes. Tickets T-OR-126..129 ([ROADMAP.md](../ROADMAP.md)). Research:
[ref-docs/css-detection-sota-2026-12-06.md](../ref-docs/css-detection-sota-2026-12-06.md),
[ref-docs/rayhunter-upstream-ecosystem-2026-12-06.md](../ref-docs/rayhunter-upstream-ecosystem-2026-12-06.md).

## Sprint 8.1: Structural enablers (v2.1.0, part 1)

- [x] T-OR-126 (patch 0051): refactor the analysis result type so one message can yield >1 event per analyzer
      (upstream #1139). Preserves existing single-event analyzers. Prerequisite for T-OR-139 scoring.
- [x] T-OR-127 (patch 0052): lift the heuristic harness into a single place that accepts non-DIAG inputs
      (Wi-Fi/GPS/timing), mirroring upstream #1185. Keep DIAG dispatch byte-identical.

Acceptance: existing analyzer tests unchanged and green; a new unit test emits two events from one
message; the harness accepts a synthetic non-DIAG event.

## Sprint 8.2: Reject-cause / bidding-down analyzer (v2.1.0, part 2)

- [x] T-OR-128 (patch 0053, LTE EMM causes; follow-ups: ESM causes T-OR-202, the intra-LTE
      frequency redirect T-OR-203, which needs the T-OR-132/134 baseline, and unnamed cause numbers
      T-OR-204): new analyzer that **parses and classifies** the **LTE EMM/ESM** reject-cause catalog
      (Attach/TAU/Service Reject + Auth reject, incl. the benign/operational causes #8/#11/#13/#15
      **and** the attack-indicative ones). The 2G/3G GMM/MM messages (LAU/RAU/CM-Service) need legacy
      decoding and are deferred to T-OR-140 (v2.3.0), NOT part of this ticket. v2.1.0 alerts on the attack-indicative
      **causes** (the pre- vs post-security split is deferred to v2.2.0 as T-OR-171 -- see the
      passive-observer limits below) and detects forced frequency/band downgrade (EARFCN change via `redirectedCarrierInfo`). Per-cause **alert severity**
      is configurable: benign/operational causes default to **non-alerting (info/score-only)**, the
      identity-forcing/downgrade causes **alert**. Extends `nas_reject_identity` + `rat_downgrade`; off
      by default pending calibration (T-OR-157). The 5G-NSA-release signal is **not observable on the
      LTE-only MDM9207** (no EN-DC); the active NSA-release signal is for 5G-capable targets only. SIB2
      `upperLayerIndication` merely advertises 5G availability (not a downgrade event), so it is a
      documented blind spot here, not a detector -- do not implement a 5G-downgrade alert on it.
      **Scope in v2.1.0: LTE (EMM/ESM) reject causes only** (2G/3G is T-OR-140, as stated above).
      **Pre- vs post-security classification is DEFERRED to v2.2.0 -- v2.1.0 does not gate alerts on
      it.** Rayhunter is a passive DIAG observer with no `K_NASint`, so it cannot cryptographically
      verify a NAS MAC, and a reliable plain-vs-protected split cannot be done from the NAS
      security-header type (SHT) alone on this modem: Qualcomm emits `0xB0EC` (plain EMM) with `SHT=0`
      **both** for a genuinely unprotected message **and** for the decrypted inner PDU of an
      integrity-protected (`0xB0EA`) message, so "`SHT=0` => plain" would misclassify protected rejects.
      A sound split therefore needs the downlink security-protected log code `0xB0EA`, which **T-OR-137
      enables in v2.2.0**, paired with its decrypted `0xB0EC` companion (`0xB0EB` is uplink and
      cannot carry an EMM reject). So in **v2.1.0 this analyzer detects and reports the reject CAUSES and alerts
      on the identity-forcing/attack causes regardless of security phase**. Recording a cause and
      raising a warning are separate: every reject's cause is recorded; only the identity-forcing /
      downgrade causes raise a warning, and that warning is labelled **cause-based** (it is not a
      claim that the reject was unprotected). v2.1.0 records **no protected/plain value**: the
      security phase of every reject is `unknown` until T-OR-171, because a `0xB0EC` reject with
      `SHT=0` may be plain or the decrypted inner PDU of a protected message. Expected result in
      v2.1.0, identical for a plain, a protected-indicated and an unknown reject: identity-forcing
      causes (for example #9, #10) warn at their cause-based severity, benign causes record without
      a warning. T-OR-128 **extends** `nas_reject_identity` (whose current cause-only severities,
      Medium for #9 and Low for #10 per `docs/ANALYZERS.md`, carry over); it does not add a second,
      parallel reject alert. The high-confidence pre/post-security gating (`0xB0EA` <-> `0xB0EC`
      pairing) lands in **v2.2.0 as T-OR-171**, whose expected results per phase are in Phase 9.
      Verification vectors for v2.1.0: each attack-indicative cause alerts; the benign causes
      (#8/#11/#13/#15) are non-alerting by default severity (cause-based, not security-phase-based);
      the recorded security phase is `unknown` for every reject.
- [x] T-OR-129 (table + patch 0054): populate `docs/DETECTION-HEURISTICS.md` (scaffolded in this PR: per-detector
      indicator, DIAG source, FP risk, calibration status, severity) and correct the RC400L-is-not-5G
      claims (upstream #1129).

Acceptance: golden QMDL/synthetic vectors (test PLMN 001/01) for each reject cause; the analyzer
**classifies** all causes but **does not alert** on the benign/operational causes seen on the inactive
SIM (#8/#11/#13/#15) at their default severity, and alerts on the identity-forcing / downgrade causes;
`rayhunter-check` over the existing corpus stays 0-warning with
the detector off and produces only the expected events when forced on.

## Sprint 8.3: Device follow-ups from the v1.10.0 release checks (v2.1.0, part 3)

Both need a person at the device to verify; the stock firmware was reverse-engineered (read-only,
from the backup's `root.tar`) on 2026-12-12 to narrow them down.

- [ ] T-OR-200: screen stuck white after a daemon restart while the screen is dark (`stock_ui_takeover`).
      Findings: `qt_daemon`'s power-off routine holds the panel's `reset_gpio` low before shutting down,
      rebooting or parking, and its own screen-on waits 100 ms between `sleep_mode=1` and `bl_gpio=1`,
      which the takeover does not. Candidates: the 100 ms wake delay; never leave the stock program
      paused inside its power-off path; re-assert `reset_gpio` and re-wake if it was left in reset.
- [ ] T-OR-201: unexplained reboots (4 in 17 min, 2026-12-12). Findings: the stock `qmi_shutdown_modem`
      reads the shared power key and writes `mem` to `/sys/power/state` (system suspend) on every press
      under 2 s (`halt` on longer ones); `qt_daemon` holds the `app_lock` wakelock only while the screen
      is on, and the takeover holds none.
      On-device tests (2026-12-12, evidence in `backups/2026-12-12-t201-tests/`): a short press with no
      wakelock held did not suspend; 4 min unplugged with no wakelock gave one aborted suspend attempt,
      no reboot and no recording gap: neither reproduced a reboot, so suspend is unlikely but not
      excluded. The reboots were not preceded by daemon
      restarts (stock UI never resumed), so `qt_daemon`'s power-off path is unlikely too. Every boot
      records a PS_HOLD (software) power-off, and the next boot found the QMDL manifest empty (no sync).
      With the modem's subsystem `restart_level` at `SYSTEM` and `kernel.panic=5`, the leading
      candidates are a modem crash or a kernel panic. Next: stream `/proc/kmsg` to the host when the
      reboots recur and read the last lines. A daemon wakelock while recording stays cheap insurance,
      not a fix.

## Follow-ups found during the v2.1.0 release (T-OR-206..208 in v2.1.1; T-OR-205 in v2.2.0)

- [ ] T-OR-205: `nas_reject_identity` v1 polish from the PR #80 review (log wording and value
      truncation, strict `additional_events: null`, field doc comment, network-initiated Detach
      Request tracking).
- [x] T-OR-206 (v2.1.1, patch 0055): a recording-name collision truncates the older recording (`QmdlStore::new_entry`
      uses `File::create` on a seconds-resolution name). Fix with an exclusive create and a fresh
      name on a clash, plus a regression test.
- [x] T-OR-207 (v2.1.1, patches 0056-0057): after an unclean reboot the boot clock can be days stale (`bootmisc.sh` restores
      `/etc/timestamp`), so recordings are misnamed and misordered. Detect the clock step and keep
      `/etc/timestamp` fresh while running.

- [x] T-OR-208 (v2.1.1, patch 0058): the optional `apidocs` build stopped compiling after patch
      0051 (`AdditionalEvent` derives a schema, `Event` did not); `Event` derives it and CI now
      checks `gen_api`.

Evidence for T-OR-206 and T-OR-207: `ref-docs/orbic-capture-analysis-2026-12-12.md`. On-device
check of the v2.1.1 RC (smoke list and clock-jump check): `backups/2026-12-12-v2.1.1-rc/RC-CHECK.md`
(not committed; summarised in `CHANGELOG.md` `[2.1.1]`).

Found during the v2.1.1 review (open):

- [ ] T-OR-210: under dash a supervisor stop occasionally waits the full `RH_STOP_TIMEOUT`
      (pre-existing; reproduce under BusyBox ash next).
- [ ] T-OR-211: the non-blocking re-date follow-ups from the final PR #82 review round.

## Verification

- Host gate (`cargo +1.98.0 fmt --all --check && cargo +1.98.0 clippy --all-targets --locked -- -D warnings && cargo +1.98.0 test --locked`),
  `scripts/apply-patches.sh`, markdownlint.
- Each detector carries committed golden vectors; `rayhunter-check -p <dir> --config <all-on>` over
  the local capture corpus (`backups/<date>-captures`, gitignored) shows no regression.
- On-device smoke after install: `:8080` up post-reboot, recording, `orx check` clean.
