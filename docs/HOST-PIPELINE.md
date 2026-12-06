# Host data pipeline (v1.8.0)

The host-side `orx` tool pulls recordings off the device and turns them into a local, re-analyzable,
shareable archive. Everything here runs on the host over USB/Wi-Fi; none of it changes the device or
the daemon. Tickets T-OR-089..093 (Phase 7).

```text
device :8080 ──orx pull-logs──▶ archive/            (QMDL + ndjson + archive-index.json)
                                   │
                        orx reanalyze (patched rayhunter-check)
                                   │
                        orx scrub / orx bundle ──▶ sanitized share dir
                                   │
                        scripts/scat-crosscheck.sh (regression check)
```

## `orx pull-logs --to <dir>` + the archive index (T-OR-089)

`pull-logs` downloads each recording's `<name>.qmdl` and its `<name>.ndjson` analysis report
(incrementally -- a completed, unchanged recording is skipped), then writes **`archive-index.json`**:
one entry per recording with its QMDL SHA-256 and size, whether a report is present, the
report-format version, the analyzer set (name + deployed version), and an alert tally by severity.
The index is recomputed from the files on disk, so it never drifts, and it is additive (an entry
survives even after the recording is purged off the device).

## `orx reanalyze --dir <archive> [--check-bin <path>]` (T-OR-090)

Re-scores the archive with **our patched `rayhunter-check`** (the newer/extra detectors), rather than
whatever analyzer set the device was running. It invokes `rayhunter-check` once per QMDL (the binary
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

## `orx scrub` and `orx bundle` -- BEST-EFFORT sanitization

> **These are best-effort, NOT a sanitization guarantee.** They remove the identifiers you DECLARE,
> in the byte encodings they know (ASCII, TBCD, NAS mobile-identity for IMSI/IMEI/IMEISV, 4-byte
> TMSI). They are **not** a NAS/RRC decoder: cellular over-the-air messages pack identifiers with
> ASN.1 UPER at arbitrary **bit** offsets, which byte-matching provably cannot catch, and they have
> not been validated against real captures (the test SIM is inactive). **Always review a bundle by
> hand before any public submission.** The guaranteed, decoder-based sanitizer is **T-OR-145
> (v2.4.0)**.

### `orx scrub <in.qmdl> -o <out.qmdl> --report <file> [--imsi D] [--imei D] [--imeisv D] [--iccid D] [--tmsi H] [--id D] [--ids-file F]` (T-OR-091)

Identifiers may be given on the command line or, to keep them out of `/proc/<pid>/cmdline` and shell
history, in an `--ids-file` (one `<label> <value>` per line; label is `imsi|imei|imeisv|iccid|tmsi|id`).

Frame-aware: de-stuffs each HDLC frame, replaces every known encoding of each declared identifier in
the de-stuffed payload with an equal-length placeholder, **blanks the CRC of any touched frame** (so
the retained CRC cannot be brute-forced against the scrubbed value), re-stuffs, then **re-scans the
output and fails closed** (writing nothing) if any declared encoding still appears. Writes a scrub
report. `--coarsen-gps`/`--coarsen-cells` are rejected with a pointer to T-OR-145.

```sh
orx scrub rec.qmdl -o rec.scrubbed.qmdl --report scrub.txt --imsi <your-imsi>
grep -c -a '<your-imsi>' rec.scrubbed.qmdl   # 0
```

A `--tmsi` value must be `0x`-prefixed hex (a bare-digit string is ambiguous and
is rejected rather than risk scrubbing the wrong bytes). **Note:** blanking a
touched frame's CRC means that frame will fail HDLC CRC validation in parsers
that check it (`rayhunter-check`, SCAT) — scrubbed captures are for sharing, not
for re-analysis.

### `orx bundle --dir <archive> --out <dir> [identifiers...] [--allow-ota]` (T-OR-092)

Builds a sanitized share directory: each QMDL scrubbed (frame-aware + re-scan-verified), each report
scrubbed (checked), a generated `SUMMARY.md` (from the archive index), and a `BUNDLE-MANIFEST.txt`
hashing every file. **Deny-by-default:** it refuses unless every frame of every recording is proven
identifier-free (an allowlist of ML1 measurement log codes); any NAS/RRC OTA frame, unknown log
code, or unclassifiable/truncated frame fails closed. `--allow-ota` proceeds with a loud warning for
a bundle you will review by hand. Refuses entirely without at least one identifier to scrub.

## `scripts/scat-crosscheck.sh <qmdl-or-dir>` (T-OR-093)

A regression check: decodes each QMDL with [SCAT](https://github.com/fgsect/scat)
(`scat -t qc -d <qmdl> -F <pcap>`) and compares the pcap packet count to our parser's analysis-row
count, flagging a divergence beyond a tolerance (default 5%) as a possible parser regression. It
auto-detects SCAT, `rayhunter-check`, and a pcap counter (`tshark`/`capinfos`) and **skips cleanly**
(exit 0) when any is absent, so it is safe to run in CI where the external tools are unavailable.
