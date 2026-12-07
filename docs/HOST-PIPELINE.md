# Host data pipeline (v1.8.0)

The host-side `orx` tool pulls recordings off the device and turns them into a local, re-analyzable,
archivable corpus. Everything here runs on the host over USB/Wi-Fi; none of it changes the device or
the daemon. Tickets T-OR-089, T-OR-090, T-OR-093 (Phase 7).

> **Identifier scrubbing / share bundles (`orx scrub`/`orx bundle`, T-OR-091/092) are NOT in v1.8.0.**
> Byte-matching removal of IMSI/IMEI/TMSI from captures cannot be *guaranteed* (identifiers are packed
> at arbitrary bit offsets in NAS/RRC), so a correct, safe sanitizer for public sharing needs the
> NAS/RRC decoder. That work is deferred to a dedicated follow-up aligned with **T-OR-145 (v2.4.0)**.

```text
device :8080 ──orx pull-logs──▶ archive/            (QMDL + ndjson + archive-index.json)
                                   │
                        orx reanalyze (patched rayhunter-check)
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

## Identifier scrubbing and share bundles -- deferred (T-OR-091/092)

`orx scrub` / `orx bundle` (removing IMSI/IMEI/TMSI from a capture and packaging a sanitized share
bundle for EFF submission) are **not shipped in v1.8.0**. A byte-matching scrubber cannot *guarantee*
removal of cellular identifiers -- NAS/RRC messages pack them with ASN.1 UPER at arbitrary bit
offsets -- so a correct, safe tool for public sharing requires the NAS/RRC decoder. That work is a
dedicated follow-up aligned with **T-OR-145 (v2.4.0)**. Until then, do not share raw captures.

## `scripts/scat-crosscheck.sh <qmdl-or-dir>` (T-OR-093)

A regression check: decodes each QMDL with [SCAT](https://github.com/fgsect/scat)
(`scat -t qc -d <qmdl> -F <pcap>`) and compares the pcap packet count to our parser's analysis-row
count, flagging a divergence beyond a tolerance (default 5%) as a possible parser regression. It
auto-detects SCAT, `rayhunter-check`, and a pcap counter (`tshark`/`capinfos`) and **skips cleanly**
(exit 0) when any is absent, so it is safe to run in CI where the external tools are unavailable.
It never falls back to `$PATH` for `rayhunter-check`. Exit 1 covers either a divergence or a
per-recording tool error (SCAT or the pcap counter failing on a file); the two are reported
separately, so a tool error is never presented as a divergence.
