# Phase 11: Host data platform & interop (v2.4.0)

Goal: extend the v1.8.0 host pipeline (archive index, batch re-analysis, `orx scrub`) into a
cell-observation platform with ecosystem interop and signed, shareable evidence. All host-side.
Tickets T-OR-141..146 ([ROADMAP.md](../ROADMAP.md)). See
[docs/CELL-DATABASE.md](../docs/CELL-DATABASE.md).

## Sprint 11.1: Interop (v2.4.0, part 1)

- [ ] T-OR-141: opt-in HTTP tap of the raw `/dev/diag` byte stream so a second tool (SCAT/QCSuper)
      can consume DIAG concurrently without the single-consumer `EBUSY` (upstream #984) + a
      live-to-Wireshark path.
- [ ] T-OR-146: finalize SCAT/QCSuper cross-decode interop (extends T-OR-093) -- import their
      GSMTAP/PCAP output and compare message counts with our parser as a regression check.

Acceptance: a concurrent SCAT/QCSuper session captures alongside Rayhunter; cross-decode counts
match within a documented tolerance; a Wireshark live session works.

## Sprint 11.2: Cell-observation platform (v2.4.0, part 2)

- [ ] T-OR-142: long-term cell-observation DB (ECGI/PCI/EARFCN/TAC/RSRP/time/location), the substrate
      for the consistency, RSRP-fingerprint and known-cell features; schema in `docs/CELL-DATABASE.md`.
- [ ] T-OR-143: known-cell cross-check vs OpenCelliD / beaconDB (Mozilla Location Service retired
      2024) -- down-weight well-established cells, surface unknown ones; offline DB import, coverage-gap
      caveats documented.
- [ ] T-OR-144: GPS intake (companion phone / USB-GPS over the headless API, GPSD-style; the RC400L
      has no GPS) + geotagged war-driving map + per-recording metadata (upstream #971/#1047/#1133).
- [ ] T-OR-145: signed / hash-chained reproducible evidence bundles (raw QMDL + derived PCAP +
      analyzer output + config/version), extending the v1.8.0 `orx scrub` (T-OR-091/092).

Acceptance: the DB persists across pulls and powers a "this cell is new here" query; known-cell
cross-check flags an injected unknown cell; evidence bundles verify end-to-end (hash chain + scrub
report proves no raw identifier survives); all identifier-bearing data stays in gitignored `backups/`.

## Verification

- Host gate + markdownlint + orx-cli tests (scrubber property test: no original identifier byte
  pattern survives; DB round-trip; bundle verify). No device writes in this phase.
