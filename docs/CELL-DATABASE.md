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
with `O_EXCL`, then a rename). `orx cells import`, `orx cells known-import` and `orx gps import` read
a stored file, add to it and write it back, so each holds an exclusive advisory lock on
`<db>/.lock` (created `0600`) from that read to the write: two runs at once cannot lose each other's
additions. A run that finds the lock held waits up to 10 s (`dblock::WAIT`) and then fails, naming
the lock file; it never writes unlocked. The kernel releases the lock when the holder exits, so a
crashed run leaves nothing to clean up (T-OR-215).

## Schema (v2.4.0)

Observations are JSON lines written by `rayhunter-check --cells` (patch 0074), one per cell sighting:

| Field | Kinds | Meaning |
|---|---|---|
| `recording` | all | recording name (file name without `.qmdl`) |
| `time` | all | the modem's timestamp, RFC 3339 |
| `kind` | all | `sib1` (a cell's broadcast identity), `sib2` (a fingerprint of that cell's SIB2), `serving` (an ML1 serving-cell measurement) or `neighbor` (one cell of an ML1 neighbour measurement); `sib2` and `neighbor` from v2.4.3 (patch 0081) |
| `plmn`, `tac`, `eci` | `sib1`, `sib2` | MCC-MNC, tracking area code, 28-bit E-UTRAN cell identity (TAC is **not** part of the ECGI, so a TAC change on the same cell is visible) |
| `band` | `sib1` | the E-UTRA band the cell broadcasts: `freqBandIndicator`, or for bands above 64 `freqBandIndicator-v9e0` from SIB1's late non-critical extension. Never derived from the EARFCN by a hand-kept table |
| `sib2_fp` | `sib2` | FNV-1a-64 of the SIB2's UPER encoding, 16 hex digits, the same in every build. Taken from a SIB2 at most 2 s after the cell's SIB1, once per SIB1 (the pairing `cell_consistency` uses) |
| `pci`, `earfcn`, `rsrp_dbm` | `serving`, `neighbor` | physical cell id, channel, RSRP (only when in the reportable range) |
| `rsrq_db` | `serving`, `neighbor` | RSRQ, when the log carries it |

A `plmn` must be `MCC-MNC` with a 3-digit MCC and a 2- or 3-digit MNC; a line with any other PLMN
is refused on import, as a line missing a field is.

A cell is emitted when it changes and otherwise at most once a minute (`REPEAT_SECONDS`), so a long
recording stays compact: 7 recordings (11 MB of QMDL) gave 1,836 observations of 39 cells. A cell's
key is `sib1:<plmn>:<tac>:<eci>` (a `sib2` row belongs to that cell), or `serving:<earfcn>:<pci>`
/ `neighbor:<earfcn>:<pci>` for a measurement (a PCI is reused across a network, so those keys are
weaker). Each neighbour repeats at most once a minute on its own. On the 2026-12-16 trip archive
(one 12 MB recording) this gave 23,659 observations: 720 SIB1 cells, every one with a band, 19 of
them sending more than one SIB2 version.

Positions are not stored per row: a GPS track is joined at query time, and an observation is placed
at the nearest fix within 10 minutes (`MAX_GAP_SECONDS`).

**Per-recording metadata (v2.4.3).** `orx pull-logs` writes `pull-metadata.json` into the archive:
release and Rayhunter versions, OS, device, capture profile and the detectors that are on, picked
field by field from `/api/system-stats` and `/api/config` so no secret can reach it, with control
characters stripped. `orx cells import` copies it once to each recording of that archive not yet
described, in `<db>/cells/recordings.ndjson`. It describes the device at pull time, which is not
necessarily what it was when a recording was made.

## Queries

- `orx cells list`: every cell seen, with first and last seen, observation count and recording
  count, and for a SIB1 cell its band and how many SIB2 versions it has sent (more than one means
  its radio parameters changed). SIB2 fingerprints are not counted as sightings.
- `orx cells recordings`: each described recording's versions, device, capture profile and
  detector count.
- `orx cells new --recording <name>`: cells the recording saw that were never seen in an earlier
  recording (SIB1 identities and serving cells only: neighbours change all the time). Once a GPS
  track exists, it also reports cells seen before but never within 5 km
  (`NEAR_KM`) of where they are now: "this cell is new here".

## Known-cell cross-check (T-OR-143)

`orx cells known-import --from <cell_towers.csv>` streams an uncompressed OpenCelliD-format CSV
(`radio,mcc,net,area,cell,unit,lon,lat,range,samples,...`; the full export is several GB), keeping
LTE rows for the MCCs already in the database (or `--mcc <list>` / `--all-mccs`), and merges them
into earlier imports (a cell already stored takes the newer row). Rows with non-finite or
out-of-range coordinates or range, or at exactly 0,0 (a placeholder, not a registration), are counted
as malformed. An import in which no row matched (no valid LTE row of the selected networks) fails,
even when `known.tsv` already holds cells from an earlier import; a 0,0 row stored by an earlier
version is ignored with a warning and dropped by the next import. `orx cells known-check` then reports each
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
  Takeout `Records.json` (`locations[]`, `latitudeE7`/`longitudeE7`, `timestamp` or `timestampMs`
  as a string or a JSON number) and the on-device Timeline export
  (`semanticSegments[].timelinePath[]`). GPX tag and attribute names match whole names only
  (`<trkptx>` is not `<trkpt>`, `latitude=` is not `lat=`, and text inside another attribute's value
  is not an attribute). Fixes are merged into the track, sorted and deduplicated; invalid coordinates
  (out of range, or 0,0) are dropped. A stored track line with an invalid position is left out with a
  warning giving the count (not silently); a stored line that does not parse is an error.
- `orx map --out <file.geojson> [--archive <pull dir>]` writes a GeoJSON FeatureCollection: the
  track as a line, each cell at the mean position of its geotagged observations, and, from a pulled
  archive, each non-Informational warning at the fix nearest its time. Warnings with no fix within
  10 minutes are counted and reported, not guessed. Open the file in any GeoJSON viewer.

- `orx gps import --dir <pull archive>` (v2.4.3) reads the fixes the device stored with each
  recording (`<recording>-gps.ndjson`, fetched by `orx pull-logs`; `system_time` is Unix seconds)
  into the same track. Exactly one of `--from` and `--dir` is given.

**Live intake (v2.4.3, T-OR-215).** A companion phone can push fixes while recording to upstream's
`POST /api/gps` with `gps_mode = 2`, over the hotspot's Wi-Fi. The daemon accepts them only behind
an `[api_auth]` password, which then guards the whole web UI and API; see
[CONFIGURATION.md](CONFIGURATION.md) (`gps_mode`) for what that means in use, and
[SECURITY-MODEL.md](SECURITY-MODEL.md) for the plaintext-over-WPA2 exposure the owner accepted.

## Evidence bundles (T-OR-145)

`orx bundle create --dir <pull archive> --recording <name> --out <dir>` packages what one recording
showed in a shareable, provably unaltered form:

| File | Content |
|---|---|
| `report.json` | the analyzer report, regenerated by the patched `rayhunter-check` and rebuilt from an allowlist of fields: analyzer names, descriptions and versions; report and Rayhunter version; message, warning and skip counts; skip-reason and identity-exposure counts; each event's time, analyzer, severity and message. Local paths become file names; the host's OS string is dropped |
| `config.toml` | with `--config`: the true/false settings only (which analyzers and features were on), under their table headers, including those whose key looks secret-bearing (`require_auth = true`), since a boolean cannot carry a secret. Any other value of a secret-bearing key (URL, password, token, key, user, SSID, ...) is listed as `REDACTED`; numbers, strings, arrays, inline tables, multiline values and comments are dropped, since any of them can carry a secret. A multiline array is skipped to the bracket that closes it, counting brackets outside strings and comments, so a `]` inside an element does not end it early and a nested array's line is never read as a table header |
| `capture.txt` | the private capture's file name, SHA-256 and size, so a later holder of that capture can prove it is the one the report came from |
| `versions.txt` | bundle format, orx and rayhunter-check versions |
| `MANIFEST.json` | each file's SHA-256 and size, the creation time and the previous bundle's hash (`--prev`) |
| `BUNDLE-HASH` | SHA-256 of the manifest |
| `MANIFEST.json.sig` | with `--sign-key`: an OpenSSH signature of the manifest (`ssh-keygen -Y sign`, namespace `orx-evidence`) |

The capture is snapshotted once, through a fixed 64 KiB buffer and hashed as it is copied (a large
capture is never held in memory), into an owner-only staging directory created beside `--out`
(`.orx-bundle-staging-*`), not in `/tmp`; `rayhunter-check` analyzes that snapshot and the directory
is removed afterwards. An `--out` that already exists, a dangling symlink included, is refused before
any work.

**A bundle carries no capture bytes.** NAS and RRC bit-pack subscriber identifiers that a byte-level
scrubber cannot remove reliably (the T-OR-091 finding), so the raw QMDL/PCAP never leaves the host.
Signing is not scrubbing. Before anything is hashed, every file is scanned, and the bundle is refused
on:

- a digit run as long as an IMSI, IMEI or ICCID (SHA-256 digests excepted);
- ten or more single digits in a list (an identity in debug form);
- digit groups joined by single `-` or spaces adding up to 14 or more digits (an IMSI or IMEI in
  groups, an IMEI with or without its check digit: `35-209900-176148`);
- a cell-identity label followed by a number (`PCI 101`, `"tac":7`, `physCellId(5)`,
  `cell_identity: 5`, `"tracking_area_code": 7`), matched case-insensitively, including snake_case
  and camelCase suffixes;
- a latitude/longitude pair (`10.1234, -30.5678`), or labelled latitude and longitude values within
  200 bytes of each other (`"lat": 10.1, "lon": -30.2`, `lat=10.1 lng=-30.2`,
  `"latitudeE7": 101000000, ...`), a home-directory path, or non-text bytes.

`orx bundle verify --dir <bundle> [--prev <bundle>] [--allowed-signers <file> --identity <id>]`
re-hashes every file, rejects any file the manifest does not list and anything in the bundle (or the
`--prev` bundle) that is not a regular file, re-runs the scan, checks the chain link and, given an
allowed-signers file, the signature. A `MANIFEST.json.sig` is checked even without an allowed-signers
file, since it is exempt from the scan: it must be an armored OpenSSH signature (at most 16 KiB,
base64 of an `SSHSIG` blob of fixed structure: version 1, our namespace, an empty reserved field,
`sha256` or `sha512`, and a key and signature of a known algorithm that match each other, with
nothing after them; Ed25519 keys and signatures have fixed lengths, while RSA moduli and
security-key application strings do not) and a valid signature of this manifest by the key it carries
(`ssh-keygen -Y check-novalidate`; without `ssh-keygen` verification fails, as below); verify then reports "signature
valid for its own key (signer not checked)". The structure bounds the file to a key and a
signature, but even an Ed25519 pair is 96 bytes that only a cryptographic check binds to the
manifest, so without `ssh-keygen` a bundle with a signature fails verification instead of passing
unchecked. Only `--allowed-signers` and `--identity` establish who signed. Tested
on all 7 recordings of a real pull.

## Cross-decode interop (T-OR-146)

`orx interop compare --ours <capture> --theirs <capture>` compares GSMTAP message counts per type
and sub-type between our `--pcapify` output and SCAT's or QCSuper's for the same recording (pcap or
pcapng; Ethernet, raw IP, Linux cooked or loopback framing; GSMTAP v2 and v3).
`scripts/scat-crosscheck.sh --per-type` runs it per recording (see [TESTING.md](TESTING.md)).

QCSuper reads recordings only as DLF, so convert first (v2.4.3, T-OR-215):

```sh
python3 -I scripts/qmdl-to-dlf.py r.qmdl r.dlf      # CRC-checked DIAG_LOG_F records only
qcsuper --dlf-read r.dlf --pcap-dump theirs.pcap --decrypt-nas
build/rayhunter/target/release/rayhunter-check -p r.qmdl -P   # ours: r.pcapng
orx interop compare --ours r.pcapng --theirs theirs.pcap
```

`--decrypt-nas` is what makes QCSuper write the plain NAS logs (0xB0EC/0xB0ED and the ESM pair) as
GSMTAP. Run on 8 recordings with QCSuper 2.1.4 (2026-12-17): every LTE RRC sub-type and LTE NAS
count matched ours exactly (10,769 of 10,769 on the largest); QCSuper has no LTE MAC decoder, so
those rows show as "not decoded by theirs". The `.dlf` holds what the recording holds, identifiers
included: it is written owner-only and is gitignored.

## Privacy

Cell identities and GPS tracks locate the unit. The database, the track, maps and raw captures stay
in gitignored storage: `/data/` and `/archive/` are in `.gitignore`, as are `*.ndjson`, `*.qmdl`,
`*.pcap`, `*.pcapng`, `*.dlf`, `*.sqlite*`, `*.gpx`, `*.geojson` and `pull-metadata.json` anywhere. Keep them out of `backups/`, which holds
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
