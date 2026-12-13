<p align="center">
  <img src="assets/icons/transparent/orx-icon-transparent-256.png" alt="Orbic-Rayhunter icon" width="140" />
</p>

<h1 align="center">Orbic-Rayhunter</h1>

<p align="center">
  <img src="assets/branding/banner-1500x500.png" alt="A pocket hotspot inspecting nearby cell towers, one highlighted as suspicious" width="100%" />
</p>

<p align="center">
<a href="https://github.com/doublegate/Orbic-Rayhunter/actions/workflows/ci.yml"><img src="https://github.com/doublegate/Orbic-Rayhunter/actions/workflows/ci.yml/badge.svg" alt="CI"></a> <a href="https://github.com/doublegate/Orbic-Rayhunter/actions/workflows/docs.yml"><img src="https://github.com/doublegate/Orbic-Rayhunter/actions/workflows/docs.yml/badge.svg" alt="Docs"></a> <a href="https://github.com/doublegate/Orbic-Rayhunter/actions/workflows/security.yml"><img src="https://github.com/doublegate/Orbic-Rayhunter/actions/workflows/security.yml/badge.svg" alt="Security"></a> <a href="rust-toolchain.toml"><img src="https://img.shields.io/badge/rust-1.98.0-f97316.svg?logo=rust" alt="Rust 1.98.0"></a> <a href="Cargo.toml"><img src="https://img.shields.io/badge/unsafe__code-forbid-16a34a.svg" alt="unsafe_code: forbid"></a><br/>
<a href="#support-matrix"><img src="https://img.shields.io/badge/device-Orbic%20RC400L%20(MDM9207)-475569.svg" alt="Device: Orbic RC400L (MDM9207)"></a> <a href="docs/BUILD.md"><img src="https://img.shields.io/badge/target-armv7%20musleabihf-64748b.svg" alt="Target: armv7 musleabihf"></a> <a href="https://github.com/EFForg/rayhunter/releases/tag/v0.13.0"><img src="https://img.shields.io/badge/upstream-Rayhunter%20v0.13.0-0ea5e9.svg" alt="Upstream: Rayhunter v0.13.0"></a><br/>
<a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg" alt="License: GPL-3.0-or-later"></a> <a href="#scope-and-legal"><img src="https://img.shields.io/badge/detection-passive%20%2F%20receive--only-22c55e.svg" alt="Detection: passive, receive-only"></a> <a href="PROJECT-STATUS.md"><img src="https://img.shields.io/badge/status-v1.7.0%20(API%20authentication)-3fb950.svg" alt="Status: v1.7.0 (API authentication)"></a>
</p>

Install, harden and extend [EFF Rayhunter](https://github.com/EFForg/rayhunter), a passive
IMSI-catcher / cell-site-simulator detector, on the **Orbic Speed RC400L** LTE hotspot.

This repository is an overlay on upstream Rayhunter, not a fork: upstream is pinned as a git
submodule, and this project adds a patch series, host tooling, device configuration, reverse
engineering notes and documentation on top. Generic improvements are written to be submitted
back to EFForg/rayhunter.

> Status: **latest release v2.4.0** (2026-12-13). The reproducible build runs on the real
> `ORB400L_V1.2.0_BVZRT`; which build is installed right now, and its verification, is recorded only
> in [PROJECT-STATUS.md](PROJECT-STATUS.md). Release by release:
> **v1.6.0** security hardening (`orx harden`, [docs/STOCK-HARDENING.md](docs/STOCK-HARDENING.md),
> the NAND-grounded [docs/SECURITY-MODEL.md](docs/SECURITY-MODEL.md)); **v1.7.0** optional HTTP
> Basic Auth for the daemon API and web UI (`[api_auth]`, T-OR-081), off by default, with an
> `Origin`-based CSRF check on state-changing requests. The section is config-file-only (never
> settable via the config API, so an attacker cannot enable auth and lock out the owner); `orx`
> authenticates from `ORX_API_PASSWORD_FILE`/`ORX_API_PASSWORD` (never argv). **v1.8.0** adds the
> host data pipeline -- `orx pull-logs` archive index, `orx reanalyze`, and a SCAT cross-decode
> check; see [docs/HOST-PIPELINE.md](docs/HOST-PIPELINE.md) (sharing came in v2.4.0, as
> capture-free evidence bundles rather than scrubbed captures). **v1.9.0** makes `orx install`
> keep the stock `misc-daemon` and insert a minimal boot hook instead of overwriting it (written
> only when it matches the hash of the hook already boot-verified on this firmware), and documents
> the firmware-level findings: boot-image signatures are enforced and stock recovery cannot repair
> the root filesystem, so firmware writes stay spare-only until the EDL restore path is proven (see
> [docs/FIRMWARE-MODIFICATION.md](docs/FIRMWARE-MODIFICATION.md)). It also fixes the on-device
> display covering the stock button menu in the full-screen `ui_level` modes. **v1.10.0** adds three on-device display modes (falling-glyph rain, a live status card, and a
> three-page technical status the device button pages through), an Auto / Light / Dark theme for
> the web UI, seven more detectors on by default, and an optional stock-UI takeover. It also
> clears the review backlog of every earlier PR (T-OR-193): fail-closed fixes across the `orx`
> tool, the device scripts and the daemon patches, and dated errata for the research notes. Its
> release build also takes the daemon-side review fixes (T-OR-196), a refresh of the daemon's
> dependencies that clears the RustSec advisories inherited from upstream v0.13.0 (T-OR-197), and
> bounds on device-supplied counts in the DIAG parsers; that build passed a 72 h soak. Known
> issue: with the stock-UI takeover on and a full-screen display mode, a daemon restart while the
> screen is dark can leave it white until a power cycle (T-OR-200), and four unexplained reboots
> seen once during the release checks are under investigation (T-OR-201). **v2.0.0** closed
> Phase 7: the final security audit, the Wi-Fi client config written owner-only, and a check that
> the upstreamable patches build on their own. **v2.1.0** (detection depth I) lets one detector
> report several events per message, feeds non-DIAG input (position, Wi-Fi) through the same
> harness, and classifies every LTE reject cause by its 3GPP meaning. **v2.1.1** never overwrites a recording
> whose name repeats, re-dates the current recording in place when the clock steps (after a crash
> the boot clock can start days behind), and keeps the boot clock's fallback timestamp current.
> **v2.2.0** adds serving/neighbour cell measurements to the system stats and web UI, LTE MAC
> frames to pcap exports, new off-by-default detectors (pre-security UEInformationRequest,
> serving-cell power jump, SIB2 changed without a new value tag), an opt-in `forensic` capture
> profile, and the installed version beside the logo in the web UI. **v2.3.0** adds a RACH
> timing-advance check, the Marlin identity-exposure ratio, a catcher score that fuses the
> detectors, and 2G/3G signalling export and checks, all off by default and all but the first not
> yet validated on a live network. **v2.4.0** (host data platform, host-only: the device keeps the
> v2.3.0 daemon) adds a long-term cell database with a "new cell here" query, a cross-check against
> OpenCelliD/beaconDB exports, GPS track import (GPX, Google location history) and GeoJSON maps of
> cells and warnings, signed hash-chained evidence bundles that share what a recording showed without
> any capture bytes, and a per-type SCAT cross-decode that matched SCAT exactly on every LTE RRC and
> NAS kind ([docs/CELL-DATABASE.md](docs/CELL-DATABASE.md)). **Next:** v2.4.1, the daemon half of
> Phase 11 (the raw-DIAG tap, T-OR-141, and the GSMTAP EARFCN fix, T-OR-214), tested on the device.
> The `orx` tooling covers doctor, backup, verify, install, uninstall, pull-logs, check, purge,
> rescue, alert, status, harden, reanalyze, cells, gps, map, bundle and interop. The commands that **write to the device** are gated:
> `install`, `uninstall` and `harden --apply` on a verified backup, `purge --apply` on a verified
> pull (or an explicit `--force`), `alert set --apply` on a config snapshot; the rest are
> read-only. Carried forward: signed release artifacts (T-OR-085) and a Bearer-token auth
> alternative (T-OR-125).

## Support matrix

| Device | Firmware | Upstream pin | Status |
|---|---|---|---|
| Orbic Speed RC400L (Verizon), Qualcomm MDM9207 | `ORB400L_V1.2.0_BVZRT` | v0.13.0 | supported since v1.0.0 (installed and verified on hardware; see [PROJECT-STATUS.md](PROJECT-STATUS.md)) |

Other firmware builds and other Rayhunter-supported devices are out of scope for the v1.x baseline.

## What the research established

Findings from the Phase 0 research pass ([ref-docs/](ref-docs/)) that shape every later phase:

- **There is no software unbrick path.** EDL (`05c6:9008`) is reachable only through a hardware
  test point under the LCD, and no working firehose loader is confirmed for this device. A
  verified, checksummed MTD backup taken before the first write is the only recovery asset, so
  it is a hard gate ([docs/BACKUP-AND-RECOVERY.md](docs/BACKUP-AND-RECOVERY.md)).
- **Upstream's default installer is network-based.** `installer orbic` logs in to the stock web
  admin and gains a root shell through a command injection in `SetRemoteAccessCfg`;
  `installer orbic-usb` (vendor USB request, ADB) is a fallback that has bricked units. No public
  report covers the current installer on `V1.2.0` specifically.
- **Upstream replaces the stock `/etc/init.d/misc-daemon`** for persistence and its uninstall is
  manual and incomplete; disk-full conditions have wedged the hotspot. Both are addressed by
  `orx backup` / `orx restore` and retention work in v0.5 to v0.9.
- **Verizon ships firmware up to `V1.3.2`.** OTA updates are blocked until their effect on the
  install path is measured.
- **Detection gaps exist upstream.** A 2026 study of a commercial fake base station (Devilray)
  shows IMSI catching via NAS Reject goes unflagged; null integrity (EIA0), authentication
  failure/reject and IMSI paging are not checked; measurement data never reaches analyzers.
  These drive the v1.2 analyzer work ([docs/ANALYZERS.md](docs/ANALYZERS.md)).
- **Captures may include user traffic.** Upstream subscribes to DIAG log code `0x11EB` (user IP
  traffic). Whether that reaches QMDL is checked on-device in Phase 1 before any capture is shared.

## Quick start (development)

```sh
git clone --recurse-submodules https://github.com/doublegate/Orbic-Rayhunter
cd Orbic-Rayhunter
cargo run -p orx-cli -- doctor     # detect the Orbic over USB, probe its web UIs
scripts/apply-patches.sh           # stage upstream + patches/ in build/rayhunter
scripts/build.sh devel             # armv7 musl daemon + rootshell into dist/
```

Building details: [docs/BUILD.md](docs/BUILD.md). Installation (from v1.0.0):
[docs/INSTALL.md](docs/INSTALL.md). Take a full backup first:
[docs/BACKUP-AND-RECOVERY.md](docs/BACKUP-AND-RECOVERY.md).

## Architecture

`upstream/` (Rayhunter, pinned tag) + `patches/` (ordered series, each tagged `[UPSTREAM]` or
`[LOCAL]`) is staged into `build/rayhunter` and cross-compiled for `armv7-unknown-linux-musleabihf`
with upstream's own toolchain and build profiles. `crates/orx-cli` is the host tool (`orx`):
device detection now, then backup, install, verify and log retrieval. `device/` holds on-device
configuration, `re/` holds reverse-engineering notes (never firmware blobs). See
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/architecture-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/architecture-light.svg">
    <img alt="Host overlay build pipeline and orx CLI connected over USB or Wi-Fi to the on-device Rayhunter runtime" src="docs/images/architecture-dark.svg" width="100%">
  </picture>
</p>

### Build pipeline

```mermaid
flowchart LR
    U["upstream/<br/>EFForg/rayhunter @ v0.13.0"] -->|git archive| S["build/rayhunter"]
    P["patches/series<br/>[UPSTREAM] then [LOCAL]"] -->|git apply --check, apply| S
    S -->|"cargo build-daemon-firmware[-devel]<br/>armv7-unknown-linux-musleabihf"| D["dist/<br/>rayhunter-daemon, rootshell, SHA256SUMS"]
    D -->|orx install| O["Orbic RC400L<br/>/data/rayhunter"]
    C["device/config/config.orbic.toml"] -->|orx install| O
```

### Detection pipeline

<p align="center">
  <img src="docs/images/detection-pipeline.svg" alt="Modem DIAG log stream to QMDL recording, LTE RRC/NAS parser, analyzers, debounced warning, and web UI, display or ntfy" width="100%" />
</p>

The analyzers shown are upstream's default heuristics; planned additions (NAS reject, authentication
failure, EIA0, IMSI paging and others) are tracked in [docs/ANALYZERS.md](docs/ANALYZERS.md).

### Install safety gate

```mermaid
flowchart TD
    A["orx doctor<br/>device found, firmware recorded"] --> S["Root shell only, no writes<br/>(installer util orbic-shell)"]
    S --> B{"Verified full backup?<br/>MTD dumps + SHA-256 on host and off-repo"}
    B -- no --> C["orx backup"] --> B
    B -- yes --> D["Block OTA updates"]
    D --> E["Upstream network installer<br/>(installer orbic)"]
    E --> F["orx install: patched daemon + config"]
    F --> G{"orx verify<br/>:8080 up, recording, survives reboot"}
    G -- fail --> H["orx restore<br/>stock misc-daemon, remove daemon"]
    G -- pass --> I["Done"]
```

## Roadmap

<p align="center">
  <img src="docs/images/release-roadmap.svg" alt="Release timeline from v0.1.0 Foundation through v1.0.0 Baseline to v2.0.0 Enhanced" width="100%" />
</p>

Details, ticket IDs and exit criteria: [ROADMAP.md](ROADMAP.md).

## Repository layout

| Path | Contents |
|---|---|
| `upstream/` | EFForg/rayhunter submodule, pinned to `v0.13.0`; never edited |
| `patches/` | `series` plus `NNNN-*.patch` files tagged `[UPSTREAM]` or `[LOCAL]` |
| `crates/orx-cli/` | the `orx` host tool |
| `scripts/` | build: `apply-patches.sh`, `build.sh`, `sync-upstream.sh`, `gen-assets.sh`; device: read-only `orbic-shell.py`, `orbic-backup.py`, `orbic-ui-read.py`, `recon/*.cmds`; state-changing `orbic-open-shell.py` (starts the `:24` listener) and `orbic-ota-block.py` (`--apply`, backup-gated); analysis: `soak.py`, `calib-run.sh`, `calib-snapshot.py`, `scat-crosscheck.sh`; the vendored PR reviewer `agy-review*.sh` |
| `device/` | on-device configuration (`config/config.orbic.toml`) |
| `re/` | reverse-engineering notes (no firmware binaries) |
| `backups/` | local-only device backups (gitignored) |
| `assets/`, `docs/images/` | artwork, icons and diagrams |
| `docs/`, `ref-docs/`, `to-dos/` | specification, research corpus, phase plans |

## Documentation

| Topic | Document |
|---|---|
| Current state, risks, next steps | [PROJECT-STATUS.md](PROJECT-STATUS.md) |
| Releases v0.1.0 to v3.0.0, tickets T-OR-001 to T-OR-171 | [ROADMAP.md](ROADMAP.md) |
| Architecture and decisions | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), [docs/adr/](docs/adr/) |
| Device facts (measured vs TBD) | [docs/DEVICE-PROFILE.md](docs/DEVICE-PROFILE.md) |
| Backup, recovery, install | [docs/BACKUP-AND-RECOVERY.md](docs/BACKUP-AND-RECOVERY.md), [docs/INSTALL.md](docs/INSTALL.md) |
| Configuration and analyzers | [docs/CONFIGURATION.md](docs/CONFIGURATION.md), [docs/ANALYZERS.md](docs/ANALYZERS.md) |
| Host data pipeline (pull/reanalyze, SCAT cross-decode) | [docs/HOST-PIPELINE.md](docs/HOST-PIPELINE.md) |
| Cell database, GPS maps, evidence bundles (v2.4.0) | [docs/CELL-DATABASE.md](docs/CELL-DATABASE.md) |
| Build, patches, CI, testing, performance | [docs/BUILD.md](docs/BUILD.md), [docs/PATCH-POLICY.md](docs/PATCH-POLICY.md), [docs/CI.md](docs/CI.md), [docs/TESTING.md](docs/TESTING.md), [docs/PERFORMANCE.md](docs/PERFORMANCE.md) |
| Security model, RE method, releases | [docs/SECURITY-MODEL.md](docs/SECURITY-MODEL.md), [docs/RE-METHODOLOGY.md](docs/RE-METHODOLOGY.md), [docs/RELEASE-PROCESS.md](docs/RELEASE-PROCESS.md) |
| Research corpus | [ref-docs/](ref-docs/) (upstream, install, hardware, firmware, DIAG/QMDL, detection literature, legal) |
| Phase and sprint plans | [to-dos/](to-dos/) |

## Scope and legal

Rayhunter is receive-only: it reads the hotspot's own modem diagnostics and never transmits on
licensed spectrum. Captures can contain identifiers (IMSI, IMEI); treat them as personal data.
See [ref-docs/legal-and-ethics.md](ref-docs/legal-and-ethics.md). This is not legal advice.

Modifying the device can brick it. This project's procedures require a verified full backup
before any write.

## License

GPL-3.0-or-later, matching upstream Rayhunter (GPL-3.0). See [LICENSE](LICENSE). Rayhunter is a
project of the Electronic Frontier Foundation; this project is independent and not affiliated
with or endorsed by EFF or Orbic.
