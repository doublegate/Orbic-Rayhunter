# Phase 11: Host data platform & interop (v2.4.0)

Goal: extend the v1.8.0 host pipeline (archive index, batch re-analysis, `orx scrub`) into a
cell-observation platform with ecosystem interop and signed, shareable evidence. Mostly host-side;
the one exception is the raw-diag tap (T-OR-141), which is an on-device daemon change.
Tickets T-OR-141..146 ([ROADMAP.md](../ROADMAP.md)). See
[docs/CELL-DATABASE.md](../docs/CELL-DATABASE.md).

## Sprint 11.1: Interop (v2.4.0, part 1)

- [ ] T-OR-141: `[UPSTREAM]`/**device** -- opt-in raw `/dev/diag` fan-out served **by the on-device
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
- [ ] T-OR-146: finalize SCAT/QCSuper cross-decode interop (extends T-OR-093) -- import their
      GSMTAP/PCAP output and compare message counts with our parser as a regression check.

Acceptance: a concurrent SCAT/QCSuper session captures alongside Rayhunter; cross-decode counts
match within a documented tolerance; a Wireshark live session works. Both compositions are tested:
in the default composition the tap is unreachable from USB and Wi-Fi and the daemon is otherwise
unaffected; after the documented ADB switch it is reachable through `adb forward` only, and the
restore returns the stock composition.

## Sprint 11.2: Cell-observation platform (v2.4.0, part 2)

- [ ] T-OR-142: long-term cell-observation DB (ECGI/PCI/EARFCN/TAC/RSRP/time/location), the substrate
      for the consistency, RSRP-fingerprint and known-cell features; schema in `docs/CELL-DATABASE.md`.
- [ ] T-OR-143: known-cell cross-check vs OpenCelliD / beaconDB (Mozilla Location Service retired
      2024) -- down-weight well-established cells, surface unknown ones; offline DB import, coverage-gap
      caveats documented.
- [ ] T-OR-144: GPS intake (companion phone / USB-GPS over the headless API, GPSD-style; the RC400L
      has no GPS) + geotagged war-driving map + per-recording metadata (upstream #971/#1047/#1133).
- [ ] T-OR-145: signed / hash-chained reproducible evidence bundles, extending the v1.8.0 `orx scrub`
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

## Verification

- Host gate + markdownlint + orx-cli tests (scrubber property test: no original identifier byte
  pattern survives; DB round-trip; bundle verify). The only device-side change is the T-OR-141 daemon
  raw-diag tap (off by default, authenticated, on a dedicated loopback-only listener reached via
  `adb forward`); daemon unit tests cover that it is a separate listener from the web UI, refuses to
  serve when disabled or unauthenticated, **refuses to bind any address other than `127.0.0.1`
  even when the web UI's `bind_address` is 192.168.1.1 / 0.0.0.0**, and rejects a connection past
  the concurrent-client cap. On-device smoke after install: the tap is off by default (nothing
  listens on its port), and when enabled it answers only on loopback via `adb forward`.
