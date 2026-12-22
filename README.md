<p align="center">
  <img src="assets/icons/transparent/orx-icon-transparent-256.png" alt="Orbic-Rayhunter icon" width="140" />
</p>

<h1 align="center">Orbic-Rayhunter</h1>

<p align="center">
  <img src="assets/branding/banner-1500x500.png" alt="A pocket hotspot inspecting nearby cell towers, one highlighted as suspicious" width="100%" />
</p>

<p align="center">
<a href="https://github.com/doublegate/Orbic-Rayhunter/releases/latest"><img src="https://img.shields.io/github/v/release/doublegate/Orbic-Rayhunter?label=release&color=3fb950" alt="Latest release"></a> <a href="https://github.com/doublegate/Orbic-Rayhunter/actions/workflows/ci.yml"><img src="https://github.com/doublegate/Orbic-Rayhunter/actions/workflows/ci.yml/badge.svg" alt="CI"></a> <a href="https://github.com/doublegate/Orbic-Rayhunter/actions/workflows/docs.yml"><img src="https://github.com/doublegate/Orbic-Rayhunter/actions/workflows/docs.yml/badge.svg" alt="Docs"></a> <a href="https://github.com/doublegate/Orbic-Rayhunter/actions/workflows/security.yml"><img src="https://github.com/doublegate/Orbic-Rayhunter/actions/workflows/security.yml/badge.svg" alt="Security"></a><br/>
<a href="#support-matrix"><img src="https://img.shields.io/badge/device-Orbic%20RC400L%20(MDM9207)-475569.svg" alt="Device: Orbic RC400L (MDM9207)"></a> <a href="https://github.com/EFForg/rayhunter/releases/tag/v0.13.0"><img src="https://img.shields.io/badge/upstream-Rayhunter%20v0.13.0-0ea5e9.svg" alt="Upstream: Rayhunter v0.13.0"></a> <a href="rust-toolchain.toml"><img src="https://img.shields.io/badge/rust-1.98.0-f97316.svg?logo=rust" alt="Rust 1.98.0"></a> <a href="Cargo.toml"><img src="https://img.shields.io/badge/unsafe__code-forbid-16a34a.svg" alt="unsafe_code: forbid"></a><br/>
<a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg" alt="License: GPL-3.0-or-later"></a> <a href="#scope-safety-and-legal"><img src="https://img.shields.io/badge/detection-passive%20%2F%20receive--only-22c55e.svg" alt="Detection: passive, receive-only"></a>
</p>

Install, harden and extend [EFF Rayhunter](https://github.com/EFForg/rayhunter), a passive
IMSI-catcher (cell-site simulator) detector, on the **Orbic Speed RC400L** LTE hotspot.

Rayhunter reads the hotspot modem's own diagnostic log and warns when the cellular network behaves
the way a fake base station does: asking for your phone's permanent identity, turning off
encryption, pushing you onto older networks. This project adds the pieces needed to run it well on
one specific device: a reversible, backup-gated install, extra detectors, a host tool for the
whole lifecycle, and the device research behind it.

It is an **overlay, not a fork**. Upstream Rayhunter is pinned as a git submodule, and this project
keeps its changes as an ordered patch series. Generic patches are tagged `[UPSTREAM]` so they can be
offered back to EFF.

## Status

The latest release is on the [Releases page](https://github.com/doublegate/Orbic-Rayhunter/releases/latest).
It runs on real hardware (`ORB400L_V1.2.0_BVZRT`). What is installed on the reference unit right
now, how it was verified, and what is in progress are in [PROJECT-STATUS.md](PROJECT-STATUS.md).
Release-by-release history is in [CHANGELOG.md](CHANGELOG.md), and planned work is in
[ROADMAP.md](ROADMAP.md).

Several of the newer detectors are off by default. They have been checked against recorded data
for false alarms, but not yet against a real attacker, which needs a shielded test lab
([docs/LAB-VALIDATION.md](docs/LAB-VALIDATION.md)).

## What you get

### Detection

- Upstream Rayhunter's heuristics, plus detectors for:
  - identity-forcing NAS reject causes;
  - null integrity and null ciphering;
  - authentication failures and IMSI paging;
  - cell-identity changes and serving-cell power jumps;
  - SIB2 changes without a new value tag;
  - RACH timing advance;
  - the Marlin identity-exposure ratio;
  - a combined "catcher score";
  - 2G/3G signalling checks.
- Each detector lists its indicator, severity and calibration status in
  [docs/ANALYZERS.md](docs/ANALYZERS.md) and [docs/DETECTION-HEURISTICS.md](docs/DETECTION-HEURISTICS.md).
- Serving and neighbour cell measurements, LTE MAC frames in pcap exports, and selectable capture
  profiles.

### On the device

- A web UI on port 8080 with recordings, warnings, system status and a light/dark theme. Optional
  HTTP Basic Auth protects it.
- On-screen display modes, from a single status line to a live status card. There is an optional
  takeover of the stock screen.
- Alerts through [ntfy](https://ntfy.sh) or a webhook, with debounce and retry.
- Recording retention, storage limits and daemon supervision.

### On the host: the `orx` tool

- Detect the device, back it up, install, verify and uninstall. Commands that write to the device
  are gated: `install`, `uninstall` and `harden --apply` on a verified full backup (every
  archive's size and SHA-256 must match its manifest), `alert set
  --apply` on a snapshot of the config it changes, and `purge --apply` on a verified local copy of
  the recordings unless you pass `--force`.
- Pull recordings incrementally and re-analyze them with newer detectors.
- A long-term cell database (serving and neighbour cells, RSRQ, broadcast bands, SIB2 versions,
  each recording's device facts), a known-cell cross-check against OpenCelliD and beaconDB exports,
  and GPS track import with GeoJSON maps of cells and warnings. Positions come from a GPS log, or
  from a companion phone over the hotspot when the web UI has a login password set.
- Shareable evidence bundles: signed, hash-chained, and free of capture bytes.
- A cross-decode check of our parser against [SCAT](https://github.com/fgsect/scat) and
  [QCSuper](https://github.com/P1sec/QCSuper).

### Safety

- Blocks over-the-air firmware updates (`scripts/orbic-ota-block.py`, backup-gated) and clears
  the stock setuid root shell; `orx harden` assesses both and applies the latter
  ([docs/STOCK-HARDENING.md](docs/STOCK-HARDENING.md)).
- Firmware-level changes stay on spare units until a restore path is proven
  ([docs/FIRMWARE-MODIFICATION.md](docs/FIRMWARE-MODIFICATION.md)).

## Support matrix

| Device | Firmware | Upstream pin | Status |
|---|---|---|---|
| Orbic Speed RC400L (Verizon), Qualcomm MDM9207 | `ORB400L_V1.2.0_BVZRT` | Rayhunter v0.13.0 | supported, installed and verified on hardware |

The RC400L is LTE-only (no 5G). Other firmware builds and other Rayhunter devices are out of scope.

## Quick start

**Install on a device.** Follow [docs/INSTALL.md](docs/INSTALL.md) in order. It takes you through
a preflight check, a verified full backup, the upstream installer, `orx install` with the patched
daemon, and a health check. The backup is not optional: the procedures refuse to write without it.

**Build from source.**

```sh
git clone --recurse-submodules https://github.com/doublegate/Orbic-Rayhunter
cd Orbic-Rayhunter
cargo run -p orx-cli -- doctor     # find the Orbic over USB and probe its web UIs
scripts/apply-patches.sh           # stage upstream + patches/ in build/rayhunter
scripts/build.sh devel             # armv7 musl daemon + rootshell into dist/
```

Build details are in [docs/BUILD.md](docs/BUILD.md), and the host gate (format, lint, tests) is in
[docs/TESTING.md](docs/TESTING.md). Release binaries (`orx` for x86_64 Linux, the daemon,
`SHA256SUMS`) are attached to each release.

## The `orx` tool

| Area | Commands |
|---|---|
| Device | `doctor`, `check`, `status`, `rescue` (read-only); `backup`, `verify`; `install`, `uninstall` (backup-gated, dry-run unless `--apply`) |
| Hardening and alerts | `harden` (assess; `--apply` is backup-gated); `alert status`, `alert test`, `alert set` |
| Recordings | `pull-logs`, `reanalyze`, `purge` (`--apply` needs a verified pull; `--force` deletes without one) |
| Data platform | `cells`, `gps`, `map`, `bundle`, `interop` ([docs/CELL-DATABASE.md](docs/CELL-DATABASE.md)) |

Run `orx --help` for every option. The API password is read from `ORX_API_PASSWORD_FILE` or
`ORX_API_PASSWORD` and never from the command line.

## How it works

`upstream/` (Rayhunter at a pinned tag) and `patches/` (an ordered series, each patch tagged
`[UPSTREAM]` or `[LOCAL]`) are staged into `build/rayhunter`. The result is cross-compiled for
`armv7-unknown-linux-musleabihf` with upstream's own toolchain. `orx` installs the daemon on the
device and works with its recordings from the host. The full picture is in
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

### Install safety gate

```mermaid
flowchart TD
    A["orx doctor<br/>device found, firmware recorded"] --> B{"Verified full backup?<br/>orx backup + orx verify"}
    B -- no --> C["orx backup"] --> B
    B -- yes --> D["Block OTA updates<br/>orbic-ota-block.py --apply"]
    D --> E["Upstream network installer<br/>(installer orbic)"]
    E --> F["orx install --apply<br/>patched daemon + config"]
    F --> G{"Health check (orx check)<br/>:8080 up, recording, survives reboot"}
    G -- fail --> H["orx uninstall --apply<br/>stock misc-daemon restored"]
    G -- pass --> I["Done"]
```

## Scope, safety and legal

- **Receive-only.** Rayhunter reads the hotspot's own modem diagnostics and never transmits on
  licensed spectrum. Lab work with a test base station happens only in a shielded or cabled setup.
- **Captures are personal data.** Recordings and pcaps contain the SIM's IMSI and the device's
  IMEI, and with the `full` capture profile your own traffic too. Keep them private. To share what
  a recording showed, use an evidence bundle (`orx bundle`), which carries no capture bytes.
- **The device can be bricked.**
  - Install, uninstall and hardening writes require a verified, checksummed file-level backup
    in which every archive verifies. Install and hardening can be undone from a backup taken
    before them; `uninstall` returns the stock boot script and removes the installed files, so a
    configuration you want to keep must be backed up again before you uninstall.
  - `alert set` snapshots the config it changes; `purge` deletes recordings for good, so keep a
    verified pull (it requires one unless you pass `--force`).
  - A corrupted `boot` partition has been recovered over EDL with QFirehose, from a verified full
    backup ([docs/EDL-NAND-RECOVERY.md](docs/EDL-NAND-RECOVERY.md)). No other partition has been
    restored this way, so do not count on it for general flash corruption.
  - Boot images are signature-checked, so *modified* firmware stays limited to spare units
    ([docs/BACKUP-AND-RECOVERY.md](docs/BACKUP-AND-RECOVERY.md)).
- See [ref-docs/legal-and-ethics.md](ref-docs/legal-and-ethics.md). This is not legal advice.

## Documentation

| Topic | Document |
|---|---|
| Current state, risks, next steps | [PROJECT-STATUS.md](PROJECT-STATUS.md) |
| Release history | [CHANGELOG.md](CHANGELOG.md) |
| Plan and tickets (`T-OR-NNN`) | [ROADMAP.md](ROADMAP.md), [to-dos/](to-dos/) |
| Install, backup and recovery | [docs/INSTALL.md](docs/INSTALL.md), [docs/BACKUP-AND-RECOVERY.md](docs/BACKUP-AND-RECOVERY.md), [docs/NAND-BACKUP.md](docs/NAND-BACKUP.md), [docs/EDL-NAND-RECOVERY.md](docs/EDL-NAND-RECOVERY.md) |
| Configuration | [docs/CONFIGURATION.md](docs/CONFIGURATION.md), [docs/DIAG-TAP.md](docs/DIAG-TAP.md) (raw DIAG stream for SCAT/QCSuper) |
| Detectors | [docs/ANALYZERS.md](docs/ANALYZERS.md), [docs/DETECTION-HEURISTICS.md](docs/DETECTION-HEURISTICS.md), [docs/LAB-VALIDATION.md](docs/LAB-VALIDATION.md) |
| Host tooling and data | [docs/HOST-PIPELINE.md](docs/HOST-PIPELINE.md), [docs/CELL-DATABASE.md](docs/CELL-DATABASE.md) |
| Security and hardening | [SECURITY.md](SECURITY.md), [docs/SECURITY-MODEL.md](docs/SECURITY-MODEL.md), [docs/STOCK-HARDENING.md](docs/STOCK-HARDENING.md) |
| Architecture and decisions | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), [docs/adr/](docs/adr/) |
| Device facts | [docs/DEVICE-PROFILE.md](docs/DEVICE-PROFILE.md), [docs/FIRMWARE-MODIFICATION.md](docs/FIRMWARE-MODIFICATION.md) |
| Building, patches, CI, testing | [docs/BUILD.md](docs/BUILD.md), [docs/PATCH-POLICY.md](docs/PATCH-POLICY.md), [docs/UPSTREAM-SUBMISSION.md](docs/UPSTREAM-SUBMISSION.md), [docs/CI.md](docs/CI.md), [docs/TESTING.md](docs/TESTING.md), [docs/PERFORMANCE.md](docs/PERFORMANCE.md), [docs/RELEASE-PROCESS.md](docs/RELEASE-PROCESS.md) |
| Reverse engineering and research | [docs/RE-METHODOLOGY.md](docs/RE-METHODOLOGY.md), [ref-docs/](ref-docs/) (dated, immutable; corrections are separate errata files) |

## Repository layout

| Path | Contents |
|---|---|
| `upstream/` | EFForg/rayhunter submodule, pinned to `v0.13.0`; never edited |
| `patches/` | `series` plus `NNNN-*.patch` files tagged `[UPSTREAM]` or `[LOCAL]` |
| `crates/orx-cli/` | the `orx` host tool |
| `device/` | on-device configuration templates |
| `scripts/` | patch staging and builds; device helpers (most read-only; `orbic-open-shell.py` and `orbic-ota-block.py --apply` change the device); analysis and calibration tools |
| `docs/`, `ref-docs/`, `to-dos/` | specification, research corpus, phase plans |
| `re/` | reverse-engineering notes (never firmware binaries) |
| `assets/`, `docs/images/` | artwork, icons and diagrams |
| `backups/`, `data/` | local only, gitignored: device backups, recordings and the cell database |

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md). Report
security issues privately as described in [SECURITY.md](SECURITY.md). Never attach captures,
dumps or identifiers to an issue.

## License

GPL-3.0-or-later, matching upstream Rayhunter (GPL-3.0). See [LICENSE](LICENSE). Rayhunter is a
project of the Electronic Frontier Foundation; this project is independent and not affiliated
with or endorsed by EFF or Orbic.
