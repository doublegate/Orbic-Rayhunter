# Cell-observation database (host)

Spec for the host-side long-term cell-observation database and known-cell cross-check that power the
spatiotemporal heuristics. Host-only (no device writes); part of the v2.4.0 host platform
(T-OR-142/143/144), building on the v1.8.0 pipeline. Research:
[../ref-docs/css-detection-sota-2026-12-06.md](../ref-docs/css-detection-sota-2026-12-06.md).

## Purpose

A single receive-only modem sees only cells it camps/reselects onto plus signalled neighbours. The
DB turns those single-point observations into **spatiotemporal** evidence ("this PCI/EARFCN never
appeared at this location before", "this TAC changed while stationary"), which is what lifts the
cell-identity (T-OR-132), RSRP-fingerprint (T-OR-133) and known-cell (T-OR-143) heuristics above
single-sample noise. Fleet aggregation (T-OR-160) merges several units' DBs for coverage.

## Schema (initial)

One observation row per decoded serving/neighbour cell sighting:

- `ts` (UTC), `recording_id`
- `ecgi` (MCC/MNC + 28-bit E-UTRAN Cell Identity -- **TAC is NOT part of ECGI**), `tac` (separate
  column, so a TAC change on the same ECGI is detectable, not a new cell), `pci`, `earfcn`, `band`
- `rsrp`, `rsrq`, `is_serving` (serving vs neighbour)
- `lat`/`lon`/`gps_source`/`accuracy` (nullable; from T-OR-144 companion GPS)
- `sib_fingerprint` (hash of the broadcast-param set used by T-OR-134)

Derived views: per-cell first/last-seen + location cluster; per-location expected cell set;
new-cell-here query; TAC-change-while-stationary query.

Storage: a local embedded store in a **dedicated gitignored `data/` (or `archive/`) tree -- NOT
`backups/`**, which holds immutable device-recovery images; mixing mutable working state with recovery
backups risks accidental pruning or verification conflicts. The `/data/` and `/archive/` trees are in
`.gitignore` (as are `*.sqlite`, `*.sqlite3` and `*.gpx` anywhere), so identifier-bearing rows are
never committed. The v1.8.0 archive index extends into this store. A scrubbed (T-OR-091) export is
what leaves the host. The GPS-intake (T-OR-144) and fleet-aggregation (T-OR-160) endpoints are authenticated,
loopback-bound by default, and validate input at the boundary (see
[SECURITY-MODEL.md](SECURITY-MODEL.md)).

## Known-cell cross-check (T-OR-143)

Import an offline cell database and down-weight well-established cells / surface unknowns:

- **Sources:** OpenCelliD (<https://opencellid.org>) and the community beaconDB
  (<https://github.com/beacondb/beacondb>). **Mozilla Location Service retired June 2024** -- do not
  use it.
- **Caveat:** coverage gaps create false "unknowns" (especially outside US/EU), and a Level-2+ clone
  that parrots a real Cell-ID defeats the check -- so it is a corroborating signal, paired with the
  Marlin ratio (T-OR-138), never standalone.

## GPS intake (T-OR-144)

The RC400L has no GPS. Location comes from a companion phone / USB-GPS over the headless API
(GPSD-style, as Crocodile Hunter did); every observation is geotagged when a fix is available, and
per-recording metadata (device, firmware, config/version) is persisted (upstream #1133). Geotagged
observations enable the war-driving map and the stationary-vs-moving discriminator.

## Privacy

GPS tracks and cell identifiers are sensitive. The DB stays local/gitignored. Two distinct egress
paths, not to be conflated:

- **Public/shareable exports** (EFF submissions, bundles): sanitized share bundles (`orx scrub`,
  T-OR-091/092) were deferred out of v1.8.0 to the decoder-aligned follow-up in v2.4.0, which also
  adds **signing / hash-chaining** (T-OR-145). Subscriber
  identifiers removed, GPS and cell IDs **coarsened**, with a scrub report proving no original
  identifier survives. This is the only form that leaves for an untrusted destination.
- **The opted-in, authenticated fleet collector** (T-OR-160, a **host-side** service -- not on the
  armv7 device; each unit's `orx` pushes to it) receives **exact** cell identity
  (ECGI/PCI/EARFCN) because aggregation needs it -- but still no subscriber identifiers, only when the
  operator opts in, over an **authenticated AND encrypted (TLS) channel** (exact cell IDs approximate
  location, so they are never sent in the clear; a tunnel replaces TLS only when the collector's
  plaintext listener is bound to the tunnel interface or loopback, never a LAN address -- see
  [SECURITY-MODEL.md](SECURITY-MODEL.md)). It is not a public export. GPS goes to it only
  coarsened (or not at all without a fix), at a precision T-OR-160 fixes and records here before any
  upload ships. External alert sinks never receive exact cell IDs or GPS (see PHASE-14).
