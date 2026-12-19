# Phase 11: Host data platform & interop (v2.4.0)

Goal: extend the v1.8.0 host pipeline (archive index, batch re-analysis, `orx scrub`) into a
cell-observation platform with ecosystem interop and signed, shareable evidence. Mostly host-side;
the one exception is the raw-diag tap (T-OR-141), which is an on-device daemon change.
Tickets T-OR-141..146 ([ROADMAP.md](../ROADMAP.md)). See
[docs/CELL-DATABASE.md](../docs/CELL-DATABASE.md).

## Sprint 11.1: Interop (v2.4.0, part 1)

- [x] T-OR-141: `[UPSTREAM]`/**device** -- opt-in raw `/dev/diag` fan-out served **by the on-device
      daemon** (the single DIAG consumer) so a second tool (SCAT/QCSuper) can consume concurrently
      without `EBUSY` (upstream #984) + a live-to-Wireshark path. The stream carries **unredacted
      IMSI/IMEI/ICCID/SMS/signaling**, so: **OFF by default**, behind **HTTP auth (T-OR-081)**, served
      by a **dedicated loopback-only TCP listener on its own port -- NOT a route on the main web-UI
      server** (whose `bind_address` is configurable, commonly 192.168.1.1, shared USB+Wi-Fi). The
      dedicated listener binds **`127.0.0.1` only** regardless of the web UI's `bind_address` and is
      reached over USB via `adb forward`; never the shared LAN IP or 0.0.0.0. **Access path:** the
      default USB composition (`f626`, see `docs/DEVICE-PROFILE.md`) and the normal network install
      expose no ADB, so the tap is reachable only after an explicit, reversible switch to an
      ADB-capable composition (backed-up `mode.cfg`, documented restore; the switch drops RNDIS
      tethering while active). In the default composition the tap is unreachable by design and the
      feature is documented as requiring that switch; no other transport (LAN, `:24` shell) is
      added. **Fails closed** (refuses
      to start unless its HTTP-auth credentials are set), uses a **bounded, lossy fan-out buffer** so
      a stalled SCAT/QCSuper reader cannot block the daemon's DIAG capture loop, and enforces a **low
      concurrent-client cap (1-2)**, rejecting further connections. Whatever a client records from
      the tap (SCAT/QCSuper PCAP or QMDL on the host) is **unredacted subscriber PII**, exactly like
      a raw capture: it stays in gitignored storage and is scrubbed before any share. Documented in
      [docs/SECURITY-MODEL.md](../docs/SECURITY-MODEL.md). This is the only device-writing/daemon item
      in the phase.
- [x] T-OR-146: finalize SCAT/QCSuper cross-decode interop (extends T-OR-093) -- import their
      GSMTAP/PCAP output and compare message counts with our parser as a regression check.

Acceptance: a concurrent SCAT/QCSuper session captures alongside Rayhunter; cross-decode counts
match within a documented tolerance; a Wireshark live session works. Both compositions are tested:
in the default composition the tap is unreachable from USB and Wi-Fi and the daemon is otherwise
unaffected; after the documented ADB switch it is reachable through `adb forward` only, and the
restore returns the stock composition. The restore is rehearsed as written in
`docs/BACKUP-AND-RECOVERY.md`, including that the device's BusyBox provides the `od` its byte
comparison uses (fix the doc if it does not). With two tap clients connected under the `full`
capture profile, the daemon's RSS is recorded and stays within the device's memory headroom (the
256-slot shared buffer holds whole DIAG containers).

## Sprint 11.2: Cell-observation platform (v2.4.0, part 2)

- [x] T-OR-142: long-term cell-observation DB (ECGI/PCI/EARFCN/TAC/RSRP/time/location), the substrate
      for the consistency, RSRP-fingerprint and known-cell features; schema in `docs/CELL-DATABASE.md`.
- [x] T-OR-143: known-cell cross-check vs OpenCelliD / beaconDB (Mozilla Location Service retired
      2024) -- down-weight well-established cells, surface unknown ones; offline DB import, coverage-gap
      caveats documented.
- [x] T-OR-144: GPS intake (companion phone / USB-GPS over the headless API, GPSD-style; the RC400L
      has no GPS) + geotagged war-driving map + per-recording metadata (upstream #971/#1047/#1133).
- [x] T-OR-145: signed / hash-chained reproducible evidence bundles, extending the v1.8.0 `orx scrub`
      (T-OR-091/092). **A shareable bundle is SCRUBBED first -- signing is not scrubbing.** The bundle
      contains the **scrubbed** QMDL/PCAP + analyzer output + config/version; the scrub report proves
      no original identifier survives; the hash chain + signature then attest that scrubbed artifact.
      Identifier removal alone is not enough: the bundle carries **approved capture records only**
      (signalling records on an allowlist; user IP traffic, SMS content and other user-plane payloads
      are dropped, not redacted), and the **analyzer output is regenerated from the sanitized
      capture** (or sanitized separately), never copied from a run over the original. A test checks
      every artifact in the bundle for private payloads and identifiers before it is signed.
      Raw (unscrubbed) QMDL stays local/gitignored and is never part of a shared bundle. **Any bundled
      config has secrets removed** (ntfy/webhook tokens, API credentials, Wi-Fi keys) -- a redacted
      config, not the live one.

Acceptance: the DB persists across pulls and powers a "this cell is new here" query; known-cell
cross-check flags an injected unknown cell; evidence bundles verify end-to-end (hash chain + scrub
report proves no raw identifier survives); the cell-observation DB and identifier-bearing working
state live in the gitignored `data/`/`archive/` tree (NOT `backups/`, which holds immutable recovery
images); any bundled config is secret-redacted.

## Notes for v2.4.0

v2.4.0 shipped the host half of this phase while the device was away (owner decision, 2026-12-13).
The release ships the tested v2.3.0 daemon unchanged. Current state lives in
[PROJECT-STATUS.md](../PROJECT-STATUS.md); the spec is [docs/CELL-DATABASE.md](../docs/CELL-DATABASE.md).

- T-OR-141 (the raw-DIAG tap) is a daemon change and moved to v2.4.1, to be tested on the device
  together with T-OR-214.
- T-OR-145 departs from the plan above: the bundle carries **no capture bytes**, not a scrubbed
  QMDL/PCAP. Removing bit-packed identifiers cannot be guaranteed, so instead of a scrub report the
  bundle holds the regenerated report (allowlisted fields), a redacted config and the capture's hash,
  and every file is scanned for identifier, cell-value, coordinate and path patterns before it is
  hashed and signed. T-OR-091 is superseded by this; T-OR-092 is delivered by it.
- T-OR-144 shipped as an offline import (GPX, Google location history) plus GeoJSON maps; the live
  companion endpoint and per-recording metadata are T-OR-215, with the T-OR-142 extras (neighbours,
  RSRQ, band, SIB fingerprint).
- T-OR-146 acceptance: SCAT 2.1.2 matched every LTE RRC and NAS kind exactly on 7 real recordings,
  after mapping SCAT's GSMTAP v3 output; the run exposed T-OR-214 (EARFCNs above 16383 truncated in
  our GSMTAP export). QCSuper 2.1.4 (v2.4.3, T-OR-215, via `scripts/qmdl-to-dlf.py`) matched every
  LTE RRC and NAS kind exactly on 8 recordings.

## Follow-ups

- [x] T-OR-214: write GSMTAP v3 (or otherwise keep the full EARFCN) for cells above EARFCN 16383 in
      pcap exports; daemon rebuild (v2.4.1); export checked on 2026-12-16 against real recordings
      with the release's parser and pcap writer.
- [x] T-OR-215 (v2.4.3; patches 0080/0081, `orx`, scripts): cell-database extras (neighbours,
      RSRQ, broadcast band, SIB2 fingerprint, per-recording metadata), the live GPS intake over
      the hotspot behind a required `[api_auth]` login (owner-approved exception, SECURITY-MODEL)
      with per-recording GPS pulled into the track, the QCSuper interop run (8 recordings, every
      RRC and NAS kind exact), a lock on the `data/` database, streamed capture hashing and
      key-value coordinate detection in bundles, and the PR #87 final-round suggestions (see
      ROADMAP).
- [x] T-OR-216 (v2.4.1, patches 0075/0076): raw-DIAG tap and pcap follow-ups from the final PR #89 review: cap concurrent
      503 responders, decide on TCP half-close, correct the pcap comment-order note, and test
      that the API cannot change `[diag_tap]` (see ROADMAP).
- [x] T-OR-217 (patches 0075/0076; device test with T-OR-141): raw-DIAG tap and pcap leftovers
      from the PR #89 reviews: a pre-authentication limit apart from the streaming slots, a
      RAT-aware wide-ARFCN comment key and a parsing pcap test, slot release on refusal, tap
      shutdown when the DIAG reader exits, `405`/`400` replies, gate ordering in `orx`, the fd guard
      and `\n` splitting in `orbic-ota-block.py`, and mode-file restore edge cases. Stripping local
      references from patches 0075 and 0076 moved to T-OR-166 (see ROADMAP).
- [x] T-OR-218 (patches 0075/0076, `orx`, scripts, docs): PR #90 review leftovers: RFC 9110 token checks
      in `classify`, one shared pre-validation helper for the two `verify` gate paths, and small
      test and doc additions, plus agy round 7 (stop-first `biased` selects in the tap; see ROADMAP).
- [x] T-OR-219 (patch 0076, docs): PR #91 review leftovers: `classify` request-line and
      path-vs-value non-ASCII tests, a stop test for `reply_and_close`, and two BACKUP step 2
      wording fixes (see ROADMAP).
- [x] T-OR-220 (patch 0076, docs): PR #92 review leftovers: a timeout around `reply_and_close` in
      the stop test, a CR-in-method `classify` case, and BACKUP step 2 guidance for a
      `mode_tmp.cfg` without a final newline or with control bytes (see ROADMAP).
- [x] T-OR-221 (docs, v2.4.2): PR #93 review leftovers for the BACKUP step 2 `mode_tmp.cfg` format-string form.
- [x] T-OR-222 (daemon, patch 0078, v2.4.2): `POST /api/config` must not reset omitted fields to their defaults.
- [ ] T-OR-223 (daemon, LOCAL; root cause found 2026-12-18 and fixed in v2.4.4, patch 0082: a warning locked Menu out for the rest of the recording; Menu over a real warning confirmed on the unit 2026-12-18; closes when the long run has seen a real pause of 6 h or more; verification pending): `stock_ui_takeover` menu hand-back and teardown release of the buttons. Mitigated in v2.4.2 (the Orbic
      template defaults to `false`); hardened in v2.4.3 (patch 0079: a liveness watch on the paused
      stock program, a restart instead of a resume after 6 h paused, pause lengths logged).
- [x] T-OR-224 (daemon, patch 0077, v2.4.2): `cell_consistency` SIB2 fingerprint must not include memory addresses.
- [x] T-OR-225 (daemon, patch 0078, v2.4.2): `[webdav]` is config-file-only on the API too, and
      `GET /api/config` no longer returns its password.
- [x] T-OR-226 (daemon, LOCAL, patch 0084, v2.4.5): replay the Menu press to the fresh `qt_daemon` after a long-pause
      restart (T-OR-223), so one press opens the stock menu (PR #97 review; see ROADMAP).
- [x] T-OR-227 (daemon, patches 0079/0080; done in v2.4.4, patches 0082/0083): PR #97 review leftovers: the GPS flush comment and a
      test fixture that can orphan its child on a start-up panic (see ROADMAP).
- [x] T-OR-228 (host, orx and scripts): PR #97 final-round hardening: coordinate nearness from the
      end of the fraction, checked signature bytes passed to `ssh-keygen`, `EINTR` retry, clearer
      size errors, strict `recordings.ndjson`, non-UTF-8 paths, and the `upstream-prep.py` comment
      pattern (see ROADMAP).
- [x] T-OR-229 (daemon, LOCAL): PR #99 leftovers in the display patch: clear the Menu-window flag
      with every cancelled handover, warning tracking that does not rely on a never-reset number,
      a warning arriving during a system poll, and a test-fixture drop guard (see ROADMAP).
- [x] T-OR-230 (daemon, LOCAL, patch 0084, v2.4.5): keep the stock UI's message pipe from filling
      while it is paused, and empty it before a restart, so the screen no longer freezes.
- [x] T-OR-231 (daemon, LOCAL): PR #101 leftovers in the display patch (see ROADMAP).
- [x] T-OR-232 (daemon, patch 0085, v2.4.6): rate an IMEI disclosure by how it was sent, and turn
      `identity_disclosure` on in the Orbic template.
- [x] T-OR-233 (daemon, UPSTREAM, patch 0086, v2.4.7): PR #103 leftovers in `identity_disclosure` (see ROADMAP).
- [x] v2.4.7 polish release: T-OR-075 (keep-screen-on, patch 0088), T-OR-173/174/190/192 (orx install
      keeps config / uninstall by name / check --shell / pull-logs collects the daemon log),
      T-OR-183 (patch 0087, final QMDL size before close), T-OR-228 (host hardening). See ROADMAP.

## Verification

- Host gate + markdownlint + orx-cli tests (scrubber property test: no original identifier byte
  pattern survives; DB round-trip; bundle verify). The only device-side change is the T-OR-141 daemon
  raw-diag tap (off by default, authenticated, on a dedicated loopback-only listener reached via
  `adb forward`); daemon unit tests cover that it is a separate listener from the web UI, refuses to
  serve when disabled or unauthenticated, **refuses to bind any address other than `127.0.0.1`
  even when the web UI's `bind_address` is 192.168.1.1 / 0.0.0.0**, and rejects a connection past
  the concurrent-client cap. On-device smoke after install: the tap is off by default (nothing
  listens on its port), and when enabled it answers only on loopback via `adb forward`.
- Done 2026-12-16 (v2.4.1): the on-device smoke passed on the test unit, with the tap off by default,
  then enabled and reached only through `adb forward` after the mode-9 switch, and the normal USB
  mode restored (see PROJECT-STATUS and `docs/DIAG-TAP.md`).
