# Roadmap

Planning entry point for Orbic-Rayhunter. Every work item has a stable ticket ID `T-OR-NNN`
minted here; IDs are never reused or renumbered. Cite the ID in branches
(`<type>/T-OR-NNN-slug`), commits, patch bodies and PRs. Current state lives only in
[PROJECT-STATUS.md](PROJECT-STATUS.md); sprint-level plans live in [to-dos/](to-dos/README.md).

Target: Orbic Speed RC400L, firmware `ORB400L_V1.2.0_BVZRT`, upstream Rayhunter pinned at
v0.13.0 (`upstream/`, commit cd462a1).

## Conventions

- Tag column: `[UPSTREAM]` = patch or contribution intended for EFForg/rayhunter, `[LOCAL]` =
  Orbic-only patch, `host` = `orx` or scripts in this repository, `device` = procedure executed
  on the unit, `doc` = documentation only.
- Before starting any `[UPSTREAM]` ticket, search upstream issues and PRs for an equivalent and
  link it in the ticket; do not duplicate upstream work
  ([ref-docs/rayhunter-upstream-overview.md](ref-docs/rayhunter-upstream-overview.md) section 12).
- Every `device` ticket that writes to the unit requires the verified backup from T-OR-017 first.
- Issue numbers `#NNN` refer to EFForg/rayhunter issues unless stated otherwise.
- Until v1.0.0, minor versions mark phase completions ([docs/RELEASE-PROCESS.md](docs/RELEASE-PROCESS.md)).

## Release overview

| Release | Theme | Phase | Tickets |
|---|---|---|---|
| v0.1.0 | Foundation | 0 | T-OR-001 .. T-OR-011 |
| v0.2.0 | Device recon + verified backup | 1 | T-OR-012 .. T-OR-020 |
| v0.3.0 | Stock upstream install via network installer | 2 | T-OR-021 .. T-OR-025 |
| v0.4.0 | Reproducible patched build deployed | 3 | T-OR-026 .. T-OR-031 |
| v0.5.0 | `orx doctor` v2 and device transport | 4 | T-OR-032 .. T-OR-033 |
| v0.6.0 | `orx backup` | 4 | T-OR-034 .. T-OR-035 |
| v0.7.0 | `orx install` and `orx verify` | 4 | T-OR-036 .. T-OR-037 |
| v0.8.0 | `orx pull-logs` and `orx restore` / uninstall | 4 | T-OR-038 .. T-OR-039 |
| v0.9.0 | Retention and purge for disk-full | 4 | T-OR-040 .. T-OR-041 |
| v1.0.0 | Baseline release | 4 | T-OR-042 .. T-OR-044 |
| v1.1.0 | Alerting (host enablement: orx alert status/test) | 5 | T-OR-187 (first minted as a duplicate T-OR-044) |
| v1.1.1 | `orx alert set` (host-side ntfy_url write) | 5 | T-OR-107 |
| v1.2.0 | Alerting daemon sinks (T-OR-045 .. T-OR-050) + analyzers (T-OR-051 .. T-OR-064) | 5 | T-OR-045 .. T-OR-064 |
| v1.3.0 | Storage and retention | 5 | T-OR-065 .. T-OR-068 |
| v1.4.0 | Performance and battery | 6 | T-OR-069 .. T-OR-074 |
| v1.5.0 | UI/UX | 6 | T-OR-075 .. T-OR-080 |
| v1.6.0 | Security hardening | 6 | T-OR-082 .. T-OR-088 (T-OR-081 carried to v1.7.0) |
| v1.7.0 | API authentication (carried-forward security) | 7 | T-OR-081, T-OR-125 |
| v1.8.0 | Host data pipeline (read/catalog/verify) | 7 | T-OR-089, T-OR-090, T-OR-093 (T-OR-091/092 deferred to T-OR-145) |
| v1.9.0 | Firmware-level work (aggressive tier) | 7 | T-OR-094 .. T-OR-099, T-OR-170 |
| v1.10.0 | Upstream sync and 72 h soak; display modes and stock-UI takeover; review backlog; daemon review leftovers and dependency advisories (re-soaked) | 7 | T-OR-100 .. T-OR-102, T-OR-176 .. T-OR-186, T-OR-193, T-OR-195 .. T-OR-197 |
| v2.0.0 | Stable release | 7 | T-OR-103 .. T-OR-105, T-OR-198, T-OR-199 |
| v2.1.0 | Detection depth I: reject-cause / bidding-down + structural enablers | 8 | T-OR-126 .. T-OR-129 (released 2026-12-12) |
| v2.1.1 | Recording-name collision and stale boot clock fixes; API docs build | 8 | T-OR-206, T-OR-207, T-OR-208 (follow-ups T-OR-210, T-OR-211) |
| v2.2.0 | Detection depth II: signal / cell-identity / measurement | 9 | T-OR-130 .. T-OR-137, T-OR-171, T-OR-200 .. T-OR-205, T-OR-209 |
| v2.3.0 | Marlin Identity-Exposure engine + scoring + 2G/3G | 10 | T-OR-138 .. T-OR-140 |
| v2.4.0 | Host data platform & interop (host-only; the device keeps the v2.3.0 daemon) | 11 | T-OR-142 .. T-OR-146, T-OR-092 (2026-12-13; follow-ups T-OR-214 .. T-OR-218) |
| v2.4.1 | Raw-DIAG tap + GSMTAP EARFCN fix (daemon half of Phase 11) | 11 | T-OR-141, T-OR-214, T-OR-216 |
| v2.5.0 | Firmware / low-level tier | 12 | T-OR-147 .. T-OR-154, T-OR-194 |
| v2.6.0 | Lab validation rig + ML + true-positive calibration | 13 | T-OR-155 .. T-OR-159 |
| v2.7.0 | Fleet + power-user UX | 14 | T-OR-160 .. T-OR-164 |
| v3.0.0 | Upstream convergence, soak, release | 14 | T-OR-165 .. T-OR-169 |

## v0.1.0 Foundation

Goal: a buildable, lintable, documented overlay repository with upstream pinned and CI defined.

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-001 | Repository scaffold: GPL-3.0-or-later, overlay layout, upstream submodule pinned to v0.13.0 | host | done |
| T-OR-002 | CI workflows: `ci.yml`, `docs.yml`, `security.yml`, `release.yml`, `upstream-watch.yml` | host | done (running on every PR since v0.1.0) |
| T-OR-003 | `orx doctor`: USB sysfs detection (f626 normal, f601 debug, 9008 EDL) and TCP probes of :80 and :8080 | host | done |
| T-OR-004 | `scripts/apply-patches.sh`, `scripts/build.sh`, `scripts/sync-upstream.sh`, `scripts/gen-assets.sh` | host | done |
| T-OR-005 | Research corpus in `ref-docs/` | doc | done |
| T-OR-006 | GitHub repository `doublegate/Orbic-Rayhunter` created | host | done |
| T-OR-007 | Specification docs, ROADMAP, PROJECT-STATUS, `to-dos/` | doc | done |
| T-OR-008 | First commit and push to `main` | host | done |
| T-OR-009 | Branch protection on `main` with required checks | host | done |
| T-OR-010 | First CI run on `main` with every job executing its real gate | host | done |
| T-OR-011 | Tag and release v0.1.0 | host | done |

Exit criteria: T-OR-001..T-OR-011 done; CI green on the tagged commit with no
`continue-on-error` on a blocking gate; `markdownlint-cli2 '**/*.md' '.github/**/*.md'` clean; README points to
PROJECT-STATUS.md.

## v0.2.0 Device recon + verified backup

Goal: know exactly what is on this unit and hold a verified, off-repo backup of every
partition before anything is written. Block OTA updates and settle the 0x11EB privacy question.

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-012 | Host-side read-only recon: `lsusb -v` per PID, `orx doctor` transcript, stock UI firmware string. Recon done (v0.2.0); the stock-UI firmware string stays open (read only after the admin login, whose page load calls the FOTA client) | device | done (one sub-item open) |
| T-OR-013 | Root shell access via upstream `installer util orbic-shell`; determine whether `SetRemoteAccessCfg` persists any state | device | done (v0.2.0) |
| T-OR-014 | On-device read-only inventory per [docs/DEVICE-PROFILE.md](docs/DEVICE-PROFILE.md) checklist | device | done (v0.2.0) |
| T-OR-015 | Raw backup of every MTD partition, streamed off-device, SHA-256 on both ends. **Done (v0.2.0) as file-level `tar` archives** (`scripts/orbic-backup.py`): raw MTD reads wedge this NAND, so the filesystems are archived through the VFS instead; a full raw NAND image came later over EDL (T-OR-098) | device | done |
| T-OR-016 | File-level archives of `/`, `/data`, `/usrdata`; byte copies of stock `/etc/init.d/*` incl. `misc-daemon` | device | done (v0.2.0) |
| T-OR-017 | Backup verification: second-pass hash comparison, encrypted off-repo copy, restore-tool inventory | device | done (v0.2.0) |
| T-OR-018 | Identify the FOTA/OTA client and block it before an active SIM is inserted. Identified and blocked (v0.2.0); reboot persistence verified in v1.9.0 (T-OR-096); the active-SIM check is T-OR-150 | device | done (active-SIM part: T-OR-150) |
| T-OR-019 | 0x11EB check: does user IP traffic land in QMDL on this unit. Answered from code (upstream subscribes to 0x11EB, so on an active plan it does); on-device confirmation needs an active data plan or the lab | device | partial (needs active SIM) |
| T-OR-020 | Firmware RE triage: `goahead` endpoints, FOTA client, stock vs upstream `misc-daemon` diff | doc | done (v0.2.0) |
| T-OR-106 | `orx doctor` reads the USB serial from the product string (`_SN:`) when sysfs has no `serial` attribute, as on the RC400L in normal mode (found in T-OR-012) | host | done |

Exit criteria: backup manifest with SHA-256 per image matching on host and device, two
consecutive passes compared, encrypted copy verified on separate media; OTA block in place and
verified across a reboot; 0x11EB result recorded with evidence in DEVICE-PROFILE.md; every
DEVICE-PROFILE.md "TBD (on-device)" row either filled or explicitly deferred with a reason.

## v0.3.0 Stock upstream install via network installer

Goal: upstream v0.13.0 release installed with the default network installer, verified, then
fully removed and reinstalled to prove the restore path.

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-021 | Install preflight gate: doctor, verified backup, `misc-daemon` diff reviewed, `/data` free space, firmware string. Done (v0.3.0); later automated as `orx install`'s preflight; the stock-UI firmware string is the open T-OR-012 item | device | done |
| T-OR-022 | Install upstream v0.13.0 release with `installer orbic` (release zip SHA-256 verified) | device | done (v0.3.0) |
| T-OR-023 | Post-install verification against the [docs/TESTING.md](docs/TESTING.md) smoke list | device | open |
| T-OR-024 | Uninstall/restore rehearsal incl. byte-identical stock `misc-daemon` restore, then reinstall | device | open |
| T-OR-025 | Field report upstream: network installer result on V1.2.0 (no public report exists) | [UPSTREAM] doc | open |

Exit criteria: install log archived; smoke list passes including a reboot; after uninstall,
`sha256sum /etc/init.d/misc-daemon` equals the backup value and no Rayhunter file remains;
reinstall passes the smoke list again.

## v0.4.0 Reproducible patched build deployed

Goal: our own build from `patches/` runs on the device and is distinguishable from upstream's.

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-026 | Compare unpatched `firmware` build with the upstream v0.13.0 release binary (size, sections, bytes). Done (v0.4.0, `re/notes/reproducible-build.md`) | host | done |
| T-OR-027 | First `[UPSTREAM]` patch: `doc/heuristics.md` fixes (SIB6 is UTRA, IMSI Requested heading version) | [UPSTREAM] | open |
| T-OR-028 | Build identification: version suffix visible in `/api/system-stats` | [LOCAL] | open |
| T-OR-029 | Conditional on T-OR-019: drop 0x11EB from the DIAG subscription in our build | [LOCAL] | open |
| T-OR-030 | Deploy `dist/` build to the device manually, verify, roll back to the release binary. Superseded and done: our build is deployed, verified and rolled back with `orx install` / `orx uninstall` (v0.9.0-v1.0.0, T-OR-036/039), which replaced the manual `.prev` procedure | device | done |
| T-OR-031 | Release pipeline dry run; tag v0.4.0. Done: v0.4.0 was tagged and published by `release.yml`, which has published every tag since | host | done |

Exit criteria: CI builds the patched series; the device reports our build identifier; rollback
to the release binary verified; reproducibility result recorded in
[docs/PERFORMANCE.md](docs/PERFORMANCE.md).

## v0.5.0 .. v0.9.0 orx tooling

Goal: every manual procedure from Phases 1-3 is a fail-closed `orx` subcommand.

| ID | Release | Ticket | Tag | Status |
|---|---|---|---|---|
| T-OR-032 | v0.5.0 | `orx doctor` v2: f622 and all known PIDs, interface list, firmware string, Rayhunter `/api/system-stats`, JSON output | host | partial (v0.5.0: JSON output + Rayhunter version; f622 classification and the interface list not done) |
| T-OR-033 | v0.5.0 | Device transport layer: shell session and checksummed file transfer (network shell; ADB only with explicit serial) | host | done |
| T-OR-034 | v0.6.0 | `orx backup`: stream every MTD partition and file-level archives, SHA-256 both ends, manifest | host | done (file-level archives only; raw MTD reads deadlock the NAND, see [docs/BACKUP-AND-RECOVERY.md](docs/BACKUP-AND-RECOVERY.md); raw NAND came later via EDL, T-OR-098) |
| T-OR-035 | v0.6.0 | `orx backup verify` and the backup gate consumed by every write command | host | done (`orx verify`) |
| T-OR-036 | v0.7.0 | `orx install`: run upstream `installer orbic`, then install `dist/` daemon and our config, refuse without verified backup | host | done |
| T-OR-037 | v1.0.4 | `orx check`: device health from :8080 (version, disk/mem/battery, recording) + port posture | host | done (installed-hash and init-hook checks deferred to T-OR-190) |
| T-OR-038 | v1.0.3 | `orx pull-logs`: download recordings (QMDL, ndjson; GPS follow-up) with manifest and hashes | host | done |
| T-OR-039 | v0.8.0 | `orx restore` / `orx uninstall`: remove Rayhunter, restore stock `misc-daemon` and other replaced files, verify against backup | host | done (`orx uninstall`) |
| T-OR-040 | v1.0.5 | `orx purge`: delete completed recordings (dry-run default, --apply); keeps active | host | done |
| T-OR-041 | v1.0.6 | `orx rescue`: free `/data` over the network shell when the daemon and web UI are down (#1192 failure mode). **Shipped read-only** (reports free space and recordings); the deleting half is T-OR-189 | host | done (read-only) |
| T-OR-188 | -- | `orx purge` selection policies (age / size / count) and a "keep flagged" guard -- the T-OR-040 follow-up earlier cited as "T-OR-040b", never minted until 2026-12-07. On-device retention already ships in T-OR-065 (v1.3.0); this is host-side purge selection, plus the `--pulled` directory follow-ups (verifying the `.ndjson` of recordings pulled before their analysis was final, and a purge path over `:24` when `:8080` is down, shared with T-OR-189) | host | open |
| T-OR-192 | -- | Collect `rayhunter.log` and `rayhunter.log.1` in `orx pull-logs` (today no `orx` command collects them; [docs/PERFORMANCE.md](docs/PERFORMANCE.md)). Minted 2026-12-07 from the PR #41 review | host | open |
| T-OR-189 | -- | `orx rescue --apply`: delete the oldest recordings over `:24` when `:8080` is down -- stop the daemon, remove the file set, reconcile `manifest.toml`, restart, close `:24`; validated on a genuinely wedged device. Earlier cited as "T-OR-041b", never minted until 2026-12-07. Manual steps: [docs/INSTALL.md](docs/INSTALL.md) section 9 | host | open |
| T-OR-190 | -- | `orx check` checks deferred from T-OR-037: installed-daemon hash against `dist/SHA256SUMS` and the `misc-daemon` init-hook check, which need the `:24` shell (not reboot-persistent) rather than `:8080`. Minted 2026-12-07 from the PR #11 review | host | open |

Exit criteria per release: subcommand has unit tests on fake sysfs/fake shell, fails closed on
missing backup or hash mismatch, and is documented in [docs/INSTALL.md](docs/INSTALL.md) or
[docs/BACKUP-AND-RECOVERY.md](docs/BACKUP-AND-RECOVERY.md) in the same change.

## v1.0.0 Baseline release

Goal: a documented, repeatable install of our build on V1.2.0 with a measured baseline.

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-042 | End-to-end rehearsal from restored stock state using only `orx` and the docs | device | open |
| T-OR-043 | First performance baseline (all [docs/PERFORMANCE.md](docs/PERFORMANCE.md) metrics) | device | open |
| T-OR-044 | v1.0.0 docs sweep, security note, release | doc | open |

Exit criteria: [docs/INSTALL.md](docs/INSTALL.md) followed verbatim succeeds; baseline table
filled; release checklist passes.

## v1.1.0 Alerting

Goal: extend upstream's ntfy path (plain `POST` body, no headers) without duplicating it.
Upstream v0.13.0 ALREADY sends a `Warning` notification on analyzer detections (and `LowBattery`)
to `ntfy_url` with per-type debounce and backoff retry, so v1.1.0 is host-side ENABLEMENT of that
existing path; the sink-type and queue extensions below (all `[UPSTREAM]`) move to v1.2.0 per the
2026-11-25 decision (enable now, patch the daemon after).

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-187 | `orx alert status`/`test`: surface the daemon's ntfy config and send a test via `:8080` (host-side enablement; `set` is T-OR-107/v1.1.1). Re-minted 2026-12-07: this ticket was first minted as a second T-OR-044 (which is the v1.0.0 docs sweep); the v1.1.0 CHANGELOG entry and older commits cite it as T-OR-044 | host | done (v1.1.0) |
| T-OR-107 | `orx alert set --ntfy-url <url>\|--clear [--apply]`: write the daemon's `ntfy_url` via a faithful read-modify-write of `/api/config` (host-side; dry-run unless `--apply`) | host | done (v1.1.1) |
| T-OR-045 | ntfy title, priority and tags headers mapped from event severity | [UPSTREAM] (v1.2.0) | done (patch 0001) |
| T-OR-046 | Notification endpoint authentication (bearer token or basic auth) | [UPSTREAM] | done (patch 0002) |
| T-OR-047 | Generic webhook sink with a JSON body (type, message, timestamp; no identifiers) | [UPSTREAM] | done (patch 0003) |
| T-OR-048 | MQTT sink (discuss with upstream first; dependency weight on armv7) | [UPSTREAM] | deferred (post-v1.2.0) |
| T-OR-049 | Gotify sink | [UPSTREAM] | done (patch 0004) |
| T-OR-050 | Persistent retry queue for notifications that survives loss of backhaul and daemon restart | [UPSTREAM] | deferred (post-v1.2.0; overlaps v1.3.0 storage) |

Exit criteria: each sink tested against a local test server; no IMSI/IMEI/GUTI in any payload;
existing `ntfy_url` behavior unchanged when new keys are absent. Status: the four scoped sinks
(T-OR-045/046/047/049) are `patches/0001-0004`, host-validated on upstream's own gates; MQTT and the
persistent queue are deferred by the 2026-11-25 scope decision. On-device validation is batched with
the analyzers phase (firmware rebuild + reinstall).

## v1.2.0 Analyzers

Goal: close the published blind spots, ranked in
[ref-docs/lte-imsi-catcher-detection.md](ref-docs/lte-imsi-catcher-detection.md) section 5.
Details: [docs/ANALYZERS.md](docs/ANALYZERS.md).

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-051 | Analyzer test harness: synthetic RRC/NAS vectors, golden-output checks, capture scrubber | [UPSTREAM] | landed at patch level (patch 0006: `nas_plain`/`packet_time`/`collect_events`; the `emm_message` builder came with patch 0007); the capture scrubber needs on-device captures, so it is deferred to T-OR-061 |
| T-OR-052 | NAS Reject with identity-forcing or service-denying cause (originally titled "Unauthenticated NAS Reject"; the landed detector does not verify the reject was unprotected, see T-OR-108) (rank 1, Devilray blind spot) | [UPSTREAM] | landed (patch 0007, `nas_reject_identity`; keys on cause #9 Medium / #10 Low; unprotected + IMSI-re-attach confirmation deferred to parser support; off by default pending T-OR-061 calibration) |
| T-OR-053 | Authentication failure / authentication reject (rank 2) | [UPSTREAM] | landed (patch 0008, `auth_failure`; #20 High / #21 Low / #26 Medium / reject High; stateless; off by default pending T-OR-061; stateful suppression T-OR-109) |
| T-OR-054 | Own permanent-identity disclosure, incl. `epsid` parsing gap (rank 3) | [UPSTREAM] | **landed** (patch 0013, `identity_disclosure`): Identity Response with IMSI (Medium) / IMEI/IMEISV (High), Attach Request with IMSI-type EPS mobile identity (Low); stateless, keys on message + identity type, never digits. Off by default pending calibration. Request side stays with upstream `imsi_requested`; real-capture firing needs an active SIM |
| T-OR-055 | Null integrity (EIA0) and security never activated (rank 4) | [UPSTREAM] | landed (NAS half: patch 0009, `null_integrity`; EIA0 in NAS Security Mode Command -> High; stateless; off by default pending T-OR-061). RRC-SMC-EIA0 landed (patch 0016, `rrc_null_integrity`, part of T-OR-111); DRB-before-SMC + emergency suppression remain T-OR-111 |
| T-OR-056 | IMSI paging (rank 5) | [UPSTREAM] | **landed** (patch 0015, `imsi_paging`): flags any PCCH paging record addressing a UE by IMSI (Medium: PCCH is broadcast and MME restoration is a benign cause); reads only the identity type. The "is it our IMSI" salted-hash compare (needs the device IMSI over AT) is T-OR-116 |
| T-OR-057 | Dedicated-priority and sunset-RAT downgrade, SIB8 (rank 6) | [UPSTREAM] | **landed** (patch 0014, `rat_downgrade`): `MobilityFromEUTRACommand` CellChangeOrder or Handover to GERAN (High), Handover to UTRA (Informational), Handover/e-CSFB to CDMA2000 (Low), NR/E-UTRA ignored; SIB8 broadcast (Low at landing; demoted to Informational in patch 0023, T-OR-122). Vectors pycrate-encoded, telcom_parser-decoded. Follow-up tracked as T-OR-115 (`idleModeMobilityControlInfo` dedicated priorities + per-MCC sunset policy table) |
| T-OR-058 | Measurement plumbing: ML1 serving/neighbor RSRP/PCI/EARFCN into analyzer input (rank 8 prerequisite) | [UPSTREAM] | landed (patch 0018, `Ml1Measurement` + a `Analyzer::report_measurement` trait method (default delegates to `report_skipped_packet`) + harness dispatch of 0xB17F/0xB180; additive, no public-enum change. RACH TA plumbing + RSRP/TA outlier feature are T-OR-117) |
| T-OR-059 | Cell identity consistency: same ECGI advertised with two tracking area codes in one recording | [UPSTREAM] | landed (patch 0019, `cell_consistency`: SIB1 ECGI<->TAC, keyed on full ECGI, fires once per cell, bounded state; Low, off by default; ECGI<->PCI and the rest in T-OR-118) |
| T-OR-060 | Recording-level identity-exposure summary (rank 10) | [UPSTREAM] | landed (patch 0020, `rayhunter-check`: per-recording tally of permanent-identity-exposure events -- identity disclosure / IMSI requested / IMSI paging -- in the summary log and the JSON `identity_exposure` map; raw counts, the per-connection normalized rate is T-OR-119) |
| T-OR-061 | Negative baselines on US carriers and severity calibration | device | open |
| T-OR-062 | Stretch: SIB reselection-parameter anomaly features (rank 9) | [UPSTREAM] | open |
| T-OR-063 | Stretch: emergency-alert spoofing context (rank 11) | [UPSTREAM] | open |
| T-OR-064 | Stretch: RRC Connection Reject DoS context (rank 12) | [UPSTREAM] | open |
| T-OR-108 | T-OR-052 precision follow-ups: confirm the reject was integrity-unprotected (NAS security-header type -- needs DIAG/parser verification, overlaps T-OR-061) and correlate a following IMSI re-attach (needs T-OR-110 mobile-identity parsing); fold in the broader cause tiers (#3/#6/#7, #11-#15/#22/#42) post-calibration | [UPSTREAM] | open (identity-correlation part now buildable: T-OR-110 landed in patch 0012) |
| T-OR-109 | T-OR-053 stateful follow-up: suppress a benign Authentication Failure #21 (SQN resync) that is followed within milliseconds by a successful re-authentication, and raise its severity when no re-auth follows; deduplicate repeated auth-failure/reject on a retry storm (the inactive/unprovisioned-SIM case, which fails before any successful authentication). Authentication Reject is NOT suppressed by "before a successful authentication" scoping: that would miss the inactive-SIM storm, which never authenticates, and would also hide a rogue base station's injected reject on a fresh attach. Instead, raise it when it follows a successful authentication on the same connection (a network that just authenticated the UE has no benign reason to reject it) and dedup the pre-auth storm | [UPSTREAM] | open |
| T-OR-110 | **Enabling: `pycrate-rs` EPS mobile-identity IE parsing.** The generated `ID`/`EPSID` structs are empty, so identity type and digits (IMSI/IMEI/IMEISV/GUTI; type nibble + BCD, TS 24.301 9.9.3.12) cannot be read. Hand-add the IE to those structs (or fix the generator) in EFForg/pycrate-rs, bump the Cargo.lock pin, and validate against real DIAG captures. Unblocks T-OR-054 and the identity-correlation part of T-OR-108; also sharpens T-OR-056 (compare paged identity to the SIM IMSI) | [UPSTREAM] (EFForg/pycrate-rs) | **landed** (patch 0012, pinned to `doublegate/pycrate-rs@77b1cc8` until upstreamed): hand-written `mobile_identity.rs` + generator emits type aliases. Validated against GUTI/M-TMSI/IMEISV and IMSI/IMEI vectors none of which come from this device (the in-tree vectors are synthetic: test PLMN 001/01, the published example IMEI, made-up IMEISV/TMSI/GUTI values), cross-checked with Python pycrate and Wireshark; a real-capture IMSI/IMEI check awaits an active SIM. Upstream submission to EFForg is the maintainer's call (EFF requires a human-written description and AI disclosure) |
| T-OR-111 | T-OR-055 follow-ups. **Landed (patch 0016, `rrc_null_integrity`):** an RRC EIA0 selection -> High, checking both a Security Mode Command and a handover RRCConnectionReconfiguration (`securityConfigHO`, intra-LTE/inter-RAT). **Still open:** (i) the "security never activated" DRB-setup/measurement-reconfiguration-with-no-prior-SMC detection; (ii) stateful emergency suppression -- an emergency call legitimately uses EIA0, whether via a Security Mode Command after an emergency `AttachRequest` (`eps_attach_type` = EPSEmergencyAttach), via `securityConfigHO` on a handover, or an RRC connection established with `establishmentCause = emergency`; suppressing that needs connection state. Until (ii) lands, the stateless detector accepts emergency calls as a known false positive (off by default) | [UPSTREAM] | open |
| T-OR-112 | **Enabling: RRC golden-vector test harness.** Upstream Rayhunter does not unit-test its RRC analyzers (connection_redirect_downgrade, incomplete_sib, priority_2g_downgrade have no tests), so there was no pattern for building an RRC `LteInformationElement` in a test, and hand-encoding UPER PDUs blind is error-prone. Added `test_util` builders (`lte_rrc`/`bcch_dl_sch`/`dl_dcch`) that wrap raw RRC octets through the live `lte_rrc` decode path, seeded with identifier-free golden vectors captured from the device (BCCH-DL-SCH SystemInformation + DL-DCCH DLInformationTransfer; real PCCH paging carries an S-TMSI so T-OR-056 builds synthetic paging). Unblocks T-OR-056, T-OR-057, and the RRC half of T-OR-111 | [UPSTREAM] | landed (patch 0011) |
| T-OR-113 | **Tooling: `rayhunter-check --config <file>`.** The check tool hardcoded `AnalyzerConfig::default()`, so offline re-analysis silently ran only the default-on analyzers and could exercise no default-off detector (ours or a future one). Added a `--config` flag that loads a config's `[analyzers]` table, so archived QMDL can be re-scored with the v1.2.0 detectors. This is the reproducible calibration path (the daemon's live NDJSON has no per-message denominator); drives `scripts/calib-*`. Upstreamable | [UPSTREAM] | landed (patch 0010) |
| T-OR-114 | **Tooling: `scripts/orbic-open-shell.py`.** The documented way to re-open the non-persistent `:24` root shell after a reboot (`installer util orbic-start-telnet --admin-password <PASS>`) puts the admin password in the host process list. Added a host tool that performs the identical `SetRemoteAccessCfg` injection but reads the password from the mode-600 file via the self-tested `orbic-ui-read.py` login machinery, so it never reaches argv. `--selftest` asserts the payload still matches upstream's exploit string. Host-only (this repo's tooling, not a Rayhunter patch) | host | landed |
| T-OR-115 | T-OR-057 follow-up: dedicated-priority downgrade via `idleModeMobilityControlInfo` in RRC Connection Release (per-UE reselection priorities favoring a legacy RAT), and a per-MCC "sunset market" policy table to raise SIB8/CDMA2000 and legacy reselection to High where the RAT is decommissioned | [UPSTREAM] | open |
| T-OR-116 | T-OR-056 follow-up: compare a paged IMSI to the device's own IMSI, held only as a salted in-memory hash, to split "paged by OUR IMSI" (higher confidence) from paging by another IMSI. Needs the device IMSI read over AT (T-OR-061 session on an active SIM) | [UPSTREAM] | open |
| T-OR-117 | T-OR-058 follow-up: plumb RACH timing advance (LTE MAC RACH trigger/attempt logs 0xB167/0xB168) into `report_measurement`; add connected-mode serving-cell PCI from the ML1 connected-mode logs (0xB192/0xB193/0xB197), since 0xB17F/0xB180 are idle-mode reselection logs that stop in RRC_CONNECTED; and add the RSRP/TA outlier corroboration feature (RACH TA near 0 on a new, strongest cell; RSRP outliers per PCI). Needs the T-OR-061 on-device session for calibration | [UPSTREAM] | open |
| T-OR-118 | T-OR-059 follow-ups: **ECGI<->PCI consistency** (same ECGI on two PCIs) -- deferred from T-OR-059 because attributing an ML1 serving measurement to a cell is unreliable across idle-mode reselection without the per-SIB1 PCI (packet header) or calibrated hysteresis, so it needs the T-OR-061 session; TAC change while GPS is stationary (needs GPS tagging); MCC/PLMN mismatch across the serving cell; short-lived-cell detection (needs per-cell dwell timing); key on every PLMN of a RAN-shared (MOCN) `plmn-IdentityList`, not only the first (a clone that reorders the list evades the match today); and bounded eviction past the 4096-cell cap instead of stopping, since today the analyzer stops tracking new cells for the rest of the recording (with a one-shot Informational event), so a pre-flood of bogus SIB1s can blind it | [UPSTREAM] | open |
| T-OR-119 | T-OR-060 follow-up: connection-normalized identity-exposure RATE (exposure events per LTE connection, the original per-connection denominator; the upstream Marlin baseline reports a median under 3% of LTE connections). Needs per-connection segmentation of a recording, so it is a calibration-session (T-OR-061) item | [UPSTREAM] | open |
| T-OR-120 | **Parser fix: ServingCellTiming (0xB114) accepts `num_records == 0`.** Upstream asserted `num_records` in `1..=20`; the MDM9207 emits `0xB114` with zero timing-adjustment records, so the stock parser hard-failed and skipped every such log (224 of 238 skips across the 2026-11-28 real-capture set). Widened to `0..=20`; regression test uses the exact on-device bytes. Draft upstream report: `docs/upstream-reports/0001-*`. Behavior-preserving for detections (verified A/B) | [UPSTREAM] | landed (patch 0021) |
| T-OR-121 | **Real-capture vector: NAS Attach Reject cause #8 true negative.** First non-synthetic vector for the NAS-reject path -- `07 44 08`, captured from the Orbic (SIM inactive, 2026-11-25). Cause #8 (services not allowed) must not fire (only #9/#10 do); a sanity assertion confirms the same decode path still fires on #9 | [UPSTREAM] | landed (patch 0022) |
| T-OR-122 | **Calibration fix: SIB8/CDMA2000 bare advert demoted to Informational.** The `rat_downgrade` SIB8 sub-check (patch 0014) fired Low on any LTE cell broadcasting SIB8 (CDMA2000 interworking) -- 1096 alerts across the 2026-11-28 real-capture set (12 of 19 recordings) on the Orbic's Verizon network, where SIB8 is legitimate (1xRTT/eHRPD heritage). Demoted the passive advert to Informational (diagnostic, no display alert); it now corroborates an active directed move to CDMA2000 (Handover/e-CSFB, which stay Low) rather than standing alone. Analyzer version bumped to 1. Dropped the real-capture warning count 1116 -> 20 (remaining 20 are expected inactive-SIM artifacts). A per-MCC "CDMA2000 decommissioned" policy to raise the bare advert back to a real indicator stays T-OR-115 | [UPSTREAM] | landed (patch 0023) |
| T-OR-123 | **End-to-end real-capture NAS vector.** The T-OR-121 true-negative exercises the real Attach Reject octets (`07 44 08`) at the analyzer boundary via `nas_plain()`. A stronger regression would feed a full redacted DIAG NAS-OTA (`0xB0EC`) frame through `Message::from_bytes` + IE extraction, covering the DIAG/QMDL-to-analyzer path too (agy suggestion on PR #38). Needs a redacted real 0xB0EC frame extracted from a QMDL | [UPSTREAM] | open |
| T-OR-124 | **Parser gap: `UnsupportedGsmtapType(LteMacFramed)`.** The analysis pipeline skips LTE MAC-framed GSMTAP frames -- observed 4x in the v1.2.1 calibration set (~1.05 M messages pulled 2026-11-28 before the v1.6.0 work); the later, separate set of 10 recordings made under v1.5.0 (82,365 messages, [ref-docs/orbic-capture-analysis-2026-11-28.md](ref-docs/orbic-capture-analysis-2026-11-28.md), with its [errata](ref-docs/orbic-capture-analysis-errata-2026-12-07.md)) carried 8, one per capture with a complete RACH attempt, and 0 after the fix -- two different capture sets, not conflicting counts (same skip class as the 0xB114 fix, T-OR-120). Either decode LTE MAC frames into analyzer input (RACH/TA and scheduling info could feed T-OR-117's TA-outlier feature) or explicitly confirm-and-ignore them so they stop counting as skips. Quantify the true skip rate with an offline `rayhunter-check` pass over archived QMDL (T-OR-113) before deciding. **Resolved (patch 0032): confirm-and-ignore.** Rate is ~4 frames / ~1.05M (negligible); decoding MAC into an IE is net-new machinery feeding the unbuilt T-OR-117, so `GsmtapType::LteMac`/`LteMacFramed` IE-conversion errors are now dropped without a skip reason (both analysis paths), stopping the unsupported-skip count while `--pcapify` still emits them. Decoding can be revisited if T-OR-117 lands | [UPSTREAM] | done (landed as patch 0032, released in v1.6.0, validated on real captures 2026-11-28) |
| T-OR-191 | T-OR-054 / T-OR-110 test follow-ups deferred from the PR #28 review: assert the rendered `Debug`/`Serialize` output of malformed and unknown mobile identities leaks no digits, raw BCD or hex; unit-test `tmsi()` and `digits()`; add a 3-digit-MNC GUTI vector (e.g. 001/001); extend the length sweep past 12 bytes to the `Type4LV` maximum (255); use `u8::try_from(len)` in the vector builders. Minted 2026-12-07 | [UPSTREAM] | done (patches 0012/0013, `test_util` + `identity_disclosure` tests: rendered-output leak asserts, `tmsi()`/`digits()`, a 3-digit-MNC GUTI (310/410), lengths up to 255, `u8::try_from`) |

Exit criteria: T-OR-051..T-OR-060 merged into the series with golden vectors; each analyzer
off-by-default until T-OR-061 shows an acceptable false-positive rate; upstream PR opened for
each `[UPSTREAM]` analyzer.

## v1.3.0 Storage and retention

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-065 | On-device retention: size and age caps, oldest unflagged recordings deleted first | [UPSTREAM] | landed (patch 0025): `max_recording_store_size_mb` + `max_recording_age_days` (0=off); `prune_recordings` deletes oldest unflagged completed recordings on the disk-check cadence; `ManifestEntry.flagged` protects warned recordings; current never deleted. Orbic config sets a 128 MB cap |
| T-OR-066 | Disk-full guard root cause (#1192) and `rayhunter.log` rotation | [UPSTREAM] | landed (patch 0026): log rotates to `.1` on start; #1192 root cause (shared `/data`) + layered mitigations documented in docs/PERFORMANCE.md |
| T-OR-067 | Configurable DIAG log-code subscription (privacy and storage minimization) | [UPSTREAM] | landed (patch 0024): `capture_profile` config -- `full` (default, upstream) or `signalling` (drops ML1/MAC PHY firehose + `0x11eb` user IP traffic; keeps RRC+NAS). `DiagDevice` log-code set made configurable |
| T-OR-068 | Measured storage growth per hour and calibrated default caps in our config | device | measured (idle LTE ~0.17 MB/hr compressed QMDL, 2026-11-28; calibrated the 128 MB T-OR-065 store cap; docs/PERFORMANCE.md). Active-LTE rate still needs a client passing traffic |

Exit criteria: a fill test to the configured cap leaves the hotspot and web UI working; measured
growth rates recorded in PERFORMANCE.md.

## v1.4.0 Performance and battery

Baseline first: no optimization lands without a before/after number.

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-069 | Re-baseline all PERFORMANCE.md metrics on the v1.3 build | device | idle-LTE rows measured on the v1.3 build (CPU/RSS/storage/log; docs/PERFORMANCE.md). Active-LTE + battery rows gated on an active SIM / standalone-battery session |
| T-OR-070 | CPU and RSS profile of the daemon under idle and active LTE | device | measured (idle LTE: 0.40% of one core, ~3.03 MB RSS flat, 2026-11-28). No hot path at idle. Active-LTE needs an active SIM |
| T-OR-071 | QMDL write path and flash wear: bytes written per hour, write batching | [UPSTREAM] | deferred: idle write rate ~48 B/s is not a measured hot path (profile-first rule); revisit under active LTE (needs active SIM) |
| T-OR-072 | Battery drain per hour and display power by `ui_level` | device | blocked: device stays pinned at 100% while USB-connected; unmeasurable cabled. Needs a standalone-on-battery session with out-of-band telemetry |
| T-OR-073 | Boot-to-recording time | device | measured: ~19 s software-reboot-to-first-recording (device-intrinsic, 2026-11-28; docs/PERFORMANCE.md) |
| T-OR-074 | Daemon supervision and respawn (upstream has none), with measured restart cost | [LOCAL] | landed (patch 0027): init-script `__supervise` mode respawns the daemon with capped quadratic backoff + rapid-crash cap; clean stop via trap; `tests/supervise-respawn.sh`. Restart cost measured on-device: <0.1 s respawn after SIGKILL (restart #0, 0 s backoff) |

Exit criteria: every change carries a before/after row; no regression in detection on golden
vectors.

## v1.5.0 UI/UX

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-075 | Keep-screen-on option (#916, #539) | [UPSTREAM] | open |
| T-OR-076 | Do not show recording state while booted in charge mode (#1160) | [UPSTREAM] | done (patch 0031; charge reasons verified from stock boot scripts) |
| T-OR-077 | Web UI: per-analyzer explanations and false-positive guidance for new analyzers | [UPSTREAM] | open |
| T-OR-078 | Web UI: WebDAV and notification sink configuration (today config-file only) | [UPSTREAM] | open |
| T-OR-079 | `orx status`: host-side live view of device state via the API | host | done (v1.5.0) |
| T-OR-080 | Framebuffer geometry probed instead of hardcoded 128x128 | [UPSTREAM] | done (patch 0030) |

## v1.6.0 Security hardening

Threat model: [docs/SECURITY-MODEL.md](docs/SECURITY-MODEL.md).

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-081 | HTTP API and web UI authentication | [UPSTREAM] | done (v1.7.0): optional HTTP Basic Auth via an `[api_auth]` config section (patch 0033); off by default (serde-default, startup warning when unset), enforced by an axum middleware on all API + UI routes when a non-empty password is set; constant-time byte comparison (length not hidden), password redacted from `GET /api/config` (and from `Debug`), an `Origin`-based CSRF check rejecting cross-origin writes, and the `[api_auth]` section is config-file-only (never settable via `POST /api/config`, so an unauthenticated client cannot enable auth); `orx` sends it from `ORX_API_PASSWORD_FILE`/`ORX_API_PASSWORD` (never argv). Bearer-token support is the Phase 2 follow-up T-OR-125 |
| T-OR-082 | Configurable bind address and interface restriction (today `0.0.0.0:8080`) | [UPSTREAM] | bind address landed (v1.5.0, patch 0028): `bind_address` config, default `0.0.0.0`; unparsable falls back with a warning; serde-default for back-compat. Interface restriction **not** done: the bind selects the destination address only (Linux weak host model), so a packet for it is accepted on any interface without a firewall rule or `SO_BINDTODEVICE` |
| T-OR-083 | Remove nc/rootshell exposure: no lingering port 24 or 8081 listener, no setuid `/bin/rootshell` | [LOCAL] host | done (v1.6.0): `orx harden` assesses setuid `/bin/rootshell` + a stale `:8081` listener, `--apply` clears the setuid bit (symlink-safe, gated on a verified backup); `:24` is checked over TCP by `orx check` |
| T-OR-084 | Stock web admin hardening: admin password, Wi-Fi key, remote-access settings | doc device | done (v1.6.0): [docs/STOCK-HARDENING.md](docs/STOCK-HARDENING.md) -- a strong admin password distinct from the Wi-Fi key is the pivotal control given the RE-confirmed post-auth `SetRemoteAccessCfg` root injection (the `orx doctor` OTA advisory belongs to T-OR-086) |
| T-OR-085 | Signed release artifacts and `orx` signature verification before install | host | open (carried forward from v1.6.0; realized by T-OR-168 in v3.0.0) |
| T-OR-086 | Update path hardening: update checker scope, no unattended install, OTA state check in `orx doctor` | host | done (v1.6.0): update path documented in [docs/STOCK-HARDENING.md](docs/STOCK-HARDENING.md); `orx doctor` prints the OTA posture; `orx harden` verifies the T-OR-018 `.orx-disabled` block over the shell |
| T-OR-087 | Secrets at rest on device: permissions of `config.toml` (ntfy topic, WebDAV password) and `wpa_sta.conf` | [UPSTREAM] | landed (patch 0029 + install): config.toml written 0600 by install, re-tightened to 0600 by the daemon on load; GET redaction already in place. wpa_sta.conf is managed by the stock UI (not written by orx) |
| T-OR-088 | Threat-model review and pre-release security audit | doc | done (v1.6.0): [docs/SECURITY-MODEL.md](docs/SECURITY-MODEL.md) pre-release review against the v1.5.0 NAND-image RE -- confirmed the post-auth web injection, the `.orx-disabled` OTA block, unenforced secure boot / EDL read path, and the separate QMI backend; residual T-OR-081/T-OR-085 |

## v1.7.0 API authentication (carried-forward security)

The two security items carried forward from v1.6.0. T-OR-081 ships here; T-OR-085 and the
Bearer-token follow-up remain.

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-081 | HTTP API and web UI authentication (see the v1.6.0 security table above) | [UPSTREAM] | done (v1.7.0): optional HTTP Basic Auth, patch 0033 |
| T-OR-125 | API auth Phase 2: HTTP Bearer-token (`Authorization: Bearer`) as an alternative to Basic, keeping Basic as the fallback; a small web-UI token field and an `orx` token source. A single middleware accepts either scheme when its credential is configured | [UPSTREAM] | open |

## v1.8.0 Host data pipeline

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-089 | Incremental `orx pull-logs` sync with a local archive index | host | done (v1.8.0) |
| T-OR-090 | Host batch re-analysis with `rayhunter-check` over the archive (`orx reanalyze`) | host | done (v1.8.0) |
| T-OR-091 | `orx scrub`: remove IMSI/IMEI/GUTI/S-TMSI, coarsen cell IDs and GPS. **Deferred out of v1.8.0** -- byte-matching cannot guarantee sanitizing NAS/RRC (bit-packed identifiers); requires the NAS/RRC decoder, so aligned with **T-OR-145 (v2.4.0)** | host | superseded by T-OR-145 (v2.4.0): sharing is by capture-free bundles, captures are never scrubbed and shared |
| T-OR-092 | Reports and sanitized share bundles (for EFF submissions). **Deferred with T-OR-091** to the T-OR-145-aligned follow-up | host | done (v2.4.0, as T-OR-145's evidence bundles) |
| T-OR-093 | Cross-decoding check against SCAT/MobileInsight for parser regressions (`scripts/scat-crosscheck.sh`) | host | done (v1.8.0) |

## v1.9.0 Firmware-level work (aggressive tier)

Only after T-OR-017; every write has a documented restore. Receive-only rules unchanged.
**Write-restore gate:** this is the first firmware-writing release, so any raw-partition/boot/kernel
write here is gated on the T-OR-147 EDL write-restore proof (v2.5.0). **NV/EFS2 writes are out of
scope regardless of T-OR-147** (boot/raw recovery is a different mechanism from NV restore). Until the
proof lands, v1.9.0 performs only reversible file/config-level writes (the `misc-daemon` hook, OTA
`.orx-disabled` block, service toggles) and defers higher-risk writes to v2.5.0, where T-OR-149..152
carry only the remaining net-new scope rather than re-doing it. These Medium-tier rootfs/init writes
are **spare-unit-first** and, for the primary, were gated on T-OR-170; T-OR-170 closed negative (no
stock rootfs recovery), so any **novel** boot-affecting rootfs/init write stays spare-only until the
EDL UBI-rootfs route behind T-OR-147 is proven by T-OR-194 (T-OR-147 itself proves raw-`boot` recovery only). The
shipped hook (T-OR-095) is byte-identical to the boot-verified install and falls under the carve-out
in [docs/FIRMWARE-MODIFICATION.md](docs/FIRMWARE-MODIFICATION.md).

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-094 | Boot chain RE (read-only): `aboot`, `boot`, kernel cmdline, test-key signing. **Done (v1.9.0):** aboot enforces the boot-image signature regardless of the fuse (constant-true `target_use_signed_kernel()`, CodeAurora "Android LK" cert); no software unlock; the kernel loads unsigned modules. See `ref-docs/orbic-aboot-secure-boot-enforcement-2026-12-06.md` and the addendum | doc | done |
| T-OR-095 | Replace whole-file `misc-daemon` overwrite with a minimal boot hook. **Done (v1.9.0):** `insert_hook`/`remove_hook` derive the script from the backup's stock one (byte-identical on this firmware, golden-tested); a post-install backup is now a valid rollback source; boot-verified on hardware | [LOCAL] | done |
| T-OR-096 | Permanent OTA suppression with a documented reversal. **Done (v1.9.0):** reboot persistence verified on hardware, reversal documented in `docs/STOCK-HARDENING.md`; gap found: the web UI's local firmware upload is not covered (T-OR-175); the active-SIM check stays T-OR-150 | device | done |
| T-OR-097 | Disable unneeded stock services, each measured for RAM/CPU/battery effect. **Inventory done (v1.9.0), disables deferred:** per-service RSS measured (`docs/PERFORMANCE.md`); no memory pressure, battery unmeasurable while cabled, no recovery path; candidates carried to T-OR-151 | device | deferred |
| T-OR-098 | Full raw NAND backup via EDL/firehose (read-only). **ACHIEVED on hardware 2026-11-28** -- see [docs/NAND-BACKUP.md](docs/NAND-BACKUP.md). EDL reached via the Reset+Power button combo (no soldering; first confirmed on the RC400L); the EG25 `prog_nand_firehose_9x07.mbn` loader authenticates (fuse unblown, `PK_HASH 0xcc3153a8...`); `edl rl --memory=nand` (no `--genxml` -- NAND bug) dumped all 17 partitions (total 0x20000000 = 512 MiB, contiguous), sizes matching the MIBIB table, `aboot` byte-identical to an independent `/dev/mtdblock7` pull. `edl reset` returned the device to normal. Logical/no-OOB images (sufficient for backup + offline RE). No NAND writes performed | doc | done |
| T-OR-099 | `diagchar` driver RE: ioctl conventions, mask sharing with other DIAG clients. **Done (v1.9.0):** one global logging mode (memory-device and USB are mutually exclusive); DCI clients coexist | doc | done |
| T-OR-170 | **Establish & test an offline rootfs/init recovery path** on a spare, **via stock `recovery`/`recoveryfs` only** (no EDL/NAND write in v1.9.0). **Prerequisite:** a read-only offline RE of the T-OR-098 `recovery`/`recoveryfs` dump proving a `ubi0:rootfs` restore mechanism exists, BEFORE any destructive drill. **Induced-failure pass criteria:** backup first, deliberately break the spare's rootfs/`init.d` (confirm non-boot), then prove stock recovery restores `ubi0:rootfs` and cold-boots, verified at the **logical/volume-content level** (`ubireader` + per-file hashes -- NOT a raw-partition SHA, since UBI re-lays-out on write) plus a functional check (a factory reset only wipes `usrdata` and does NOT pass). Drill runs only on an expendable spare. **Gates Medium-tier rootfs/init primary writes** (v1.9.0 + Sprint 12.2). If it fails, the **EDL UBI-rootfs-write fallback defers to v2.5.0 behind T-OR-147** (spare-backup + a `ubinize` UBI image, never a raw write); until a path passes, Medium-tier writes stay spare-only. **Closed (v1.9.0): no stock path exists.** Recovery is unreachable once init is broken (no recovery key; entry needs a running kernel or a raw `misc` write) and, when entered, only installs a carrier-signed package and reboots. Per the prerequisite clause the destructive drill was not run; the EDL fallback (T-OR-147, v2.5.0) is the only offline repair path established so far (whether locked fastboot permits `flash`/`erase` is still open). See `ref-docs/orbic-t-or-170-recovery-drill-assessment-2026-12-06.md` | doc device | done (negative) |
| T-OR-172 | `[UPSTREAM]` display: after a button press, leave the screen to the device's own UI for 20 s, so full-screen `ui_level` modes (EFF logo, demo, high visibility) no longer repaint over the stock menu every second. **Done (v1.9.0, patch 0034):** in the full-screen modes, watches the key-capable input devices (proximity sensor excluded) and skips repaints for 20 s after the last press; an active detection warning is never hidden; verified on hardware 2026-12-06. (A crash on the first boot after install was traced from a RAM dump to a stock modem-firmware exception before the daemon started, unrelated; see `docs/BACKUP-AND-RECOVERY.md`) | [UPSTREAM] | done |
| T-OR-173 | `orx install` must preserve an existing device `config.toml` (it currently writes the template over it, dropping user settings such as `ui_level` and a hand-added `[api_auth]`; upstream's installer writes the config only if absent) | host | open |
| T-OR-174 | `orx uninstall` must remove only what install deployed (`rm -rf /data/rayhunter/bin` also deletes upstream's Wi-Fi client helpers, which install never restores) | host | open |
| T-OR-175 | Close the stock web UI's local firmware upload (`goahead` `/action/FirmwareUpgrade` writes `/cache/update.zip` for recovery to install); the T-OR-018 rename block does not cover it | device | open |

## v1.10.0 Upstream sync and 72 h soak

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-100 | Rebase the series onto the latest upstream tag. **Checked 2026-12-06: upstream latest is still the pinned v0.13.0; re-check before v2.0.0-rc.1** | host | done (no-op) |
| T-OR-101 | Drop `[UPSTREAM]` patches merged upstream; record in CHANGELOG. **None merged as of 2026-12-06** | host | done (no-op) |
| T-OR-102 | 72 h continuous recording soak with PERFORMANCE.md metrics sampled hourly. Done for v1.10.0: the release build (daemon `23708040...`) passed 2026-12-09 to 2026-12-12 (`docs/PERFORMANCE.md`); the earlier `06c7833b...` soak was superseded | device | done |
| T-OR-103 | Release candidate v2.0.0-rc.1 with full uninstall/restore rehearsal. Done 2026-12-12: `orx uninstall --apply` restored the stock `misc-daemon` (`8f9bb4ce...`), removed the daemon, init script and config (recordings kept), and the stock UI ran normally; the RC (daemon `cd53cb97...`) was then installed from a fresh verified backup and passed the smoke list | device | done |
| T-OR-176 | `ui_level` 5: falling-glyph rain (katakana-style symbols drawn for the project, mirrored at random), coloured by severity; 10 fps. **Done (patches 0035-0036)** | [UPSTREAM] | done |
| T-OR-177 | `ui_level` 6: live status card (state, recording, disk, battery gauge, alert counts, last alert); redraw 1 s, data 2 s, H:MM:SS times. **Done (patches 0035-0036)** | [UPSTREAM] | done |
| T-OR-178 | `ui_level` 7: technical status, three pages (DIAG stream, per-detector hits, last event); the device button turns the page (30 s hold). **Done (patches 0035-0036)** | [UPSTREAM] | done |
| T-OR-179 | v1.9.0 review deferrals. **Done (v1.10.0):** `AsyncFd` read interest + shutdown-biased `select!` (patch 0034); the boot-hook gate warns once (`check_boot_verified_hook` returns `HookVerification`, the caller prints); CLI tests for `--allow-unverified-hook` against the built binary (`crates/orx-cli/tests/cli_flags.rs`); CONFIGURATION says to delete the `[api_auth]` `.bak` once the edit works | host [UPSTREAM] doc | done |
| T-OR-180 | Detector defaults: enable the seven project detectors with zero false positives on all recordings in the shipped config template. **Done (v1.10.0)** | config | done |
| T-OR-181 | Technical screen radio fields: serving cell (PLMN, ECGI/TAC, PCI, EARFCN) and RSRP/RSRQ from the analysis harness's cell and ML1 measurement data | [UPSTREAM] | open |
| T-OR-182 | Web UI: stop polling `/api/gps` every second while GPS is disabled (it logged a 404 console error each time). **Done (patch 0038)** | [UPSTREAM] | done |
| T-OR-183 | Daemon shutdown logs `failed to update QMDL entry size while closing it: NoCurrentEntry`: the entry is closed before the final size update (present in upstream v0.13.0) | [UPSTREAM] | open |
| T-OR-184 | Display: a press on a dark screen only wakes it (Orbic backlight GPIO), so the stock home screen no longer takes over the screen's lit period. **Done (patch 0036)** | [UPSTREAM] | done |
| T-OR-185 | Web UI Auto / Light / Dark theme toggle. **Done (patch 0037)** | [UPSTREAM] | done |
| T-OR-186 | `stock_ui_takeover`: grab the stock screen program's buttons, pause it, own the backlight; Menu hands its menu back for 8 s, a 2 s OK hold hands over for power-off (patch 0039). **Done (v1.10.0):** verified on hardware (menu, 30 s sleep/wake, power-off on the second hold); on in the Orbic template | [LOCAL] | done |
| T-OR-193 | Review-backlog remediation: every still-open finding from the Antigravity, Codex, CodeRabbit and Copilot reviews of PRs #1-#66 (about 500 audited items plus PR #66 rounds 3-5) fixed with tests or answered with evidence, in one PR stacked on #66; reviewer-template fixes re-synced; tickets T-OR-187..192 minted for the deferrals. Each original PR carries a comment pointing at the fix. Minted 2026-12-07. **Done:** PR #67, squash-merged into #66 as 976e6cd after eight review rounds (the last two with no blocking issue; their remaining items are T-OR-195) | host / [UPSTREAM] / [LOCAL] / doc | done |
| T-OR-195 | Post-convergence hardening from PR #67 review round 7 (no blocking issues; deferred so the backlog PR could merge): read `config.toml` through the same `O_NOFOLLOW\|O_NONBLOCK` descriptor that `tighten_secret_file` chmods (patch 0029); skip log rotation in `start)` when a supervisor is already running (0027); portable permission check in `calib-run.sh` (python `st_mode & 0o077`, not GNU `find -perm /077`); `reanalyze` reuses its staging file instead of unlink-and-recreate; `scat-crosscheck.sh` relies on `pipefail` and validates `total_messages` as a non-bool int; `wants_help` per-subcommand value flags and empty values; `pull` rejects empty or repeated `Transfer-Encoding`; nits: clear `last_event` on a mid-boot takeover (0039), the watchdog-sleeper TERM window (0027), the `orx purge` synopsis in INSTALL.md. Added from round 8: `hold_handover` cleared on a later Menu press (0039); `stop)`'s 10 s wait derived from `RH_STOP_TIMEOUT` (0027); close the fd when `fchmod` fails (`orbic-backup.py`, `orbic-shell.py`); reap the backoff `sleep` on a TERM (0027); the reviewer's bracket-expression check in `agy-review.sh` (template). Added from #66 post-#67 round 1 (the rounds after #67 merged into #66, numbered apart from the earlier #66 rounds 3-5 that T-OR-193 covers): a mid-boot takeover clears all pending button state (0039); `"2G/3G"` vs a 5-char count overlaps 1 px on 128x128 (0035/0036); re-read `(last, presses)` together after `poll_sys` (0036); `get_config` normalises `ntfy_url` like `gotify_url` (0005); rate-limit the repeating bind-retry warning (0028); `purge --apply` pre-verifies every pulled copy or names already-deleted recordings in an error; `soak.py` password-file owner/mode checks (as `orbic-ui-read.py` does); supervise-respawn kills its background processes on exit; `ota_state_from_ls` reports Unknown on an I/O error; bounded, no-follow reads in `archive`/`purge`; `strip_suffix('%')`; a shared transfer deadline in `TcpShell::put`; colorblind battery colour (0035); the takeover checkbox help text (0039); the `agy_jail_rt` guard (template). Added from #66 post-#67 round 2: drain every queued `DisplayState` per display-loop pass, and drop an abandoned takeover without the 1 s sleep (0039); a `resume_stock_ui` test with a stubbed `pidof`; create `soak.md` exclusively like `soak.csv`; synthetic menu presses not relying on the debounce, and the 0039 commit message on per-press device logging. Added from #66 post-#67 round 3: re-check the stock program's input devices after `SIGSTOP` and bind its identity to `(pid, starttime)` (0039); do not resume the stock UI while an orphaned daemon still holds the grab (0039 init script); retention excludes the current recording by index, not name (0025); `rescue` TOML scan handles multi-line arrays and refuses a duplicate `qmdl_store_path`; a `MediaQueryList.addListener` fallback for old WebKit (0037); stricter `HTTP/1.0`/`1.1` status parsing and capped device tokens in errors; `severity_counts` width and `Canvas::hline` with `x1 < x0` (0035); `menu_code` cleared with an expired handover (0039); the PROJECT-STATUS `orx ops` row and the T-OR-184/185 bullets in the Phase 7 to-do. Added from #66 post-#67 round 4: a button device whose `try_clone` fails is still recorded as watched (0039); `pid > 0` before `kill` (0039); `soak.py` keeps its CPU baseline when a `/proc/<pid>/stat` read fails; `verify` clips `root.state`; `pull` drains nothing on a `204` without `Content-Length`; `check` names `ENETUNREACH`/`EHOSTUNREACH` instead of "timed out"; `read_bounded` uses `saturating_add`. Added from #66 post-#67 round 5: `alert set --clear --apply` clears a whitespace-only `ntfy_url`; `start)` does nothing (no rotation, no prestart) when a supervisor already runs (0027); supervise-respawn's fake daemons install their TERM trap before writing their pid; `orbic-backup.py` checks label collisions against the whole output directory, not just `--only`; `soak.py` fails a recording that shrinks mid-segment; `scat-crosscheck.sh` refuses a whitespace-only `--scat`; `archive::build_index` reads reports without following symlinks. Added from #66 post-#67 round 6 (the last): `orbic-shell.py` refuses glob characters in `diff` operands (`diff d* x`) and accepts `diff --`; `soak.py` re-checks `:24` after an interrupted open (a late-binding listener) and reports an invalid credential file as an error, not a traceback. Added from PR #69 round 3 (test helper): a symlink-to-directory cleanup test; skip a colliding temp-dir name instead of clearing it; the chain scanner recurses into `src/` subdirectories, follows a chain onto the next line, respects identifier boundaries and ignores `//` inside strings; refuse a NUL in a label; document that labels may contain spaces. Minted 2026-12-07. **Split 2026-12-08:** every host-side item (orx-cli, `scripts/`, `tests/`, docs) and the PR #69 round-3 items are done in the v1.10.0 release PR (`ota_state_from_ls`, `strip_suffix('%')` and the `soak.py` password-file checks were already fixed in #67). The daemon / web-UI patch items and the two reviewer-template items moved to **T-OR-196**, so the released v1.10.0 daemon stays the exact build the 72 h soak measured | host / [LOCAL] / [UPSTREAM] / doc | done (host part; rest is T-OR-196) |
| T-OR-196 | Daemon and web-UI items split from T-OR-195 (first held out of v1.10.0 so the released daemon would be the soaked build; **moved into v1.10.0 on 2026-12-08** when the owner chose to fix the dependency advisories, T-OR-197, and re-soak, so this row is listed under v1.10.0 in the release overview). Patch 0029: read `config.toml` through the same `O_NOFOLLOW\|O_NONBLOCK` descriptor `tighten_secret_file` chmods. 0027: `start)` does nothing (no rotation, no prestart) when a supervisor already runs; the watchdog-sleeper TERM window; `stop)`'s 10 s wait derived from `RH_STOP_TIMEOUT`; reap the backoff `sleep` on a TERM. 0039: a mid-boot takeover clears all pending button state (`last_event` included); `hold_handover` and `menu_code` cleared on a later Menu press or an expired handover; drain every queued `DisplayState` per display-loop pass and drop an abandoned takeover without the 1 s sleep; re-check the stock program's input devices after `SIGSTOP` and bind its identity to `(pid, starttime)`; a button device whose `try_clone` fails is still recorded as watched; `pid > 0` before `kill`; the init script does not resume the stock UI while an orphaned daemon still holds the grab; a `resume_stock_ui` test with a stubbed `pidof`; synthetic menu presses that do not rely on the debounce; the takeover checkbox help text; the commit message on per-press logging. 0035/0036: `"2G/3G"` vs a 5-char count overlaps 1 px on 128x128; re-read `(last, presses)` together after `poll_sys`; a colorblind-safe battery colour; `severity_counts` width; `Canvas::hline` with `x1 < x0`. 0005: `get_config` normalises `ntfy_url` like `gotify_url`. 0028: rate-limit the repeating bind-retry warning. 0025: retention excludes the current recording by index, not name. 0037: a `MediaQueryList.addListener` fallback for old WebKit. Reviewer template (fix in `antigravity-pr-review`, then re-sync): the bracket-expression check in `agy-review.sh`; the `agy_jail_rt` guard. Minted 2026-12-08. **Done** as follow-up patches 0040-0047 (one per area; the earlier patches are left unchanged, since squashing fixes into them conflicted with later patches that rewrite the same lines), except the two reviewer-template items, which wait for an `antigravity-pr-review` re-sync | [UPSTREAM] / [LOCAL] / template | done (template items pending) |
| T-OR-197 | **Daemon dependency advisories** (found by the T-OR-104 audit): the daemon's own `Cargo.lock`, inherited from upstream v0.13.0, carried 20 RustSec vulnerabilities (22 counting two the JSON summary omits), and CI's `cargo audit` only covered orx-cli's dependency-free lockfile. **Done (patch 0049):** semver-compatible refresh (rustls 0.23.46, rustls-webpki 0.103.17, serde_json 1.0.157, url 2.5.9, webpki-roots 1.0.12, tokio 1.54.1, ...; aws-lc-rs 1.18.0 / aws-lc-sys 0.44.0, the smallest step the patched rustls allows) and the button poller moved off tokio's deprecated-unsound `AsyncFd::with_interest`. The 10 that remain are not in the shipped firmware daemon (devel `rustcrypto-tls` backend, host installer, installer-gui) and are listed with reasons in `.github/daemon-audit-ignore.txt`; a new `daemon-audit` job in `security.yml` audits the staged daemon workspace and blocks on anything else. Shipped with it in v1.10.0: patch 0048, DIAG-parser bounds on four device-supplied counts that could make the parser reserve up to 128 GiB (process abort) or ~2-4 GB (a panic on the 32-bit device), pulled forward from the v2.2.0 measurement work (T-OR-130). Minted 2026-12-08 | [UPSTREAM] / ci | done |

Exit criteria: soak completes with no daemon exit, no storage exhaustion, hotspot reachable
throughout.

## v2.0.0 Stable release

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-104 | Final security audit and documentation sweep. **Done 2026-12-08** against the v2.0.0 code (main + T-OR-196): every SECURITY-MODEL.md claim re-checked with file:line evidence, five stale/wrong claims corrected, results in its "Audit 2026-12-08" section. Its two follow-ups were minted as T-OR-197 (the daemon's `Cargo.lock`, 22 RustSec advisories with 7 in linked crates, plus a CI audit of it; done in v1.10.0) and T-OR-198 (`wpa_sta.conf` 0600 from the start; done in v2.0.0, patch 0050). The 22 here and the 20 in T-OR-197 are the same finding: `cargo audit`'s JSON summary counts 20 and omits two it lists | doc | done |
| T-OR-198 | `wpa_sta.conf` created 0600 from the start (from T-OR-104): the `wifi-station` crate (0.10.1) writes it with the default mode and chmods afterwards, so the Wi-Fi client key is briefly readable by local processes. Fix upstream in `wifi-station` or wrap the write in the daemon. Minted 2026-12-08. **Done 2026-12-10** (patch 0050): the config endpoint calls a daemon-side `write_wpa_conf` that keeps `wifi-station`'s rules and content but writes a temporary file unique per call (`<name>.tmp.<pid>.<nanos>.<n>`), created exclusively with mode 0600 and `O_NOFOLLOW`, then renames it over the target (never writing through a symlink, and overlapping saves never touch each other's file; it is flushed before the sync, so a failed write is never renamed into place); 6 tests | [UPSTREAM] | done |
| T-OR-199 | Patch-series order matches the policy: `docs/PATCH-POLICY.md` said `[UPSTREAM]` patches come before `[LOCAL]` ones, but the series is in release order with four `[LOCAL]` patches (0027, 0039, 0046, 0047) among them, and 0045 did not apply without 0039. Policy corrected to what it protects (the `[UPSTREAM]` set applies, and builds, without the `[LOCAL]` ones); 0045 regenerated with two lines of context (the full series' tree is byte-identical); `PATCH_SET=upstream scripts/apply-patches.sh` checks that it applies and a CI step that it compiles (`cargo check --locked`). Minted 2026-12-10. **Done 2026-12-10** | host | done |
| T-OR-200 | Screen stuck white after a daemon restart while the screen is dark (`stock_ui_takeover`, patch 0039; found in the v1.10.0 release checks 2026-12-12). Reproduced: with the screen dark (30 s idle), a config save restarts the daemon, which resumes `qt_daemon` and pauses it again 2 s later; the panel then shows plain white, OK does not wake it, and only a power cycle recovers it. The driver reads the normal dark state (`bl_gpio=0`, `sleep_mode=0`) and the daemon keeps recording. Suspected: the resumed `qt_daemon` starts its own panel wake and is paused partway through. Fix: re-initialise or re-wake the panel when taking over, or wait for the stock program to settle before pausing it; add an on-device check. Also: after a cold boot the first wake press was once missed. Moved from v2.0.0 to v2.1.0 on 2026-12-12: a fix can only be verified by someone watching the screen. Shipped in v1.10.0 as a known issue: the takeover is off in the daemon's defaults, and the Orbic template turns it on but installs `ui_level = 1`, where it does not run, so only units switched to a full-screen level are exposed. Minted 2026-12-12 | [LOCAL] | open |
| T-OR-201 | Unexplained device reboots, 2026-12-12 01:26-01:43 EST (found in the v1.10.0 release checks). Four reboots in 17 minutes, about 2-11 minutes after each boot, one coinciding with an OK press; then none in many later presses or the following minutes. Each was a processor-controlled shutdown (PMIC: PS_HOLD; power-on reason Hard_Reset), not power loss or the watchdog; the daemon's log stops mid-run with no shutdown message, and no new process appeared. They followed an unusual sequence: the T-OR-200 white screen, several daemon restarts that paused and resumed `qt_daemon`, and power cycles; the 72 h soak before it had none. Evidence: `backups/2026-12-12-reboots/` (gitignored). Next: capture the kernel log across a recurrence (stream `/proc/kmsg`), test with `stock_ui_takeover = false`, and rule out a stock modem crash. Moved from v2.0.0 to v2.1.0 on 2026-12-12: it needs a person at the device to reproduce. Minted 2026-12-12 | device | open |
| T-OR-105 | Release v2.0.0 (2026-12-12) | host | done |

Exit criteria: [docs/RELEASE-PROCESS.md](docs/RELEASE-PROCESS.md) checklist passes; all
`[UPSTREAM]` tickets either merged upstream, open as upstream PRs, or explicitly declined with
the reason recorded.

## v2.1.0 Detection depth I -- reject-cause / bidding-down + structural enablers

Goal: the highest-signal, parse-only detection gain (the Marlin reject-cause family) plus the two
structural refactors the later detection work needs. See
[ref-docs/css-detection-sota-2026-12-06.md](ref-docs/css-detection-sota-2026-12-06.md) and
[ref-docs/rayhunter-upstream-ecosystem-2026-12-06.md](ref-docs/rayhunter-upstream-ecosystem-2026-12-06.md).

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-126 | Analysis format: allow >1 event per (analyzer, message) -- prerequisite for scoring and multi-flag alerts (upstream #1139). **Done (patch 0051):** `Analyzer::analyze_events` returns several events; the report keeps the most severe per analyzer in `events` and the rest in an `additional_events` list written only when non-empty, so single-event reports are byte-identical and `REPORT_VERSION` stays 2 | [UPSTREAM] | done |
| T-OR-127 | Single heuristic harness in `main` that can be fed non-DIAG inputs (Wi-Fi/GPS/timing), mirroring the upstream #1185 harness refactor. **Done (patch 0052):** `HeuristicInput::External` (a position fix, or a Wi-Fi AP reduced to its OUI) through the same dispatch, without advancing the DIAG packet counter; nothing feeds it yet | [UPSTREAM] | done |
| T-OR-128 | NAS reject-cause + bidding-down analyzer (Marlin family). **v2.1.0 scope = LTE EMM/ESM reject causes** (Attach/TAU/Service Reject/Auth) + forced freq/band downgrade; **alerts on CAUSE** and extends `nas_reject_identity` + `rat_downgrade`. The **pre- vs post-security split is deferred to v2.2.0 (T-OR-171)** -- SHT alone misclassifies on this modem (0xB0EC SHT=0 appears for protected inner PDUs too). GMM/MM 2G/3G causes (LAU/RAU/CM-Service) are gated on legacy decoding (T-OR-140, v2.3.0). No active 5G-NSA-release signal on the LTE-only MDM9207. **Done for the LTE EMM causes (patch 0053):** `nas_reject_identity` v1 records the cause of every Attach/TAU/Service Reject (security phase `unknown`); #9 Medium and #10 Low unchanged, #3/#6/#7/#12/#14/#35 warn Low, every other cause (#8/#11/#13/#15 included) is an Informational record; per-cause severity via `[analyzers] nas_reject_cause_severity`; still off in the code defaults; 0 new warnings over the 52-recording corpus. Follow-ups: ESM causes (T-OR-202), the intra-LTE frequency redirect (T-OR-203; routine load balancing looks the same, so it needs the per-operator baseline of T-OR-132/134), and unnamed cause numbers (T-OR-204) | [UPSTREAM] | done (LTE EMM) |
| T-OR-129 | Correct the RC400L-is-not-5G claims (upstream #1129) and populate `docs/DETECTION-HEURISTICS.md` (scaffolded in this PR). **Done:** per-detector table in DETECTION-HEURISTICS.md; patch 0054 corrects upstream's `doc/orbic.md` (it claimed 5G NR and Wi-Fi 6; the RC400L is LTE Cat 4, bands 2/4/5/13/66 per the FCC grant, Wi-Fi a/n/ac); our own docs were already right | doc / [UPSTREAM] | done |

## v2.2.0 Detection depth II -- signal / cell-identity / measurement

Goal: adopt the upstream measurement-parsing branches and build the heuristics they unlock. Realizes
the long-pending T-OR-058 / T-OR-117 / T-OR-118.

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-130 | Serving + neighbour RSRP/RSRQ/PCI/EARFCN via ML1 0xB17F/0xB180 (adopt/rebase upstream `fix-81-2`, modularizing `lib/diag`) -- extends the T-OR-058 measurement plumbing (done, patch 0018) to neighbour cells. **Done (patches 0059, 0060):** `fix-81-2`'s parser has been in upstream since v0.12.0 (see `ref-docs/rayhunter-upstream-ecosystem-errata-2026-12-08.md`), so nothing was adopted; measurements now carry RSRQ/RSSI with TS 36.133 range checks (the neighbour-count cap of 32 and the container/UMTS-NAS bounds this work found shipped earlier in patch 0048, T-OR-197), and the daemon shows the latest serving cell and per-carrier neighbours in `/api/system-stats` (`cell`) and the web System Information panel. Over the 52 unit recordings: 275,160 serving and 65,293 neighbour reports, all in range, 0 parse errors | [UPSTREAM] | done |
| T-OR-131 | LTE MAC DL/UL parsing -> GSMTAP/PCAP (adopt upstream `fix-457`) for foxhunting data. **Done (patch 0061):** upstream merged then removed `fix-457` (its writer emitted raw Qualcomm subpacket records as the MAC payload); the transport-block samples are now decoded per SCAT's layouts and exported as framed MAC-LTE GSMTAP via `gsmtap::parser::parse_all` (pcap only; the analyzer path is unchanged, so reports are byte-identical). All 40,634 MAC logs on the unit decode (41,563 transport blocks, 0 errors); in the 34 h soak recording Wireshark decodes all 15,026 new frames (0 malformed), and the P-RNTI blocks match the RRC paging count | [UPSTREAM] | done |
| T-OR-132 | Cell-identity consistency monitor (ECGI/PCI/EARFCN/TAC churn, TAC-change-while-stationary) -- realizes T-OR-118. Capture input (2026-12-10, `ref-docs/orbic-capture-analysis-2026-12-10.md`): a boot scans 9 cells over 6 TACs on 4 bands in ~2 min, so the stationary grace window must cover the first-attach/cell-search phase (minutes, or until the first stable camp), and cells must be keyed on (EARFCN, PCI) or the ECGI: the serving PCI is reused on a second carrier **Partly done (patch 0063, 2026-12-12):** `cell_consistency` v1 learns the first 5 min after the recording's first SIB1 as the initial search, then records each new cell (ECGI key) once as Informational, capped at 32; 11 records on the stationary unit's 57-recording corpus, 0 warnings. Open: TAC-change-while-stationary needs GPS (T-OR-144) | [UPSTREAM] | in progress |
| T-OR-133 | Anomalous-propagation / RSRP fingerprint feature (impossible power, post-reselection dominance); corroborating-weight only **Done (patch 0066, 2026-12-12):** new analyzer `propagation_fingerprint` records, as Informational, a serving-cell (EARFCN, PCI) change to a cell whose first 5 RSRP samples average at least 20 dB above the previous serving level; boot search (5 min) not judged; 0 records on the 57-recording corpus. "Impossible power" is the parser's reporting-range check | [UPSTREAM] | done |
| T-OR-134 | SIB/MIB distribution monitor (learn per-operator SIB1/SIB2 fields; harden SIB6/7 + incomplete-SIB). Capture input (2026-12-10): the band-66 serving cell signals `freqBandIndicator = 64` in SIB1 and its real band in `freqBandIndicator-v9e0`/`multiBandInfoList-v9e0`, so any band-based logic must read those **Partly done (patch 0067, 2026-12-12):** `cell_consistency` v2 warns Low, once per cell, when a SIB2 differs from the one seen under the same SIB1 `systemInfoValueTag` (TS 36.331 5.2.1.3), after the initial search; 0 on the corpus. Open: learned per-operator SIB1/SIB2 distributions (needs multi-operator data); no band logic exists yet, so `freqBandIndicator-v9e0` is a note for whoever adds it | [UPSTREAM] | in progress |
| T-OR-135 | RACH timing-advance outlier (0xB167/0xB168/0xB062 -> `report_measurement`) -- realizes T-OR-117 (upstream #756) **Done (patch 0069, 2026-12-13):** the MAC RACH attempt log `0xB062` (default `full` profile; it already decodes the Msg2 timing advance, so `0xB167`/`0xB168` are not needed) reaches `report_measurement` as `RachAttempt`; new analyzer `rach_timing_advance` (off by default) records, as Informational, a successful access answered with timing advance <= 1 (about 160 m) by a serving cell at -70 dBm or stronger. Calibrated on the corpus without an active SIM: the refused attaches still run random access, 66 attempts over 89 recordings with TA 3-67 or no response (65535), 0 records. The T-OR-117 remainder (connected-mode PCI from 0xB192/0xB193/0xB197, per-PCI RSRP outliers) stays open | [UPSTREAM] | done |
| T-OR-136 | Paging anomaly + pre-security measurement/UEInformationRequest-solicitation flags, including upstream's LPP location-information heuristic (issue #1072 / PR #1184) **Partly done (patch 0064, 2026-12-12):** new analyzer `pre_security_ue_info` flags an RRC UEInformationRequest before the RRC Security Mode Command on a connection set up in the recording (Medium, off by default). Open: paging-rate anomaly (needs per-network calibration: 160-900 records/h diurnal swing on one cell) and the LPP location heuristic | [UPSTREAM] | in progress |
| T-OR-137 | Detector-targeted DIAG capture profiles (forensic/rach/measurement) enabling 0xB0C1/0xB0C2/0xB0EA/0xB0EB/0xB061/**0xB062**/0xB167/0xB168 (0xB062 is consumed by T-OR-135); config-only (low-risk), gated on the read-only diagchar-contention check T-OR-099 (v1.9.0). The capture-profile enablement is a prerequisite for the consumers of these codes, T-OR-135 (Sprint 9.2) and T-OR-171 (Sprint 9.3) -- enable the profile first. T-OR-130 (Sprint 9.1) does not need it: its ML1 `0xB17F`/`0xB180` are captured by the default `full` profile and dropped only by `signalling` (patch 0024), so T-OR-130 runs with `capture_profile = "full"`. Capture input (2026-12-10): in idle, MAC DL `0xB063` is 99.6% P-RNTI paging that duplicates RRC `0xB0C0` (6-8% of bytes), `0xB17F` alone is 49-58% of bytes, and `0xB180` volume swings 20x with serving strength (666/h vs 34/h for ~2.7 dB), so size profiles across serving-RSRP regimes **Partly done (patch 0065, 2026-12-12):** `capture_profile = "forensic"` = full + 0xB0EA/0xB0EB/0xB0C1/0xB0C2/0xB061/0xB167/0xB168, opt-in. Open: confirm on the device that the modem emits each code; size the profile across RSRP regimes | [UPSTREAM] device | in progress |
| T-OR-171 | **Pre- vs post-security reject-cause gating** (the v2.2.0 completion of T-OR-128, deferred from v2.1.0): classify a reject as protected vs plain by **pairing** the downlink security-protected code `0xB0EA` (enabled by T-OR-137) with its decrypted companion `0xB0EC` -- a `0xB0EC` reject paired with a `0xB0EA` frame is protected (for a ciphered `SHT=2` frame the cause is readable only in that companion), an unpaired one is plain, and the companion never also raises a plain-reject alert (no longer guessing from SHT, which misclassifies on 0xB0EC). `0xB0EB` is uplink and cannot carry an EMM reject. **EMM rejects only:** ESM rejects keep T-OR-128's cause-only alerts (phase `unknown`) unless their protected-ESM inputs are separately validated. A missing, ambiguous or profile-off record classifies the reject `unknown`, which keeps its cause-based severity. Prerequisites: confirm the modem emits `0xB0EA` for downlink EMM, and add a `0xB0EA` decoder that delivers the pairing result to the analyzer (the harness parses only plain NAS today). Gate/weight the reject-cause alerts on that classification. Capture input (2026-12-10): every corpus reject follows its Attach Request with no Authentication Request or Security Mode Command in between, so a sequence rule ("no SMC since the attach this recording saw") can label those pre-security without `0xB0EA`; consider it as a first step. Cause #13/#15 rejects are followed by attach retries on other TAs within seconds (#8 is not), a benign boot pattern worth a synthetic vector **First step done (patch 0062, 2026-12-12):** an Attach Reject after an Attach Request by IMSI/IMEI with no Security Mode Command since is labelled pre-security (analyzer v2); all 43 corpus rejects are. Open: the 0xB0EA/0xB0EC pairing for the general case | [UPSTREAM] | in progress |
| T-OR-202 | **ESM reject causes** (follow-up of T-OR-128): classify the ESM cause of PDN Connectivity / Bearer Resource Allocation / Modification Reject the way `nas_reject_identity` v1 classifies EMM causes (catalog meaning, Informational by default, configurable severity). Needs the ESM reject messages from pycrate-rs | [UPSTREAM] | planned |
| T-OR-203 | **Intra-LTE frequency redirect anomaly** (follow-up of T-OR-128): flag an RRC release that redirects the UE to another EARFCN when the per-operator baseline of T-OR-132/134 says that is unusual; routine load balancing looks the same, so it waits for that baseline | [UPSTREAM] | planned |
| T-OR-204 | **Unnamed EMM cause numbers** (follow-up of T-OR-128 review): pycrate-rs decodes a cause value it does not name as `Other` without the number, so a reject shows `#?` and a `nas_reject_cause_severity` override for that value is refused at load. Change the generated cause enums (fork `doublegate/pycrate-rs`) to keep the raw value, then let overrides apply to any 0-255 cause | [UPSTREAM] | planned |
| T-OR-205 | **`nas_reject_identity` v1 polish** (PR #80 review leftovers): duplicate-key warning wording; truncate rejected values echoed in warning logs; reject `additional_events: null` in the web parser as strictly as other non-arrays; refresh the `nas_reject_cause_severity` field doc comment; RSSI bound in the CHANGELOG/ANALYZERS notes; track network-initiated EMM Detach Requests (same cause IE) alongside the rejects | [UPSTREAM] | planned |
| T-OR-206 | **A recording-name collision truncates the older recording** (capture analysis 2026-12-12): recordings are named by start time in seconds and `QmdlStore::new_entry` opens them with `File::create`, so a replayed boot clock (T-OR-207) or two daemon starts in the same second would wipe an existing capture and duplicate its manifest entry. Fix: exclusive create (`create_new`) and a fresh name on a clash; regression test | [UPSTREAM] | done (v2.1.1) |
| T-OR-207 | **A stale boot clock misnames recordings** (capture analysis 2026-12-12): after an unclean reboot the stock `bootmisc.sh` restores `/etc/timestamp` (written only on an orderly halt or reboot), so the clock can start days behind until network time arrives; recordings are named, ordered and expired by that time, and time-window heuristics see a multi-day jump. Fix: detect a clock step (wall vs monotonic) and start a new recording, or rename, once time is sane; refresh `/etc/timestamp` periodically while running | [UPSTREAM]/[LOCAL] | done (v2.1.1) |
| T-OR-208 | **The optional `apidocs` build no longer compiles** (found while adding the T-OR-207 manifest fields): patch 0051 (T-OR-126) derives `utoipa::ToSchema` for `AdditionalEvent`, which holds an `Event` that has no schema derive. CI never builds the feature. Fix the derives and add an `apidocs` `cargo check` to CI | [UPSTREAM] | done (v2.1.1) |
| T-OR-209 | **Installed version in the web UI** (owner request, 2026-12-12): show `vX.Y.Z` beside the Rayhunter logo in the header. `scripts/build.sh` passes the overlay version as `ORX_RELEASE_VERSION`; the daemon reports it as `runtime_metadata.release_version`; the header falls back to upstream's version when unset. The release process bumps the version before the RC build, and the smoke list checks the RC reports the version about to be tagged | [LOCAL] | done (v2.2.0) |
| T-OR-210 | **A supervisor stop under dash occasionally waits the full `RH_STOP_TIMEOUT`** (found 2026-12-13 while debugging the v2.1.1 test 18b CI failure): with `sh` = dash, about one stop in four to eight sends TERM to the daemon but only ends when the watchdog kills it after `RH_STOP_TIMEOUT` (8 s). The v2.1.0 init script shows it too (10 of 40 runs), so it predates v2.1.1; bash does not show it. The stop is still bounded by the watchdog. Next: reproduce under the device's BusyBox ash, then find whether the TERM is lost or the wait misses the exit | [LOCAL] | open |
| T-OR-211 | **v2.1.1 re-date follow-ups** (non-blocking findings from the final PR #82 review round, deferred under the stop rule): (1) after a half-done re-date (a rename and its undo both failed) a second clock step in the same run re-dates the partly moved entry again, so mark the run's re-date spent on that error too; (2) handle filesystems without hard links in `rename_no_overwrite` (`renameat2(RENAME_NOREPLACE)`, or document the requirement for `[UPSTREAM]`); (3) `start_recording` adds the clock offset with unchecked arithmetic; (4) `save_timestamp` leaves its temp file when the write fails; (5) test 18c can race the fake daemon's start (`pgrep` before it exists) | [UPSTREAM] / [LOCAL] | open |
| T-OR-212 | **v2.2.0 detector follow-ups** (non-blocking suggestions from the PR #83 review, round 1): (1) `nas_reject_identity` clears its pending IMSI/IMEI attach only on SMC, Attach Reject or a GUTI attach; also clear it on Attach Accept, Authentication Reject, Detach, TAU/Service and after T3410; (2) a large forward clock step ends the 5 min initial-search window of `cell_consistency` and `propagation_fingerprint` early (T-OR-207 scenario); (3) `pre_security_ue_info` resets its connection state only on RRC Connection Release; also on re-establishment (reject) and MobilityFromEUTRACommand; (4) the status screens count the `forensic` profile's added log codes as Other; (5) the MAC pcap and live-status cell code paths noted in the review; from round 2: (6) an end-to-end SIB1+SIB2 test for `cell_consistency` v2; (7) `propagation_fingerprint`: no "impossible power" claim (it records a jump, not an impossible level), transient-cell baselines (its tests now use synthetic cells, done in round 3); (8) MAC transport-block direction/id mapping, SFN masking and layout tests (patch 0061); (9) stable ordering of neighbour carrier rows in the web UI; (10) per-connection dedup/cap in `pre_security_ue_info` | [UPSTREAM] | open |
| T-OR-213 | **v2.3.0 detector follow-ups** (non-blocking suggestions from the PR #85 review, deferred): (1) RRC Connection Setup retries in poor radio conditions count as separate non-exposing connections in `identity_exposure_ratio`; key a connection on RRCConnectionSetupComplete or drop setups with no traffic before a retry, when live captures allow calibrating it; (2) `legacy_rat_l3`: TS 24.007 header edge cases (skip indicator on RR, extended PD) and the remaining reject causes; (3) a cached "some analyzer observes events" flag in the harness instead of checking per message; (4) per-detector weights in `catcher_score` so the corroborating Informational detectors (`rach_timing_advance`, `propagation_fingerprint`) count 1 while routine Informational records (non-alerting reject causes, new-cell records) stay 0 -- a uniform Informational weight would let an inactive SIM's routine records reach the threshold | [UPSTREAM] | open |
| T-OR-214 | **GSMTAP export truncates EARFCNs above 16383.** `gsmtap/parser.rs` masks the EARFCN to GSMTAP v2's 14-bit ARFCN field (inherited from upstream), so a band 66/71 cell appears in pcap exports with a wrong, smaller channel; found by the T-OR-146 cross-decode (SCAT writes GSMTAP v3 for those cells). Detection is unaffected (analyzers and `--cells` read ML1). Fix: write GSMTAP v3 for such cells, as SCAT does, or carry the full EARFCN another way; needs a daemon rebuild, so tested on the device | [UPSTREAM] device | done (patch 0075; v2.4.1 device test pending) |
| T-OR-215 | **v2.4.0 host-platform follow-ups**: (1) cell database: neighbour cells, RSRQ, band, a SIB parameter fingerprint (T-OR-134) and per-recording metadata (device, firmware, configuration); (2) a live GPS intake endpoint for a companion phone while recording (authenticated, loopback-bound, per SECURITY-MODEL); (3) a QCSuper run of `orx interop compare` (only SCAT 2.1.2 was exercised); (4) a lock on the `data/` database so two concurrent `orx cells import` or `gps import` runs cannot lose each other's additions (each write is atomic, the read-modify-write is not; PR #87 review); (5) bundle polish from the PR #87 review: stream-hash large captures instead of reading them into memory, and catch key-value coordinate forms (`"lat": 10.1234`) in the bundle scan; (6) the final-round agy suggestions on PR #87: apply the regular-file check to `--prev` bundles and validate a `MANIFEST.json.sig` even when no allowed-signers file is given; fail fast on a dangling `--out` symlink; stage the capture snapshot outside `/tmp`; more label spellings (`cell_identity`, `tracking_area_code`) and 14-digit grouped IMEIs in the scan; keep boolean settings whose key looks secret-bearing (`require_auth = true`); multiline-array edge cases in the config redaction; reject `(0,0)` known-cell rows and fail a known-import that matched no row even when `known.tsv` exists; validate the PLMN when parsing observations; report rather than drop malformed stored track lines; stricter GPX tag/attribute matching; numeric `timestampMs` | host | open |
| T-OR-216 | **v2.4.1 raw-DIAG tap and pcap follow-ups** (final-round agy suggestions on PR #89): (1) cap concurrent 503 responders with a small semaphore and a short write timeout, dropping excess connections at once, so a client retrying in a loop cannot pile up tasks and file descriptors; (2) decide on TCP half-close: a client that shuts its write side after the `GET` (`nc`, `socat`) is treated as disconnected today, so either document that clients must keep the write half open or detect disconnects by write failure instead of read EOF; (3) correct the `pcap.rs` comment: with no GPS fix, `{"earfcn":N}` is the first packet comment, so readers must match on the JSON key rather than position; (4) tests that `set_config` keeps the stored `[diag_tap]` and ignores API attempts to change it, and for `diag_tap::container_bytes`. Shipped in v2.4.1 (patches 0075/0076): (1) a cap of 4 in-flight 503 replies with a 1 s write; (2) decided: read EOF stays a disconnect so slots free promptly, and DIAG-TAP.md says clients must keep the write half open; (3) and (4) as listed | [UPSTREAM] daemon | done (v2.4.1; device test pending) |
| T-OR-217 | **Raw-DIAG tap and pcap leftovers** (agy rounds of 2026-12-14/15 on PR #89, non-blocking; done 2026-12-15, patches 0075/0076, device test with T-OR-141): (1) connections hold one of 4 pre-authentication places until their request authenticates, and only then one of the 2 streaming slots, so local connections that never finish a request cannot hold the streaming slots; (2) the wide-channel comment key follows the GSMTAP type (`earfcn`/`uarfcn`/`arfcn`) and the pcap test parses the Enhanced Packet Block; (3) stripping local ticket and review references from patches 0075 and 0076 moved to their EFF submission (T-OR-166); (4) refusals never hold a streaming slot; the listener holds only a weak sender, and is woken when the capture loop's sender drops, so clients disconnect and the listener closes at once if the DIAG reader exits without a shutdown; the `handle` comment on late body bytes is accurate; `verify::gate` checks every row's metadata before hashing and stops at the first failing archive (`orx verify` stays exhaustive); in `orbic-ota-block.py` the fd-close guard ends before `os.fdopen` and manifest lines split on `\n` (control characters refused) as in `verify.rs`; BACKUP-AND-RECOVERY documents a backup with no `mode.cfg` and restoring mode 0644; `405` for non-GET `/diag`; the ETXTBSY regression test uses two spawner threads (still 8/8 against the old helper); (5) from agy round 8: a repeated manifest key is quoted (`!r`) in the error, a header line without a colon is a `400`, and the docs note the `:24` shell also answers over USB while RNDIS is up; (6) from the PR #90 review: the listener wakes on reader exit without a further connection, a client subscribes before its `200` is written, a bare `\r` at the end of a manifest is refused as in `verify.rs`, the 405 test checks `Allow: GET`, the pcap test covers the plain `arfcn` key, and the step-3 restore check handles a backup without `mode.cfg`; agy round 2 on PR #90: the reader-stop token is a child of the shutdown token and every per-client task ends on it (a connection still sending its request no longer waits out `REQUEST_TIMEOUT`), an empty method or path and a header name that is empty or has whitespace before its colon are a `400`, and `wide_arfcn_key` lists every GSMTAP type instead of a `_` arm | [UPSTREAM] daemon | done |
| T-OR-218 | **Tap busy-reply test: fresh idle connections per retry** (agy round 2 on PR #90, nitpick): `busy_replies_are_capped_and_excess_clients_closed_without_one` opens its `MAX_PENDING` idle connections once, outside its retry loop; on a runner slow enough to retry for longer than `REQUEST_TIMEOUT` (10 s) they expire and free pending places, changing what later attempts test. Recreate the tap (or the idle connections) per attempt. Test-only; no flake seen | [UPSTREAM] daemon | open |

## v2.3.0 Marlin Identity-Exposure engine + scoring + 2G/3G

Goal: the state-of-the-art flagship (Identity-Exposure Ratio) plus a weighted multi-factor score and
2G/3G coverage. Active-SIM calibration applies to the ratio denominator.

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-138 | Identity-Exposing-Message ratio engine (exposing/total with a learned baseline) -- Marlin NDSS'25. v2.3.0 implements the **LTE (EMM/RRC) subset** of the 53-message catalog live; the 2G/3G messages are conditional on T-OR-140 **Partly done (patch 0070, 2026-12-13):** new analyzer `identity_exposure_ratio` (off by default) counts RRC connections (Setup to Release) and the ones carrying a Marlin-catalog LTE message (the catalog the diagnostic analyzer used, now the shared `is_identity_exposing_nas`), and warns Low once when >= 50% of the last 10-20 connections were exposing (a sliding window, so a long benign stretch cannot dilute a later run). Fixed thresholds from the published separation; the learned per-operator baseline and "statistically anomalous uptick" logic need an active SIM (T-OR-157/167). An inactive SIM makes every connection exposing; the corpus never reaches 10 connections per recording (at most 9 random-access attempts) | [UPSTREAM] | in progress |
| T-OR-139 | Weighted multi-factor "catcher score" fusing per-connection features (SnoopSnitch-style), replacing per-message booleans; needs T-OR-126 **Done (patch 0071, 2026-12-13), v1:** `Analyzer::observes_events`/`observe_events` let an analyzer see the other analyzers' events for each message; new analyzer `catcher_score` (off by default) sums each other detector's most severe event in a 10 min window (Low 1, Medium 3, High 9) and warns Medium at 4 from >= 2 detectors. It fuses alongside the per-message detectors rather than replacing them. Untested on a live network; 0 warnings on the corpus with every detector on | [UPSTREAM] | done |
| T-OR-140 | 2G/3G L3 -> GSMTAP/PCAP (upstream #1013) + SnoopSnitch-class 2G/3G heuristics (A5/0-A5/1, missing auth, silent/Type-0 SMS, orphaned traffic, IMSI paging) where observable **Partly done (patches 0072-0073, 2026-12-13):** GSM RR (`0x512f`), UMTS NAS (`0x713a`) and WCDMA RRC (`0x412f`) logs are exported as GSMTAP (SCAT's framing); new analyzer `legacy_rat_l3` (off by default) flags no/A5/2 ciphering (Medium), A5/1 (Low), IMSI/IMEI identity requests, TMSI-deleting LU/GMM rejects and Type-0 SMS (Low). Synthetic vectors only: the RC400L is LTE-only and never logs 2G/3G (owner decision to ship untested, 2026-12-13). Open: missing authentication, orphaned traffic, 2G IMSI paging, the 2G/3G half of the Marlin catalog in the ratio | [UPSTREAM] | in progress |

## v2.4.0 Host data platform & interop

Goal: extend the v1.8.0 host pipeline into a cell-observation platform with interop and shareable
evidence. See [docs/CELL-DATABASE.md](docs/CELL-DATABASE.md). v2.4.0 shipped the host half while the
device was away (owner decision, 2026-12-13); the daemon change (T-OR-141) moved to v2.4.1 so it can
be tested on the device.

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-141 | Opt-in raw `/dev/diag` HTTP tap for concurrent SCAT/QCSuper + live-to-Wireshark (upstream #984) -- runs IN the on-device daemon (single-consumer fan-out). Streams UNREDACTED IMSI/IMEI/ICCID/signaling, so: OFF by default, behind HTTP auth (T-OR-081), bound **`127.0.0.1` only** and reached via `adb forward` over USB (the device shares 192.168.1.1 across USB+Wi-Fi, so any non-loopback bind would expose Wi-Fi clients); never a LAN IP or 0.0.0.0 | [UPSTREAM] device | done (patch 0076; device test pending, see docs/DIAG-TAP.md) |
| T-OR-142 | Long-term cell-observation DB (ECGI/PCI/EARFCN/TAC/RSRP/time/location). Shipped: `rayhunter-check --cells` (patch 0074) exports SIB1 identity and serving-cell measurements; `orx cells import/list/new` keep a deduplicated JSON-lines store under `data/` with a "new cell (here)" query; neighbours, RSRQ, band and per-recording metadata go to T-OR-215 | [UPSTREAM] host | done (v2.4.0) |
| T-OR-143 | Known-cell cross-check vs OpenCelliD / beaconDB (Mozilla Location Service is retired) -- flag unknown cells. Shipped: `orx cells known-import` (offline CSV export, LTE rows of the database's networks) and `known-check` (known / unknown / far from the registered position) | host | done (v2.4.0) |
| T-OR-144 | GPS intake (companion/API, GPSD-style) + geotagged war-driving map + per-recording metadata (upstream #971/#1047/#1133). Shipped: `orx gps import` (GPX, Google Takeout and Timeline exports) and `orx map` (GeoJSON: track, cells, warnings placed by time); the live companion endpoint and per-recording metadata go to T-OR-215 | host | done (v2.4.0, offline intake) |
| T-OR-145 | **Signed/hash-chained reproducible evidence bundles** (subsumes the deferred `orx scrub`/`orx bundle`, T-OR-091/092). Shipped as `orx bundle create/verify`: the bundle carries **no capture bytes** (removing bit-packed identifiers cannot be guaranteed), only the regenerated report rebuilt from allowlisted fields, a secret-redacted config and the capture's hash; every file is scanned for identifier, cell-value, coordinate and path patterns before hashing; manifest hash chain and `ssh-keygen -Y` signature | host | done (v2.4.0) |
| T-OR-146 | SCAT/QCSuper cross-decode interop finalized (extends T-OR-093). Shipped: `orx interop compare` (per GSMTAP type/sub-type, pcap/pcapng, GSMTAP v2 and v3) and `scripts/scat-crosscheck.sh --per-type`; SCAT 2.1.2 matched every LTE RRC and NAS kind exactly on 7 real recordings | host | done (v2.4.0) |

## v2.5.0 Firmware / low-level tier

Goal: the firmware tier. The high-risk write-class work is bring-up'd on a **spare RC400L unit**,
gated behind a proven EDL write-restore path. See
[docs/FIRMWARE-MODIFICATION.md](docs/FIRMWARE-MODIFICATION.md) and
[ref-docs/orbic-edl-write-restore-2026-12-06.md](ref-docs/orbic-edl-write-restore-2026-12-06.md).
Every device write is gated on a verified full backup (T-OR-017) and must be reversible.

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-147 | **Prove an EDL write-restore path on a spare unit**: induce a boot failure, then restore via ECC-regenerating firehose `program` (default mode, payload-only input) + cold-boot from the non-booting state; non-destructive scratch write first (`ubireader`->`ubiupdatevol` is the UBI-volume restore path, but an on-device `ubiupdatevol` does NOT satisfy this gate, which needs the raw-partition EDL write + cold boot). No full erase. This ticket's own writes are the controlled proof on a spare; **once proven it GATES the production raw-partition/boot/kernel write-class tickets (T-OR-153 etc.) everywhere incl. v1.9.0**. NV/EFS2 writes stay out of scope regardless. Populates `docs/FIRMWARE-MODIFICATION.md` | doc device | open |
| T-OR-148 | Deeper `diagchar` driver RE (beyond the read-only contention check, which is T-OR-099 in v1.9.0); optional, only if a capture profile needs more than the stock client exposes | doc | open |
| T-OR-149 | Extend the T-OR-095 boot hook (done, v1.9.0, ORB400L only) to other firmware builds, each boot-verified on a spare and added to the hook SHA gate (backup-gated). Net-new scope only; T-OR-095 is not re-done | [LOCAL] | open |
| T-OR-150 | The active-SIM part of OTA suppression that T-OR-096 (done, v1.9.0) could not test: reboot-persistent suppression held over an extended period with an active SIM | device | open |
| T-OR-151 | The service disables deferred from T-OR-097 (inventory done, v1.9.0): disable unneeded stock services one-at-a-time with before/after RAM/CPU/battery and a revert each | device | open |
| T-OR-152 | Perf/battery/thermal (sysfs governor/`lpm`) + display/LED/keep-screen-on -- realizes T-OR-075 | device | open |
| T-OR-153 | **HIGH RISK:** custom kernel module / boot-image tweak on a spare unit, behind T-OR-147 | [LOCAL] device | open |
| T-OR-154 | NV/EFS2 read-only enumeration for capture-fidelity context (never values; no NV writes) | device | open |
| T-OR-194 | **Prove the EDL UBI-rootfs recovery route on a spare** (after T-OR-147): induce a rootfs/init failure, restore the UBI-backed rootfs over EDL from a `ubinize` image, and pass the criteria in [docs/FIRMWARE-MODIFICATION.md](docs/FIRMWARE-MODIFICATION.md) -- erase counters and bad blocks handled, cold boot from the non-booting state, and a complete-tree comparison with the backup (paths, file hashes, symlink targets, owner/mode; nested mounts excluded identically). A pass clears the primary for novel boot-affecting rootfs/init writes (T-OR-149..151); until then they stay spare-only. Minted 2026-12-07 from the PR #63 review | doc device | open |

## v2.6.0 Lab validation rig + ML + true-positive calibration

Goal: the shielded lab rig produces the labeled attack/benign corpus that unlocks honest detector claims and
the ML layer, and finally calibrates the off-by-default detectors. Active SIM + shielded lab.
See [docs/LAB-VALIDATION.md](docs/LAB-VALIDATION.md) and
[ref-docs/css-lab-validation-rig-2026-12-06.md](ref-docs/css-lab-validation-rig-2026-12-06.md).

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-155 | Build the rig (srsRAN/OAI/Open5GS + test SIMs; eNB on test PLMN 001/01; only-own-SIM-attaches). Per ADR 0003 the whole radiating setup (SDR + the opened/tapped RC400L, whose PCB radiates) sits in a **certified RF-isolation enclosure** qualified at every band the rig uses (optional 2G/3G equipment stays out of scope until authorization and containment cover its uplink and downlink bands), resolved before any active RF; a **documented lawful authorization** (for example an FCC Part 5 license/STA) covering the measurement and routine operation, plus a specialist-approved procedure, comes first -- an accredited RF test facility may host the measurement but accreditation is not authorization to transmit; the leakage ceiling is then an **in-situ** measurement of the assembled enclosure at operating conditions (datasheet S21 + paper link budget does NOT suffice; no Part 15 safe harbor; no ISM proxy; that measurement is the only cellular-band emission into a not-yet-verified enclosure, and only under that authorization), and routine lab operation stays blocked until it passes -- **ADR 0003 stays `proposed` until T-OR-155 settles the basis**; thereafter containment integrity is re-verified each session. Populate `docs/LAB-VALIDATION.md` | lab doc | open |
| T-OR-156 | Graded attacker-level (0-4) + multi-step-attack test corpus -> labeled attack/benign vectors per detector | lab | open |
| T-OR-157 | True-positive calibration of the lab-applicable off-by-default detectors against the lab corpus -- the **TP half of T-OR-061**; set severities. Propagation/RSRP detectors (T-OR-133, RF side of 132/135) are lab-not-applicable and stay corroborating-only (field captures give FP, not TP, evidence). The real-carrier **false-positive baseline** comes from the active-SIM field soak (T-OR-167), not the lab; promote to on-by-default only once BOTH justify it | lab | open |
| T-OR-158 | ML / graph anomaly fusion (offline/companion; message-transition graph or sequence model) trained on the lab corpus; not on-device armv7 | host | open |
| T-OR-159 | Wi-Fi OUI heuristic (upstream #1185) if the RC400L exposes `nl80211` scan; corroborating-only | [UPSTREAM] | open |

## v2.7.0 Fleet + power-user UX

Goal: multi-unit coverage and the power-user surface.

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-160 | Fleet aggregation endpoint (merge multi-unit observations into one cell-DB/map) + pluggable alert sinks (MQTT/Matrix/syslog/email) -- realizes T-OR-048/050. Host-side collector (not on-device); loopback by default, **TLS required off-loopback**; durable retry queue on the host (not the device daemon); GPS to the collector only coarsened; external sinks get a coarsened summary only, no GPS | host | open |
| T-OR-161 | Finder / foxhunt "proximity mode" after an alert (RSRP-trend, receive-only; upstream #736) | host | open |
| T-OR-162 | Plain-language per-heuristic explanations (compile-enforced) + fail-visible harness (from fork `holdTheDoorHoid`) + per-analyzer UI descriptions -- realizes T-OR-077 | [UPSTREAM] | open |
| T-OR-163 | Bulk recording retention/rotation/download (upstream #1202/#1205), i18n/old-browser (#903/#1198), UI detection levels / custom PNGs (#914), full Wi-Fi disable (#880; a device write: opt-in, backup-gated, reversible over USB with tether + ADB confirmed reachable, reconciled with T-OR-151's keep-the-hotspot rule) | [UPSTREAM] device | open |
| T-OR-164 | Plugin architecture for heuristics (upstream #990) -- if the refactor warrants | [UPSTREAM] | open |

## v3.0.0 Upstream convergence, soak, release

Goal: converge with upstream, submit the generic heuristics, soak with an active SIM, and ship v3.0.0.

| ID | Ticket | Tag | Status |
|---|---|---|---|
| T-OR-165 | Rebase the series onto the latest upstream tag; adopt merged upstream (wifi-heuristics harness, GUI installer); drop `[UPSTREAM]` patches merged upstream | [UPSTREAM] | open |
| T-OR-166 | Submit the generic heuristics (Marlin family, cell-ID, TA, SIB-dist, scoring) as PRs to EFF -- human's step per the AI policy; strip local ticket and review references from patch comments first (patches 0075/0076 carry some, from T-OR-217); each only after its T-OR-167 live-carrier FP baseline (and T-OR-157 lab TP rate) is recorded | [UPSTREAM] | open |
| T-OR-167 | Extended multi-day soak with an active SIM; PERFORMANCE.md. Also the live-carrier FP baseline: thresholds tuned on designated sessions are frozen before the FP rate is measured on separate held-out sessions | host | open |
| T-OR-168 | Final security audit + threat-model refresh (5G/SUCI/overshadow blind-spot honesty) + signed release artifacts (realizes T-OR-085) | doc | open |
| T-OR-169 | Release v3.0.0 (full ceremony; gitleaks over full history) | host | open |
