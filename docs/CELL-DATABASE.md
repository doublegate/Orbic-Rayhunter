# Cell-observation database (host)

Spec for the host-side long-term cell-observation database, the known-cell cross-check, GPS intake
and maps, and the evidence bundles that share what a recording showed. Host-only (no device writes);
the v2.4.0 host platform (T-OR-142..146), building on the v1.8.0 pipeline
([HOST-PIPELINE.md](HOST-PIPELINE.md)). Research:
[../ref-docs/css-detection-sota-2026-12-06.md](../ref-docs/css-detection-sota-2026-12-06.md).

## Purpose

A single receive-only modem sees only the cells it camps on or reselects to, plus signalled
neighbours. The database turns those single-point observations into **spatiotemporal** evidence
("this cell was never seen here before", "this TAC changed while stationary"). That evidence is what
lifts the cell-identity (T-OR-132), RSRP-fingerprint (T-OR-133) and known-cell (T-OR-143) heuristics
above single-sample noise. Fleet aggregation (T-OR-160) will merge several units' databases.

## Data flow

```text
pulled archive (orx pull-logs)
  -> rayhunter-check --cells (patch 0074)      one JSON line per observation
  -> orx cells import                          data/cells/observations.ndjson (deduplicated)
GPX / Google location history
  -> orx gps import                            data/gps/track.tsv (deduplicated)
OpenCelliD / beaconDB CSV export
  -> orx cells known-import                    data/cells/known.tsv (LTE rows, the DB's MCCs)
queries: orx cells list | new | known-check;  orx map (GeoJSON)
```

`--db <dir>` selects the database directory (default `data/`, relative to the current directory).
Directories are created `0700` and files written `0600`, atomically (a new temporary file created
with `O_EXCL`, then a rename).

## Schema (v2.4.0)

Observations are JSON lines written by `rayhunter-check --cells` (patch 0074), one per cell sighting:

| Field | Kinds | Meaning |
|---|---|---|
| `recording` | all | recording name (file name without `.qmdl`) |
| `time` | all | the modem's timestamp, RFC 3339 |
| `kind` | all | `sib1` (a cell's broadcast identity) or `serving` (an ML1 serving-cell measurement) |
| `plmn`, `tac`, `eci` | `sib1` | MCC-MNC, tracking area code, 28-bit E-UTRAN cell identity (TAC is **not** part of the ECGI, so a TAC change on the same cell is visible) |
| `pci`, `earfcn`, `rsrp_dbm` | `serving` | physical cell id, channel, serving RSRP (only when in the reportable range) |

A cell is emitted when it changes and otherwise at most once a minute (`REPEAT_SECONDS`), so a long
recording stays compact: 7 recordings (11 MB of QMDL) gave 1,836 observations of 39 cells. A cell's
key is `sib1:<plmn>:<tac>:<eci>`, or `serving:<earfcn>:<pci>` for a measurement (a PCI is reused
across a network, so that key is weaker).

Positions are not stored per row: a GPS track is joined at query time, and an observation is placed
at the nearest fix within 10 minutes (`MAX_GAP_SECONDS`).

Planned, not in v2.4.0: neighbour cells, RSRQ, band, a SIB parameter fingerprint (T-OR-134), and
per-recording metadata (device, firmware, configuration).

## Queries

- `orx cells list`: every cell seen, with first and last seen, observation count and recording
  count.
- `orx cells new --recording <name>`: cells the recording saw that were never seen in an earlier
  recording. Once a GPS track exists, it also reports cells seen before but never within 5 km
  (`NEAR_KM`) of where they are now: "this cell is new here".

## Known-cell cross-check (T-OR-143)

`orx cells known-import --from <cell_towers.csv>` streams an uncompressed OpenCelliD-format CSV
(`radio,mcc,net,area,cell,unit,lon,lat,range,samples,...`; the full export is several GB), keeping
LTE rows for the MCCs already in the database (or `--mcc <list>` / `--all-mccs`), and merges them
into earlier imports (a cell already stored takes the newer row). Rows with non-finite or
out-of-range coordinates or range are counted as malformed. `orx cells known-check` then reports each
observed SIB1 cell as:

- **known**: registered (and, with a track, seen within its registered range plus 2 km);
- **unknown**: not in the export;
- **far**: registered, but seen further from its registered position than its range plus 2 km.

- **Sources:** OpenCelliD (<https://opencellid.org>, a free API key gives the full export) and the
  community beaconDB (<https://github.com/beacondb/beacondb>). **Mozilla Location Service retired in
  June 2024**; do not use it. orx makes no network request: you download the export yourself.
- **Caveats:** crowd-sourced coverage has gaps, so "unknown" is common and is a lead, not a finding
  (the command says so). A catcher that copies a real cell's identity defeats the check. It is a
  corroborating signal, paired with the identity-exposure ratio (T-OR-138), never standalone.

## GPS intake and maps (T-OR-144)

The RC400L has no GPS. Positions come from another device's log, imported after the fact:

- `orx gps import --from <file>` reads GPX (`<trkpt>`, `<wpt>`, `<rtept>` with a `<time>`), Google
  Takeout `Records.json` (`locations[]`, `latitudeE7`/`longitudeE7`, `timestamp` or `timestampMs`)
  and the on-device Timeline export (`semanticSegments[].timelinePath[]`). Fixes are merged into the
  track, sorted and deduplicated; invalid coordinates (out of range, or 0,0) are dropped.
- `orx map --out <file.geojson> [--archive <pull dir>]` writes a GeoJSON FeatureCollection: the
  track as a line, each cell at the mean position of its geotagged observations, and, from a pulled
  archive, each non-Informational warning at the fix nearest its time. Warnings with no fix within
  10 minutes are counted and reported, not guessed. Open the file in any GeoJSON viewer.

A live intake (a companion phone pushing fixes to the daemon while recording, GPSD-style,
upstream #971/#1047/#1133) is not in v2.4.0. It needs the daemon's API and an authenticated,
loopback-bound endpoint (see [SECURITY-MODEL.md](SECURITY-MODEL.md)).

## Evidence bundles (T-OR-145)

`orx bundle create --dir <pull archive> --recording <name> --out <dir>` packages what one recording
showed in a shareable, provably unaltered form:

| File | Content |
|---|---|
| `report.json` | the analyzer report, regenerated by the patched `rayhunter-check` and rebuilt from an allowlist of fields: analyzer names, descriptions and versions; report and Rayhunter version; message, warning and skip counts; skip-reason and identity-exposure counts; each event's time, analyzer, severity and message. Local paths become file names; the host's OS string is dropped |
| `config.toml` | with `--config`: the analyzer configuration, allowlisted: table headers (without comments) and single-line `key = value` pairs whose value is a boolean, a number or a short identifier-like string. A secret-bearing key (URL, password, token, key, user, SSID, ...) becomes `REDACTED`; comments, multiline strings, arrays, inline tables and free-form strings are dropped |
| `capture.txt` | the private capture's file name, SHA-256 and size, so a later holder of that capture can prove it is the one the report came from |
| `versions.txt` | bundle format, orx and rayhunter-check versions |
| `MANIFEST.json` | each file's SHA-256 and size, the creation time and the previous bundle's hash (`--prev`) |
| `BUNDLE-HASH` | SHA-256 of the manifest |
| `MANIFEST.json.sig` | with `--sign-key`: an OpenSSH signature of the manifest (`ssh-keygen -Y sign`, namespace `orx-evidence`) |

**A bundle carries no capture bytes.** NAS and RRC bit-pack subscriber identifiers that a byte-level
scrubber cannot remove reliably (the T-OR-091 finding), so the raw QMDL/PCAP never leaves the host.
Signing is not scrubbing. Before anything is hashed, every file is scanned, and the bundle is refused
on:

- a digit run as long as an IMSI, IMEI or ICCID (SHA-256 digests excepted);
- ten or more single digits in a list (an identity in debug form);
- a cell-identity label followed by a number (`PCI 101`, `"tac":7`, `physCellId(5)`), matched
  case-insensitively, including snake_case and camelCase suffixes;
- a latitude/longitude pair, a home-directory path, or non-text bytes.

`orx bundle verify --dir <bundle> [--prev <bundle>] [--allowed-signers <file> --identity <id>]`
re-hashes every file, rejects any file the manifest does not list, re-runs the scan, checks the chain
link and, given an allowed-signers file, the signature. Tested on all 7 recordings of a real pull.

## Cross-decode interop (T-OR-146)

`orx interop compare --ours <capture> --theirs <capture>` compares GSMTAP message counts per type
and sub-type between our `--pcapify` output and SCAT's or QCSuper's for the same recording (pcap or
pcapng; Ethernet, raw IP, Linux cooked or loopback framing; GSMTAP v2 and v3).
`scripts/scat-crosscheck.sh --per-type` runs it per recording (see [TESTING.md](TESTING.md)).

## Privacy

Cell identities and GPS tracks locate the unit. The database, the track, maps and raw captures stay
in gitignored storage: `/data/` and `/archive/` are in `.gitignore`, as are `*.ndjson`, `*.qmdl`,
`*.pcap`, `*.pcapng`, `*.sqlite*` and `*.gpx` anywhere. Keep them out of `backups/`, which holds
immutable device-recovery images.

Two egress paths, not to be conflated:

- **Shareable exports** (EFF submissions): evidence bundles, as above. They carry no capture bytes,
  no cell identities and no positions. The byte-level `orx scrub` once planned (T-OR-091) is replaced
  by this design.
- **The opted-in, authenticated fleet collector** (T-OR-160, a host-side service, not on the armv7
  device; each unit's `orx` pushes to it) receives **exact** cell identity (ECGI/PCI/EARFCN) because
  aggregation needs it, but no subscriber identifiers. It is used only when the operator opts in,
  over an **authenticated and encrypted (TLS) channel**: exact cell IDs approximate location, so they
  are never sent in the clear. A tunnel replaces TLS only when the collector's plaintext listener is
  bound to the tunnel interface or loopback, never a LAN address (see
  [SECURITY-MODEL.md](SECURITY-MODEL.md)). It is not a public export. GPS goes to it only coarsened
  (or not at all), at a precision T-OR-160 fixes and records here before any upload ships. External
  alert sinks never receive exact cell IDs or GPS (see PHASE-14).
