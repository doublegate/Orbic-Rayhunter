# Architecture

Specification of how Orbic-Rayhunter is put together. Upstream internals are summarized in
[ref-docs/rayhunter-upstream-overview.md](../ref-docs/rayhunter-upstream-overview.md).

## Components

```text
                        host (Linux)                                     Orbic RC400L (armv7, MDM9207)
 +---------------------------------------------------+        +------------------------------------------+
 | upstream/  (EFForg/rayhunter @ pinned tag)        |        | /data/rayhunter/                         |
 |      |  git archive                               |        |   rayhunter-daemon  <- patched build     |
 |      v                                            |  USB   |   config.toml       <- device/config/    |
 | build/rayhunter  <- patches/series applied        | RNDIS  |   qmdl/             recordings + ndjson  |
 |      |  cargo (upstream toolchain + profiles)     | / ADB  | /etc/init.d/misc-daemon (replaced; stock |
 |                       copy backed up)    |
 |      v                                            | <----> | /etc/init.d/rayhunter_daemon             |
 | dist/ rayhunter-daemon, rootshell, SHA256SUMS     |        |                                          |
 |                                                   |        | /dev/diag -> daemon -> analyzers         |
 | orx (crates/orx-cli): doctor, backup, install,    |        |   -> web UI :8080, ntfy, WebDAV upload   |
 |      verify, pull-logs, restore                   |        +------------------------------------------+
 +---------------------------------------------------+
```

## Responsibilities

| Unit | Owns | Does not own |
|---|---|---|
| `upstream/` | Rayhunter source at an exact tag | anything Orbic-Rayhunter-specific |
| `patches/` | every change to Rayhunter, as an ordered series | build orchestration |
| `scripts/` | staging, building and upstream sync | device interaction |
| `crates/orx-cli` | all host-to-device interaction (detection, backup, install, verify, logs) | reimplementing upstream's installer: it calls it |
| `device/` | files placed on the device beyond the daemon | firmware images |
| `re/` | reverse-engineering findings | firmware binaries |

Dependency direction is one-way: `orx-cli` -> (`dist/` artifacts, upstream `installer`) ->
device. `scripts/` never talks to the device. Patches never depend on `orx-cli`.

## Build pipeline

1. `scripts/apply-patches.sh`: `git archive` of the submodule's committed tree into a scratch
   directory, then each `patches/series` entry with `git apply --check` first, then a
   content-compared sync (`rsync --checksum --delete`) into `build/rayhunter` that leaves
   `target/` and `node_modules/` alone. Only files whose content changed are rewritten (with a
   fresh mtime), so Cargo rebuilds exactly what changed. The submodule working tree is never
   modified.
2. `scripts/build.sh devel|firmware`: upstream's `rust-toolchain.toml`, `npm run build -w
   daemon/web`, then upstream's cargo aliases (`build-daemon-firmware[-devel]`,
   `build-rootshell-firmware[-devel]`) for `armv7-unknown-linux-musleabihf`.
3. Artifacts and `SHA256SUMS` in `dist/`. CI uploads them; `release.yml` attaches them to tags.

## Install path

v1.0.0 reuses upstream's installer to obtain root and install: `installer orbic` (network: web
admin login, then a root shell via the `SetRemoteAccessCfg` injection; `orbic-network` is an alias)
is the primary path, and `installer orbic-usb` (vendor USB request, ADB, `/bin/rootshell`) is a
documented fallback only, because it has bricked units. Then `orx install` replaces the daemon with the `dist/` build and the config
with `device/config/config.orbic.toml`. `orx` wraps these steps with a mandatory backup check
and post-install verification. Details: [INSTALL.md](INSTALL.md).

## Extension points for v1.x

- Analyzers: new heuristics are upstream-style analyzers added by `[UPSTREAM]` patches under
  `lib/src/analysis/`, enabled through the existing `[analyzers]` config table.
- Notifications: upstream ships ntfy; additional sinks extend the same notification path.
- Host pipeline: `orx pull-logs` and later aggregation stay host-side to keep the device lean.

## Extension points for v2.x (v2.1.0 -> v3.0.0)

The v2.x arc ([ROADMAP.md](../ROADMAP.md) Phases 8-14) adds four architectural seams, all keeping
the device lean and the heavy work host-side:

- **Heuristic harness refactor** (T-OR-126/127): the analysis result type allows >1 event per
  (analyzer, message), and a single harness accepts non-DIAG inputs (Wi-Fi/GPS/timing) -- so the
  advanced detectors and the weighted "catcher score" (T-OR-139) compose without per-message booleans.
  Since patch 0071 an analyzer can also opt in (`observes_events`) to see the other analyzers'
  events for each message after they have run, which `catcher_score` uses.
- **2G/3G signalling** (T-OR-140, patches 0072-0073): GSM RR, UMTS NAS and WCDMA RRC logs become
  GSMTAP for pcap export (SCAT's framing), and GSM DCCH/SACCH and DTAP messages reach analyzers as
  `InformationElement::Legacy` (undecoded L3 without L2 framing). The RC400L's modem is LTE-only,
  so its recordings never contain them.
- **Measurement + scoring** (T-OR-130/135/138/139): the existing `report_measurement` trait carries
  RSRP/neighbour/RACH-TA; detectors feed a fused score rather than independent flags. Since
  T-OR-130 (patches 0059-0060) the serving and neighbour measurements carry RSRQ/RSSI with
  3GPP reporting-range checks, and the daemon keeps the latest of each in its live status and
  serves them in `/api/system-stats` (`cell`) and the web System Information panel. The DIAG
  parsers bound every device-supplied count before deku reserves memory for it (patch 0048,
  T-OR-197, in v1.10.0).
- **Installed version** (T-OR-209, patch 0068, `[LOCAL]`): `scripts/build.sh` passes the overlay
  version (`[workspace.package]` in `Cargo.toml`) to the daemon build as `ORX_RELEASE_VERSION`; the
  daemon reports it as `runtime_metadata.release_version` in `/api/system-stats`, and the web UI
  header shows it as `vX.Y.Z` beside the logo (upstream's version when the field is absent).
- **MAC transport-block export** (T-OR-131, patch 0061): LTE MAC DL/UL logs (`0xb063`/`0xb064`)
  become framed MAC-LTE GSMTAP frames in pcap exports (`gsmtap::parser::parse_all`); the
  analyzer path (`parse`) still drops MAC frames, so analysis is unchanged.
- **Host cell-observation platform** (Phase 11): a long-term cell DB + known-cell cross-check + GPS,
  all host-side ([CELL-DATABASE.md](CELL-DATABASE.md)); fleet aggregation (T-OR-160) merges units.
- **Offline ML + lab rig** (Phase 13): the ML / graph fusion layer and calibration run off-device on
  the shielded-lab corpus ([LAB-VALIDATION.md](LAB-VALIDATION.md)), never on the armv7 target.

Device-writing work is not confined to one phase (all the following are planned/open): v1.9.0
(Phase 7, T-OR-095..097) will write file/config-level firmware, the v2.5.0 firmware tier (Phase 12,
[FIRMWARE-MODIFICATION.md](FIRMWARE-MODIFICATION.md)) adds the high-risk partition/boot writes, and
T-OR-141 (moved to v2.4.1) is an on-device daemon change. All
device writes run under the backup/reversal gates, with high-risk writes spare-unit-gated behind T-OR-147.

Decisions: [adr/0001-overlay-submodule.md](adr/0001-overlay-submodule.md),
[adr/0002-gpl-licensing.md](adr/0002-gpl-licensing.md),
[adr/0003-lab-rig-conducted-rf.md](adr/0003-lab-rig-conducted-rf.md) (proposed).
