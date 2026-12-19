# Host data pipeline (v1.8.0, extended in v2.4.0)

The host-side `orx` tool pulls recordings off the device and turns them into a local, re-analyzable,
archivable corpus. Everything here runs on the host over USB/Wi-Fi; none of it changes the device or
the daemon. Tickets T-OR-089, T-OR-090, T-OR-093 (Phase 7); v2.4.0 adds the cell database, GPS
intake and maps, evidence bundles and per-type cross-decode (T-OR-142..146), specified in
[CELL-DATABASE.md](CELL-DATABASE.md).

```text
device :8080 ──orx pull-logs──▶ archive/            (QMDL + ndjson + archive-index.json)
                                   │
                        orx reanalyze (patched rayhunter-check)
                                   │
                        scripts/scat-crosscheck.sh --per-type (regression check)
                                   │
            orx cells import / gps import / map / bundle create   (v2.4.0)
```

## `orx pull-logs --to <dir>` + the archive index (T-OR-089)

`pull-logs` downloads each recording's `<name>.qmdl` and its `<name>.ndjson` analysis report
(incrementally -- a completed, unchanged recording is skipped), then writes **`archive-index.json`**:
one entry per recording with its QMDL SHA-256 and size, whether a report is present, the
report-format version, the analyzer set (name + deployed version), and an alert tally by severity.
The index is recomputed from the files on disk, so it never drifts, and it is additive (an entry
survives even after the recording is purged off the device).

From v2.4.3 (T-OR-215) it also fetches each recording's GPS records into `<name>-gps.ndjson`
(`GET /api/gps-records/{name}`, owner-only, listed in `PULL-MANIFEST.txt`; a `404` from an older
daemon or a recording without GPS is not an error, an empty file means the recording has no fixes: the daemon creates one for every recording, so it does not show that GPS was on) and
writes **`pull-metadata.json`** (device versions, capture profile, detectors on; see
[CELL-DATABASE.md](CELL-DATABASE.md)). `orx purge --pulled` then requires a listed GPS file to match
its hash, as it does the analysis report. An archive pulled before v2.4.3 has no GPS files: run
`pull-logs` again before purging, which fetches the missing ones.

From v2.4.7 (T-OR-192) each pull also saves the **daemon's own log**: `GET /api/log` serves the
current `/data/rayhunter/rayhunter.log`, stored as `rayhunter-log-<UTC YYYYMMDDTHHMMSSZ>.log`
(the host's clock at pull time). The file is created exclusively (owner-only, 0600), so a later
pull never overwrites an earlier log: two pulls in the same second add a `-<pid>-<n>` suffix. It
is listed in `PULL-MANIFEST.txt` like the captures, so a log changed after it was pulled fails the
next pull as a changed capture does. The fetch is best effort, like `pull-metadata.json`: a `404`
(a daemon without the route) is noted, any other failure is a warning, and the recordings already
pulled are kept. Limits:

- **`rayhunter.log.1` is not collected.** The log of the previous daemon run (rotated at start,
  patch 0026) has no API route and is reachable only over the `:24` shell, which pull-logs never
  opens. Read it there (`cat /data/rayhunter/rayhunter.log.1`) when you need it.
- **The log carries identifiers** such as the home PLMN and cell details, so treat it as the
  captures are treated. No other command reads it: the archive index, `orx reanalyze`,
  `orx cells import` and `orx purge --pulled` look only at `<name>.qmdl` and its `<name>.ndjson` /
  `<name>-gps.ndjson`, and **`orx bundle create` never includes it** (a bundle holds only the
  regenerated report, the redacted config, the capture hash and versions).

## `orx reanalyze --dir <archive> [--check-bin <path>] [--config <toml>]` (T-OR-090)

Re-scores the archive with **our patched `rayhunter-check`** (the newer/extra detectors), rather than
whatever analyzer set the device was running. `--config <toml>` is passed through to
`rayhunter-check` and selects analyzers as a device `config.toml` does (its `[analyzers]` table);
without it the check tool's defaults apply. It invokes `rayhunter-check` once per QMDL (the binary
writes one combined report per run, so per-recording invocation preserves the `<name>.ndjson`
convention), then refreshes the archive index.

`rayhunter-check` is the upstream `check` crate — a **host** binary, not the armv7 daemon that
`scripts/build.sh` produces. Build it from the patched tree:

```sh
scripts/apply-patches.sh                       # stages patched upstream into build/rayhunter
cargo build --release -p rayhunter-check --manifest-path build/rayhunter/Cargo.toml
```

`orx reanalyze` finds it at `build/rayhunter/target/release/rayhunter-check` or `dist/rayhunter-check`,
or pass `--check-bin <path>`. It never runs a bare `./rayhunter-check` from the current directory.

## Sharing: evidence bundles, not scrubbed captures (T-OR-091/092 -> T-OR-145)

A byte-matching scrubber cannot *guarantee* removal of cellular identifiers: NAS/RRC messages pack
them with ASN.1 UPER at arbitrary bit offsets. So no `orx scrub` exists, and raw captures are never
shared. v2.4.0 shares what a recording showed instead: `orx bundle create` writes a signed,
hash-chained bundle with the regenerated analyzer report (allowlisted fields), a redacted config and
the capture's hash, and **no capture bytes**; every file is scanned for identifiers before it is
hashed. See [CELL-DATABASE.md](CELL-DATABASE.md#evidence-bundles-t-or-145).

## Pcap exports: channel numbers above 16383 (v2.4.1)

Pcap exports (the web UI's pcap download and `rayhunter-check --pcapify`) wrap each LTE RRC message
in GSMTAP v2, whose ARFCN field is 14 bits. For a cell whose EARFCN does not fit (above 16383, such
as LTE band 66 or 71), the field reads **0** and the real EARFCN is in a pcapng packet comment,
`{"earfcn":N}`, after any GPS comment (T-OR-214, patch 0075). With no GPS fix it is the only
comment, so a script reading it must match the `"earfcn"` key, not the comment's position. Wireshark shows the comment on the
frame and still decodes the RRC message. Before v2.4.1 these cells showed a wrong, smaller channel
(the EARFCN masked to 14 bits). Detection never depended on this field: the analyzers and
`--cells` read the EARFCN from the ML1 logs.

## `scripts/scat-crosscheck.sh <qmdl-or-dir>` (T-OR-093)

A regression check: decodes each QMDL with [SCAT](https://github.com/fgsect/scat)
(`scat -t qc -d <qmdl> -F <pcap>`) and compares the pcap packet count to our parser's analysis-row
count, flagging a divergence beyond a tolerance (default 5%) as a possible parser regression. It
auto-detects SCAT, `rayhunter-check`, and a pcap counter (`tshark`/`capinfos`) and **skips cleanly**
(exit 0) when any is absent, so it is safe to run in CI where the external tools are unavailable.
It never falls back to `$PATH` for `rayhunter-check`. Exit 1 covers either a divergence or a
per-recording tool error (SCAT or the pcap counter failing on a file); the two are reported
separately, so a tool error is never presented as a divergence.

**Use `--per-type` (v2.4.0, T-OR-146).** Since v2.2.0 the capture profiles record ML1 measurement
logs, which our parser counts as messages but which never become GSMTAP, so the total comparison
diverges by design (about 90%). `--per-type` writes our `--pcapify` pcapng for each recording and
runs `orx interop compare` against SCAT's pcap, comparing counts per GSMTAP type and sub-type; that
comparison then decides the verdict and the totals are shown as context. SCAT writes GSMTAP v3 for
cells whose EARFCN exceeds v2's 14-bit field; orx maps those back to v2 kinds. A kind only we produce
(SCAT 2.1 has no LTE MAC export) is reported, not failed. First run, SCAT 2.1.2 on 7 real
recordings: every LTE RRC and NAS kind matched exactly. QCSuper 2.1.4 on 8 recordings (v2.4.3,
through `scripts/qmdl-to-dlf.py`): the same, exactly; see [CELL-DATABASE.md](CELL-DATABASE.md).

```sh
python3 -m venv build/scat-venv && build/scat-venv/bin/pip install signalcat
cargo build -p orx-cli
scripts/scat-crosscheck.sh <pull dir> --scat build/scat-venv/bin/scat --per-type
```
