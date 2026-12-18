# Security Model

Threat model for Rayhunter on the Orbic RC400L as installed by this project, and the mitigations
mapped to v1.6 tickets (T-OR-081..T-OR-088, [ROADMAP.md](../ROADMAP.md)). Vulnerability reporting:
[SECURITY.md](../SECURITY.md).

## Assets

| Asset | Where | Why it matters |
|---|---|---|
| Captures (QMDL, ndjson, PCAP) | `/data/rayhunter/qmdl/`, host archives | contain IMSI, IMEI, GUTI, cell IDs with timestamps (location history), other subscribers' S-TMSIs in paging, possibly user IP traffic via 0x11EB ([ref-docs/legal-and-ethics.md](../ref-docs/legal-and-ethics.md) section 5.1) |
| GPS records | `<entry>-gps.ndjson` when `gps_mode` is on | precise location history |
| Device backups | `backups/`, off-repo copy | IMEI, NV/RF calibration, keys, Wi-Fi credentials, admin password ([BACKUP-AND-RECOVERY.md](BACKUP-AND-RECOVERY.md)) |
| Stock admin password | device; equals the Wi-Fi password on Verizon units | grants root through the web-UI injection the installer uses |
| Wi-Fi AP key | device | network access to every service below |
| Notification secrets | `ntfy_url` topic, `ntfy_auth`, `gotify_token`, `webhook_url`, WebDAV password in `config.toml` (v1.2.0 adds the notification credentials; `GET /api/config` returned the WebDAV password, and `POST` could repoint the uploads, through v2.4.1, T-OR-225); Wi-Fi client credentials in `wpa_sta.conf` | topic/URL disclosure lets others read or spoof alerts; a leaked `ntfy_auth`/`gotify_token`/webhook token authenticates to the sink |
| Device integrity | rootfs, init scripts, daemon binary | a tampered daemon can hide detections or exfiltrate captures |
| Detection integrity | analyzers, display, notifications | the user's safety decisions depend on alerts being present and accurate |
| Host | the machine running `orx` and the upstream installer | holds backups and the admin password during install |

## Adversaries

| Adversary | Capability | Goal |
|---|---|---|
| Cell-site simulator operator | RF access; may attempt DoS, downgrade, identity catching | avoid detection, identify the user |
| Hotspot LAN client | any device that joins the AP (shared, guessed or default Wi-Fi key) | read captures, change config, disable analyzers or notifications, gain root |
| Wi-Fi client-mode LAN peer | devices on the upstream network when `wifi_enabled = true` | same as a hotspot client, since the API binds `0.0.0.0` |
| Physical-access attacker | holds the device briefly; USB access | root via USB AT/ADB paths, copy captures |
| Notification or WebDAV operator | receives payloads | learns alert timing; with WebDAV, the captures |
| Supply chain | upstream release, our release, build dependencies, GitHub account | ship a modified daemon |
| Carrier OTA | pushes firmware | remove the install, close the root path, change behavior |
| Operator error | the maintainer or user | data loss, bricked unit, leaked identifiers |

## Attack surface

| Surface | Exposure | Source |
|---|---|---|
| Stock GoAhead web admin (80/443) | login plus command injection in `/action/SetRemoteAccessCfg` gives a root shell to anyone with the admin password; no CVE assigned | [ref-docs/orbic-firmware-v1.2.0.md](../ref-docs/orbic-firmware-v1.2.0.md) section 6 |
| `nc` shell on port 24 | unauthenticated root shell while the listener runs (`busybox nc -ll -p 24 -e /bin/sh`); started by the installer and by `util orbic-shell`; empirically NOT reboot-persistent on this unit (absent after an install reboot) | [ref-docs/rayhunter-install-orbic.md](../ref-docs/rayhunter-install-orbic.md) section 3.2 |
| `nc` file transfer on port 8081 | unauthenticated write while a transfer listener runs. `orx install`/`uninstall` open a **one-shot, watchdog-bounded** root-owned `nc -l` on `0.0.0.0:8081` for each file (the window is the caller's timeout, clamped 30 s..30 min), staged through an internal `.ncpart` that is renamed onto the `.orx-new` staging file only when nc exits cleanly AND the received byte count exactly equals what was sent (a wrong-LENGTH peer write is discarded by the `wc -c` size gate before any rename); `send_file` then verifies SHA-256 on the `.orx-new` file, and `install::execute` does the final atomic `mv` onto the live path only after that passes (a same-length wrong payload is caught here). A pre-connect peek fails closed on a stale/failed listener. Residual: the listener binds all interfaces (incl. Wi-Fi) for a watchdog-bounded window; a peer connecting first can waste one transfer, and up to the window's worth of unthrottled writes into `.ncpart` could fill the small `/` UBIFS rootfs before the watchdog fires. Tightening the bind (USB-only `-s`) and the window is the open Phase 4 to-do item `T-OR-036d` (not yet a ROADMAP ticket) | [ref-docs/rayhunter-install-orbic.md](../ref-docs/rayhunter-install-orbic.md) section 3.3 |
| `/bin/rootshell` (USB installer only) | setuid root: any local process becomes root | [ref-docs/rayhunter-upstream-overview.md](../ref-docs/rayhunter-upstream-overview.md) section 1 |
| `AT+SYSCMD` via `atfwd_daemon` | root command execution without authentication over the USB AT interface (PID f601 / f622) | [ref-docs/orbic-firmware-v1.2.0.md](../ref-docs/orbic-firmware-v1.2.0.md) section 5 |
| ADB (f601 / f622) | shell over USB (in f622 the unprivileged `shell` user, uid 2000, measured 2026-12-16; root stays one `AT+SYSCMD` away); persistent if the USB installer was used | [ref-docs/orbic-rc400l-hardware.md](../ref-docs/orbic-rc400l-hardware.md) section 3 |
| Rayhunter HTTP API on `0.0.0.0:8080` | **unauthenticated by default** (v1.7.0, T-OR-081, adds optional HTTP Basic Auth via `[api_auth]`; when unset, as before): download all recordings, delete them, read and write config (including `ntfy_url`, WebDAV, analyzer toggles, `wifi_enabled`), trigger Wi-Fi scans, set clock offset, force display state | [ref-docs/rayhunter-upstream-overview.md](../ref-docs/rayhunter-upstream-overview.md) sections 3.3, 7 |
| Notification and WebDAV egress | plain HTTP POST to a configured URL; topic-in-URL secrecy; WebDAV basic auth | [ref-docs/rayhunter-upstream-overview.md](../ref-docs/rayhunter-upstream-overview.md) section 6 |
| Update checker | polls GitHub `releases/latest` every 6 h when enabled; display only, no install | [ref-docs/rayhunter-upstream-overview.md](../ref-docs/rayhunter-upstream-overview.md) section 6 |
| Install and update path | release zips verified by `.sha256` from the same GitHub release; no signatures (T-OR-085, realized by T-OR-168 in v3.0.0). `orx install` verifies the daemon against the `SHA256SUMS` beside it and refuses an unverifiable daemon unless `--allow-unverified` (spare units only) is given (`crates/orx-cli/src/install.rs`, `main.rs`). Since v1.10.0 `release.yml` creates releases as drafts, and the release checklist compares the rebuilt daemon's SHA-256 with the on-device-tested build before publishing ([RELEASE-PROCESS.md](RELEASE-PROCESS.md) step 9). A checksum from the same release protects against corruption, not against a compromised release account | [ref-docs/rayhunter-install-orbic.md](../ref-docs/rayhunter-install-orbic.md) section 2 |
| Carrier OTA | on-demand updater is `oma_dm`+`dmclient`+`mdm-daemon` (no persistent daemon); auto-FOTA off in `fota_cfg.xml`; T-OR-018 renames the three to `.orx-disabled` (NAND-image confirmed). Newer builds up to V1.3.2 exist | [ref-docs/orbic-firmware-v1.2.0.md](../ref-docs/orbic-firmware-v1.2.0.md) sections 1-2; [ref-docs/orbic-nand-image-re-2026-11-28.md](../ref-docs/orbic-nand-image-re-2026-11-28.md) |
| Parsers | RRC/NAS/DIAG parsing of attacker-controlled over-the-air input in the daemon | [ref-docs/qualcomm-diag-qmdl.md](../ref-docs/qualcomm-diag-qmdl.md) section 6 |

Important consequence: on the stock firmware, anyone who knows the admin password (by default the
Wi-Fi password) already has root through the vendor web UI, independent of Rayhunter. The
Rayhunter API, when left unauthenticated (the default), lowers the bar further: any LAN client can
disable detection or redirect notifications without any password. Setting `[api_auth]` (v1.7.0,
T-OR-081) closes that specific gap for same-network clients, but over plaintext LAN HTTP it is not
a confidential channel, so the Wi-Fi key remains the primary boundary.

## Captured identifiers

- Captures are personal data of the owner and, through paging and possibly 0x11EB, of
  bystanders. Default local; no telemetry. Raw captures are never shared: no byte-level scrubber can
  guarantee removing bit-packed identifiers. Share an evidence bundle instead (`orx bundle`,
  T-OR-145, v2.4.0): the regenerated report built from allowlisted fields, a redacted config and the
  capture's hash, with no capture bytes, refused if any file matches an identifier, cell-value,
  coordinate or path pattern ([CELL-DATABASE.md](CELL-DATABASE.md#evidence-bundles-t-or-145)).
- The cell database, GPS track and maps (`orx cells`, `orx gps`, `orx map`, v2.4.0) locate the unit.
  They live under the gitignored `data/` tree, created `0700`/`0600` with `O_EXCL` temporary files,
  and are never shared as they are.
- Analyzers never write IMSI, IMEI, GUTI or S-TMSI into event messages ([ANALYZERS.md](ANALYZERS.md)).
- 0x11EB (user IP traffic) is **not yet verified** on the device: T-OR-019 needs an active SIM
  (this unit's SIM is refused at attach), and dropping it from the default build if it carries
  user traffic (T-OR-029) is open. Until then, `capture_profile = "signalling"` (T-OR-067) drops
  0x11EB together with the physical-layer codes; the RRC/NAS it keeps still carry identifiers
  ([CONFIGURATION.md](CONFIGURATION.md)).
- Captures can be seized or subpoenaed; users at risk should treat the device as a location log
  ([ref-docs/legal-and-ethics.md](../ref-docs/legal-and-ethics.md) section 5.2).

## Mitigations

| Threat | Mitigation | Ticket | Until then |
|---|---|---|---|
| LAN client uses the API | **landed (v1.7.0):** optional HTTP Basic Auth via `[api_auth]` (patch 0033) — off by default, enforced on all API + UI routes when a non-empty (non-whitespace) password is set, with an `Origin`-based CSRF check rejecting cross-origin state-changing requests (it fails closed: a repeated or non-UTF-8 `Origin`, a non-`http://` scheme, or a missing or duplicated `Host` counts as cross-origin; only a request with no `Origin` at all, as CLI tools send, is let through; an empty authority such as `Origin: http://` is cross-origin, and an explicit default port `:80` on either side is ignored when comparing). An unset, empty or whitespace-only password means no auth, everywhere. A configured `bind_address` that cannot be bound yet is retried in the background and never widened to `0.0.0.0`. A config-parse error is reported by line and column only, never echoing the document (including `[api_auth]`), and the daemon's `Config` `Debug` output redacts every secret key; `orx` sends it from `ORX_API_PASSWORD_FILE`/`ORX_API_PASSWORD`. Bearer-token alternative is T-OR-125 | T-OR-081 | set `[api_auth]`; still keep a strong, unique Wi-Fi key (plaintext HTTP is not a confidential channel) and no untrusted clients on the AP |
| API reachable from the Wi-Fi client network | **bind address landed (v1.5.0, patch 0028)**: `bind_address` selects the destination address only (Linux weak host model), so it narrows exposure but is not an interface filter; interface restriction is not done. Fail-open by design: an **unparsable** `bind_address` is logged as an error and falls back to `0.0.0.0` so the daemon keeps recording (an unbindable but valid one is retried and never widened) | T-OR-082 | `wifi_enabled = false`; check the daemon log for a `bind_address` error after any config change |
| Lingering port 24 / 8081 listeners; setuid rootshell | **landed (v1.6.0):** `orx check` asserts :24/:8081 closed over TCP (fails closed); `orx harden` adds the shell-side view (setuid `/bin/rootshell`, the `:8081` transfer listener -- not `:24`, which it runs over -- and OTA) and `--apply --backup-dir` clears the setuid bit (removal path) after snapshotting the undo. See [STOCK-HARDENING.md](STOCK-HARDENING.md) | T-OR-083 | also spot-check `nmap -Pn -p 24,8081 192.168.1.1` after install/reboot |
| Admin password equals Wi-Fi key; stock remote-access settings | **landed (v1.6.0):** [STOCK-HARDENING.md](STOCK-HARDENING.md) — because `/action/SetRemoteAccessCfg` is a RE-confirmed *post-auth* root injection, a strong admin password distinct from the Wi-Fi key is the pivotal control (guidance in [STOCK-HARDENING.md](STOCK-HARDENING.md); `orx doctor`'s printed advisory covers the OTA path, T-OR-086) | T-OR-084 | strong, unique Wi-Fi key and admin password |
| Tampered release artifacts | signed releases; `orx` verifies signatures before install (**open**, realized by T-OR-168 in v3.0.0). Landed meanwhile: draft releases plus a daemon fingerprint check against the tested build before publishing (v1.10.0); `orx install` refuses a daemon missing from or mismatching `SHA256SUMS` | T-OR-085 | verify `SHA256SUMS` and build from source when in doubt |
| Unwanted updates (Rayhunter or carrier) | **landed (v1.6.0):** update-path documented in [STOCK-HARDENING.md](STOCK-HARDENING.md) (Rayhunter's checker is display-only; `orx` never installs unattended); `orx doctor` prints the OTA posture and `orx harden` verifies the live block — the T-OR-018 block renames `oma_dm`/`dmclient`/`mdm-daemon` to `.orx-disabled` (NAND-image confirmed) | T-OR-086 | `auto_check_updates = false`; OTA block (T-OR-018) |
| Secrets readable on device | restrictive permissions for `config.toml` and `wpa_sta.conf`: the daemon clears group/other bits on `config.toml` without following a symlink (patch 0029) and, since v1.10.0, reads it through that same descriptor (0040, `tighten_secret_file` in `daemon/src/config.rs`). `wpa_sta.conf`, which holds the Wi-Fi client PSK, is owner-only from creation since v2.0.0 (patch 0050, T-OR-198): the daemon writes a temporary file unique to each write, created exclusively with mode 0600 and `O_NOFOLLOW`, and renames it over the target. The rename never writes through a symlink, and because each write has its own temporary file, overlapping config saves cannot corrupt it (before it, the `wifi-station` crate 0.10.1 wrote it with the default mode and chmod'ed it 0600 afterwards, so the key was briefly readable under the umask); `GET /api/config` redacts `wifi_password`, `ntfy_auth`, `gotify_token`, `webhook_url` (v1.2.0); a config write that omits a redacted secret preserves it, but **drops** it if its endpoint URL changes, so the unauthenticated config API cannot repoint a URL and harvest the stored credential; the daemon strips the destination URL from a notification transport error before logging it; notification requests **do not follow HTTP redirects** (`reqwest` keeps `Authorization` off a cross-origin 30x but not a custom `X-Gotify-Key`, so a captive portal or redirecting proxy cannot exfiltrate the Gotify token), and a `gotify_url` query/fragment is dropped so a `?token=` cannot ride along | T-OR-087 | do not configure WebDAV; keep the ntfy topic private; prefer `https` sinks |
| Vulnerable daemon dependencies (supply chain) | **landed (v1.10.0):** the daemon's `Cargo.lock` is refreshed past the 20 RustSec vulnerabilities inherited from upstream v0.13.0 (patch 0049: rustls, rustls-webpki, serde_json, url, tokio, ...), and the `daemon-audit` CI job runs `cargo audit` over the staged daemon workspace, blocking on any vulnerability not listed with a reason in `.github/daemon-audit-ignore.txt`, and on yanked crates. An entry excepts one exact (advisory, crate, version): the same advisory in any other version, such as the firmware's own rustls-webpki line, still fails, and a stale or mistyped entry fails too. The listed ones are not in the shipped firmware daemon (`pq-tls` build): the devel `rustcrypto-tls` backend, the host installer and installer-gui. The job enforces this: it fails if a listed crate version appears in the firmware daemon's dependency tree. The orx-cli lockfile keeps its own audit | T-OR-197 | an advisory published after a release is only caught by the weekly scheduled run; the excepted rustls-webpki 0.102.8 advisories still affect the `devel` build (`rustcrypto-tls`), which is for development only; unsound advisories warn without blocking (glib 0.18, installer-gui only) |
| Device-supplied counts sizing allocations | **landed (v1.10.0):** patch 0048 bounds four counts read from DIAG bytes (container entries and entry length, UMTS-NAS length, ML1 neighbour cells) that made the parser reserve up to 128 GiB (process abort) or 2-4 GB (a panic on the 32-bit device) before reading. Container entry counts and lengths must also fit the bytes actually received, and the count is capped at 327,680 so the entry reservation stays within the 10 MiB read buffer; what is reserved is bounded by what was read | T-OR-197 (with T-OR-130) | a full 10 MiB read of minimal entries still costs up to ~5 MiB of entry headers on the device, proportional to real input |
| Model drift | **v1.6.0 review done:** this model was reviewed against the v1.5.0 NAND-image RE (see the pre-release audit note below); the attack surface, OTA block, and secure-boot posture were confirmed or sharpened from the extracted firmware. **v2.0.0 audit done (T-OR-104):** every claim re-checked against the v2.0.0 code, see [the 2026-12-08 audit](#audit-2026-12-08-v200-t-or-104) | T-OR-088, T-OR-104 | this document |
| Parser crashes on hostile input | upstream fuzzing fixes (v0.9.0); golden and malformed vectors in the harness | T-OR-051 | none beyond upstream |
| Detection suppressed by DoS or downgrade | analyzers for rejects and legacy-RAT steering | T-OR-052, T-OR-057, T-OR-064 | upstream analyzers |
| Bricking or data loss by operator error | backup gate in every write command | T-OR-035 | manual backup gate |

## Pre-release audit (v1.6.0, 2026-11-28)

This model was reviewed (T-OR-088) against the full v1.5.0 NAND-image reverse engineering
([ref-docs/orbic-nand-image-re-2026-11-28.md](../ref-docs/orbic-nand-image-re-2026-11-28.md),
its [deep-dive](../ref-docs/orbic-nand-deep-re-2026-11-28.md) and
[errata](../ref-docs/orbic-nand-deep-re-errata-2026-11-28.md); later narrowed by the
[2026-12-07 image errata](../ref-docs/orbic-nand-image-re-errata-2026-12-07.md) and
[deep-dive errata](../ref-docs/orbic-nand-deep-re-errata-2026-12-07.md)). Findings that confirmed or
sharpened the model:

- **GoAhead `/action` is auth-gated; `SetRemoteAccessCfg` is a *post-auth* command injection**
  (ability/role auth in `route.txt`, MD5 hashes in `auth.txt`) — not a pre-auth bypass. This is
  why the admin password (default = Wi-Fi key) is the pivotal control (T-OR-084).
- **OTA block mechanism confirmed:** T-OR-018 renames `oma_dm`/`dmclient`/`mdm-daemon` to
  `.orx-disabled`; the hardened v1.5.0 image ships that way. Auto-FOTA is off in `fota_cfg.xml`.
  `orx harden` verifies this live (T-OR-086).
- **Secure boot is not enforced:** `aboot` is "General Use Test Key" signed and the fuse is unblown
  (`fuse_flag=0`), so the public EG25 9x07 firehose loader authenticates in EDL. Reaching EDL needs
  only the Reset+Power button combo (no hardware test point). This is a prolonged-physical-access
  read path (T-OR-098, read-only backup), not a remote one.
- **The web backend is a separate QMI/DIAG daemon** (`QCMAP_ConnectionManager` over its own IPC);
  GoAhead is one client of a shared OEM IPC bus. An authenticated web session reaches the full
  `qcmap_cm` control surface, reinforcing that an authenticated session is root-equivalent.

No new remotely-exploitable surface was found beyond what this model already lists. T-OR-081
(unauthenticated Rayhunter API) is addressed in v1.7.0 by optional HTTP Basic Auth (`[api_auth]`),
with a Bearer-token alternative tracked as T-OR-125; the remaining residual item is T-OR-085
(unsigned release artifacts).

Known limitations of the v1.7.0 Basic Auth, by design and documented rather than fixed: it is
plaintext over LAN HTTP (not a confidential channel — the Wi-Fi key stays the primary boundary);
there is **no failed-login rate limiting**, so a strong password matters and lockout/backoff is a
possible future hardening; and `[api_auth]` is config-file-only (never settable via the API) so it
cannot be bootstrapped or changed over the unauthenticated config surface.

Out of scope: defending against an attacker with prolonged physical access and the EDL/firehose
read path (reachable via the Reset+Power button combo; secure boot not enforced — T-OR-098), and
modem baseband compromise. Baseband vulnerabilities found during this work go to Qualcomm PSIRT and
the OEM, not to this public repository
([ref-docs/legal-and-ethics.md](../ref-docs/legal-and-ethics.md) section 6).

## Audit 2026-12-08 (v2.0.0, T-OR-104)

Every claim in this document was re-checked against the v2.0.0 code as it stood then: `main` after
PR #70 plus the T-OR-196 patches 0040-0047 (all of which are part of the v1.10.0 build), staged with `scripts/apply-patches.sh` (47 patches). Device-side
claims were checked against the patched daemon tree and init script, not the unit (it was mid-soak).

| Area | Verdict | Evidence |
|---|---|---|
| `:24` root shell and its read-only gate | verified | `scripts/orbic-shell.py` refuses writers, injection, raw flash/kmsg paths, recursion, `diff` directory/glob/`~`/`//` operands and options after a swallowed `--` (self-test); the admin password is read from a mode-600 file, never argv (`scripts/orbic-open-shell.py`, self-test asserts no password flag) |
| `:8081` transfer listener | verified, wording fixed | one-shot, watchdog `listen_secs` = timeout clamped 30..1800 s (`crates/orx-cli/src/transport.rs`); `T-OR-036d` is a Phase 4 to-do item, not a ROADMAP ticket |
| `:8080` API auth (0033) | verified | `[api_auth]` off by default, config-file-only (`daemon/src/config.rs`); no failed-login rate limit (documented limitation) |
| Bind address (0028) | **stale, fixed** | landed in v1.5.0; the unparsable-value fallback to `0.0.0.0` (fail-open, keeps recording) was not stated here |
| Config 0600 (0029, 0040) | verified, updated | `tighten_secret_file` with no-follow tests; 0040 reads through the same descriptor |
| `wpa_sta.conf` mode | **fixed in v2.0.0** for files written by config saves (T-OR-198, patch 0050); a file left loose by an older build is not retightened until the next save. Check with `ls -l /data/rayhunter/wpa_sta.conf` (the Orbic's path); fix with `chmod 600` on it or a config save | `wifi-station` 0.10.1 `config.rs` writes with the default mode, then chmods 0600 |
| Takeover (0039, 0047) | **stale, fixed** | identity is now (PID, start time, `comm`) with `pid > 0` (`display/stock_ui.rs:77,254`); init script keeps the stock UI paused under an orphaned daemon (`dist/scripts/rayhunter_daemon:31`) |
| OTA block | verified | `orx harden` verifies the `.orx-disabled` renames (`crates/orx-cli/src/harden.rs`) |
| Backup-before-write gates | verified | `install`/`uninstall` (`install.rs` `execute` -> `verify::gate`), `harden --apply`, `purge --apply` (verified pull or `--force`), `alert set --apply` (config snapshot) |
| Secrets | verified | API password from env/file only; admin password file-only; gitleaks clean over the full history |
| Captured identifiers | **wrong, fixed** | no `orx scrub` (byte scrubbing cannot be guaranteed); sharing is by capture-free evidence bundles (T-OR-145, v2.4.0); 0x11EB not yet verified (T-OR-019/029 open) |
| Install/release integrity | **stale, fixed** | `orx install` verifies `SHA256SUMS` and refuses an unverifiable daemon without `--allow-unverified`; draft releases + daemon fingerprint check (v1.10.0); signatures still open (T-OR-085 -> T-OR-168) |
| Supply chain: CI | verified | all 34 workflow `uses:` pinned by commit SHA; every CI `cargo` build/test runs `--locked`; the one git dependency (`pycrate-rs`, patch 0012) is pinned by a full 40-hex `rev` |
| Supply chain: daemon dependencies | **gap, closed in v1.10.0** (T-OR-197: patch 0049 and the `daemon-audit` CI job) | CI `cargo audit` scans only the repo-root lockfile (`orx-cli`, no dependencies). The daemon's own `Cargo.lock` (upstream v0.13.0 + patches) is never audited and has 22 RustSec advisories; 7 are in crates the daemon links: `rustls` 0.23.37, `webpki-roots` 1.0.0, `url` 2.5.4, `serde_json` 1.0.151 (with `raw_value` enabled transitively, so RUSTSEC-2026-0650's stack overflow may be reachable through JSON parsing -- not proven), `rsa`, `crypto-bigint`, `curve25519-dalek`. Dependabot does not see that lockfile either |
| Blind spots (overshadowing, 5G, single connection) | verified | unchanged; the RC400L is LTE-only (upstream's own Orbic page is corrected in the v2.1.0 work, T-OR-129) |

Tool results: `cargo audit` on the host lockfile: 0 vulnerabilities; on `build/rayhunter/Cargo.lock`:
22 vulnerabilities, 23 allowed warnings (yanked/unmaintained). (T-OR-197 and the threat table above cite 20: `cargo audit`'s JSON summary counts 20 of the same 22 and omits two it lists.) `gitleaks git` over the full history:
112 commits, no leaks. GitHub: 0 open CodeQL alerts, 0 open Dependabot alerts. `lychee --offline`
over the Markdown: 407 links OK, 0 errors.

Follow-ups, minted 2026-12-08: (1) T-OR-197, **done in v1.10.0** -- refresh the daemon's lockfile in a patch (at least
`rustls` >= 0.23.46, `webpki-roots` >= 1.0.10, `url` >= 2.5.9, `serde_json` >= 1.0.157) and add a
CI `cargo audit` over the staged daemon tree, blocking once clean; (2) T-OR-198, **done in v2.0.0** (patch 0050) -- create `wpa_sta.conf` 0600
from the start (an upstream `wifi-station` change or a daemon-side wrapper).

## Display and input changes (v1.10.0)

The daemon already runs as root. v1.10.0 adds privileged actions on the device's own UI; none
writes to flash, and none takes input from the network.

| Action | Where | Risk | Containment |
|---|---|---|---|
| Read `/dev/input/event*` (all key devices) | patches 0034-0036 | sees every button press | only timing, key code and up/down are used; nothing is logged beyond the device name and role at startup |
| `EVIOCGRAB` the stock UI's input devices, `SIGSTOP`/`SIGCONT`/`SIGKILL` `qt_daemon`, read and drop what is queued in its message FIFO (`/tmp/.qt_pipe`), write panel sysfs (`bl_gpio`, `sleep_mode`) | patches 0039, 0079, 0082, 0084, `stock_ui_takeover` | a frozen stock UI or a dark screen if cleanup fails; a stock UI that replays queued presses on resume (observed once in testing: the unit powered off) | grab before pause, and never pause unless every input device the stock UI has open is grabbed (fail closed); the PID's own `/proc/<pid>/comm` and start time re-checked before every signal, and a PID <= 0 never signalled (0047); the stock UI's inputs re-checked after it is paused, failing closed when `/proc/<pid>/fd` cannot be read; takeover abandoned on any failure, which releases the grab and resumes the stock UI, and the display then falls back to its ordinary button handling; resumed on drop and by the init script after every daemon exit (on `stop`, only after the daemon has released its grab, and never while an orphaned daemon still runs); power-off still reachable (second OK hold). While a detection warning is showing, an ordinary press does not hand the screen to the stock UI (OK keeps turning pages); a Menu press or a 2 s OK hold does, as a deliberate request (0082), the warning is drawn again afterwards, and a new warning ends a menu handover at once. `SIGKILL` is sent only when the vendor watchdog is the parent and will start a fresh instance. The FIFO is emptied before it fills, so the stock programs writing to it never hang on a paused reader, and before a restart, so the new instance does not (0084, T-OR-230); dropped messages are stock status updates, never Rayhunter data, and only a FIFO is ever read. If the stock screen program has not opened its inputs yet at boot, the daemon retries every 2 s for up to 20 s before falling back to the ordinary button handling. A wake press on a dark screen only wakes it and ends any earlier yield window, so it never hands the screen over. Off in the code default and, since v2.4.2, in the Orbic template |
| Write a synthetic Menu key press to the `wps_reset` input device | patch 0039 | could inject a key into the stock UI | only the Menu key code just read from that device, only during a handover the user started with that key: one press, or two when the stock UI has to be woken first, up to about 7 s late after a restart (0084) |
| Status screens show detector names and messages | patch 0035 | identifiers on a physical screen | analyzer messages never contain identifier values; the screens show counts, sizes, times and messages only |

The web UI's new `stock_ui_takeover` option sits behind the same API surface and the same optional
`[api_auth]` as every other config field; an unauthenticated client that can reach the API could
switch the takeover on or off, as it could any other setting. The theme choice is not a config
field at all: it is stored per browser in `localStorage` and never reaches the device.

## Firmware-level findings (v1.9.0, read-only RE)

These change the threat picture for anyone holding root on the unit, including through the
unauthenticated `:24` shell or `atfwd_daemon`'s `AT+SYSCMD` over USB:

- **Boot images are signature-enforced** (T-OR-094): aboot checks the boot image's RSA-2048
  signature unconditionally and the device record has no software unlock, so an attacker cannot
  persist through a modified `boot`/`recovery` image either.
- **The kernel is not a boundary for root.** It loads **unsigned modules** (`CONFIG_MODULES=y`, no
  `CONFIG_MODULE_SIG`) and exposes unrestricted `/dev/mem` and `/dev/kmem`. Root userspace is
  therefore equivalent to kernel code execution, and it persists across reboot through the
  writable root filesystem (init scripts, as Rayhunter's own boot hook does). This is why closing
  `:24` after every use matters.
- **A second firmware-install path** (T-OR-096): the stock web UI's `/action/FirmwareUpgrade`
  writes an uploaded package to `/cache/update.zip`, which recovery installs. It needs the stock
  admin login and a carrier-signed package; the OTA rename block does not cover it (T-OR-175).
- **No stock offline recovery** (T-OR-170): a root-level change that breaks init cannot be repaired
  without EDL, which is itself unproven (T-OR-147).

## Firmware-modification tier (v2.5.0, planned)

The v2.5.0 firmware tier (Phase 12) writes to the device. Its own threat is **bricking**: there is no
proven software unbrick path, so the policy in [FIRMWARE-MODIFICATION.md](FIRMWARE-MODIFICATION.md)
gates every write on a verified full backup + tested reversal, bring-up's all write-class work
(custom kernel/boot; NV/EFS2 out of scope regardless) on a **spare unit behind a proven EDL write-restore path** (T-OR-147), and
keeps NV/EFS2 writes out of scope **regardless** of T-OR-147 (boot/raw recovery is a different
mechanism from NV restore, which needs its own proof; T-OR-154 is read-only). Receive-only and the no-licensed-TX
rule holds for the lab validation rig (Phase 13) by **containment under a measured leakage ceiling**,
per [ADR 0003](adr/0003-lab-rig-conducted-rf.md): because the RC400L is a sealed hotspot with no
external antenna port, opening it for a conducted tap still leaves its PCB/PA radiating, so the **whole
radiating setup (SDR + UE) sits inside a certified RF-isolation enclosure** qualified at every band
the rig uses (a conducted tap is optional, inside it, for equipment protection only). A **documented
lawful authorization** to transmit (for example an FCC Part 5 license/STA) and a specialist-approved
procedure come first; an accredited RF test facility may host the measurement, but accreditation and
a passing leakage check do not authorize transmission. The **measured leakage ceiling** is then an
in-situ measurement of the assembled enclosure at operating conditions (a datasheet spec + paper link
budget does not suffice; Part 15 §15.209 is not a safe harbor for cellular-band TX), and routine lab
operation stays blocked until it passes -- the exact basis is resolved in T-OR-155,
and **ADR 0003 stays `proposed` until then**. Thereafter **containment integrity is re-verified each
session** (not a radiated measurement). No active-SIM lab RF runs until
that is established and measured ([LAB-VALIDATION.md](LAB-VALIDATION.md)).

## New endpoints in the v2.x arc (planned)

Several v2.x features add network surfaces; each carries explicit controls so it cannot leak
identifiers or widen the attack surface:

- **Raw `/dev/diag` tap (T-OR-141, patch 0076, v2.4.1; device-tested 2026-12-16; usage in [DIAG-TAP.md](DIAG-TAP.md)).** Streams **unredacted**
  IMSI/IMEI/ICCID/SMS/signaling for concurrent SCAT/QCSuper. **Off by default** and requires HTTP auth
  (T-OR-081). Reachability: the device serves the **same IP (192.168.1.1) on both USB tether and
  Wi-Fi** (INSTALL.md), so binding to that IP does NOT exclude Wi-Fi clients. The tap therefore binds
  **`127.0.0.1` only** and is reached over USB via `adb forward` (which Wi-Fi clients cannot use) --
  never the shared LAN IP or `0.0.0.0`. ADB is not exposed in the default USB composition, so using
  the tap requires an explicit, reversible switch to an ADB-capable composition; in the default
  composition the tap is unreachable by design. It MUST be a **dedicated loopback-only TCP listener on its own
  port**, NOT a route mounted on the main web-UI server (whose `bind_address` is configurable and
  commonly `192.168.1.1`, shared across USB and Wi-Fi) -- mounting it there would either expose
  unredacted subscriber identifiers to Wi-Fi clients or break LAN UI access. The dedicated listener
  **refuses to bind any address other than `127.0.0.1` regardless of the web UI's `bind_address`**. It
  **fails closed**: the tap listener refuses to start unless HTTP-auth credentials are set (they are
  optional on the main web UI, so the tap enforces its own), and it uses a **bounded, lossy fan-out
  buffer** so a stalled SCAT/QCSuper reader cannot block the daemon's DIAG capture loop. On the
  single-core armv7 target it also enforces a **low concurrent-client cap (1-2)** to bound memory/CPU,
  rejecting further connections. It is the highest-exposure endpoint in the project and is treated as such.
- **Live GPS intake over the hotspot (T-OR-215, v2.4.3): an owner-approved exception to the TLS
  rule below.** A companion phone posts fixes to upstream's `POST /api/gps` on `:8080` over the
  hotspot's Wi-Fi, which carries no TLS. The owner chose this (2026-12-17) over a tunnel, with these
  conditions, enforced by patch 0080: the intake is **fail-closed** -- it refuses positions (`403`)
  unless `[api_auth]` has a password, a config write cannot select `gps_mode = 2` without one
  (`400`), and startup warns if `config.toml` does. Residual exposure, accepted: the Basic Auth
  password and every position cross the Wi-Fi as plaintext HTTP, protected only by WPA2, so anyone
  holding the hotspot key can read both; the password guards every route, not just GPS; it is set
  only in `config.toml` through the root shell; and orx reads it only from `ORX_API_PASSWORD_FILE`
  (mode 600) or `ORX_API_PASSWORD`, never argv. Stored fixes (`<entry>-gps.ndjson`) are precise
  location history: `orx pull-logs` writes them owner-only and lists them in the pull manifest, and
  `orx purge --pulled` deletes a recording only when a listed GPS file still matches its hash.
- **GPS intake API (T-OR-144) and fleet aggregation endpoint (T-OR-160), host-side.** Apart from
  the hotspot exception above, GPS intake is an offline file import (`orx gps import`) with no
  listener; the rules below govern any other live endpoint. Authenticated,
  bound to loopback by default, with input validation at the boundary; they never accept or emit raw
  subscriber identifiers (scrubbed per [CELL-DATABASE.md](CELL-DATABASE.md)). **When either binds
  off-loopback** (a companion phone's GPS must cross a network), **TLS is required**, so
  coordinates and auth credentials are never sent in cleartext. The one alternative is a tunnel with
  a **plaintext listener that is not reachable outside it**: bound to `127.0.0.1` behind an SSH
  tunnel, or to the WireGuard interface address only -- never `0.0.0.0` or a LAN address, where LAN
  clients could reach the plaintext service directly (or else firewall rules that drop every non-tunnel
  source, verified). The fleet collector's TLS requirement in [CELL-DATABASE.md](CELL-DATABASE.md)
  follows the same rule.
- **Evidence-bundle signing (T-OR-145, v2.4.0).** Bundles are signed with the owner's own OpenSSH key
  (`ssh-keygen -Y sign`, namespace `orx-evidence`, so a signature cannot be replayed as a git or SSH
  signature); orx only passes the key path to `ssh-keygen` and never reads the key. Keys live outside
  the repo. Verification uses an allowed-signers file and an explicit identity. Without them, a
  present `MANIFEST.json.sig` is still checked (T-OR-215): it is exempt from the identifier scan, so it
  must be a bounded, armored `SSHSIG` whose every field is fixed (v2.4.3) and a valid signature of
  the manifest by its embedded key, checked with `ssh-keygen -Y check-novalidate`; without
  `ssh-keygen` a signed bundle fails verification (the key and signature bytes are only bound to
  the manifest by that check). That proves integrity against that key only, not who signed. Signing
  attests the bundle; it is not scrubbing, which is why the bundle carries no capture bytes. The
  unredacted capture snapshot that `bundle create` analyzes is staged owner-only beside `--out`, not
  in the shared `/tmp`, and removed afterwards.
- The mutable cell-observation DB lives in a dedicated gitignored `data/`/`archive/` tree, **not** in
  `backups/` (which holds immutable device-recovery images), to avoid mixing live state with recovery backups.
  Its read-modify-write imports hold an exclusive lock on `<db>/.lock` (`0600`) so concurrent runs
  cannot lose additions (T-OR-215).

## Detection blind spots (honesty)

Detection efficacy is specified and calibrated in [DETECTION-HEURISTICS.md](DETECTION-HEURISTICS.md).
Three limits are documented rather than hidden:

1. **Overshadowing** (downlink/uplink injection) defeats all current passive detectors.
2. **5G is out of the device's observation space.** The MDM9207 is **LTE-only and never camps on 5G**,
   so it never experiences a 5G->LTE transition in its own connection, and -- because Rayhunter
   observes only this modem's own connection -- it sees nothing of a nearby 5G-capable handset's
   connection either. A 5G-SA SUCI-catcher and the 5G->LTE downgrade it induces are therefore **not
   detectable on this device at all**. SIB2 `upperLayerIndication` is broadcast 5G-capability
   information, not downgrade evidence.
3. **Single-connection scope.** The project detects what a single camped LTE modem experiences, not
   the whole RF environment.
