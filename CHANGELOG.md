## [Unreleased]

### Added

- EDL NAND **`boot` recovery** (T-OR-239, 2026-12-22). A T-OR-147 Step-3 `boot` write with the
  streaming writer soft-bricked the primary (WELCOME hang): that writer produces **4-bit** BCH parity
  on this chip, while boot-class partitions need **8-bit**. Writing the factory `boot.bin` with
  **QFirehose + the firehose programmer** recovered it the same day (cold boot, stock UI and Rayhunter
  intact). Adds `scripts/edl-restore.sh` (one partition, from a verified full backup),
  `scripts/edl-backup-oob.sh` + `re/edl-nand-write/edl-streaming-rawoob-read.patch` (**experimental**
  read-only raw capture; no restore from it yet, T-OR-240), `tests/edl-scripts.sh`,
  `docs/EDL-NAND-RECOVERY.md` and `re/edl-nand-write/QFIREHOSE-AND-LOADERS.md`. This **corrects** the
  Step-2 "proven" note below: the streaming write is valid only for partitions that nothing reads with
  8-bit ECC (e.g. `scrub`).
- EDL NAND write-restore path **proven** on the device (T-OR-147 Step 2, 2026-12-21): a direct,
  ECC-regenerating NAND write over EDL now round-trips byte-identically, via the HWID-matched
  streaming loader (`…_enprg_peek.bin`) plus a direct block program (ported from qtools `qwdirect`,
  block-bounded). Root cause of the prior failure was the firehose write path (the firehose loaders'
  NAND-program/ECC config is wrong for this chip and bkerler/edl's firehose/streaming write code is
  incomplete), not the device. The round-trip is byte-identical through the ECC-on read pipeline; whether the
  controller-regenerated ECC/OOB matches what SBL/`aboot` expect at boot is **not** yet established --
  that is Step 3's cold-boot proof, which remains and is **spare-first** (induce a `boot`-class
  failure -> restore -> cold-boot; rehearsed on a spare, then owner-gated primary). Research record:
  `ref-docs/orbic-edl-nand-write-2026-12-21.md`;
  reusable patch: `re/edl-nand-write/edl-streaming-direct-write.patch`.
- EDL NAND write **hardened writer** added (2026-12-21): the full `program_linout` with a bad-block
  pre-scan before any erase, per-codeword `NAND_FLASH_STATUS` OP_ERR/MPU_ERR/DEVICE_STS_ERR
  (`FS_ERR=0x10110`) checks, erase-status and `memwrite()`-return aborts, and a per-block ECC
  re-assert; the write loop is wrapped so `nand_post()` always re-asserts ECC on exit, and it also
  aborts on a busy controller (`fs & 0xF`). The **write mechanism is proven on-device (2026-12-21)**:
  the patch as committed that day (its bad-block pre-scan has since been replaced, see Fixed)
  wrote a **distinct marker** to the primary's `scrub` that read back byte-identical (flash
  actually changed, not a silent no-op), `scrub` was restored to pristine, and the unit cold-booted
  healthy; verbose characterization showed `FS_ERR` never fires on a good write (erase `0x00E000A0`,
  program OR `0x00E070A0`). This satisfies precondition (a)'s write mechanism; before a `boot`-class
  write two gaps remain (bad-block *detection* unverified on this layout; a mandatory whole-partition
  read-back oracle — see the ref-doc "Known limitations"). Opt-in
  env vars: `ORX_EDL_STATUS_VERBOSE=1` (log raw status OR+AND for characterization),
  `ORX_EDL_ALLOW_PARTIAL=1` (else a truncated image fails closed), and
  `ORX_EDL_ALLOWED_BLOCKS=START:END_EXCLUSIVE` (blast-radius guard for a `boot`-class write; rejects a
  negative/inverted range; SCRUB-only by default).
  Patch: `re/edl-nand-write/edl-streaming-direct-write-hardened.patch`; record:
  `ref-docs/orbic-edl-nand-write-hardened-2026-12-21.md`.

### Fixed

- The hardened EDL NAND writer's bad-block pre-scan never read the flash (a misnamed register in
  bkerler/edl's `check_block()`), so a marked block would have been erased. It now uses its own check
  that reads the marker and refuses to write when it cannot tell. Tested in simulation only
  (`tests/edl-bad-block.py`, run in CI; T-OR-240).
- EDL recovery docs: raw restore is untested, not failed; `TZ` and `efs2_bak` have no skipped blocks; the
  8-bit parity can be checked offline. See
  `ref-docs/orbic-edl-qfirehose-recovery-errata-2026-12-22.md`.

## [2.5.1] - 2026-12-21

Review-backlog cleanup on the primary unit: the unfinished non-blocking review comments from the
v2.4.7 (PR #105) and v2.5.0 (PR #107) rounds, plus a few older deferred follow-ups. No new features;
every change is a correctness, safety or efficiency fix. The firmware EDL write-class cluster
(T-OR-147/149/153/194) remains deferred to its own drill.

### Changed

- **`orx services`** (T-OR-235): the `/proc` probe uses one `awk` per process for name/RSS instead
  of two `sed` passes, cutting its forks on the single-core armv7 modem; the `/etc/init.d` inventory
  now marks each script boot-enabled from its `/etc/rc*.d` links.
- **`orx check --shell`** (T-OR-234): probes the `:24` root-shell port once and reuses the result
  for the `--shell` gate, instead of probing it up to three times on an unreachable host.
- **`orx uninstall`** (T-OR-234): reports a directory left because it is non-empty separately from
  one whose `rmdir` failed on a read-only filesystem or permissions, instead of labelling both
  "kept non-empty".
- **daemon harness** (T-OR-213): caches whether any analyzer observes others' events as analyzers
  are added, rather than rescanning every analyzer on each message.

### Fixed

- **`identity_disclosure`** (T-OR-233, hardened per the T-OR-234 review): reads an uplink Identity
  Response copy that a reordered feed logs before the decrypted NAS entry, so its protection is
  reported instead of "copy never arrived". Only a content-confirmed readable copy (Plain /
  IntegrityOnly / NullCiphered) is carried backward; a length-only Ciphered match is not, so a
  coincidental same-length uplink can never downgrade a genuine disclosure to Informational.
- **`orx` cell database** (T-OR-234): `record_recordings` refuses a manifest line that parses as
  JSON but is not an object with a string `recording`, instead of silently keeping it and
  re-describing its recording.
- **daemon recording loop** (T-OR-234): the DIAG reader closes the current entry on every exit path
  (dropped control channel, stream error, or the stream ending), not only a clean shutdown, and no
  longer panics if the DIAG stream ends.
- **daemon re-date** (T-OR-211): a re-date left half done (a rename and its undo both failed) no
  longer gets re-dated again by a second clock step in the same run; the web-UI clock offset is
  added to the recording's start time with checked arithmetic, falling back to the raw clock instead
  of panicking on an overflowing correction.
- **daemon menu handover** (T-OR-234): the "swallow our own injected press" mark uses the queued
  menu-press key code; the input-grab seam takes a `BorrowedFd` rather than a raw descriptor.

## [2.5.0] - 2026-12-19

Firmware / low-level tier, non-destructive subset. The high-risk EDL write-class cluster
(T-OR-147 EDL write-restore proof, T-OR-194 UBI-rootfs recovery, T-OR-153 persistent kernel/boot
writes, T-OR-149 boot hook for other builds) is explicitly **deferred**: it hinges on a deliberate
induce-failure-then-restore drill over an EDL path never once exercised on this hardware, with no
proven offline unbrick path, so it is not run this release. Everything here is reversible on the
primary with no brick risk.

### Added

- **Opt-in battery power profile** (T-OR-152, patch 0089, `[LOCAL]`): a `power_profile` config key
  (default `stock`, a no-op). `battery` selects a power-saving CPU governor (`conservative`, else
  `powersave`) at daemon start if the kernel offers one; otherwise (the RC400L offers only
  `interactive`/`performance`) it caps the peak frequency (`scaling_max_freq` to the highest bin
  <= ~1 GHz, `998400` kHz here), only ever lowering it. Runtime sysfs only -- no partition, boot
  image or init script -- so it reverts on reboot. `stock` does not undo a prior `battery` change
  (reverting takes a reboot). The measured governor/frequency facts are in `docs/PERFORMANCE.md`; a
  battery-life delta is not yet measured (deferred to a soak).
- **`orx services`** (T-OR-151): a read-only process-footprint and `/etc/init.d` inventory over an
  already-open `:24` root shell (never opens or closes it). It changes nothing on the device -- the
  "before" picture for the manual, one-at-a-time service disable/measure/revert procedure. A
  *persistent* service disable remains a boot-affecting change deferred with the EDL cluster above.

### Changed

- **NV/EFS2 read-only enumeration** (T-OR-154): documented the NV/EFS2 read surface for
  capture-fidelity context from the existing NAND RE -- partition map and the DIAG-relevant items --
  **without reading any live NV/EFS2 values**. No NV/EFS2 write is in scope regardless of the EDL
  cluster.
- **Diagchar driver RE** (T-OR-148): assessed as not needed this release -- the existing read-only
  DIAG-contention RE (T-OR-099) already covers the shipped capture profiles; deeper RE is deferred
  until a capture profile needs more than the stock client exposes.
- **OTA-suppression persistence** (T-OR-150): verified the v1.9.0 suppression (T-OR-096) persists
  across a reboot with the active SIM; see `docs/STOCK-HARDENING.md`.

## [2.4.7] - 2026-12-18

### Added

- **Keep-screen-on option** (T-OR-075, patch 0088, `[LOCAL]`): `keep_screen_on` (off by default)
  keeps the panel lit instead of sleeping it after the idle timeout, while `stock_ui_takeover` is
  on. No effect without the takeover, where the device's own UI owns the backlight.
- **`orx check --shell`** (T-OR-190): over an already-open `:24` shell, compare the installed
  daemon's SHA-256 against `dist/SHA256SUMS` (override with `--sums`) and verify the `misc-daemon`
  boot hook is present and intact. Skipped (and non-zero exit) if `:24` is closed; `orx check` never
  opens or closes the shell.
- **`orx pull-logs` collects the daemon log** (T-OR-192): `GET /api/log` is saved under a dated,
  owner-only name and listed in the pull manifest. `rayhunter.log.1` is only reachable over `:24`,
  which pull-logs does not open; it is never put in an evidence bundle.

### Changed

- **`orx install` keeps a device's existing `config.toml`** (T-OR-173): without `--config` it probes
  `/data/rayhunter/config.toml` over `:24` and leaves it in place if present (fail-closed on any
  doubt); `--reset-config` forces the template. A config written by upstream's installer is kept too.
  The dry run now needs `:24` open unless `--config`/`--reset-config` is given, because it probes.
- **End-of-recording analyzer reporting** (T-OR-233, patch 0086, `[UPSTREAM]`): a disclosure whose
  follow-up never arrives before a recording ends is now reported at the end rather than lost.
  `identity_disclosure` also reads the null cipher straight from the copy instead of tracking NAS
  security state, which removes several sticky-state false-severity cases.

### Fixed

- **`orx uninstall` removes only what it deployed** (T-OR-174): it no longer `rm -rf`s
  `/data/rayhunter/bin`, so upstream's Wi-Fi client helpers survive; it removes its files by name and
  `rmdir`s only empty install directories.
- **Stock-UI takeover review follow-ups** (T-OR-229, T-OR-231, patch 0088, `[LOCAL]`): a cancelled
  handover no longer leaves a stale menu yield; the queued Menu press carries its own key code; the
  injected-press mark is armed only on the pass that sends it; the grabs are kept when a warning
  cancels a handover mid-restart; a restarted stock UI that opens an ungrabbed device fails closed;
  a re-sent press is logged only after it is written; a filling message pipe is drained when the
  paused program is found dead; and the pipe is opened once per drain.
- **Final QMDL size no longer lost on shutdown** (T-OR-183, patch 0087, `[UPSTREAM]`): the size is
  written before the entry is closed, not after, so the shutdown `NoCurrentEntry` error is gone.
- **Host hardening** (T-OR-228): evidence-bundle coordinate spans cover the whole value; `ssh-keygen`
  reads a private copy of the exact signature bytes already checked (no swap between the structure
  and cryptographic checks); interrupted reads are retried; oversize `pull-metadata.json` and
  malformed `recordings.ndjson` are reported instead of mis-handled; non-UTF-8 paths keep their exact
  bytes when a trailing slash is trimmed.

## [2.4.6] - 2026-12-18

### Changed

- **The IMEI detector no longer cries wolf** (T-OR-232, patch 0085, `[UPSTREAM]`):
  `identity_disclosure` rated every time the modem gave the network its hardware ID (IMEI) High.
  Many networks ask for it after each sign-on, over the encrypted connection, as a routine check. It
  now goes by how the answer was actually sent: High in the clear or if that is unknown, Medium if
  signed but readable (or with the null cipher), Informational, so no alert, if encrypted. On this
  project's recordings with an active SIM, all 119 former High alerts become Informational. The
  rules for the SIM's permanent ID (IMSI) are unchanged.
- **`identity_disclosure` is on in the Orbic template** (owner decision, T-OR-232). Expect Low and
  Medium alerts when the SIM's permanent ID is sent, which happens mostly while roaming or after a
  network has rejected the SIM, and on every sign-on attempt with an unactivated SIM; set it to
  `false` there. An existing configuration kept with `orx install --config` is not changed.

## [2.4.5] - 2026-12-18

### Fixed

- **Frozen screen and dead buttons after a long stock-UI takeover** (T-OR-230, patch 0084,
  `[LOCAL]`; the freeze affects v2.4.3 and v2.4.4 with
  `stock_ui_takeover = true`, the hung stock programs every version since v1.10.0): the other stock programs
  send the stock screen program its updates through a pipe (`/tmp/.qt_pipe`) that only it reads.
  While the takeover kept it paused, the 64 KiB pipe filled in about 40 minutes and
  `notifymgr` hung; after a pause of 6 h or more, Menu restarted the stock program, which then hung
  on the same full pipe before it had opened its buttons. The daemon now empties the pipe before it
  fills, and again before any restart. If messages were dropped, the stock program is restarted
  rather than resumed, so it does not show stale information. Until you update, set
  `stock_ui_takeover = false`; a frozen unit recovers with a power cycle.
- **One Menu press opens the stock menu** (T-OR-226, patch 0084). On the test unit the first press
  after any pause showed only the stock status bar: the resumed stock program put its screen to
  sleep at once, and the re-sent press merely woke it. The daemon now lets it settle and, if it has
  gone to sleep, wakes it before sending the Menu press. After a restart it waits for the program's
  buttons and splash screen first (the menu opens after about 7 s) and keeps the takeover running;
  before, the takeover ended there. If the program does not come up within 30 s, the screen is left
  to it.

## [2.4.4] - 2026-12-18

### Fixed

- **Dead menu button under the stock-UI takeover: root cause found and fixed** (T-OR-223, patch
  0082, `[LOCAL]`): a Menu press only woke the screen while a detection warning was showing, and a
  warning stays until the next recording starts, so after any warning the stock menu (and its
  admin-password screen) was unreachable for the rest of the recording: days on the December trip,
  and again on 2026-12-18 after a Medium IMSI-paging warning. Menu now opens the stock menu over a
  warning too, under the takeover and under the ordinary button handling (which applies with the
  takeover off or after a long-pause restart ends it), on every level that watches the buttons,
  the technical screen included; the warning is drawn again when the screen comes back, and
  a new warning ends the menu window at once. After a pause of 6 h or more the first press still
  restarts the stock program, so the menu then opens on a second press (T-OR-226). OK still only
  turns pages over a warning, and the 2 s OK hold still reaches power-off. The Orbic template keeps
  `stock_ui_takeover` off until the multi-day run confirms the fix.
- T-OR-227: the takeover test fixture no longer leaves a child process behind when it fails to
  start, and the GPS record flush comment says when the flush runs (patches 0082/0083).

## [2.4.3] - 2026-12-17

### Added

- **Cell database extras** (T-OR-215, patch 0081 and `orx`): `rayhunter-check --cells` adds
  neighbour-cell observations, RSRQ, the band each cell broadcasts in its SIB1 (with
  `freqBandIndicator-v9e0` for bands above 64; never guessed from the EARFCN) and a SIB2 fingerprint
  (FNV-1a over its UPER encoding, the same in every build). `orx cells list` shows each cell's band
  and how many SIB2 versions it has sent.
- **Per-recording metadata** (T-OR-215): `orx pull-logs` writes `pull-metadata.json` (versions, OS,
  device, capture profile, detectors on; allowlisted fields only, no secret), `orx cells import`
  records it for each recording of the archive, and `orx cells recordings` lists it.
- **Live GPS from a companion phone** (T-OR-215, patch 0080): `GET /api/gps-records/{name}` serves a
  recording's stored positions; `orx pull-logs` fetches them into `<name>-gps.ndjson` and
  `orx gps import --dir <archive>` adds them to the track. Positions reach the daemon through
  upstream's `POST /api/gps` (`gps_mode = 2`) over the hotspot, which now needs a login (see Security).
- **QCSuper interop** (T-OR-215): `scripts/qmdl-to-dlf.py` converts a recording for
  `qcsuper --dlf-read`; on 8 recordings QCSuper 2.1.4 matched our parser exactly on every LTE RRC and
  NAS kind.
- **Upstream submission staging** (T-OR-166): `scripts/upstream-prep.py` stages the `[UPSTREAM]`
  series for EFF with this project's ticket and review references removed (comments and messages
  only; `patches/` unchanged) and a branch per heuristic group; `docs/UPSTREAM-SUBMISSION.md`
  summarizes each group. Opening the PRs remains the maintainer's step.

### Security

- **The GPS intake requires a login** (T-OR-215, patch 0080): `POST /api/gps` refuses positions
  (`403`) unless `[api_auth]` has a password, a config write cannot select `gps_mode = 2` without one
  (`400`), and startup warns. That password guards the whole web UI and API, is set only in
  `config.toml`, and crosses the hotspot Wi-Fi as plain HTTP with the positions (WPA2 only): an
  owner-approved exception to the TLS rule, documented in SECURITY-MODEL.
- `orx purge --pulled` requires a listed `<name>-gps.ndjson` to match its pulled hash before deleting
  the recording; pull metadata from the device is stored and printed with control characters
  stripped.
- `orx bundle verify` no longer passes a `MANIFEST.json.sig` it cannot check: the file is exempt
  from the scan, and even a well-formed Ed25519 key and signature are 96 bytes only `ssh-keygen`
  binds to the manifest, so without `ssh-keygen` a signed bundle fails verification. The structure
  check also requires an empty reserved field, `sha256`/`sha512`, a known key algorithm and a
  matching signature algorithm.

### Changed

- **Stock UI takeover watch** (T-OR-223, patch 0079): while the stock screen program is paused, the
  daemon checks every 5 s that it is the same live process and releases the buttons if it is gone;
  after a pause of 6 h or more a hand-back restarts it under its vendor watchdog instead of resuming
  it; hand-backs and releases log how long it was paused. The Orbic template keeps the takeover off
  until a multi-day run confirms the cause. Only a live program is signalled: a zombie is neither
  resumed nor killed, and a hand-back to a program that died since the last check ends the
  takeover; a failed restart resumes the program instead; its watchdog is recognized by exact name. After a restart the Menu press
  is not replayed yet, so the stock menu opens on a second press (T-OR-226).

### Fixed

- **PR #97 review** (T-OR-215): a recording's GPS records are streamed rather than read into
  memory, and each fix is flushed when written; a unit already set to `gps_mode = 2` without a login
  can still take unrelated config changes; a SIB2 pairs only with the SIB1 just before it, even when
  that SIB1 was not stored, and its repeat key includes the TAC; `orx map` places only SIB1 and
  serving-cell sightings; a pull removes the previous `pull-metadata.json` before it writes any
  recording; `orx` requires a TAC and lowercase
  fingerprint on SIB2 rows, reports each cell's band from its latest SIB1, and drops a previous
  `pull-metadata.json` when a new snapshot fails; `cells known-import` parses the export before
  taking the database lock; the lock file is re-checked after opening; bundle verification reads at
  most 16 KiB of `MANIFEST.json.sig`, checks the SSHSIG structure and namespace, decodes base64
  strictly and canonically, finds E7 coordinates of any length and labelled coordinates split by
  tabs or newlines, measures latitude/longitude nearness between the label-to-value spans (a
  padded value is not out of reach), matches coordinates in logarithmic time per label, refuses a dangling `--out`
  given with a trailing slash, and handles a TOML string closed by four or five quotes; `qmdl-to-dlf.py` skips a frame cut off inside an escape and leaves
  no output file on failure; `upstream-prep.py` drops the `[UPSTREAM]` tag, checks the daemon crate
  too and fails (with cargo's output) when the cleaned series does not build, rewrites continuation
  lines, rejoins a stranded period, and keeps parentheticals that name no ticket; it leaves no
  placeholder files behind when the check is interrupted, and never treats a Rust attribute as a
  comment. `cells import` validates `pull-metadata.json` before writing anything, reading an
  archive's GPS files is bounded at 16 MiB each, and a symlinked `--db` is refused even with a
  trailing slash.

- **Concurrent database imports could lose additions** (T-OR-215): `orx cells import`,
  `orx cells known-import` and `orx gps import` now hold an exclusive advisory lock on `<db>/.lock`
  (`0600`) from reading a stored file to writing it back. A run that finds the lock held waits up to
  10 s, then fails naming the lock file.
- **Evidence bundles** (T-OR-215, from the PR #87 reviews): the capture is copied to its snapshot
  and hashed through a fixed 64 KiB buffer instead of being read whole into memory; the snapshot is
  staged owner-only beside `--out` instead of in `/tmp`; a dangling `--out` symlink is refused
  before any work; a `--prev` bundle must hold only regular files, as the verified bundle must.
- **Bundle scan gaps** (T-OR-215): the scan now also refuses labelled coordinates
  (`"lat": 10.1, "lon": -30.2`, `lat=... lng=...`, `latitudeE7`/`longitudeE7`), the labels
  `cell_identity` and `tracking_area_code`, and 14-digit grouped identifiers (an IMEI without its
  check digit, `35-209900-176148`, or space-grouped).
- **Config redaction** (T-OR-215): a boolean whose key looks secret-bearing (`require_auth = true`)
  is kept instead of being shown as `REDACTED`; a multiline array is skipped to its real closing
  bracket (brackets inside strings and comments are ignored), so a `]` in an element cannot end it
  early and a nested array's line is never copied as a table header.
- **`orx bundle verify` ignored `MANIFEST.json.sig` without `--allowed-signers`** (T-OR-215): the
  file must now be an armored OpenSSH signature and a valid signature of the manifest by its embedded
  key (`-Y check-novalidate`); verify reports that the signer was not checked, and fails when
  `ssh-keygen` is not installed (see Security).
- **Cell and GPS intake validation** (T-OR-215): known-cell rows at 0,0 are malformed; a
  known-import that matches no row fails even when `known.tsv` already exists; an observation whose
  PLMN is not a 3-digit MCC and 2- or 3-digit MNC is refused; stored track lines with an invalid
  position are counted and warned about instead of dropped silently; GPX tag and attribute names
  match whole names only (`<trkptx>`, `latitude=` and text inside another attribute's value no longer
  match); Google location history accepts a numeric `timestampMs`.

## [2.4.2] - 2026-12-17

Fixes for the known issues listed in v2.4.1 (T-OR-221..T-OR-224), plus a security fix found while
reviewing them (T-OR-225). Upstream pin: EFF Rayhunter v0.13.0 (patch series 0001-0078). This
release changes the on-device daemon; it was device-tested on `ORB400L_V1.2.0_BVZRT` on
2026-12-17: installed over a verified full backup with the running config, version 2.4.2 and
recording checked; a one-key `POST /api/config` changed only that key (all 14 detectors and the
storage cap kept); a `POST` carrying `[webdav]` was ignored and `GET` showed no WebDAV password;
and the trip recordings re-checked with the release's parser gave no SIB2 alert (v2.4.1's code
gave two on the same recordings).

### Fixed

- **False "SIB2 changed without a new value tag" alerts** (T-OR-224, patch 0077, `[UPSTREAM]`):
  `cell_consistency` fingerprinted a SIB2 by its debug text, and the `bitvec` type in it prints a
  heap address, so two byte-identical broadcasts could look different and fire a Low alert. It
  fires once per cell, so a false alert also hid a later real change on that cell. It now hashes
  the SIB2's UPER re-encoding (through a new `telcom_parser::encode`); a SIB2 that does not
  re-encode is skipped. This caused the one SIB2 alert in the December 2026 trip recordings.
  Regression tests decode identical SIB2s into separate live allocations, whose debug texts
  differ, and fail with the old fingerprint.
- **`POST /api/config` no longer resets the settings a body leaves out** (T-OR-222, patch 0078,
  `[UPSTREAM]`): the body is merged onto the running config (objects such as `analyzers` key by
  key; `null` clears an optional setting), where it used to be deserialized alone, so a one-key
  body turned off every detector that defaults to off and removed the storage caps. A body that
  is not a JSON object, or a value of the wrong type, now gets `422` and nothing is written, and a
  write that arrives after another has triggered the restart gets `503` (it would otherwise merge
  onto the config being replaced). The redacted secrets keep their rule: `null` or left out keeps
  the stored value, for `ntfy_auth` and `gotify_token` only while their URL is unchanged, so a
  body that repoints the URL never carries the stored credential to it. The web UI and `orx alert
  set` send the complete config and behave as before; `[api_auth]` and `[diag_tap]` stay
  config-file-only.

### Security

- **`[webdav]` is config-file-only on the API, and its password is no longer readable** (T-OR-225,
  patch 0078, `[UPSTREAM]`): the docs already called `[webdav]` config-file-only, but `POST
  /api/config` accepted it, so any client that could reach the API (unauthenticated by default)
  could point `webdav.url` at its own server and have every capture uploaded there, and `GET
  /api/config` returned the WebDAV password. `POST` now ignores `[webdav]` like `[api_auth]`, and
  `GET` redacts the password. Set it by editing `config.toml`.

### Changed

- **The Orbic config template turns `stock_ui_takeover` off** (T-OR-223, mitigation): on the test
  unit, after days with the takeover on, the menu button stopped opening the stock menu, which
  holds the admin-password screen, and the buttons stayed dead until a restart. The cause is still
  open; set it to `true` to opt in. Installs that pass their own config are unaffected.

### Documentation

- **Restore steps print their own verdicts** (T-OR-221): the `:24` shell shows no prompt or exit
  status, so every command in BACKUP-AND-RECOVERY's mode-file restore and DIAG-TAP's mode-9 switch
  now prints `OK` or `FAILED` (or `PRESENT`/`ABSENT`). The `mode_tmp.cfg` restore explains the
  one-argument `printf` form for content with non-printable bytes, with an example.

## [2.4.1] - 2026-12-16

The daemon half of Phase 11: an opt-in raw DIAG tap (T-OR-141) so SCAT or QCSuper can read the
modem alongside Rayhunter, and a GSMTAP fix that keeps EARFCNs above 16383 out of the 14-bit ARFCN
field (T-OR-214), plus the review follow-ups T-OR-216..T-OR-220 and a full-backup gate for device
writes. Upstream pin: EFF Rayhunter v0.13.0 (patch series 0001-0076). This release changes the
on-device daemon; it was device-tested on `ORB400L_V1.2.0_BVZRT` on 2026-12-16: installed over a
verified full backup, version and recording checked, the tap enabled through `config.toml`,
reached over `adb forward` after the temporary mode-9 USB switch, capped at two clients (`503` for
a third), decoded with our parser and SCAT 2.1.2, then disabled and the normal USB mode restored.

### Added

- **Raw DIAG tap** (T-OR-141, patch 0076, `[UPSTREAM]`; off by default): with `[diag_tap] port` set
  and an `[api_auth]` password, the daemon streams the modem's raw DIAG messages (QMDL format) at
  `GET /diag` on a listener bound to `127.0.0.1` only, so SCAT or QCSuper can read alongside
  Rayhunter over `adb forward`. The stream is unredacted (IMSI, IMEI, SMS, signalling). The tap is
  config-file-only (the config API also refuses to move the web UI onto the tap's port), refuses to
  start without a password, accepts exactly one `Authorization` header, and streams to at most two
  clients. A connection takes one of those two slots only after it authenticates, so local
  connections that never finish a request cannot hold the streaming slots, though four of them can
  fill the request places (further connections get a `503`) until they finish or time out
  (T-OR-217). It caps its "busy" replies so a retrying client cannot pile up work, answers `405` to
  other methods on `/diag` and `400` to a malformed request (a method or header name that is not an
  RFC 9110 token, a path byte other than visible ASCII, a control byte other than tab in a header
  value, or a header line without a colon; T-OR-218), closes every refused connection cleanly within
  1 s so curl sees the status code (decided by the request head alone, whatever TCP does with a
  body), never blocks the capture loop, and disconnects its clients if the daemon's DIAG reader
  stops. It forwards only the log codes the active `capture_profile` enables and sends nothing to
  the modem. See [docs/DIAG-TAP.md](docs/DIAG-TAP.md). Daemon change, device-tested on 2026-12-16,
  including the USB-mode switch (see the overview above).

### Changed

- **The backup gate checks the whole backup** (PR #89 review): `orx install`, `uninstall` and
  `harden --apply`, and `orbic-ota-block.py`, used to verify only the root-filesystem archive, so a
  write could go ahead with a missing or corrupt `data`, `usrdata` or `cache` archive. They now
  require every manifest entry to be `ok`/`ok-live` and every archive to match its recorded size and
  SHA-256, as the project's "verified full backup" rule says. `orx verify` uses the same policy.
  `orbic-ota-block.py` now also reads the manifest as strictly as `orx`: a symlinked or oversized
  manifest, a repeated key or a token that is not `key=value` is refused, and the manifest and each
  archive are opened without following symlinks and checked on the open file, so nothing can be
  swapped in between the check and the hash; every row is checked before any archive is hashed, and
  manifest lines split on `\n` or `\r\n` only, with control and invisible-format characters (BiDi
  controls, zero-width characters, U+2028/U+2029) refused even in comments, as in `orx`, so a
  separator cannot hide a failed row behind a `#`; the refusal names the line (T-OR-218). `orx`'s
  write gate likewise checks every row before reading any archive and stops at the first archive
  that fails; `orx verify` still checks and reports them all (T-OR-217). Both apply the same
  pre-checks in the same order before looking at any archive result, and the write gate does so
  before hashing (T-OR-218). Existing complete backups pass unchanged.

### Fixed

- **Pcap exports no longer show a wrong channel for band 66/71 cells** (T-OR-214, patch 0075,
  `[UPSTREAM]`): an EARFCN above 16383 does not fit GSMTAP v2's 14-bit ARFCN field and was
  truncated to a wrong, smaller number. The field now reads 0 (as SCAT writes it) and the real
  EARFCN is in a pcapng packet comment, `{"earfcn":N}`, which Wireshark shows on the frame; the
  packets still decode as LTE RRC. The key follows the GSMTAP type (`uarfcn` for UMTS, `arfcn`
  otherwise), so a future non-LTE caller is not mislabelled (T-OR-217). Detection was never
  affected. Daemon change. Checked on 2026-12-16 against the trip recordings from the test unit
  with the release's own parser and pcap writer (the code behind the daemon's pcap download):
  all 1,116 packets from cells above 16383 carried `0` in the field and the `earfcn` comment.
- **Two flaky tests** (development only):
  - `orx`'s `check_bin_runs_with_config_passthrough` failed about once in 300 runs with "Text file
    busy": another test thread could fork while the test still had its fake script open for
    writing. Tests now create executables through a child process
    (`testutil::write_executable`). Its regression test runs two spawner threads instead of four,
    which still caught the old helper on 8 of 8 measured runs.
  - The tap's busy-reply test assumed each refused client's permit was released before the next
    connected. It now holds the permits on purpose and checks the client past the cap.

### Known issues

- **False "SIB2 changed without a new value tag" alerts** (`cell_consistency`, Low, since v2.2.0):
  the check fingerprints the decoded SIB2's debug text, which includes a memory address, so two
  identical broadcasts can look different. It fires once per cell, so a false alert also hides a
  later real change on that cell in the same recording. Treat this alert as unreliable until
  T-OR-224 is fixed.
- **`POST /api/config` resets every omitted API-writable setting to its default** (inherited
  behaviour; the file-only `[api_auth]` and `[diag_tap]` are kept): a body with one key turns off
  the detectors that default to off and removes the storage caps it does not mention.
  Send the complete config, as the web UI and `orx alert set` do (T-OR-222).
- **`stock_ui_takeover` makes the stock menu button unresponsive** on the test unit (it acts only at
  the full-screen `ui_level` values, 2 and above; the template's `ui_level = 1` is unaffected). To
  get the stock menu back, set it to `false` and restart the unit (`reboot` in the `:24` shell, or
  power it off and on): turning it off through a config restart alone left the buttons dead until
  the unit restarted (T-OR-223).

## [2.4.0] - 2026-12-13

The host data platform (Phase 11, host half): a long-term cell database, a known-cell cross-check,
GPS track import and maps, signed evidence bundles, and a per-type SCAT cross-decode. Patch 0074
(check crate only) on top of v2.3.0 (0001-0073) and upstream v0.13.0. **Host-only:** the release
ships the tested v2.3.0 daemon unchanged, so the device's web UI keeps showing v2.3.0. The daemon
half of Phase 11 (the raw-DIAG tap, T-OR-141) moved to v2.4.1 so it can be tested on the device.
Everything new writes under the gitignored `data/` tree, owner-only. Follow-ups: T-OR-214, T-OR-215.

### Added

- **Cell observations** (T-OR-142, patch 0074, `[UPSTREAM]`): `rayhunter-check --cells <file>`
  writes one JSON line per cell sighting: a cell's SIB1 identity (PLMN, TAC, cell identity) or a
  serving-cell measurement (PCI, EARFCN, RSRP), each when the cell changes and otherwise at most once
  a minute. The output locates the unit; the help text says to keep it private.
- **Cell database** (T-OR-142): `orx cells import --dir <pull>` adds a pull's observations to
  `data/cells/observations.ndjson` (a re-import adds nothing); `orx cells list` shows every cell
  seen; `orx cells new --recording <name>` lists the cells a recording saw for the first time, or,
  with a GPS track, never within 5 km of where they are now.
- **Known-cell cross-check** (T-OR-143): `orx cells known-import --from <cell_towers.csv>` loads an
  OpenCelliD or beaconDB CSV export (downloaded by you; orx makes no network request), and
  `orx cells known-check` reports each observed cell as known, unknown, or far from its registered
  position. An unknown cell is a lead, not a finding: crowd-sourced coverage has gaps.
- **GPS intake and maps** (T-OR-144): `orx gps import --from <file>` reads GPX and Google location
  history (Takeout `Records.json` and the on-device Timeline export) into a deduplicated track;
  `orx map --out <file.geojson> [--archive <pull>]` draws the track, each cell at the mean position
  of its observations, and each warning at the fix nearest its time (within 10 minutes; unplaced
  warnings are counted, not guessed). The RC400L has no GPS, so intake is offline for now.
- **Evidence bundles** (T-OR-145, delivers T-OR-092): `orx bundle create` packages what one
  recording showed: the analyzer report regenerated by the patched `rayhunter-check` and rebuilt from
  an allowlist of fields, the configuration's true/false settings (which analyzers were on; no
  numbers, strings or comments), and the capture's SHA-256. It
  carries **no capture bytes**, because bit-packed identifiers cannot be reliably scrubbed (this
  supersedes the planned `orx scrub`, T-OR-091). Every file is scanned before it is hashed, and the
  bundle is refused on an IMSI/IMEI/ICCID-length digit run, a digit list, a labelled cell value, a
  coordinate pair, a home path or non-text bytes. `--prev` chains bundles; `--sign-key` signs the
  manifest with `ssh-keygen -Y` (namespace `orx-evidence`). `orx bundle verify` re-hashes, re-scans,
  rejects unlisted files and checks the chain link and the signature.
- **Cross-decode interop** (T-OR-146): `orx interop compare --ours <capture> --theirs <capture>`
  compares GSMTAP counts per type and sub-type between our `--pcapify` output and SCAT's or
  QCSuper's (pcap or pcapng; Ethernet, raw IP, Linux cooked or loopback framing; GSMTAP v2 and v3).
  `scripts/scat-crosscheck.sh --per-type` runs it per recording and lets it decide the verdict.
  First real run, SCAT 2.1.2 on 7 recordings: every LTE RRC and NAS kind matched exactly.

### Changed

- `scripts/scat-crosscheck.sh`: with `--per-type`, the total-count comparison is shown as context
  only. It counts every DIAG message, including the ML1 measurement logs recorded since v2.2.0 that
  never become GSMTAP, so the totals now diverge by design (about 90%).
- `orx` writes its new private files through a temporary file created with `O_EXCL` under a unique
  name, lets `rayhunter-check` write into a new `0700` temporary directory, refuses a symlink as a
  database directory, and creates a bundle's output directory exclusively. A planted file or
  symlink at those names is refused. Swapping an ancestor directory after the check needs write
  access to the user's own directories and is outside this threat model.

### Known issues

- Pcap exports truncate EARFCNs above 16383 (band 66/71 cells) to GSMTAP v2's 14-bit field, so
  Wireshark shows a wrong channel for them; detection is unaffected (T-OR-214, v2.4.1). Found by the
  SCAT cross-decode, which writes GSMTAP v3 for those cells.

## [2.3.0] - 2026-12-13

RACH timing advance, the Marlin identity-exposure ratio, a catcher score that fuses the detectors,
and 2G/3G signalling export and checks. Patches 0069-0073 on top of v2.2.0 (0001-0068) and
upstream v0.13.0. Every new detector is off by default, and all but the RACH check ship untested on
a live network (owner decision: the unit's SIM is not activated and its modem is LTE-only).
Verified on the device with the smoke list: the web UI header shows v2.3.0 and the API reports
`release_version` 2.3.0. Follow-ups: T-OR-213.

### Added

- **RACH timing advance** (T-OR-135, patch 0069, `[UPSTREAM]`; off by default): the LTE MAC RACH
  attempt log (`0xb062`, in the default capture profile) now reaches the analyzers with the
  random access response's timing advance, and the new `rach_timing_advance` analyzer records,
  as Informational, a successful access answered at close range (timing advance at most 1, about
  160 m) by a serving cell measured at -70 dBm or stronger. Corroborating only. 0 records over 89
  recordings, whose 66 random-access attempts were answered from about 0.2-5.3 km or not at all.
- **Identity-exposure ratio** (T-OR-138, patch 0070, `[UPSTREAM]`; off by default; untested on a
  live network): counts the radio connections in a recording and how many carried an
  identity-exposing message (the LTE part of the Marlin catalog, now shared with the diagnostic
  analyzer), and warns Low once when at least half of the last 10 to 20 connections were exposing. A SIM
  that is not activated is refused on every attach, so such a unit is all-exposing; no recording
  in the corpus reaches 10 connections.
- **Catcher score** (T-OR-139, patch 0071, `[UPSTREAM]`; off by default; untested on a live
  network): analyzers can now see the other analyzers' events for each message, and the new
  `catcher_score` warns Medium when, within 10 minutes, the other detectors' most severe events
  (Low 1, Medium 3, High 9) add up to 4 from at least two detectors. Informational records (the
  corroborating detectors such as `rach_timing_advance`) weigh 0, so they never reach it. With every detector on, the
  corpus gives 74 single-detector warnings and no score warning.
- **2G/3G signalling** (T-OR-140, patches 0072-0073, `[UPSTREAM]`; off by default; tested on
  synthetic messages only, as the RC400L is LTE-only): GSM RR, UMTS NAS and WCDMA RRC logs are
  exported to pcap (framed as SCAT does), and the new `legacy_rat_l3` analyzer checks them for no
  or weak ciphering (A5/0, A5/2 Medium; A5/1 Low), identity requests for the IMSI/IMEI, rejects
  that force a new IMSI identification, and Type-0 ("silent") SMS.

## [2.2.0] - 2026-12-13

Detection depth II (Phase 9, first part). Patches 0059-0068 on top of v2.1.1 (0001-0058) and
upstream v0.13.0. The new detectors are off in the code defaults; `cell_consistency` is on in the
Orbic template. Verified on the device with the smoke list (no soak for this release, owner
decision): the web UI header shows v2.2.0, `/api/system-stats` reports `release_version` 2.2.0, and
the serving cell and three neighbour carriers appear in System Information. Partly done and carried
on: T-OR-132, T-OR-134, T-OR-136, T-OR-137 and T-OR-171 (see ROADMAP); T-OR-135 is not started.

### Added

- **The web UI shows the installed version** (T-OR-209, patch 0068, `[LOCAL]`): `vX.Y.Z` beside the
  Rayhunter logo in the header. `scripts/build.sh` bakes the overlay version into the daemon
  (`ORX_RELEASE_VERSION`), which reports it as `runtime_metadata.release_version` in
  `/api/system-stats`; the header falls back to upstream's version when the field is absent.

- **Detection depth II, part 1** (Phase 9 Sprint 9.1, patches 0059-0061):
  - **Serving and neighbour cells in the system stats** (T-OR-130, 0059-0060): ML1 measurements
    now carry RSRQ and RSSI as well as RSRP, with 3GPP reporting-range checks; the daemon keeps
    the latest serving cell (PCI, EARFCN, RSRP/RSRQ/RSSI) and the latest neighbour report per
    carrier (cell count and strongest cell), serves them as an optional `cell` object in
    `GET /api/system-stats` (with each report's age), and the web UI's System Information panel
    shows them. Upstream's `fix-81-2` parser was already in v0.12.0+, so nothing was adopted.
  - **LTE MAC transport blocks in pcap exports** (T-OR-131, 0061): MAC DL/UL logs
    (`0xb063`/`0xb064`) become framed MAC-LTE GSMTAP frames in `rayhunter-check --pcapify` and the
    daemon's pcap download, one per logged transport block (MAC header only, as with SCAT).
    Analysis is unchanged: reports over the 52 unit recordings are byte-identical.
  - The DIAG count bounds this work found (neighbour cells, container header, UMTS NAS length)
    were pulled forward into v1.10.0 as patch 0048 (T-OR-197, above), so they are not repeated
    here.
  - **Docs:** `ref-docs/orbic-capture-analysis-2026-12-10.md` re-checks the v1.10.0 install and
    re-soak recordings with this branch's checker. It found 0 parse errors, 0 skips and 0
    false-positive warnings, and it gives input for T-OR-128/132/134/137/171: modem retries
    after reject causes #13 and #15, a boot cell-scan grace window, (EARFCN, PCI) keying,
    `freqBandIndicator-v9e0`, and capture-profile byte shares. It also gives the on-disk idle
    growth: about 0.15 MB/h compressed.
- **Detection depth II, part 2** (Phase 9, patches 0062-0067; off in the code defaults, and
  `cell_consistency` is on in the Orbic template):
  - **Pre-security reject label** (T-OR-171 first step, 0062): `nas_reject_identity` v2 labels an
    Attach Reject `pre-security` when the Attach Request identified the UE by IMSI/IMEI (no usable
    security context) and no Security Mode Command followed; other rejects stay `security phase
    unknown`. Severity is unchanged. All 43 rejects in the 57-recording corpus are pre-security.
  - **Initial-search grace window and new-cell records** (T-OR-132, 0063): `cell_consistency` v1
    learns the first 5 minutes after the recording's first SIB1, then records each new cell once
    as Informational (at most 32). The corpus has 11, from reselections and re-scans.
  - **UEInformationRequest before AS security** (T-OR-136, 0064): new analyzer
    `pre_security_ue_info`, Medium.
  - **SIB2 changed without a new value tag** (T-OR-134, 0067): `cell_consistency` v2 warns Low
    when a cell's SIB2 changes but its SIB1 `systemInfoValueTag` does not, which TS 36.331 forbids.
    A SIB2 is paired only with the SIB1 decoded within 2 s before it (once), nothing is learned in
    the initial search, and a baseline older than 3 hours is relearned. 0 warnings over 89
    recordings (1.23 million messages).
  - **Serving-cell power jump** (T-OR-133, 0066): new analyzer `propagation_fingerprint`
    records, as Informational, a change to a serving cell at least 20 dB stronger than the previous
    one. It is the first consumer of the ML1 measurement interface; 0 records on the corpus.
  - **`forensic` capture profile** (T-OR-137, 0065): `full` plus the security-protected NAS, RRC
    MIB / serving-cell info and RACH codes. Opt-in; whether the modem emits each code is still to
    be confirmed on the device.

## [2.1.1] - 2026-12-12

Recording names and dates survive a stale boot clock. Patches 0055-0058 on upstream v0.13.0.
Verified on the device with the smoke list and the clock-jump check (no soak for this release):
a recording started two days behind was re-dated in place when the clock stepped forward, kept its
original name and start time, kept capturing, and downloaded whole; a second step was only logged.

### Fixed

- **The API docs build compiles again** (T-OR-208, patch 0058, `[UPSTREAM]`). Patch 0051 gave
  `AdditionalEvent` an OpenAPI schema but not the `Event` it holds, so upstream's generator
  (`cargo run --bin gen_api --features apidocs`) stopped compiling. `Event` now derives the
  schema too, and CI checks the generator in the patched tree.
- **A recording can no longer overwrite an older one** (T-OR-206, patch 0055, `[UPSTREAM]`).
  - **The bug:** recordings are named after their start time in seconds, and the store opened
    their files with a truncating create. A repeated name (a boot clock replayed to an earlier
    time, or two daemon starts in the same second) would wipe the older capture and leave two
    manifest entries with one name. A stale-clock boot on the unit came within 13 s of an existing
    name (`ref-docs/orbic-capture-analysis-2026-12-12.md`).
  - **The fix:** the store now takes the first free name from the start second on, skipping
    names used in the manifest or held by a file on disk. It also creates the files exclusively, so
    a clash fails instead of truncating. Names stay numeric for crash recovery, and `start_time`
    keeps the real time.
- **A stale boot clock no longer misnames recordings** (T-OR-207).
  - **The cause:** after a crash or power cut, the stock image starts the clock at its last orderly
    shutdown (`/etc/timestamp`), which can be days behind.
  - **Daemon fix (patch 0056, `[UPSTREAM]`):** when the system clock steps by 5 minutes or more
    while recording (compared with a monotonic clock, so drift never adds up), the current
    recording is re-dated in place: its start time moves by the step and its files are renamed to
    match, while capture and analysis keep running on the open files.
    - Nothing is restarted, so a forged clock step cannot reset detection.
    - Re-dating happens at most once per run and never for a recording that has raised a
      warning, so a forged step cannot rewrite evidence either.
    - The web UI's clock offset does not trigger it.
    - The manifest entry keeps the original name and start time beside the corrected ones
      (`original_name`, `original_start_time`; omitted when never re-dated).
    - The step is measured against the boot-time clock (`CLOCK_BOOTTIME`), so a long suspend is
      not mistaken for one; corrected times outside 2020-2100 are refused; a recording named from
      the web UI's corrected clock is not re-dated; and a crash during a re-date is finished at
      the next start (the manifest is written before the files are renamed). Renames never
      overwrite (hard link, then unlink), and a re-dated recording's original name stays reserved
      so a later recording cannot take it.
  - **Device fix (patch 0057, `[LOCAL]`):** the daemon supervisor rewrites `/etc/timestamp`
    every 30 minutes (atomically; a clock earlier than 2024 is never written), so a post-crash
    clock is at most that far behind, and a time once pushed into the future is not kept.

## [2.1.0] - 2026-12-12

Detection depth I (Phase 8). Four `[UPSTREAM]` analysis patches (0051-0054) on top of v2.0.0, so
the series is 0001-0054 on upstream Rayhunter v0.13.0, and the default behaviour is unchanged.

- **Reports:** one analyzer can now report several events per message.
- **Harness:** non-DIAG input (position fixes, Wi-Fi access points) now goes through the same
  analyzer dispatch.
- **Reject causes:** `nas_reject_identity` classifies every LTE EMM reject cause.
- **Docs:** upstream's Orbic page no longer claims 5G.

The release candidate (daemon `b30c670f...`) passed the on-device smoke list on
`ORB400L_V1.2.0_BVZRT` and a 3 h sampled soak passed (2026-12-12 16:41-19:41 EST; 4 hourly samples: RSS 3.3 MiB, CPU 0.38-0.43%, free RAM 99.4-99.7 MiB, no restart).

A capture analysis of the 17 newest recordings
(`ref-docs/orbic-capture-analysis-2026-12-12.md`) found two daemon defects, ticketed for v2.2.0:

- **T-OR-206:** a recording-name collision truncates the older recording.
- **T-OR-207:** after an unclean reboot the boot clock can be days stale, and recording names
  follow it.

The known issues T-OR-200 and T-OR-201 are unchanged and move to v2.2.0.

### Added

- **Detection depth I** (Phase 8, patches 0051-0054):
  - **Several events per analyzer per message** (T-OR-126, 0051): each report row keeps the
    most severe event per analyzer in `events` and the rest in `additional_events`, written
    only when non-empty; single-event reports are unchanged and older reports still read
    (`rayhunter-check`, live status, web UI and `orx archive` updated).
  - **Non-DIAG harness input** (T-OR-127, 0052): position fixes and Wi-Fi APs (OUI only) can
    be fed through the same analyzer dispatch; nothing feeds it yet. An invalid position fix
    (non-finite, out of range, negative accuracy) is recorded as skipped and not dispatched.
  - **`nas_reject_identity` v1 records every LTE reject cause** (T-OR-128, 0053): #9 (Medium)
    and #10 (Low) unchanged; the downgrade/denial causes #3, #6, #7, #12, #14 and #35 warn at
    Low; every other cause (this unit's per-boot #8 among them) is an Informational record
    without a warning; the security phase is reported as unknown. Per-cause severities can be
    set in `[analyzers] nas_reject_cause_severity`. Still off in the daemon's code defaults.
    Over the 52 recordings on the unit (567,729 messages): 0 new warnings.
    Every cause the decoder names carries its 3GPP meaning in the message. A malformed
    override (a non-string value, or a value the decoder cannot name) is logged and ignored
    without failing the config load; follow-ups are T-OR-202 (ESM causes), T-OR-203 (frequency
    redirects) and T-OR-204 (unnamed cause numbers).
  - **Upstream's Orbic page no longer claims 5G** (T-OR-129, 0054, upstream #1129): the RC400L
    is LTE Cat 4 (bands 2/4/5/13/66 per its FCC grant) with Wi-Fi a/n/ac. A per-detector table
    is in `docs/DETECTION-HEURISTICS.md`.
  - **Docs:** the inactive-SIM Attach Reject is EMM cause **#8**, not #7 as the 2026-11-28
    capture analysis said (raw bytes checked; `ref-docs/orbic-reject-cause-errata-2026-12-08.md`).

## [2.0.0] - 2026-12-12

Stable release (Phase 7 close). v2.0.0 adds no new features to v1.10.0. It contains:

- the final security audit (T-OR-104);
- a daemon fix that writes the Wi-Fi client config owner-only from creation (T-OR-198, patch 0050);
- a build check that the `[UPSTREAM]` patches apply and compile without the `[LOCAL]` ones
  (T-OR-199).

The patch series is 0001-0050 on upstream Rayhunter v0.13.0. The release candidate passed the full
uninstall/restore rehearsal (T-OR-103) and the on-device smoke list on `ORB400L_V1.2.0_BVZRT`, and
then a soak: a 3 h sampled soak passed (4 hourly samples: RSS 3.7-3.8 MiB, CPU 1.22-1.38%, free RAM 98.5-99.2 MiB), after 6.3 h of unsampled running since the install with no reboot. The known issues T-OR-200 (screen stuck white after a restart while dark)
and T-OR-201 (unexplained reboots seen once) from v1.10.0 are unchanged and move to v2.1.0,
because a fix for either can only be verified with someone at the device.

### Security

- **Security audit** (T-OR-104): `docs/SECURITY-MODEL.md` re-checked claim by claim
  against the code that became v1.10.0 (`main` + T-OR-196), with an "Audit 2026-12-08" verdict table. Corrected:
  `orx scrub` does not exist yet (deferred to T-OR-145); 0x11EB is not yet verified on the device;
  `orx install` already refuses an unverifiable daemon; the unparsable-`bind_address` fallback to
  `0.0.0.0`; the takeover's (PID, start time) identity. Found: CI's `cargo audit` covers only the
  `orx-cli` lockfile, while the daemon's lockfile carries 22 RustSec advisories (the 20 below plus
  two `cargo audit`'s summary omits; fixed in
  v1.10.0 as T-OR-197); `wpa_sta.conf` is chmod'ed 0600 only after it is written (T-OR-198). gitleaks (full history),
  CodeQL and Dependabot: clean.
- **`wpa_sta.conf` is owner-only from creation** (T-OR-198, patch 0050, `[UPSTREAM]`).
  The station config holding the Wi-Fi client key used to be written by `wifi-station` with the
  default mode and chmod'ed 0600 afterwards; the daemon now writes a `.tmp` file created
  exclusively with mode 0600 and `O_NOFOLLOW` under a name unique to each write, then renames it
  over the target, so the key is never readable by other local processes, nothing is written
  through a symlink, and two config saves at once cannot corrupt the file.
- **Patch-series order** (T-OR-199): `docs/PATCH-POLICY.md` described `[UPSTREAM]`
  patches as coming before `[LOCAL]` ones, which the release-ordered series never did. The
  policy now asks for what that order was meant to protect: the `[UPSTREAM]` patches alone apply
  onto the pinned tag and build. `PATCH_SET=upstream scripts/apply-patches.sh` checks that they
  apply (regression-tested) and a new CI step `cargo check --locked`s that tree; 0045 is regenerated with two lines of context so it no longer
  depends on `[LOCAL]` 0039, and the full series still produces a byte-identical tree.

## [1.10.0] - 2026-12-12

Display, web-UI and hardening release (Phase 7, v1.10.0 scope). It contains:

- three new on-device screens (glyph rain, live status, technical status);
- an optional takeover of the Orbic's stock screen and buttons;
- a web-UI light/dark theme;
- the daemon and web-UI review fixes (T-OR-196);
- a refreshed daemon dependency lockfile, past its RustSec advisories, plus DIAG-parser
  allocation bounds (T-OR-197).

The patch series is 0001-0049 on upstream Rayhunter v0.13.0. The released daemon passed a
72 h soak on `ORB400L_V1.2.0_BVZRT` with flat memory (`docs/PERFORMANCE.md`). The device's new
TLS stack was exercised with `orx alert test` against a host TLS listener: it completed a TLS 1.3
handshake and rejected the listener's untrusted certificate. No alert was delivered, and delivery
to a server with a valid certificate was not exercised on the device.

### Added

- **Three new on-device display modes** (patches 0035-0036, `[UPSTREAM]`, T-OR-176..178),
  selectable as "Device UI Level" in the web UI:
  - **Glyph rain** (`ui_level = 5`): falling columns of katakana-style symbols (drawn for this
    project as 5x7 bitmaps, plus digits, randomly mirrored) with bright heads and fading trails,
    coloured by the highest severity in the current recording: green (blue in colorblind mode)
    when clear, then yellow, orange, red. 10 fps.
  - **Live status** (`ui_level = 6`): a summary card with a header and clock, the state as a large
    word (CLEAR / LOW / MEDIUM / HIGH) and the detector that caused it, recording time and size,
    free disk, a battery gauge, per-severity alert counts and time since the last alert. Running
    times tick in seconds (`H:MM:SS`, then `12h05m` and `4d04h` as they grow). On the Orbic, the
    clock shows `HH:MM` with its colon blinking each second (the local takeover patch 0039).
  - **Technical status** (`ui_level = 7`): three pages: the DIAG stream (message counts by type,
    rate, skipped and failed analyses, QMDL size, uptime), every enabled detector with its hit
    count (hits first), and the last event with its full message. **The device's button turns the
    page** (and holds it for 30 s); otherwise pages rotate every 5 s. Without `stock_ui_takeover` the stock UI
    still receives the presses underneath, so use short presses here and switch modes to use the
    stock menu; with it (the Orbic template's default) the daemon owns the buttons.
  - Both status screens redraw every 1 s (at once on a button press) and re-read battery, disk
    and uptime every 2 s.
  - Data comes from a live snapshot fed by the recording loop and the recording's analysis; the
    screens show counts, sizes, times and detector messages only, never identifiers. Rain and
    live status keep the button yield (the stock menu stays usable); the technical screen uses
    the button for paging instead. None of them hides an active warning.
  - Measured daemon CPU: 1.8-1.9% of one core for the logo, status and technical screens, and
    2.1% for the rain at its earlier 4 fps; at 10 fps it is estimated (not yet measured) at about
    2.6% (`docs/PERFORMANCE.md`).
- **Web UI theme: Auto / Light / Dark** (patch 0037, `[UPSTREAM]`). A button in the header cycles
  the theme; Auto (the default) follows the operating system's light/dark setting and tracks
  changes. The choice is remembered per browser, applied before first paint (no flash), and the
  dark palette covers every surface, status tint, form field and icon (including the dialogs'
  close button).

### Fixed

- **Waking the screen no longer shows the stock home screen** (patch 0036, T-OR-184). A button
  press used to hand the screen to the device's own UI for 20 s, including the press that only
  lights a dark screen, so the stock "NO SERVICE / Retrieving data usage info" screen covered
  most of the ~25 s the screen stays lit. On the Orbic the panel driver reports the backlight
  (`bl_gpio`, measured: 1 lit, 0 dark); a press on a dark screen now only wakes it, so Rayhunter's
  screen stays up (every level redraws at once: the live status screens and the rain, and the
  image levels too, whose repaint wait also ends on a press). Key-up and auto-repeat events no longer restart the yield.
- **Status screens, from review** (patch 0036): the second report of a wake press no longer
  counts as a page turn or a menu press; a press ends a rain batch at once; long running times
  shorten (H:MM:SS, then `12h05m`, then `4d04h`) so no row overlaps; the status subtitle names the
  detector behind the severity shown and says "in last recording" once recording stops; DIAG
  stream counts restart with each recording and the message rate drops to zero when traffic
  stops; event text that does not fit ends in "...". Dark-theme styling no longer applies to
  checkboxes and radios (patch 0037).
- **The web UI no longer polls `/api/gps` while GPS is disabled** (patch 0038, T-OR-182). It
  requested it every second and logged a 404 error each time.
- Patch 0034: input watchers register read-only interest and check for shutdown first
  (T-OR-179).
- `orx install --allow-unverified-hook` prints its "never booted" warning once instead of twice;
  the flag's handling is covered by tests against the built `orx` binary (T-OR-179).
- CONFIGURATION: delete the `[api_auth]` `config.toml.bak` once the edited config works
  (T-OR-179).
- **Review backlog (PRs #1-#66):** every still-open finding from the Antigravity, Codex,
  CodeRabbit and Copilot reviews of earlier PRs is fixed or answered (one PR, stacked on #66).
  User-visible results:
  - **Device scripts:** `orbic-shell.py` closes a read-only-gate bypass (`dmesg '<' -c`) and
    refuses raw `/dev/mtd*` reads, `grep`/`diff` recursion and `ss`; with `--out-dir` it prints
    only a status line. The recon command lists are non-executable `.cmds` files.
    `orbic-backup.py` refuses colliding archive names and `//`-style mount points, and
    `--allow-live` reports the members that changed between passes (`changed=N`).
    `orbic-ui-read.py` exits 1 on a failed endpoint and redacts MCC/MNC/PLMN/GPS fields.
    `$ORBIC_PASSWORD_FILE` overrides the default password file, which is checked on the open
    descriptor (regular file, owner, mode 600).
  - **Calibration and cross-checks:** `calib-snapshot.py` reports partial detector coverage as
    `PARTIAL` (exit 2) instead of clean. `scat-crosscheck.sh` counts `rayhunter-check`'s
    reports correctly (it compared every recording as 0 messages), compares the tolerance
    exactly, reports tool failures per recording, and never runs a `rayhunter-check` found on
    `$PATH`.
  - **orx:** `<cmd> --help` exits 0; a flag value may not be another option, empty or
    repeated. Pulled captures are mode 600 in a 700 directory, and `pull-logs` refuses a
    previously pulled file that changed locally. The `alert` commands hide credentials in an
    `ntfy_url` (userinfo, query and fragment; a `://` later in a schemeless URL is not taken for
    a scheme, and leading whitespace/control characters and `//` or `///` forms cannot hide
    userinfo) and sanitise device text in their errors; config
    snapshots are created exclusively (0600, fsync) and never overwritten; an unchanged
    `alert set --apply` no longer restarts the daemon. Concurrent `pull-logs` runs no longer
    collide (unique hidden temp files), an HTTP body must finish sending within the overall
    timeout, and `purge --pulled` refuses duplicate entries in either pull file and a
    symlinked capture; both pull files are read without following a symlink and with a size cap,
    and a manifest name must be one plain file (no path, `..` or control characters). `check` warns on an implausible disk percentage or an unreadable battery
    level, and `status` shows "battery: unknown". The archive index refuses a report line over
    1 MiB, and a failed `reanalyze` commit leaves the index consistent with the disk. `reanalyze`
    gains `--config`, and its index now counts the checker's alerts (it always recorded zero);
    its rewritten reports use the daemon's positional layout (each alert in its analyzer's
    slot, so the web UI attributes it correctly; a repeated analyzer name is refused), an
    oversized checker report is refused, and each run stages into its own unique temp file.
    A flag value may not start with `-` (`--to -h` no longer creates a directory `-h`), and a
    value flag that swallows another option is a usage error even with `--help`.
    `harden` checks its gate before any device traffic, exits 1 on a failed probe or a failed
    pre-state capture/undo record, and uses a 30 s shell timeout;
    `doctor --json` gains an `ota` object. `install` refuses a shebang-only init script, stages
    device files under `umask 077`, and reports a reboot only when the link actually drops.
    `status` exits 1 on an unreachable or unparsable daemon. A set but unusable
    `ORX_API_PASSWORD`/`ORX_API_USER` is an error instead of running unauthenticated. The
    backup gate rejects control and BiDi characters, duplicate mount points and colliding
    archive names.
  - **Host scripts:** `orbic-backup.py` refuses a mount point or exclude with a trailing newline
    (a root-shell command injection) and quotes its excludes; `scat-crosscheck.sh` reads
    `--tolerance` in base 10 (`08` no longer fails open); `orbic-backup.py` creates its archive and
    manifest temp files with
    unique names, exclusively and without following symlinks; `orbic-ui-read.py` requires
    HTTP 200 as well as retcode 0 for a login; `scat-crosscheck.sh` checks for `python3`
    up front and counts packets without buffering the whole decode; `orbic-shell.py` refuses a
    `/proc/<pid>/{fd,root,cwd}` or `/dev` path even behind an option (`--file=...`, `-fdev/...`),
    relative ones and clustered short options included (the shell's cwd is `/`), refuses `diff`
    with a system directory as an operand (`diff -N /proc /etc`, `diff dev x`) or with
    `-N`/`--from-file`/`--to-file`, refuses
    abbreviated recursion options (`--rec`, `-d rec`), `/proc/kmsg`/`kcore`/`mem`, and a glob
    containing `..`, and never follows a
    symlink when writing a transcript; `calib-run.sh` no longer chmods an existing capture
    directory (it warns if it is group/world-readable); `soak.py` fails a soak in which no
    recording ever grew, even when every recording rolled over after two samples, and does not
    pass a soak in which every sample landed on a different recording; a malformed HTTP reply
    is a failed sample rather than a crash, redirects are refused, API replies are capped at
    4 MiB, the root-shell close check reads `ps w` (untruncated command lines), the shell
    sentinel is a per-call nonce, and the API credential follows `orx`'s rules (no `:` in the
    user, no whitespace-only password; the password file must be a private regular file). A
    shell reply cut off before its end marker is a failed sample, never a partial reading. A
    `PULL-MANIFEST.txt` entry with leading spaces is refreshed by `reanalyze` like any other.
  - **soak.py:** an interrupted sample still fails the run if the `:24` shell could not be
    confirmed closed; a recording that stops growing for 3 consecutive samples fails the run;
    SIGTERM and SIGHUP are handled like Ctrl-C.
  - **Daemon (patches 0005-0036, 0039):** a malformed `config.toml` no longer makes the
    daemon print the whole file, `[api_auth]` password included (the parse error now reports only
    a category with line and column, never the offending text), and the config's `Debug` output
    redacts every secret and reduces `ntfy_url`/`gotify_url`/`webdav.url` to their origin. The web/API Origin check fails closed
    on a repeated or non-UTF-8 Origin, a non-`http://` scheme or a missing/duplicate Host.
    Config mistakes never stop recording: an unparsable `bind_address` logs an error and falls
    back to all interfaces; a valid one that cannot be bound yet at boot is retried in the
    background and never widened (the web UI waits, recording does not); a retention cap too
    large to represent is disabled with a warning. `ntfy_auth` is dropped whenever `ntfy_url`
    is blank, and URLs are compared normalised; `config.toml` is tightened through its open
    descriptor (`O_NOFOLLOW`, fchmod).
    Retention prunes before the low-space check, continues past a failed delete (a recording
    whose files could not be deleted stays listed and is retried on the next pass), writes the
    manifest once per prune (rolled back if that write fails) and scans reports line by line
    instead of loading them whole; a report line that cannot be parsed, or is longer than
    1 MiB, counts as a warning, so a recording with a corrupt analysis file is never
    auto-deleted. The init script's supervisor now waits for the daemon on
    stop (KILL after 8 s), including through a second stop signal, caps its backoff, rotates an
    oversized log and removes its pidfile; `stop` waits for it and resumes the stock UI. A
    supervisor still running after the 10 s wait makes `stop` exit 1 without resuming the
    stock UI (it may still hold the input grab), so `restart` stops there instead of
    reporting success with nothing supervising. `start`/`stop` ignore and remove a
    stale pidfile instead of signalling an unrelated process, and `restart` (like `start`) runs
    through `/bin/sh`, so it works on a non-executable copy.
    `tests/supervise-respawn.sh` fails in CI instead of skipping. WebDAV settings are redacted
    in `Debug` output too, an `Origin: http://` with no host is rejected, an explicit `:80` is
    ignored when comparing Origin and Host, and an empty or whitespace password means no auth.
  - **rayhunter-check:** a `.pcap` named explicitly is analysed even when a `.qmdl` of the same
    name sits beside it (only a directory walk skips such duplicates); `--config` errors give
    only a category with line and column, never the offending line.
  - **Detectors:** `nas_reject` no longer calls cause #10 identity-forcing; `rat_downgrade`
    (v2) reports a bare SIB8 advert once per run instead of on every broadcast repeat;
    `imsi_paging` (v1) counts repeats and reports the CN domain; `null_integrity` names the
    cipher by its 3GPP name. `rayhunter-check --config` rejects misspelled analyzer keys.
  - **Display:** with the stock-UI takeover, a warning cancels any handover except an
    explicit 2 s OK hold (power-off stays reachable), and OK keeps turning pages during a
    warning; the daemon waits up to 20 s for the stock screen program at boot; a wake press
    ends the yield window. The framebuffer probe reads the active mode (`fb0/mode`) first,
    then `fb0/modes`, then `virtual_size`.
  - **Reviewer:** the vendored Antigravity reviewer is re-synced (denied egress kept on an
    early exit; fail-closed proxy and redaction guards).
  - **Docs:** seven dated errata supplements in `ref-docs/`; tickets T-OR-187..195 minted (187
    re-mints a duplicate T-OR-044; 193 is this backlog; 194 the EDL UBI-rootfs recovery drill;
    195 the non-blocking hardening deferred from the backlog PR's last review round).
- **Host-side review leftovers** (T-OR-195, host part; the daemon-side items are T-OR-196 for
  v2.0.0, so this release ships exactly the daemon build the 72 h soak measured):
  - **orx HTTP:** only `HTTP/1.0` and `HTTP/1.1` status lines are accepted; an empty or repeated
    `Transfer-Encoding` is refused as ambiguous framing; device-supplied header values and
    recording names are clipped in error messages; a `204` or `205` reply to a POST (which
    never has a body) is not drained. Local files are opened through an lstat / open / fstat /
    lstat check, so a file renamed away and replaced by a symlink to itself is refused.
  - **`orx purge --apply --pulled`** verifies every local copy before deleting anything: a read
    error now stops the run with "nothing was deleted" instead of after some deletions. Copies
    are hashed through a no-follow open, so a file swapped for a symlink is refused. Each copy
    is verified again right before its own delete, so a copy removed while an earlier delete
    was in flight is skipped, not deleted.
  - **`orx` archive index** never follows a symlinked `.qmdl` or report (a linked report is an
    error); hashes and sizes come from the same no-follow descriptor.
  - **`orx check`** names an immediate `ENETUNREACH`/`EHOSTUNREACH` ("network unreachable",
    "host unreachable") instead of reporting every unreachable device as "timed out".
  - **`orx rescue`** steps over multi-line arrays and multi-line strings when it scans the
    device's `config.toml` for `qmdl_store_path`, refuses a duplicate key instead of taking
    the first, and refuses an array or string left open to the end of the file instead of
    falling back to the default path.
  - **Releases are created as drafts** (`release.yml`): the releaser checks that the rebuilt
    daemon is the tested one, swapping in the tested build if not, then publishes
    (`docs/RELEASE-PROCESS.md` step 9).
  - **`daemon-audit` is a required check on `main`** (2026-12-09): a daemon dependency
    advisory now blocks the merge of any PR that changes the daemon's dependency inputs
    instead of only showing a red check; other PRs skip the job (counted as passing) and the
    weekly scheduled run covers them.
  - **A failed weekly `security` run opens an issue** (`alert` job): a `security`-labelled
    "Scheduled security run failed" issue with the run link and job results, or a comment on
    the open one, so a newly published advisory is visible without relying on email settings.
  - **Releases re-run the daemon audit** (`docs/RELEASE-PROCESS.md` step 3): `list`, `guard`
    and `audit` on the release commit the same day, plus `cargo audit` for the host crates,
    and no open `security` issue.
  - **`orx alert set --clear --apply`** clears a whitespace-only `ntfy_url` (it reported
    "unchanged" before).
  - **`orx <command> --help`** uses each subcommand's own value options, so `orx status --out -h`
    prints help while `orx backup --out -h` is reported as a missing value; an empty value is
    malformed.
  - **`orx reanalyze`** reuses its exclusive staging file instead of deleting and recreating it,
    and refuses a staging path that is a symlink.
  - The upload in the `:24` transport (`TcpShell::put`) has one deadline for the data and the
    completion status, matching the device-side listener's watchdog.
  - **`scripts/soak.py`:** fails a recording that shrinks between samples; keeps its CPU
    baseline when one `/proc/<pid>/stat` read fails; after an interrupted shell open it waits and
    re-checks `:24` for a late-binding listener; an unusable credential file is an error (exit 2),
    not a traceback; `soak.md` is created exclusively.
  - **`scripts/orbic-shell.py`:** `diff` refuses glob operands (`diff d* x` would expand to
    `dev` on the device) and accepts `--`, checking what follows as operands. Fixed a gap in
    the existing directory check: `diff //proc /etc` passed, because `normpath` keeps two
    leading slashes, which Linux resolves as one. Every dash-led word is checked as an option
    even after `--`, since an argument-taking option (`diff -L -- -N ...`) swallows the `--`
    and getopt keeps parsing options.
  - **`scripts/orbic-backup.py`:** archive-name collisions are checked against the archives
    already in the output directory (whose `MANIFEST.txt` is read without following a
    symlink), not only the `--only` selection; the descriptor is closed if `fchmod` fails or is
    interrupted (also in `orbic-shell.py`).
  - **`scripts/scat-crosscheck.sh`:** a whitespace-only `--scat` is refused (it would have run
    the first SCAT option as a command); `total_messages` must be a non-negative JSON integer
    (`true`, `"5"` and `5.7` are refused); the tshark count relies on `pipefail`.
  - **`scripts/calib-run.sh`:** the capture-directory permission warning uses a portable
    `st_mode` check instead of GNU-only `find -perm /077`.
  - **Tests:** `tests/supervise-respawn.sh` kills every process it started on any exit, and its
    fake daemons install their TERM trap before publishing their pid; the `TestDir` helper skips
    a colliding name instead of clearing it, refuses a NUL in a label, and its unbound-chain
    scanner recurses into subdirectories, follows a chain onto the next line, respects
    identifier boundaries and ignores `//` inside strings.
- **Docs, ticket bookkeeping:** ROADMAP statuses reconciled with the work actually done (the
  Phase 1-3 and v1.8.0 tickets still marked `open`, with any remaining sub-item named); every
  ticket now appears in a phase to-do (back-filled sections in Phases 4-7); `to-dos/README.md`
  gains a per-phase status column and complete ticket ranges; README and PROJECT-STATUS
  describe the v1.10.0 re-soak plan.
- **Daemon-side review leftovers** (T-OR-196, patches 0040-0047; part of the re-soaked v1.10.0
  build):
  - `config.toml` is read through the same descriptor whose permissions are tightened; a
    symlinked config whose target is a FIFO or device is neither read nor waited on (0040).
  - `GET /api/config` reports `ntfy_url` trimmed, a blank value as unset, and notifications use
    that same trimmed URL (0041).
  - Retention removes entries by index, not by name, and never deletes files another listed
    recording still uses: recordings that share a name share their files, so a namesake of the
    current, a flagged, or a kept recording is kept too, and namesakes deleted together have
    their files removed once (0042).
  - The repeating HTTP bind-retry warning is rate-limited: attempts 1-4, then 8, 16, 32, ...
    (0043).
  - The web UI's Auto theme follows the system setting on old WebKit (`addListener`
    fallback) (0044).
  - Status screens: a count never overlaps its label; the alert counts fit a 128 px screen by
    dropping whole groups lowest severity first (High last), never by cutting a count
    mid-number; the battery's good level is blue in colourblind mode; an empty rule draws
    nothing (0045).
  - Supervisor: `start` over a running supervisor does nothing (no log rotation, no prestart);
    `stop` waits `RH_STOP_TIMEOUT` + 2 s; no stray `sleep` survives a stop (0046).
  - Stock-UI takeover: the screen program is identified by PID and start time and a PID <= 0 is
    never signalled; its inputs are re-checked after pausing it (failing closed if they cannot
    be listed); a mid-boot takeover starts with no pending press state; the re-sent menu press
    is ignored explicitly rather than through the debounce, and that mark is set only when a
    press can be and was re-sent, lapses after 500 ms, and is cleared when a warning cancels
    the handover; the re-sent press starts with a key-up, so it still reaches the stock menu
    while Menu is physically held (the input core drops a key-down for a key already down); every queued display state is applied each pass; an
    abandoned takeover ends at once and waits the 2 s retry interval before another start; a
    button device whose descriptor cannot be shared is never grabbed through a second open
    (that would blind the daemon's own watcher), so the takeover is refused; the init script
    leaves the stock UI paused while an orphaned daemon still runs (0047).
- **Daemon dependency advisories fixed** (T-OR-197, patch 0049): the daemon's `Cargo.lock`,
  inherited from upstream v0.13.0, carried 20 RustSec vulnerabilities, including rustls
  (unauthenticated ServerHello downgrade, pre-authentication Brotli allocation, handshake
  messages across encryption levels), rustls-webpki (distrusted intermediates) and serde_json
  (stack overflow on untrusted input). They are fixed by semver-compatible updates: rustls
  0.23.46, rustls-webpki 0.103.17, serde_json 1.0.157, url 2.5.9, webpki-roots 1.0.12,
  tokio 1.54.1, with aws-lc-rs 1.18.0 / aws-lc-sys 0.44.0, the smallest step the patched rustls
  allows. The button poller moved off tokio's deprecated, unsound `AsyncFd::with_interest`.
  The advisories that remain are not in the shipped firmware daemon (the devel `rustcrypto-tls`
  backend, the host installer, the installer GUI); each is listed with its reason in
  `.github/daemon-audit-ignore.txt`.
- **The daemon's dependencies are now audited in CI** (`daemon-audit` job in `security.yml`):
  `cargo audit` over the staged upstream + patches workspace, blocking on any vulnerability not
  in that list and on yanked crates, on every change to `patches/` or `upstream/` and weekly.
  An entry excepts one exact (advisory, crate, version), so the same advisory in another
  version still fails, and a stale or mistyped entry fails as well.
  The job also fails if an excepted crate version appears in the firmware daemon's
  dependency tree, the invariant the exceptions rest on, and it fails on any ignore-list line
  that is not `RUSTSEC-YYYY-NNNN <crate> <version>: <reason>` (`scripts/daemon-audit.sh`,
  offline tests in `tests/daemon-audit.sh`, documented in `docs/CI.md`). Before this, only
  orx-cli's own (dependency-free) lockfile was audited.
- **DIAG parser no longer sizes allocations from unchecked device counts** (patch 0048): four
  counts read from DIAG bytes could make the parser reserve memory before reading anything:
  container entries, container entry length, UMTS-NAS length, and ML1 neighbour cells. The
  worst case was 128 GiB, a process abort on any platform; the others ran to 2-4 GB, a panic
  on the 32-bit device. Each is now bounded and a violating record is a parse error. A
  container's entry count and entry lengths must also fit the bytes actually received, and
  the entry count is capped so its reservation stays within the 10 MiB read buffer. A 12-byte
  header can therefore no longer make the parser reserve megabytes. Found in the v2.2.0
  measurement work and pulled forward into v1.10.0.

### Changed

- **Stock-UI takeover** (`stock_ui_takeover`, patch 0039, T-OR-186; off in the daemon's code
  default, on in our Orbic config template after a hardware check):
  on the Orbic, for the full-screen Device UI Levels, the daemon pauses the device's own screen
  program so its "NO SERVICE" screen never breaks in, switches the screen on and off itself,
  lets OK turn pages without switching the screen off, and opens the device's menu for 8 s on
  Menu. Switchable in the web UI's config form. Fails closed: unless every input the stock
  program has open can be grabbed, it is not paused, and if the takeover cannot start or has
  to end, the display falls back to the ordinary button handling.
- **The display hands the screen to the device's menu for 8 s after a press** (was 20 s), so
  "Back Home" returns to the selected Device UI Level quickly (patch 0036).
- **The power-button double-tap is off on the technical status screen** (`ui_level = 7`): that
  screen turns a page on every press of the same button, so two quick page turns no longer
  restart the recording (patch 0036).
- **Seven of the project's detectors are now on by default** in the shipped config template
  (`device/config/config.orbic.toml`): `nas_reject_identity`, `auth_failure`, `null_integrity`,
  `rrc_null_integrity`, `imsi_paging`, `rat_downgrade` and `cell_consistency`. Four of them (`rrc_null_integrity`,
  `imsi_paging`, `rat_downgrade`, `cell_consistency`) were missing from the template entirely and so fell back to the daemon's off default. Evidence: all 25
  recordings on the unit (2026-11-28 to 12-06) re-analyzed with every detector on produced 0
  warnings from these seven, and the new template produces 0 warnings in total. `identity_disclosure`
  (24 Low hits) and `no_nas_messages` (3 Low) stay off: both fire on every attach cycle of an
  unactivated SIM. Calibration is false-positive-side only, and only four of the seven have even
  that: `auth_failure`, `null_integrity` and `rrc_null_integrity` key on Authentication and
  Security Mode messages, which this unit's unactivated SIM never reaches, so they have **no**
  false-positive baseline yet (they are on because each fires only on a message that is itself
  anomalous; see `docs/CONFIGURATION.md`). True-positive calibration remains T-OR-061. The daemon's code defaults are unchanged (the `[UPSTREAM]` patches stay off by default).
- **CI actions updated** (folds Dependabot PR #59; all still pinned by commit SHA):
  `actions/setup-python` v5 -> v7.1.0 (Node 24; the removed `pip-install` input and EOL Python
  versions are unused here, the job pins Python 3.12), `taiki-e/install-action` v2.90.8 ->
  v2.90.11, and `github/codeql-action` `init`/`analyze` to the current v4 commit.

### Known issues

- **The screen can stick on plain white after a daemon restart** (T-OR-200). This affects only
  units that have `stock_ui_takeover = true` and a full-screen `ui_level` (2-7) together.
  - The takeover is off in the daemon's defaults. The Orbic template turns it on but installs
    `ui_level = 1`, where the takeover does not run, so a template install is unaffected until
    a full-screen mode is chosen.
  - **Trigger:** the daemon restarts while the screen is dark (after 30 s idle). A config save
    from the web UI, an `orx alert set --apply` that changes the value (a dry run does not restart),
    or a supervisor restart after a crash all restart it.
  - **Effect:** the panel turns white and the power/OK button no longer wakes it.
  - **Not affected:** recording, detection and the web UI carry on normally.
  - **Workaround:** power-cycle the unit by holding the power/OK button until it switches off (the
    screen stays white meanwhile; with the takeover, the first hold may only hand the screen over,
    so hold again), then switch it on.
  - **To avoid it:** wake the screen (press OK) before changing the config, or set
    `stock_ui_takeover = false`. With the takeover off, the stock screen can break into the
    full-screen modes again.
  - **Fix:** planned under T-OR-200.
- **Unexplained reboots seen once, under investigation** (T-OR-201). During the release checks
  the unit rebooted four times in 17 minutes (one reboot coincided with an OK press), then ran
  normally through many presses. Each was a processor-controlled shutdown with nothing in
  Rayhunter's log, so the trigger is not yet known: the stock firmware and the screen takeover
  are both candidates. They followed a T-OR-200 white screen and several daemon restarts; the
  72 h soak before them had none. If it happens to you, setting `stock_ui_takeover = false` is
  the first thing to try.

## [1.9.0] - 2026-12-06

Firmware-level tier, first pass (Phase 7, v1.9.0 scope). Read-only reverse engineering of the boot
chain, stock recovery and the DIAG driver settles what firmware-level changes are possible on this
unit and how they can be undone, and the installer's boot hook stops overwriting a stock file. One
daemon fix ships: the on-device display no longer covers the stock button menu (patch 0034). The
series is now `0001-0034`, so **reinstall** (`orx install --apply`) to get the display fix; the
`misc-daemon` it deploys is byte-identical on this firmware. **Before reinstalling, note any
settings you changed** (web UI config, or a hand-added `[api_auth]`): install still writes the
config template over the device's `config.toml` (T-OR-173), so re-apply them afterwards.

### Fixed

- **Full-screen display modes no longer cover the device's own menu (T-OR-172, patch 0034,
  `[UPSTREAM]`).** The framebuffer UI repaints every second. In the full-screen `ui_level` modes
  (2 orca GIF, 3 EFF logo, 4 high visibility, 128 flag) each repaint covered the whole screen, so the
  stock menu disappeared within a second of every button press and could not be navigated; the
  subtle mode (1) only draws a 2-pixel line and was unaffected. In the full-screen modes the daemon
  now watches the `/dev/input/event*` devices that can report keys (sysfs `capabilities/ev`) and
  skips its repaint for 20 s after the most recent press; the next repaint restores the selected
  image with the latest status. **An active detection warning is never hidden:** while one is
  showing, the display keeps repainting even during menu use. The devices are opened without an
  exclusive grab, so the stock UI still receives every press, and non-blocking through tokio's
  `AsyncFd`, so a daemon stop or restart cancels the watchers at once (blocking `tokio::fs` reads
  would leave threads stuck in `read(2)` and make shutdown hang).
  `struct input_event` is read with the kernel's own layout (16 bytes on this 32-bit daemon, 24 on
  64-bit targets). SAR/proximity sensors that report key codes are excluded by name: the RC400L's
  "SX9310 Cap Touch" sends key events when a hand moves near the unit, which would otherwise keep
  the normal status display off the screen. Verified on hardware 2026-12-06 with the EFF logo
  selected.

### Changed

- **Minimal boot hook instead of a whole-file overwrite (T-OR-095).** `orx install` used to copy
  upstream's complete `misc-daemon` over the stock `/etc/init.d/misc-daemon`. It now takes the stock
  script from the verified backup and inserts two self-guarding blocks (start after
  `start_atfwd_daemon start`, stop after `start_loc_launcher stop`), keeping every stock byte.
  `insert_hook` refuses a script that is already hooked or whose anchors are missing, duplicated or
  out of order; `remove_hook` removes exactly the canonical blocks and refuses anything else, and
  round-trips (`insert_hook(remove_hook(x)) == x`). Anchors match whole lines only. **Hash gate:**
  install writes the hooked script only when the backup's stock script has the boot-verified
  `ORB400L_V1.2.0_BVZRT` SHA-256 and the derived script has the boot-verified hooked SHA-256; any
  other firmware is refused unless `--allow-unverified-hook` is passed (spare units only). A backup taken **after** an install is therefore
  now a valid rollback source for `orx uninstall` (`stock_of`), where previously it was refused.
  On `ORB400L_V1.2.0_BVZRT` the derived script is byte-identical to upstream's hooked copy, pinned
  by an env-gated golden test against the real files and boot-verified on hardware (2026-12-06; all
  four deployed files hash-identical before and after reboot, Rayhunter autostarted by the hook).

### Findings (read-only RE, documented in `ref-docs/`)

- **Secure boot is enforced, fuse or not (T-OR-094).** aboot's `target_use_signed_kernel()` is a
  constant `true`; a boot or recovery image that fails its RSA-2048 signature check halts with
  "Device is tampered". The device record is locked and has no software unlock. A modified
  `boot`/`recovery` image will not boot; **never write one.** The kernel (3.18.48) does load
  unsigned modules (`CONFIG_MODULE_SIG` unset), which is the open low-level route for T-OR-153.
- **No stock offline recovery path (T-OR-170, closed negative).** Once init is broken, recovery
  cannot be entered (no key combo; entry needs a running kernel or a raw `misc` write), and even
  when entered it only installs a carrier-signed `/cache/update.zip` and reboots itself. The
  destructive drill was therefore not run; EDL (T-OR-147, v2.5.0) is the only offline repair path
  established so far (whether locked fastboot permits `flash`/`erase` is still open).
- **DIAG concurrency (T-OR-099).** `diagchar` keeps one global logging mode, so memory-device
  logging (Rayhunter) and USB DIAG are mutually exclusive; DCI clients coexist.

### Documented

- **OTA block persistence and reversal (T-OR-096).** The T-OR-018 updater block survives reboot
  (verified 2026-12-06) and factory reset does not undo it; reversal is `orbic-ota-block.py --undo`
  with its manifest. New gap: the stock web UI's local firmware upload (`goahead`
  `/action/FirmwareUpgrade` -> `/cache/update.zip`) is not covered (T-OR-175); it needs the admin
  login and a carrier-signed package.
- **Stock service inventory (T-OR-097).** Per-service RSS measured on the unit
  (`docs/PERFORMANCE.md`); disables deferred to T-OR-151 (about 98 MB available, battery not
  measurable while cabled, no offline recovery path if a disable breaks boot).

### Known issues

- **Stock modem-firmware crash at boot (observed once).** On the first boot after the v1.9.0
  install the modem firmware raised an exception during early boot, before Rayhunter starts, and the
  kernel reset the chip into Qualcomm crash-dump mode (`11f6:900e`), where it stays until
  power-cycled. A RAM dump confirmed the cause; the next boot was normal. Recovery steps are in
  `docs/BACKUP-AND-RECOVERY.md`.
- `orx install` overwrites an existing device `config.toml`, dropping hand-added settings such as
  `[api_auth]` (T-OR-173). `orx uninstall` deletes upstream's Wi-Fi client helpers in
  `/data/rayhunter/bin` (T-OR-174).

## [1.8.0] - 2026-12-06

Host data pipeline, read/catalog/verify side (Phase 7). Three new host-side capabilities turn the
QMDL recordings pulled off the device into a local, self-describing, independently re-analyzable and
cross-checkable corpus: an incremental **archive index** (T-OR-089), batch **re-analysis** with the
patched `rayhunter-check` (T-OR-090), and a **SCAT cross-decode** regression harness (T-OR-093).
Everything runs on the host over USB/Wi-Fi; there is **no device or daemon change** and **no new
on-device patch** -- the firmware patch series is unchanged at `0001-0033`, so an existing v1.4.0+
device install keeps working as-is and does not need reflashing for this release. `orx` host tool
only.

**Deferred from this release -- identifier scrubbing / sanitized share bundles (`orx scrub`,
`orx bundle`; T-OR-091/092).** A prototype byte-matching scrubber (remove declared IMSI/IMEI/TMSI
from a capture, then package a sanitized EFF-submission bundle) went through seven review rounds that
kept surfacing genuine identifier-leak paths, several introduced by its own fixes. The root cause is
structural, not a bug: byte-matching **cannot guarantee** sanitizing cellular traffic, because NAS
and RRC messages pack identifiers with ASN.1 UPER at arbitrary **bit** offsets that no byte search
can see, and the inactive test SIM means the tool was only ever false-positive-validated. Shipping a
best-effort scrubber on a privacy-critical public-sharing path is the wrong trade, so the whole
feature is split into a dedicated follow-up aligned with the guaranteed, decoder-based sanitizer
**T-OR-145 (v2.4.0)**. Until then, do not share raw captures. See `docs/HOST-PIPELINE.md`.

### Added

- **Archive index -- `orx pull-logs` now writes and refreshes `archive-index.json`** (T-OR-089,
  `crates/orx-cli/src/archive.rs`). After every pull the archive carries a machine-readable catalog
  with one entry per recording: QMDL **SHA-256 + byte size** (content identity, so a re-pull or a
  truncated transfer is detectable), whether an analysis report (`<name>.ndjson`) is present, the
  **report-format version**, the **analyzer set** that produced it (each analyzer's name + the
  version deployed on the device that ran it), and an **alert tally by severity**
  (high/medium/low/informational + total). The alert tally reads both report encodings -- the bare
  severity string and the legacy `{"type":"QualitativeWarning","severity":...}` form -- so an alert
  is never silently dropped from the count; line 1 is treated as report metadata only when it
  actually carries `analyzers`/`report_version` and no events. Index building tolerates a truncated
  or non-UTF-8 report (`read` + lossy decode, empty-stem recordings skipped) rather than aborting the
  whole index on one bad file.
- **Batch re-analysis -- `orx reanalyze --dir <archive> [--check-bin <path>]`** (T-OR-090,
  `crates/orx-cli/src/reanalyze.rs`). Re-scores an already-pulled archive with a chosen
  `rayhunter-check` build (the upstream `check` crate from our patched tree) so new/updated analyzers
  can be run over old captures offline, without touching the device. One `rayhunter-check` invocation
  **per QMDL** (upstream's combined-report mode would collapse per-recording reports into one), each
  report written **atomically and all-or-nothing**: outputs stage to a `.part` and are renamed into
  place only after *every* recording has re-scored successfully, so an interrupted run never leaves a
  half-updated archive or a report mismatched to its index. It errors on an empty archive (0 QMDLs),
  rejects a 0-byte report as a failed run, then refreshes `archive-index.json`. The `rayhunter-check`
  binary is resolved from `build/rayhunter/target/release/rayhunter-check`, then `dist/rayhunter-check`,
  then `--check-bin`; the resolved path is canonicalized so the binary that is validated is exactly
  the one executed (a bare name is never run from the current directory via `$PATH`), preserving
  binary provenance.
- **SCAT cross-decode regression harness -- `scripts/scat-crosscheck.sh <qmdl-or-dir>`** (T-OR-093).
  An independent oracle for the parser: it decodes each recording with an external tool (SCAT,
  `scat -t qc`), counts the resulting GSMTAP packets (`tshark`/`capinfos -M -c`, machine-readable so
  SI-suffixed counts don't silently become 0), and compares against our parser's analysis-row count
  within a configurable `--tolerance`. It fails **closed**: a non-numeric `--tolerance`, a missing
  option argument, or a non-zero exit from the decode/count tools is reported as an explicit `ERROR`
  (never read as "within tolerance"), and it `SKIP`s cleanly with guidance when SCAT or the counting
  tools are absent. Binary discovery matches `orx reanalyze`.

### Changed

- `orx` grows the `reanalyze` subcommand and its dispatch/usage; the unexpected-argument error path
  across all subcommands now routes through a `redact_arg` helper that never echoes a value that
  could be an identifier (it keeps only a clear option-name prefix, otherwise reports a length).

### Security / privacy

- The read/catalog/verify pipeline is **identifier-free by construction**: the archive index records
  content hashes, sizes, report-format/analyzer versions and per-severity **counts** -- never any
  subscriber identifier and never a recording's contents. `orx reanalyze` runs a provenance-checked
  (canonicalized, never `$PATH`-resolved) local binary, and the SCAT harness fails closed on any tool
  error rather than reporting a false "match". The one feature that *would* have written sanitized
  copies of captures (`orx scrub`/`orx bundle`) is deliberately **not shipped** here (see the
  deferral note above) precisely because its guarantee could not be met with byte-matching.

### Documentation

- Planned the full **v2.1.0 -> v3.0.0** arc (Phases 8-14, tickets T-OR-126..171): advanced passive
  detection, a host data/interop platform, a shielded lab-validation rig + ML, a firmware/low-level
  tier, and fleet/power-user features, with four dated `ref-docs/` and four new `docs/`
  (DETECTION-HEURISTICS, CELL-DATABASE, LAB-VALIDATION, FIRMWARE-MODIFICATION) and ADR 0003
  (`proposed`) for the lab RF-containment model. Planning only; no code or device behaviour.
- `ref-docs/orbic-capture-analysis-2026-12-06.md`: offline re-analysis of all 12 on-device
  recordings (181,599 DIAG messages, 2.2x the 2026-11-28 corpus) on the v1.7.0 analyzer -- still
  0 warnings / 0 skipped, and the inactive SIM now draws four distinct EMM reject causes
  (#8/#15/#13/#11), none of them the identity-forcing #9/#10, which is a broader false-positive
  negative test for `nas_reject_identity`. The LTE-MAC RACH pool grew to 17 complete attempts
  (T-OR-117 test data). Aggregate counts only; captures stay gitignored.
- Settled the modem SoC label as **MDM9207** from the device's own authoritative self-identification
  (`/sys/devices/soc0/soc_id` = 297, `/sys/devices/soc0/machine` = `MDM9207`, USB descriptor
  `MDM9207-MTP`). An earlier same-day rename to "MDM9607" (based only on the weaker `uname`
  `Linux mdm9607` and device-tree `qcom,mdm9607-mtp` labels, which are the generic 9x07-platform
  name) was **reverted**: the socinfo/USB evidence outweighs the kernel/DT labels. Recorded in
  `ref-docs/orbic-soc-identity-2026-12-06.md`; no functional impact (kernel, toolchain target and
  on-device behaviour unchanged). RE `ref-docs/` that say "MDM9607" refer to the same 9x07-family part.

### Testing & verification

- `orx-cli` host suite: **162 tests** green (`cargo +1.98.0 test --locked`), covering the index
  schema + dual-encoding alert tally, truncated/non-UTF-8 report tolerance, the per-QMDL atomic
  all-or-nothing reanalyze (including the empty-archive and 0-byte-report error paths and the
  canonicalized `--check-bin` provenance), and `redact_arg` never echoing a value.
- Gates clean on the release commit: `cargo fmt --all --check`, `cargo clippy --all-targets -D
  warnings`, `shellcheck scripts/scat-crosscheck.sh`, `markdownlint-cli2`, `actionlint`, and
  `scripts/apply-patches.sh` (the `0001-0033` series still applies onto the pinned upstream, i.e. the
  deferral of `orx scrub`/`orx bundle` did not disturb any device patch).
- Field evidence: all 12 on-device recordings (181,599 DIAG messages) re-analyzed via `orx reanalyze`
  on the v1.7.0 analyzer set -- still 0 warnings / 0 skipped (the inactive SIM remains a
  false-positive-only test surface; true-positive calibration stays gated on an active SIM, T-OR-061).

### Known limitations

- **`scripts/scat-crosscheck.sh` is experimental / uncalibrated.** `rayhunter-check`'s analysis-row
  count includes non-OTA DIAG records (LTE ML1 measurements `0xB17F`/`0xB180`/`0xB193`, LTE MAC),
  whereas `scat -t qc -F` emits only GSMTAP **OTA** packets, so the two counts measure different
  populations and a naive comparison will diverge on real ML1/MAC-heavy captures. It has not yet been
  run against live SCAT output. It is a regression tripwire, not a calibrated equivalence check;
  calibrating it (comparing only overlapping OTA log types) is tracked with the T-OR-146 interop work.
- **No device-side change.** New analyzers still require a firmware rebuild + reinstall to run *on*
  the device; `orx reanalyze` is the offline path to apply them to already-pulled captures.
- Identifier scrubbing / share bundles are **not available** in this release (deferred to T-OR-145);
  raw captures must not be shared until that lands.

## [1.7.0] - 2026-12-06

API authentication. Optional HTTP Basic Auth for the Rayhunter daemon API and web UI via a new
`[api_auth]` config section (T-OR-081, patch 0033), off by default (behaviour unchanged when
unset). When a non-empty password is set, an axum middleware requires a login on every API and
static-UI route, with an `Origin`-based CSRF check on state-changing requests; the section is
config-file-only (never settable via `POST /api/config`, authenticated or not, so an attacker
cannot enable auth and lock out the owner) and the password is redacted from `GET /api/config` and from `Debug`.
`orx` authenticates from `ORX_API_PASSWORD_FILE`/`ORX_API_PASSWORD` (never argv), failing closed.
Carried forward: T-OR-085 (signed artifacts) and the Bearer-token alternative (T-OR-125).

### Added

- Optional HTTP Basic Auth for the Rayhunter daemon API and web UI (T-OR-081, patch 0033,
  `[UPSTREAM]`). A new `[api_auth]` config section (`username`, optional `password`) enables a
  login on every API and static-UI route when a non-empty password is set; when unset, the daemon
  behaves exactly as before (unauthenticated) and logs a startup warning. Additive and off by
  default (`serde(default)`, so existing `config.toml` files keep working). The password is
  redacted from `GET /api/config`, and `[api_auth]` is config-file-only: it is never settable
  through `POST /api/config`, so the unauthenticated config API cannot be used to turn auth on with
  an attacker-chosen password and lock out the owner (enable/rotate/clear it by editing
  `config.toml` and restarting the daemon). The password requires at least one non-whitespace
  character to enable auth. Credentials are compared byte-wise in constant time (the comparison does
  not branch on content; it does not hide credential length) over a length-bounded base64 decode,
  and are never logged (`ApiAuthConfig` redacts the password in its `Debug`). When auth is on, a
  cross-origin state-changing request (its `Origin` is present and does not match `Host`) is
  rejected `403`, so a logged-in browser's cached credentials cannot be driven cross-origin by a
  malicious LAN page (CSRF). Scope: plaintext LAN HTTP, so this guards against casual same-network
  clients, not a wire attacker; the Wi-Fi key remains the primary boundary. Phase 2 (bearer token,
  keeping Basic as the fallback) is tracked as T-OR-125.
- `orx` now authenticates to the daemon API when credentials are configured: `ORX_API_PASSWORD_FILE`
  (preferred; a 0600, regular-file whose first line is the password), else `ORX_API_PASSWORD`, with
  `ORX_API_USER` (default `admin`). The password is read from the environment, never a command-line
  flag, so it stays out of the process argument list; the file form is preferred because an inline
  `ORX_API_PASSWORD=...` can enter shell history and an env var is readable via `/proc`. The file
  read fails closed (an unreadable/empty/oversized/non-regular file is an error, never silent
  unauthenticated). `pull-logs`, `doctor`/`check`/`status`, `alert` and `purge` all carry the credential,
  which is only ever sent to the daemon port.

### Documentation

- `ref-docs/orbic-capture-analysis-2026-11-28.md`: offline analysis of all 10 on-device recordings
  (82,365 DIAG messages) after the v1.6.0 install -- validates the T-OR-124 fix on real traffic
  (8 `LteMacFramed` skips under v1.5.0 -> 0 under v1.6.0), a 0-warning detector baseline including
  the off-by-default detectors (attach rejects at EMM cause #7 pre-auth), and the ML1/MAC signal
  pool available for a future T-OR-117 analyzer. Aggregate counts only; captures stay gitignored.

## [1.6.0] - 2026-11-28

Security hardening. `orx harden` assesses the stock-firmware exposure an install can leave behind
-- a setuid `/bin/rootshell`, a stale `:8081` listener, and the carrier OTA state -- failing
closed; its `--apply` remediates only the setuid bit (the listeners are transient, the OTA block is
T-OR-018's) and is gated on a verified backup; `orx doctor` gained an OTA
advisory; `docs/STOCK-HARDENING.md` and a `docs/SECURITY-MODEL.md` pre-release threat-model review
(grounded in the v1.5.0 NAND-image RE) landed; and the analyzer stops counting LTE MAC frames as
unsupported skips. Carried forward: T-OR-081 (HTTP API auth) and T-OR-085 (signed artifacts).

### Changed

- Analysis: LTE MAC GSMTAP frames (`GsmtapType::LteMac` and `GsmtapType::LteMacFramed`; the observed ones were MAC-framed, from a complete RACH attempt)
  are no longer counted as unsupported skips (T-OR-124, patch 0032). They are carried into
  GSMTAP/pcap for `--pcapify` but are not RRC/NAS information elements, so both analysis paths now
  drop them without a `skipped_message_reason` -- a confirm-and-ignore (the observed rate was ~4
  frames / ~1.05M; decoding into an IE is deferred to a future LTE-MAC analyzer, T-OR-117).

### Added

- `orx harden` (T-OR-083, T-OR-086): assess (and `--apply`) the stock-firmware security exposure an
  install can leave behind, over the `:24` root shell -- a setuid `/bin/rootshell`, a lingering TCP
  8081 installer listener, and the carrier OTA updater state (`oma_dm`/`dmclient`/`mdm-daemon`,
  which the T-OR-018 block renames to `.orx-disabled`, confirmed in the v1.5.0 NAND image). The
  `:24` root-shell port is NOT assessed by `orx harden` (it runs *over* `:24`); its closed-state is
  checked over TCP by `orx check`. **Fails closed**: a probe that cannot confirm an item is
  `[warn]` and exits non-zero, never a reassuring `[ok]`. Read-only by default; `--apply` is gated
  on a verified backup (`--backup-dir`, the same `verify::gate` as `orx install`), clears only the
  setuid bit of a confirmed-setuid regular file (refusing a symlink), and never kills the `:24`
  shell it runs over. `orx doctor` also prints an OTA-posture advisory.

### Documentation

- `docs/STOCK-HARDENING.md` (T-OR-084): stock-admin hardening guide -- a strong admin password
  distinct from the Wi-Fi key is the pivotal control because `/action/SetRemoteAccessCfg` is a
  RE-confirmed *post-auth* root injection -- plus the install-left-exposure and OTA-path checklists.
- `docs/SECURITY-MODEL.md` (T-OR-088): pre-release threat-model review against the v1.5.0 NAND-image
  RE -- confirms the post-auth web injection, the `.orx-disabled` OTA block, the unenforced secure
  boot / EDL read path, and the separate QMI backend; the T-OR-083/084/086 mitigations are marked
  landed. Residual: T-OR-081 (API auth) and T-OR-085 (signed artifacts).

- Full raw NAND backup **achieved on hardware** ([docs/NAND-BACKUP.md](docs/NAND-BACKUP.md),
  T-OR-098): all 17 partitions imaged read-only via EDL + the EG25 9x07 firehose loader (which
  authenticates -- fuse unblown), after reaching EDL with the Reset+Power button combo (no
  soldering; first confirmed on the RC400L). Sizes match the MIBIB table; `aboot` cross-verified
  byte-identical against an independent `/dev/mtdblock7` pull; device reset cleanly back to normal.
  Images are logical/no-OOB and stay in the gitignored `backups/` tree (IMEI/IMSI/calibration --
  never committed). New roadmap item T-OR-124 for the `LteMacFramed` GSMTAP parser gap seen in the
  pulled captures.

## [1.5.0] - 2026-11-28

UI/UX and operational visibility: a live `orx status` snapshot, a framebuffer
geometry probe so the on-device UI is correct on panels other than 128x128, and
charge-only-boot display suppression that still surfaces detector warnings. Two
security-hardening items (configurable HTTP bind address, `config.toml` secrets
at rest `0600`) landed on `main` ahead of the v1.6.0 security pass and ship here.

### Changed

- Display: the Orbic UI probes the framebuffer geometry from sysfs
  (`/sys/class/graphics/fb0/virtual_size`) instead of assuming 128x128, falling
  back to 128x128 if unreadable -- correct on a unit with a different panel.
  The probe is cached (read once) and the device-sourced value is bounded to
  1024 per axis before use, so a bogus reading cannot overflow the pixel-count
  math or drive a large allocation (T-OR-080, patch 0030).
- Display: on a charge-only boot the daemon no longer paints the ordinary
  recording/paused status over the stock charging screen; a normal boot is
  unaffected (T-OR-076, patch 0031, upstream rayhunter#1160). The charge-boot
  reasons are the exact values the RC400L's own stock boot scripts test
  (`androidboot.poweronreason` equal to `USB` or `Reset_POFF_CHG`), matched
  whole (not as substrings); a normal boot reports `Hard_Reset` or `Reset_PON_CHG`. A detector
  **warning is still shown** on charge (hiding an alert because the device
  booted to charge would defeat the tool's purpose); only the recording-status
  indicator is suppressed. See
  [docs/DEVICE-PROFILE.md](docs/DEVICE-PROFILE.md).

### Security

- `config.toml` secrets at rest (T-OR-087, patch 0029): `orx install` now writes
  `config.toml` `0600` (owner-only) instead of `0644`, and the daemon re-tightens
  it to `0600` on load, so the ntfy topic/auth and WebDAV password are not left
  world-readable on `/data`. `GET /api/config` already redacts secret values.

### Added

- `orx status`: a concise live snapshot of the running daemon from its API --
  version, current recording (size + warning count), enabled detectors and
  capture profile, retention caps, storage, and battery. Complements `orx check`
  (pass/fail health) with an at-a-glance operational view. (T-OR-079)
- `bind_address` config (T-OR-082, patch 0028): the HTTP API/UI bind IP, default
  `0.0.0.0` (all interfaces, upstream behavior). Restrict to a single interface
  (e.g. the AP gateway `192.168.1.1`) or `127.0.0.1` where the network allows,
  since the API has no authentication yet. An unparsable value falls back to
  `0.0.0.0` with a warning.

## [1.4.0] - 2026-11-28

Performance and battery (Phase 6, Sprints 6.1-6.2). Measurement-first: baseline the v1.3 build on
the real device, optimize only a *measured* hot path -- and when the profile showed none, ship no
speculative optimization. Also adds crash supervision so a daemon failure can no longer silently
stop recording. Active-LTE and battery-drain numbers are gated on an active SIM / a
standalone-battery session and are left **unmeasured rather than estimated**.

### Added

- **On-device profiling baseline of the v1.3 daemon** (T-OR-069/070, `docs/PERFORMANCE.md`).
  Profiled on the unit 2026-11-28 (SIM inactive, all detectors enabled, 0 hotspot clients) with a
  documented, reproducible method (daemon CPU from `/proc/<pid>/stat` utime+stime and RSS from
  `/proc/<pid>/status` VmRSS/VmHWM sampled every 15 s; compressed QMDL growth from
  `/api/qmdl-manifest` `qmdl_size_bytes` every 3 min). Idle-LTE result: daemon CPU **0.40% of one
  core mean / 0.47% p95**, RSS **~3.03 MB steady (VmHWM 3136 kB), flat with no leak**, compressed
  QMDL **~0.17 MB/hr (~4 MB/day, ~48 B/s)**, and `rayhunter.log` ~2 KB/hr. This also pinned the
  #1192 disk-exhaustion root cause to shared stock-firmware activity, not rayhunter: on-device `du`
  showed QMDL 176 KB + analysis NDJSON 8 KB + log 2 KB over a window where `/data` free space fell
  ~8 MB/hr.
- **Daemon supervision** (T-OR-074, patch 0027): the init script now runs rayhunter-daemon under a
  supervisor that restarts it on a crash with quadratic backoff (bounded by the attempt limit, not a delay cap), resets the backoff after a
  healthy run, and gives up after repeated rapid failures -- so a daemon crash no longer silently
  stops recording until the next reboot (upstream has no supervision). `stop` still shuts down
  cleanly. Covered by `tests/supervise-respawn.sh`.

### Not optimized (by measurement, not omission)

- At idle there is **no measured write hot path and no CPU cost to the gzip writer worth
  optimizing** (T-OR-071), so no speculative change was made and DIAG-mask/log-volume reduction has
  no idle headroom to recover.
- **Battery drain (T-OR-072) is unmeasurable in the cabled lab** -- the device stays pinned at 100%
  on USB and does not discharge -- so a drain-by-`ui_level` profile needs a standalone-battery
  session. Active-LTE CPU/RSS/storage likewise need an active SIM + a client passing traffic. Both
  are left empty in `docs/PERFORMANCE.md` rather than estimated.

## [1.3.0] - 2026-11-28

Storage and retention (Phase 5, Sprint 5.5). The recording store is now
self-limiting, the DIAG capture surface is configurable for storage and privacy,
the daemon log is rotated, and the #1192 disk-exhaustion root cause is documented
from on-device measurement. All new behavior is off by default except where the
Orbic config opts in (a 128 MB store cap).

### Changed

- `rayhunter.log` is rotated to `rayhunter.log.1` on daemon start instead of
  being truncated and discarded (T-OR-066, patch 0026), so the previous session
  survives a restart for diagnosing a wedge (#1192) and log storage is bounded
  to the last two sessions. `docs/PERFORMANCE.md` documents the #1192 root cause
  (shared `/data`) and the layered mitigations, and records the measured idle
  QMDL growth (~0.17 MB/hr; T-OR-068).

### Added

- On-device recording retention (T-OR-065, patch 0025): `max_recording_store_size_mb`
  and `max_recording_age_days` caps (both 0 = off, upstream behavior). When over
  the cap, the oldest *unflagged* completed recordings are deleted first; a
  recording that raised a warning, and the current recording, are never
  auto-deleted. `ManifestEntry` gains a `flagged` bool, set the first time an
  analyzer warns. Retention fails closed against deleting evidence: a missing
  `flagged` field defaults to protected, prune authoritatively re-checks each
  candidate's analysis file (protecting any with a warning, or that can't be
  read), and a failed container analysis flags the recording. The Orbic config
  enables a 128 MB store cap.

- `capture_profile` config option (T-OR-067, patch 0024): selects the DIAG
  log-code subscription. `full` (default) is behavior-identical to upstream;
  `signalling` drops the high-volume physical-layer logs (ML1 `0xb17f`/`0xb180`,
  MAC `0xb062`/`0xb063`/`0xb064`, serving-cell timing `0xb114`) and user IP
  traffic (`0x11eb`), shrinking the QMDL and dropping the captured user data
  plane. The retained RRC/NAS codes still carry subscriber identifiers, so a
  signalling capture stays sensitive. Applied at daemon start (restart to change).

## [1.2.1] - 2026-11-28

Real-capture calibration release. A pass over ~1.05 M real messages pulled from
the Orbic RC400L (SIM inactive, Verizon) drove a diag parser fix, the first
non-synthetic golden vector, and a false-positive fix in the inter-RAT detector.
Detectors still ship off by default; this is the first release informed by
on-device traffic.

### Fixed

- Diag parser: `ServingCellTiming` (LTE ML1 log `0xB114`) now accepts
  `num_records == 0` (empty timing-adjustment list) instead of hard-failing the
  `1..=20` assertion. The Orbic RC400L (MDM9207) emits this log with zero records
  while camped, so the stock parser skipped every one -- 224 of 238 skipped
  messages across the 2026-11-28 real-capture set. Behavior-preserving for
  analyzers; it only stops dropping the log. (T-OR-120, patch 0021; draft upstream
  report in `docs/upstream-reports/0001-serving-cell-timing-zero-records.md`.)

### Changed

- `rat_downgrade`: a bare SIB8/CDMA2000-interworking advert is now **Informational**
  (diagnostic, no display alert) instead of Low. Real-capture calibration
  (2026-11-28, Orbic on Verizon) scored ~1.05 M real messages with every detector
  enabled and found this sub-check firing on every cell that broadcasts SIB8 --
  1096 alerts, 12 of 19 recordings, no attack present -- because SIB8 is legitimate
  wherever CDMA2000/1xRTT still runs. The passive advert now corroborates an active
  directed move to CDMA2000 (Handover/e-CSFB, which stay Low) rather than standing
  alone. Analyzer version -> 1; real-capture warning count dropped 1116 -> 20 (the
  rest are expected inactive-SIM artifacts). (T-OR-122, patch 0023.)

### Added

- First real-capture (non-synthetic) golden vector: a NAS Attach Reject carrying
  EMM cause #8, captured from the device with the SIM inactive, as a true-negative
  regression test for the NAS-reject detector. (T-OR-121, patch 0022.)

## [1.2.0] - 2026-11-28

Second enhancement release: the v1.2.0 IMSI-catcher detector suite. Eleven new `[UPSTREAM]`
analyzer/tooling patches (0006–0020) on top of the v1.1.x notification sinks — NAS and RRC
detectors, ML1 measurement plumbing, cell-identity consistency, and a recording-level
identity-exposure summary. Every detector ships **off by default** pending on-device
false-positive calibration (T-OR-061). Detector vectors are cross-validated with the reference
Python pycrate ASN.1 encoder against the Rust `telcom_parser` decoder; they are not yet validated
against a live capture (the device's built-in SIM is inactive). Requires a firmware rebuild and
device reinstall.

### Added (daemon notification sinks + detectors, `[UPSTREAM]` patches)

- **ntfy header enrichment** (T-OR-045, patch 0001): opt-in `ntfy_headers` sends ntfy
  `Title`/`Priority`/`Tags` derived from the notification type; default-off keeps today's plain POST.
- **ntfy endpoint auth** (T-OR-046, patch 0002): optional `ntfy_auth` Authorization header
  (Bearer/Basic) for a protected topic. Secret: redacted from `GET /api/config`, preserved across a
  config round-trip that omits it, and dropped if `ntfy_url` changes (so the unauthenticated config
  API cannot repoint the URL and harvest the token).
- **Generic webhook sink** (T-OR-047, patch 0003): optional `webhook_url` receives a JSON body
  `{source, type, message, timestamp}` with no subscriber identifiers, independently of ntfy. The
  notification worker now delivers to multiple sinks, each debounced/retried independently.
  `webhook_url` is treated as a secret (it may embed a token): redacted + preserved. Transport
  errors are URL-stripped before logging so a private ntfy topic cannot leak into the daemon log.
- **Gotify sink** (T-OR-049, patch 0004): optional `gotify_url`/`gotify_token` POST Gotify JSON
  `{title, message, priority}` to `<gotify_url>/message` with an `X-Gotify-Key` header. `gotify_token`
  redacted + preserved like `ntfy_auth`.

### Security / hardening (patch 0005, PR #16 review follow-up)

- Notification HTTP client **disables redirects** (`reqwest::redirect::Policy::none()`): reqwest
  strips `Authorization` on a cross-origin 30x but not a custom `X-Gotify-Key`, so a redirecting
  proxy/captive portal could otherwise harvest the Gotify token. Credential header values are marked
  sensitive.
- `gotify_message_url` **drops any query/fragment** so a `?token=` cannot leak through the unredacted
  `gotify_url` in `GET /api/config` (the token belongs in the redacted `gotify_token`).
- Empty-string secrets no longer send a blank header; a header value with invalid bytes fails closed
  (the request is not sent unauthenticated); webhook payload `timestamp` is the detection time, not
  the retry time; sinks are **delivered concurrently** per tick so a hung sink cannot block the
  others; `POST /api/test-notification` now tests every configured sink and reports per-sink results.
- Review follow-up refinements: a single `redirect_safe_client()` the worker and `test_notification`
  both use (the no-redirect policy lives in one place); whitespace-only `webhook_url` cleared like the
  other secrets; a slash-/query-only `gotify_url` that normalizes to empty is skipped; the
  `gotify_url` normalize-and-resolve logic is one tested `resolve_gotify` helper.
- **`orx-cli` hardening** (`orx alert set`): `validate_ntfy_url` rejects embedded `user:pass@`
  userinfo (which leaked when the URL was printed) and checks the authority shape (non-empty host, a
  bracketed IPv6 literal, an optional numeric non-zero port) and rejects `\` anywhere in the URL
  outright -- it is a shape check, not full WHATWG host validation);
  the config snapshot (`pull::write_atomic`) now writes via an O_EXCL, mode-`0600` temp with a unique
  name and removes the partial temp on error; `.gitignore` ignores `orx-config-before-*.json`.

These are `patches/0001-0005` on the pinned upstream v0.13.0 daemon, validated on upstream's own gates
(`cargo fmt`, `clippy -D warnings`, 120 tests from `cargo test -p rayhunter-daemon`, `daemon/web`
check + tests). MQTT (T-OR-048) and a
persistent retry queue (T-OR-050) are deferred. On-device validation is batched with the analyzers phase.

### Added (toward v1.2.0 — analyzer phase)

- **Analyzer test harness** (T-OR-051, `[UPSTREAM]` patch 0006): shared `#[cfg(test)]` helpers in
  `lib/src/analysis/test_util` — `packet_time` (deterministic timestamps), `nas_plain` (build a plain
  LTE NAS `InformationElement` from a raw payload), and `collect_events` (run an analyzer over a
  sequence and gather its `Event`s for a golden comparison) — the foundation the detectors
  (T-OR-052+) build on. The per-detector named vector builders grow with each analyzer, and the
  capture scrubber (sanitizing a real QMDL for committed vectors) is deferred until on-device captures
  exist (T-OR-061). Validated on `cargo test -p rayhunter` (lib).
- **NAS Reject (identity-forcing) detector** (T-OR-052, `[UPSTREAM]` patch 0007, config key
  `nas_reject_identity`): flags an Attach/TAU/Service Reject carrying an identity-forcing EMM
  cause (#9 "UE identity cannot be derived" -> Medium, #10 "implicitly detached" -> Low) -- the
  NAS-Reject IMSI-catching path (the Devilray "identity reveal" blind spot that the Identity-Request
  analyzer misses). It keys on the cause alone and does not (yet) confirm the reject was
  integrity-unprotected or that an IMSI re-attach followed -- the NAS security-header type is not
  preserved through the decrypted-NAS log, and the Attach Request's EPS mobile identity is not decoded
  by the current parser. **Off by default**: #9/#10 also occur benignly (MME restart, GUTI/MME-pool
  mismatch, idle-timer implicit detach), so it needs T-OR-061 on-device false-positive calibration.
- **Authentication failure / reject detector** (T-OR-053, `[UPSTREAM]` patch 0008, config key
  `auth_failure`): flags a NAS Authentication Failure (EMM cause #20 MAC failure -> High, #21 synch
  failure -> Low, #26 non-EPS authentication unacceptable -> Medium) or an Authentication Reject (-> High). A false base station with
  no access to the subscriber's home keys cannot produce a valid AUTN, so the USIM rejects the
  challenge with an Authentication Failure (#20 is the direct signature, near-impossible benignly on
  a home network); an Authentication Reject is sent by a network that cannot validate the UE or
  injected by a rogue base station to invalidate the USIM. Stateless. **Off by default**: #21 also
  fires on a genuine SQN resync or a SIM swap, and an inactive/unprovisioned SIM draws a legitimate Authentication Reject on every
  attach/auth retry (stateful suppression and dedup are tracked as T-OR-109), so it needs T-OR-061
  calibration.
- **Null integrity (EIA0) detector** (T-OR-055, `[UPSTREAM]` patch 0009, config key `null_integrity`):
  flags a NAS Security Mode Command that selects the null integrity algorithm EIA0 (-> High). EIA0
  leaves NAS signalling unauthenticated, so the network cannot be verified and signalling can be
  forged -- a stronger false-base-station indicator than the null ciphering (EEA0) the existing
  `nas_null_cipher` analyzer covers. Stateless. **Off by default**: EIA0 is legitimate for an
  unauthenticated emergency-services attach (accepted as a known false positive until T-OR-111 adds
  emergency-attach suppression), so it needs T-OR-061 calibration. (NAS half only; the RRC Security
  Mode Command and no-SMC-before-DRB parts are deferred to T-OR-111 pending RRC test vectors.)
- **RRC golden-vector test harness** (T-OR-112, `[UPSTREAM]` patch 0011): `test_util` gains
  `lte_rrc`/`bcch_dl_sch`/`dl_dcch` builders that wrap raw RRC octets through the live `lte_rrc`
  decode path, seeded with identifier-free vectors captured from the device, so the RRC analyzers
  (which upstream ships untested) can finally be unit-tested. Unblocks T-OR-056/T-OR-057.
- **`scripts/orbic-open-shell.py`** (T-OR-114): re-opens the non-persistent `:24` root shell after
  a reboot without the admin password in argv. It runs the same `SetRemoteAccessCfg` injection as
  upstream's `orbic-start-telnet` but reads the password from the mode-600 file through the
  self-tested `orbic-ui-read.py` login path; `--selftest` asserts the payload still matches
  upstream's exploit string. `docs/INSTALL.md` and `docs/BACKUP-AND-RECOVERY.md` now show it as the
  secret-safe re-open.
- **Recording-level identity-exposure summary** (T-OR-060, `[UPSTREAM]` patch 0020): `rayhunter-check`
  now tallies, per recording, how often the network obtained or targeted a UE's permanent identity
  (IMSI/IMEI) -- events from the identity-disclosure, IMSI-requested and IMSI-paging analyzers,
  grouped by analyzer -- in the summary log and as an `identity_exposure` map in the JSON report.
  A report-side aggregate over events the harness already produces; no analysis change.
- **Cell identity consistency detector** (T-OR-059, `[UPSTREAM]` patch 0019): flags an E-UTRAN cell
  that advertises the same identity (ECGI = PLMN + cellIdentity, from SIB1) with two different
  tracking area codes within one recording -- possible identity cloning or tracking-area rotation by
  a false base station. Corroborative, Low, fires once per cell, off by default (`cell_consistency`);
  keys on the full ECGI (so a shared cellIdentity across PLMNs is not a false positive) and never
  logs the identifiers. The ECGI<->PCI correlation, GPS-stationary TAC change, MCC mismatch and
  short-lived cells are deferred to T-OR-118.
- **ML1 measurement plumbing** (T-OR-058, `[UPSTREAM]` patch 0018): physical-layer serving/neighbor
  cell measurements (PCI, EARFCN, RSRP) now reach analyzers through a new
  `Analyzer::report_measurement` trait method (whose default delegates to `report_skipped_packet`,
  so time-based analyzers keep ticking) and a harness dispatch of the `0xB17F`/`0xB180` ML1 log
  bodies. Additive and backward-compatible (no public-enum change); carries no subscriber identity.
  The measurement input a cell-identity-consistency analyzer (T-OR-059) consumes.
- **RRC null integrity (EIA0) detector** (T-OR-111a, the first part of T-OR-111; `[UPSTREAM]` patch
  0016): flags an RRC configuration selecting the null integrity algorithm (EIA0 -> High) in a
  Security Mode Command or a handover reconfiguration (`securityConfigHO`), leaving access-stratum
  signalling unauthenticated -- the AS-layer counterpart to the NAS EIA0 that `null_integrity`
  catches. Off by default (`rrc_null_integrity`). T-OR-111 still has two open parts: the "security
  never activated" check (a DRB set up with no prior Security Mode Command) and stateful
  emergency-case suppression.
- **IMSI paging detector** (T-OR-056, `[UPSTREAM]` patch 0015): flags a PCCH paging record that
  addresses a UE by its permanent IMSI instead of a temporary S-TMSI (Medium) -- a known
  IMSI-catcher technique to confirm a target's presence (MME restoration is a benign cause). Reads only the identity type, never the paged digits.
  Off by default (`imsi_paging`); comparing the paged IMSI to the device's own is T-OR-116.
- **Inter-RAT downgrade detector** (T-OR-057, `[UPSTREAM]` patch 0014): flags a network-directed
  move off LTE toward a legacy RAT -- a `MobilityFromEUTRACommand` CellChangeOrder or Handover to 2G/GERAN
  (High), a Handover to 3G/UTRA (Informational), a Handover or e-CSFB to CDMA2000 or a SIB8 CDMA2000
  broadcast (Low); NR/E-UTRA ignored. Complements the broadcast-reselection analyzers. Off by default (`rat_downgrade`).
  Vectors are TS 36.331 PDUs encoded with Python pycrate and decoded through telcom_parser.
- **Permanent-identity disclosure detector** (T-OR-054, `[UPSTREAM]` patch 0013): flags the UE
  disclosing a permanent identity over NAS -- an Identity Response carrying the IMSI (Medium) or the
  IMEI/IMEISV device identity (High), or an Attach Request using an IMSI as its EPS mobile identity
  instead of a GUTI (Low). The response-side complement to upstream `imsi_requested`; keys on the
  message and identity type, never the digits. Off by default (`identity_disclosure`) pending
  per-network calibration. Builds on T-OR-110.
- **Mobile-identity decoding** (T-OR-110, `[UPSTREAM]` patch 0012): the EPS mobile identity
  (TS 24.301 9.9.3.12) and mobile identity (TS 24.008 10.5.1.4) IEs now decode to an identity type
  (IMSI, IMEI, IMEISV, GUTI, TMSI) plus digits / GUTI parts / TMSI, instead of empty structs that
  discarded the value octets. Lives in a `pycrate-rs` fork pinned by full commit
  (`doublegate/pycrate-rs@77b1cc8`) until upstreamed; `Debug`/`Serialize` never emit identity
  values. Unblocks the identity-disclosure detector (T-OR-054).
- **`rayhunter-check --config`** (T-OR-113, `[UPSTREAM]` patch 0010): select which analyzers run by
  loading a config's `[analyzers]` table, so offline re-analysis can exercise detectors that are off
  by default (it otherwise ran only the default-on set). This is the reproducible calibration path.
- **Field-calibration tooling** (T-OR-061): `scripts/calib-run.sh`, `scripts/calib-snapshot.py` and
  `scripts/calib-analyzers.toml` pull a device's recordings, re-score every message offline with
  `rayhunter-check --config` (the v1.2.0 detectors enabled), and print a per-detector false-positive
  table with a real per-message denominator, so their firing rate on real traffic can be measured
  before deciding default-on/off. Captures stay out of the repo. See
  [docs/ANALYZERS.md](docs/ANALYZERS.md) ("Field calibration").

## [1.1.1] - 2026-11-25

### Added

- `orx alert set --ntfy-url <url>|--clear [--apply] [--ip <addr>]` (T-OR-107): write or clear the
  daemon's `ntfy_url` from the host, so alerting can be turned on without the Rayhunter web UI.
  It is a dry-run preview unless `--apply` (the write restarts the daemon, briefly interrupting the
  active recording). The URL is validated as an http(s) URL with a host before anything is sent.
- `--backup-dir <dir>` for `orx alert set` (default the current directory).
- `Json::as_bool` on the std-only JSON helper.

### How it stays safe

- Device-write backup gate (per AGENTS.md priority 1): before `--apply` POSTs, `set` snapshots the
  exact prior `/api/config` body to `--backup-dir` as `orx-config-before-<addr>-<epoch>.json`,
  verifies it reads back byte-identical and records its SHA-256, aborting without touching the device
  if that fails. Like
  `orx purge`'s verified pull copy, this local snapshot is the operation-appropriate restore path
  (re-POST it to revert) -- a config write is reversible and cannot brick the device, so it does not
  need the firmware-grade full-device backup that `install`/`uninstall` require.

- `POST /api/config` takes the FULL config and `GET /api/config` redacts `wifi_password` to `null`,
  so `set` does not reconstruct a config: it round-trips the exact object the GET returned and
  replaces only the `ntfy_url` key. This is byte-for-byte what the upstream web UI's config form
  POSTs when you change the notification URL (it, too, sends `wifi_password: null`). The daemon's
  `set_config` strips the Wi-Fi fields before writing `config.toml` (they live in `wpa_sta.conf`),
  so the write cannot clobber a password that `config.toml` never held. `set` refuses to write back
  a body that does not look like Rayhunter's config, and warns when Wi-Fi client mode is active.
- Validated live on the unit (ORB400L_V1.2.0_BVZRT): apply pointed `ntfy_url` at a loopback
  self-test URL, a full before/after config diff showed **only** `ntfy_url` changed (every other
  key, including the nested `webdav`/`analyzers` objects and the null `wifi_password`, preserved
  byte-for-byte), and `--clear --apply` returned the config identical to the baseline.

### Fixed

- The v1.1.0 notes referred to the host-side config write as "T-OR-046"; that ID is the upstream
  notification-auth sink in [ROADMAP.md](ROADMAP.md). The `orx alert set` ticket is **T-OR-107**.

## [1.1.0] - 2026-11-25

### Added

- `orx alert status|test [--ip <addr>]` (T-OR-044): host-side enablement of the daemon's BUILT-IN
  ntfy alerting. Upstream v0.13.0 already sends a `Warning` notification on analyzer detections (and
  `LowBattery`) to its configured `ntfy_url`, with per-type debounce and exponential-backoff retry.
  `orx alert status` reads `/api/config` and shows the current `ntfy_url` and enabled notification
  types (device strings sanitized before printing); `orx alert test` asks the daemon to POST a test
  notification (reporting clearly when no `ntfy_url` is set). Validated live: the unit reports no
  `ntfy_url` yet with `Warning, LowBattery` enabled -- alerting is one URL away.
- A std-only JSON serializer (`Json::to_json`/`set`) and `pull::http_post_json`, groundwork for the
  host-side config write (`orx alert set`, T-OR-046/v1.1.1).

### Notes

- Setting `ntfy_url` from the host restarts the daemon and the `/api/config` round-trip redacts
  `wifi_password`, so `orx alert set` is deferred to v1.1.1 (validated as a careful read-modify-write
  on-device). For now set `ntfy_url` in the Rayhunter web UI or in `config.orbic.toml` at install.
- The daemon's alerting SINK extensions (webhook headers/auth, MQTT, Gotify, persistent queue;
  T-OR-045..050, all upstream) move to v1.2.0 per the enable-now/patch-after decision.

## [1.0.6] - 2026-11-25

### Added

- `orx rescue [--ip <addr>]` (T-OR-041): a READ-ONLY diagnostic over the `:24` root shell for when
  the daemon's `:8080` API is unresponsive (e.g. `/data` filled up). It reports free space on
  `/data` and the stored recordings (oldest first, with sizes), reading `qmdl_store_path` from the
  device config. It fails closed if `/data` is not mounted or the store is missing, lists the store
  directory directly (no shell glob, so an unbounded file count cannot exceed `ARG_MAX`), accepts
  only numeric `<timestamp>.qmdl.gz` names, and rejects duplicate names. Device output is parsed
  defensively. The `:24` shell is not reboot-persistent (re-open it first; see INSTALL.md section 5).
  Validated live on the unit.
- Confirmed on the unit that `qmdl_size_bytes` in the daemon manifest is the COMPRESSED on-disk size
  (recordings are stored as `<name>.qmdl.gz`; `1795442375.qmdl.gz` is exactly 869535 bytes).

### Notes

- Deleting recordings from `orx rescue` is deliberately deferred (T-OR-041b): doing it safely means
  stopping the daemon, removing files AND reconciling the daemon's `manifest.toml`, restarting, and
  verifying recovery -- a destructive path that must be validated on a genuinely wedged device. For
  now `orx rescue` reports; the manual free-space-and-recover steps are in INSTALL.md section 9.

## [1.0.5] - 2026-11-25

### Added

- `orx purge [--apply --pulled <dir>|--force] [--ip <addr>]` (T-OR-040): deletes COMPLETED recordings from the device via
  `POST /api/delete-recording/{name}`, and NEVER the active recording. Dry-run by default -- it lists
  the recordings that would be deleted, notes the active one is kept, and recommends running
  `orx pull-logs` first since captures hold real identifiers; `--apply` requires a safety gate: `--pulled <dir>` deletes only recordings whose `<name>.qmdl` is
  present in `<dir>`, matches its `PULL-MANIFEST.txt` SHA-256, AND whose current manifest size equals
  the size `orx pull-logs` recorded for the completed recording (so a stale/partial pull cannot
  authorize deleting a larger completed recording), while
  `--force` is an explicit unguarded override; `--apply` alone is refused. The active recording is
  always excluded (even if it appears in `entries`). Fails closed on a missing `entries` array or a
  malformed `current_entry`, and reports a `403` (daemon debug mode) clearly.
  Adds a std-only `http_post` helper. The dry run was validated live; the delete path is unit-tested
  against a loopback server (the device's real captures were not deleted).

## [1.0.4] - 2026-11-25

### Added

- `orx check [--ip <addr>]` (T-OR-037): read-only device health report. Queries the daemon's
  `:8080` API (`/api/system-stats`, `/api/qmdl-manifest`) for the rayhunter version, OS/arch,
  disk/memory/battery and recording status, and probes ports -- the daemon port (`:8080`) should be
  open, while the root shell (`:24`) and installer transfer port (`:8081`) should be closed on a
  settled device. It **fails closed**: an unreachable/unparsable API, a daemon with no (or empty)
  rayhunter version, a manifest with no `entries` array, and an exposed root shell or installer
  port are all failures. Port posture uses a precise probe: a security port counts as closed only
  when the connection is actively refused -- a timeout/filtered/unreachable result is indeterminate
  and fails closed rather than reporting a reassuring "closed". Untrusted device strings are sanitized of control characters before
  printing (no ANSI/forged-line injection from a compromised device).
  Prints an `[ok]/[warn]/[fail]` summary and exits non-zero on any failure. Reuses
  the std-only JSON reader and HTTP client; no new dependencies. Validated live (device healthy).

## [1.0.3] - 2026-11-25

### Added

- `orx pull-logs --to <dir>` (T-OR-038): downloads each recording's QMDL
  (`/api/qmdl/{name}`) and analysis report (`/api/analysis-report/{name}`, NDJSON, best-effort)
  from the device's `:8080` API to a host directory, writes a `PULL-MANIFEST.txt` of SHA-256 sums,
  and skips completed recordings already pulled unchanged (tracked in a `.orx-pull-state` file).
  Streams each download to disk (bounded) so a large capture never buffers in memory, and validates
  device-supplied recording names before using them in a path or URL. The manifest parse fails
  closed (an `entries` array is required), downloads use HTTP/1.1, decode chunked (requiring the terminating zero-chunk) and verify Content-Length, file hashing is incremental, and downloads carry a typed error so only a
  genuine 404 treats the analysis report as absent (any transport/5xx/truncation error fails closed),
  only fully-pulled completed recordings are recorded as skippable, PULL-MANIFEST.txt reflects every file held locally (so a purged recording's
  entry is kept) and both it and .orx-pull-state are written atomically. Validated live on the unit (4 recordings pulled, then 3 skipped on re-run).
- A minimal std-only JSON reader (`json`) for the daemon's API responses, keeping orx-cli
  dependency-free.

### Notes

- Completion is read from the manifest's `entries` vs `current_entry` position, not `stop_reason`:
  this daemon (v0.13.0) leaves `stop_reason` null on finished entries too.

## [1.0.2] - 2026-11-25

More `orx install` hardening: deploy our hardened config, and a free-space preflight.

### Added

- `orx install` now deploys our hardened `device/config/config.orbic.toml` by default (T-OR-036b)
  instead of upstream's bare template -- so the device gets `key_input_mode = 1` (double-tap to
  record), `min_space_to_start/continue = 64/32 MiB` of `/data` headroom, `wifi_enabled = false`,
  `auto_check_updates = false` and the full analyzer set. Override with `--config <path>`;
  `device = "orbic"` is always enforced.
- Free-space preflight before any device write (T-OR-036c): on `--apply`, install runs `df` on
  `/data` and refuses if it lacks room for the daemon + config plus an 8 MiB slack, so a nearly-full
  `/data` cannot wedge the daemon and hotspot mid-write (#1192). The `df` row is validated against
  the mountpoint (fail closed on malformed output), tolerating a wrapped filesystem name. The
  few-KiB `/etc/init.d` writes are not preflighted (a full rootfs simply fails the atomic write),
  so `uninstall` is never blocked.

## [1.0.1] - 2026-11-25

Install-safety hardening and a test-flake fix. No device-facing behaviour change beyond the new
pre-install guards.

### Added

- `orx install` now guards the staged daemon before any device write (T-OR-036a): it verifies the
  daemon against a `SHA256SUMS` beside it -- refusing a corrupted or swapped artifact, and refusing
  a **missing** `SHA256SUMS` unless `--allow-unverified` -- and refuses an **unstripped** daemon
  (the ~16 MB devel build left where the ~6 MB firmware release was meant) unless
  `--allow-unstripped`. The checks run on the exact bytes that will be pushed.

### Fixed

- `probe::tcp_open_detects_listener_and_closed_port` was flaky under parallel test runs (a
  concurrent test could reuse the just-freed ephemeral port); it now retries with fresh ports and
  is deterministic.

## [1.0.0] - 2026-11-23

First stable release: a documented, reproducible, reversible install of our Rayhunter build,
**validated on the real Orbic RC400L** (`ORB400L_V1.2.0_BVZRT`). The core `orx` host tooling is
in place -- `doctor`, `backup`, `verify`, `install`, `uninstall` -- all zero-dependency and
unit-tested (64 orx-cli tests), with every device write gated on a verified rootfs backup.
(`orx pull-logs`/`check`/`purge` remain as Phase 4 follow-ups.)

### Added

- **On-device install of our build (T-OR-022 / T-OR-036).** `orx install --apply` deployed our
  reproducible firmware daemon (`scripts/build.sh firmware`, 6,109,892 B) to the unit, replacing
  upstream v0.13.0. Each file's device-side SHA-256 was verified against our build before the
  atomic `mv`; after reboot the hooked `misc-daemon` auto-started the daemon (reboot-persistent)
  and an active capture was confirmed via `/api/qmdl-manifest`.

### Fixed

- **File transfer to the device is now lossless (critical).** The busybox `nc -ll -e /bin/sh`
  control channel drops bytes when its pipe to the shell backs up, so the previous `cat > file`
  bulk write silently corrupted binaries (a 4 KiB payload arrived as ~3 KiB, independent of
  encoding; the 6 MB daemon failed its hash check). `TcpShell::put` now uses a one-shot device-side
  `nc -l` listener (the data path is socket -> file, no shell pipe), the mechanism upstream's
  installer uses -- verified byte-exact on the unit and by a loopback unit test. `send_file` still
  verifies the device-side hash afterward, so any residual race fails closed.

### Notes

- The unauthenticated root shell on TCP 24 used by `orx` to deploy is NOT reboot-persistent on this
  unit (it is the pre-Rayhunter listener, not part of the install), so it is absent after an install
  reboot; re-establish it before `orx uninstall`. Hardening it off entirely is Phase 6
  (T-OR-081/082).

## [0.8.0] - 2026-11-23

Adds `orx install` and `orx uninstall` -- the device-write operations that complete the orx tooling. Both are DRY-RUN by default (print the exact step plan) and `--apply` executes; both refuse unless `verify::gate()` passes for the backup directory, so a device write is impossible without a verified rootfs backup to roll back to. The deployed file set and paths mirror upstream's network installer and the install-footprint RE, but deploy OUR firmware build; uninstall restores the true stock misc-daemon extracted from the verified backup's `root.tar` and removes our files (leaving recordings). orx-cli stays zero-dependency; 58 unit tests, dry-run validated on the unit against the verified Sprint 1.3 backup.

### Added

- `orx install --dir <backup> [--dist <d>] [--daemon <f>] [--apply]` (T-OR-036): deploys the
  daemon, the rendered `config.toml` (device = orbic, robustly set in the root table), the
  `rayhunter_daemon` init, and the hooked `misc-daemon`, then reboots -- the upstream
  network-installer footprint with our build. Dry-run unless `--apply`; always backup-gated. Every
  file is written ATOMICALLY (send to
  `<path>.orx-new`, which the device re-hashes, then `chmod` + `mv`), so a dropped connection or
  failed chmod can never leave a half-written/non-executable init script, and `mv`-over-a-running
  binary avoids `ETXTBSY`. The daemon and init scripts are validated first (daemon = 32-bit LE ARM ELF;
  scripts = `#!` shebang, no CRLF/NUL, valid UTF-8; the init references the daemon path and the
  misc-daemon references `rayhunter_daemon`). A failed transfer cleans up its `.orx-new` temp.
- `orx uninstall --dir <backup> [--apply]` (T-OR-039): restores the TRUE stock `misc-daemon`
  extracted from the verified backup's `root.tar` (NOT copied from the device, which may already
  carry the hooked script), atomically, then removes our files (leaving `/data/rayhunter-data`
  recordings); dry-run unless `--apply`; backup-gated.

## [0.7.0] - 2026-11-23

Adds `orx verify` and the shared backup-gate, so a backup can be proven as a rollback before a device write. Also the first release routed through a pull request (CI, docs, security and the Antigravity reviewer all gate it), and it carries the agy-review fixes below. orx-cli stays zero-dependency.

### Added

- `orx verify --dir <dir>` (T-OR-035, Sprint 4.3): re-reads a backup directory's `MANIFEST.txt`
  and re-hashes each `<fs>.tar`, reporting ok / missing / too-small / size-mismatch / hash-mismatch
  per filesystem, then a gate line. The shared `verify::gate()` (the Rust counterpart of
  `orbic-ota-block.py`'s `_backup_gate`) requires rootfs `/` to be `ok`/`ok-live` AND its archive
  to verify, and is what the upcoming `orx install`/`uninstall` will call before any device write.
  Manifest parsing reads tokens by key, so both the Python and Rust manifest layouts verify. No
  device access; fully unit-tested (43 orx-cli tests). It fails closed throughout: `parse_manifest`
  errors on a malformed row (< 3 fields, a non-`key=value` token, an empty key, a non-`u64` `size=`,
  a non-64-hex `sha256=`, a duplicate `size=`/`sha256=`, or any control character);
  a row without a valid `size=` + 64-hex `sha256=` is rejected before its archive is read or hashed; a recorded state other
  than `ok`/`ok-live` fails the entry; a duplicate rootfs `/` row is ambiguous; an archive that is
  a symlink or non-regular file is rejected (checked before open and re-checked on the open handle,
  portably -- no arch-specific flag); and `orx verify` + `verify::gate()` share one gate policy over
  verdicts computed once (the ~87 MB rootfs is hashed once). Hardening from the PR's Codex +
  Antigravity review.

### Fixed

Address all eight findings from an adversarial `agy` (Antigravity) review of the v0.1.0-v0.6.0
changes that were pushed straight to `main` without a PR review:

- **Backup write-gate now verifies the archive, not just the manifest text** (`orbic-ota-block.py`
  `_backup_gate`): the `root.tar` beside the manifest must exist, clear the 1 KiB floor, and match
  the `size=`/`sha256=` the manifest records; tokens are parsed by key so both the Python and Rust
  manifest layouts are accepted. A stale, hand-edited, or deleted archive no longer passes.
- **`orx backup` emits a gate-compatible `ok-live`** (was `ok-live (tar exit N)`, whose trailing
  text made every live-rootfs manifest fail the gate's last-token check).
- **A failed `orx backup` no longer leaves a gate-passable `MANIFEST.txt`**: on a target failure it
  removes any stale `MANIFEST.txt` and writes `MANIFEST.incomplete.txt`, so a partial backup cannot
  unlock device writes.
- **`orbic-ota-block.py --apply` always persists the undo manifest**, even on a mid-loop failure
  (the device is never mutated without an undo record), refuses to overwrite an existing
  `.orx-disabled` saved binary, and `--undo` refuses to clobber a binary already present at the
  original path and warns on a restored-hash mismatch.
- **`backup::unescape` no longer corrupts non-ASCII mountpoints** (decodes bytes once via
  `from_utf8_lossy` instead of casting each UTF-8 byte to `char`; octal predicate is `0-7`).
- **`scripts/build.sh firmware` cleans up its multi-GB temp target dir** on exit (the container
  chowns it back to the host user so the trap can remove it).
- **`release.yml` matches the CHANGELOG header literally** (`index()`), not as a regex whose dots
  and `+` could match unintended versions.
- **`probe::json_str_field` matches a key, not a same-named value**, and refuses `\uXXXX` rather
  than emitting a bogus literal; **`transport` `read_until` errors on the 64 MiB cap** instead of
  returning a misleading "no marker".

All fixes carry unit tests (34 orx-cli tests + the Python gate self-test); every gate green.

## [0.6.0] - 2026-11-23

Adds `orx backup`, the first `orx` device operation and the write-gate every later command depends on. It ports the proven Python backup to native Rust on the Sprint 4.1 transport (streaming tar + inline SHA-256), and is validated end-to-end on the device. orx-cli stays zero-dependency; 33 unit tests.

### Added

- `orx backup` (T-OR-034, Sprint 4.2): archives every writable device filesystem over the root
  shell with `tar`, streamed to a `0600` `<fs>.tar` on the host while hashing inline, and writes
  a `MANIFEST.txt` in the exact format the write-gate reads. Each archive's state is `ok`, or
  `ok-live` (only with `--allow-live`, for a writable fs whose tar exits non-zero); a sub-1 KiB
  result is rejected so a failed tar cannot masquerade as a backup. The device-correct busybox
  `tar` invocation (`-C <mp> <--exclude> -cf - . 2>/dev/null`, no `--ignore-failed-read`) and the
  nested-mount excludes are unit-tested against the fake shell, and the command was validated
  end-to-end on the unit: root.tar 86.7 MB, data/usrdata/cache all `ok`, the inline SHA-256
  matching an independent `sha256sum`.
  Output files are written to an `O_EXCL` temp (fresh `0600`, no symlink follow) and renamed
  over the target, so a backup of device data (which can contain IMEI/IMSI) is never written
  through a planted symlink (flagged by the automated security review).

- `transport`: a streaming `Shell::run_to(command, sink)` that writes a command's output to a
  writer as it arrives (never buffering), for a `tar`-of-filesystem that would not fit in memory.
  Its core is a unit-tested `MarkerSplitter` that separates the payload from the trailing
  exit-status marker correctly across any chunk boundary (including a marker split mid-sequence),
  so the end marker can never corrupt a streamed backup. Foundation for `orx backup`/`pull-logs`.

## [0.5.0] - 2026-11-23

First `orx` tooling release (Sprint 4.1). `orx doctor` gains `--json`, a reported Rayhunter version and documented exit codes, and a tested, dependency-free device transport layer (shell + checksummed file transfer) lands as the foundation for the backup/install/pull-logs/uninstall commands in later Phase 4 sprints. orx-cli remains zero-dependency; 23 unit tests, all device I/O behind a trait with an in-memory fake.

### Added

- `orx-cli` `transport` module (T-OR-033, Sprint 4.1): a `Shell` trait (run a command with an
  exit-code marker, transfer a file) over the device's TCP-24 root shell, mirroring the proven
  Python tools' wire protocol. The verified transfer (`send_file`) accepts a file only when the
  device's own `sha256sum` matches the bytes sent, and rejects unsafe remote paths before
  touching the device. A `TcpShell` real implementation and an in-memory `FakeShell` let every
  caller be unit-tested with no hardware; the failure paths (hash mismatch, dropped write, unsafe
  path, read timeout) and the real `TcpShell` framing are covered (23 orx-cli tests).
- `orx-cli` `sha256` module: a std-only, streaming SHA-256 (no dependency added) for verifying
  device transfers against a device-side `sha256sum`, validated against the FIPS 180-4 known
  vectors (incl. the one-million-'a' case). Foundation for the Sprint 4.1 transport (T-OR-033).
- Hardening (from the automated security review of doctor v2): `probe::http_get` now enforces a
  single total deadline across all reads (a per-read timeout let a slow-drip peer stall
  indefinitely), and `orx doctor` validates the device-reported Rayhunter version against a
  strict `[0-9A-Za-z.+-]{1,64}` token before printing it (a compromised daemon or local MITM
  could otherwise inject terminal escape sequences).
- `orx doctor` v2 (T-OR-032, Sprint 4.1): `--json` machine-readable output, the running
  Rayhunter version read from `/api/system-stats` when `:8080` answers, and documented exit
  codes (0 found, 1 nothing found, 2 usage/host error). A minimal std-only HTTP/1.0 client and a
  dependency-free JSON string-field reader were added to `probe` (orx-cli stays zero-dependency),
  both unit-tested with a loopback fake server. `rayhunter` reachability now also counts toward a
  success exit.

## [0.4.0] - 2026-11-23

Makes our build produce the **production** daemon and records the reproducibility result. `release.yml` now ships the `firmware`-profile daemon (pq-tls, stripped, opt-level z, fat LTO -- ~6.1 MB), the device binary, instead of the `firmware-devel` build (~16 MB) that v0.1.0-v0.3.0 shipped. `scripts/build.sh firmware` builds it reproducibly in the same `messense/rust-musl-cross` container upstream uses, so it needs only docker/podman + npm, no host cross toolchain. Measured: our build reproduces the upstream release daemon to within 384 bytes (same profile/toolchain/lockfile/pq-tls); not bit-identical (embedded build paths differ).

### Changed

- `release.yml` builds and ships the production `firmware` daemon + rootshell (was
  `firmware-devel`). The release notes' build-provenance section now records the daemon profile
  and the reproducibility result.
- `scripts/build.sh firmware` now runs the cargo build inside the
  `messense/rust-musl-cross:armv7-musleabihf` container (no host `arm-linux-musleabihf` cross
  toolchain required); the web UI is still built on the host. The target dir is a scratch path
  outside the tree so the container's root-owned artifacts never land in `build/rayhunter`.

### Added

- `re/notes/reproducible-build.md` (T-OR-030): method, hashes and interpretation of the
  our-build-vs-upstream-release daemon comparison. `docs/BUILD.md` reproducibility section
  updated to match.

## [0.3.0] - 2026-11-23

Installs stock upstream Rayhunter v0.13.0 on the device and validates the end-to-end capture path. The network installer deploys the daemon, config, `rayhunter_daemon` init and the hooked `misc-daemon` exactly as the install-footprint RE predicted; after a reboot the daemon records and the Phase 1 OTA block persists. Validated on the inactive built-in SIM without an active plan -- `rayhunter-check` analyzes a live capture clean, confirming capture + offline analysis work on this unit. Upstream pin: EFForg/rayhunter `v0.13.0` (`cd462a1`). The install is the reversible footprint from Phase 1's RE; the Phase 1 backup is the rollback.

### Added

- Phase 2: upstream Rayhunter v0.13.0 installed and validated on the device (T-OR-021/T-OR-022).
  The network installer deployed the daemon + `config.toml` + `rayhunter_daemon` init + the
  hooked `misc-daemon`, as the install-footprint RE predicted; after reboot the web UI/API answer
  on :8080, the daemon records, and the OTA-block renames persisted. A live QMDL (1282 messages)
  analyzed clean by `rayhunter-check` (0 warnings), with an `EMM Attach Reject` confirming the
  inactive SIM reaches towers -- end-to-end capture + analysis without an active plan.

## [0.2.0] - 2026-11-23

Completes Phase 1: on-device reconnaissance plus the reversible OTA-update block. The carrier updater (`oma_dm`/`dmclient`/`mdm-daemon`) is reverse-engineered and reversibly disabled; the 0x11EB user-IP-traffic privacy question is answered from the upstream source; and the no-active-service path is established (an inactive SIM captures broadcast control-plane, enough to validate the capture path; analyzer accuracy work runs offline with `rayhunter-check`). Builds on v0.1.0 (foundation + recon + verified backup). Upstream pin: EFForg/rayhunter `v0.13.0` (`cd462a1`). Nothing in this release modifies the device beyond the reversible OTA block, which is backup-gated and has an undo manifest.

### Added

- `scripts/orbic-ota-block.py`: reversibly disables the on-demand OTA/FOTA updater
  (`oma_dm`/`dmclient`/`mdm-daemon`) by renaming them to `.orx-disabled`. The first tool that
  writes to the device: a fixed target allowlist (no arbitrary paths), a verified-backup gate,
  an undo manifest and `--undo`, and an audit line. Status (read-only) is the default; `--apply`
  requires `--backup-manifest`. Applied on this unit (T-OR-018).
- `re/notes/ota-mechanism.md` and `re/notes/install-footprint.md`: read-only RE of the backed-up
  firmware (T-OR-020). Auto-FOTA is off on this unit, there is no boot-time update daemon, and
  the on-demand updater is triggered only by the stock UI's `goahead` `/goform/Fota*` actions or
  a carrier-pushed OMA-DM session. The upstream install footprint is a `misc-daemon` hook plus
  files under `/data`, fully file-level reversible.
- `ref-docs/running-without-active-service-2026-11-23.md`: how to run Rayhunter without an active
  plan. An inactive SIM (the built-in Verizon SIM here) captures broadcast control-plane only
  (SIB1/Paging) -- enough for the broadcast heuristics and to validate the capture path -- while
  connection-based heuristics and user-plane capture need an active data session. Analyzer
  accuracy work proceeds offline with `rayhunter-check` + golden QMDL vectors.
- T-OR-019 (0x11EB privacy check) answered from the upstream source: it subscribes to
  `LOG_DATA_PROTOCOL_LOGGING_C` ("User IP traffic"), so an active plan would log user IP packets
  to QMDL; the empirical on-device test is deferred (no active plan), the mitigation (T-OR-029)
  justified. Recorded in docs/DEVICE-PROFILE.md and docs/TESTING.md.

### Changed

- `scripts/orbic-ui-read.py` refuses all read-shaped `Fota*` endpoints (not only
  `FotaGetVersionInfo`), since each drives the device OTA flow.
- `docs/DEVICE-PROFILE.md` and `docs/BACKUP-AND-RECOVERY.md` record the measured OTA mechanism
  and the refined, evidence-based OTA-block plan (T-OR-018).

## [0.1.0] - 2026-11-23

Foundation plus Phase 1 on-device reconnaissance and a verified pre-write backup. The repository,
CI, docs and the research corpus are in place; the host `orx` tool and the read-only device tools
(`orbic-shell.py`, `orbic-ui-read.py`, `orbic-backup.py`) are shipped and self-tested; the
RC400L's layout is measured and every writable filesystem is backed up and verified. Nothing in
this release installs or modifies anything on the device. Upstream pin: EFForg/rayhunter
`v0.13.0` (`cd462a1`).

### Added

- `scripts/orbic-ui-read.py`: a read-only client for the stock GoAhead web UI. It logs in with
  the same encoding as upstream's installer (verified against four reference vectors from
  upstream's own `encode_password`), calls only an allowlist of read endpoints, and **refuses**
  `FotaGetVersionInfo` (which would ask the device to check for an OTA update). The admin
  password is read from a mode-600 file, never argv, and identifier fields are length-redacted
  on stdout.
- `scripts/orbic-shell.py`: drives the upstream root shell (busybox `nc` on TCP 24) one command
  at a time with per-command markers and exit status. It is read-only by policy, decided entirely
  on shlex TOKENS (so quoting cannot disguise a program or flag): a fail-closed allowlist of pure
  readers, with every arbitrary-execution program (`awk`, `command`, `find`, `sed`, `dd`,
  `nanddump`, `mount`) excluded, control characters and command substitution rejected, and output
  redirects validated per token. No recon run can write flash before the Sprint 1.3 backup, and
  there is no write-enable override. `scripts/recon/` holds the inventory command lists.
- `scripts/orbic-backup.py`: the Sprint 1.3 backup tool (T-OR-015..T-OR-017). It archives each
  mounted `ubifs` filesystem with `tar` on the device, streamed to the host over the port-24 root
  shell (the device firewall blocks a connect-back), and verifies each as a complete, readable tar
  with a two-pass SHA-256 (byte-identical for a quiescent fs, readable-only for a live one like
  `/data`), promoting it to a mode-0600 `<label>.tar` only on success. **Not** a raw NAND image:
  `nanddump`/`dd` of `/dev/mtd*` deadlocks this device (raw MTD contends with the live UBI and
  wedges the NAND), and tar through the VFS is both safe and the correct rollback for a Rayhunter
  install, which only changes the mounted volumes.
- Phase 1 Sprint 1.2 on-device recon (T-OR-013/T-OR-014) recorded in docs/DEVICE-PROFILE.md:
  kernel 3.18.48 and command line, the 17-partition MTD table and UBI layout, mounts and free
  space, the available backup tools (`nanddump`, `nandwrite`, `flash_erase`, `ubinfo`,
  `sha256sum`), listening sockets, the absence of a persistent FOTA daemon, and the stock
  `misc-daemon` SHA-256 baseline. The one device change from opening the shell (`telnetd` 1->0
  in the remote-access config) is noted; identifiers are redacted.
- Repository scaffold: GPL-3.0-or-later license (ADR 0002), overlay layout (ADR 0001), upstream
  EFForg/rayhunter submodule pinned to `v0.13.0` (`cd462a1`), Rust 1.98.0 toolchain pin matching
  upstream.
- `orx` host tool (`crates/orx-cli`, `unsafe_code = "forbid"`, no dependencies) with
  `orx doctor [--ip <addr>]`: Qualcomm USB discovery through sysfs, classifying `05c6:f626`
  (stock RNDIS + CDC), `05c6:f601` (debug ADB + DIAG + AT) and `05c6:9008` (EDL), plus TCP
  reachability of the stock web UI (`:80`) and Rayhunter (`:8080`). Exit 1 when no device and no
  stock UI are found, 2 on usage or sysfs errors. Five unit tests.
- Build tooling: `scripts/apply-patches.sh` (exports the committed submodule tree with
  `git archive` and applies `patches/series` with `git apply --check` first, never touching
  `upstream/`), `scripts/build.sh devel|firmware` (upstream web frontend plus upstream cargo
  aliases for `armv7-unknown-linux-musleabihf`, artifacts and `SHA256SUMS` in `dist/`),
  `scripts/sync-upstream.sh [<tag>]` (pinned vs latest, trial patch apply),
  `scripts/gen-assets.sh` (derived icons, favicons, banners and SVG renders).
- Device configuration template `device/config/config.orbic.toml` (upstream keys only; double-tap
  recording and larger free-space floors as documented deviations).
- CI, with every action pinned to a commit SHA: `ci.yml` (host crate fmt, clippy `-D warnings`,
  tests; shellcheck; patch series apply plus armv7 daemon and rootshell build with artifact
  upload), `docs.yml` (markdownlint, lychee), `security.yml` (gitleaks 8.30.1, cargo-audit,
  CodeQL for Actions and Rust), `upstream-watch.yml` (weekly new-tag issue with trial patch
  apply), `release.yml` (tag-driven build, checksums, notes from this file, never duplicates a
  release). Dependabot for Actions and Cargo; the submodule is moved deliberately.
- Community files: README, CONTRIBUTING, SECURITY (private vulnerability reporting),
  CODE_OF_CONDUCT (Contributor Covenant 2.1), issue forms, PR template, CODEOWNERS, AGENTS.md and
  CLAUDE.md.
- Research corpus `ref-docs/`: upstream overview, Orbic install procedures, community install
  reports, RC400L hardware, firmware V1.2.0, Qualcomm DIAG/QMDL, related tools, LTE IMSI-catcher
  detection literature with a ranked analyzer backlog, legal and ethics notes, and a dated
  reconciliation supplement for five cross-document conflicts. `ref-docs/pdfs/README.md` lists 20
  locally downloaded papers with source and stated license.
- Specification `docs/`: architecture, device profile, install, backup and recovery,
  configuration, analyzers, testing, performance, security model, patch policy, build,
  reverse-engineering methodology, release process, ADRs 0001-0002.
- Planning: `ROADMAP.md` (v0.1.0 to v2.0.0, tickets T-OR-001 to T-OR-105), `PROJECT-STATUS.md`,
  and eight phase plans in `to-dos/`.
- Artwork: icon, logo, hero banner and social card generated with `agy`; four SVG diagrams
  (architecture dark and light, detection pipeline, release roadmap); README header, badges,
  research findings, layout and documentation index, and Mermaid build-pipeline and install
  safety-gate diagrams.

### Security

- Antigravity reviewer re-synced from template `1451f73`: agy runs in a bubblewrap jail
  (`AGY_ISOLATION=bwrap`) with an empty private `HOME` (no MCP servers, skills, hooks or
  repositories), read-only `/usr` and `/etc`, and a D-Bus proxy exposing only its own keyring
  item. Its network is a TLS-intercepting egress proxy that allows only exact Google hosts and
  rebuilds every request. Credential-shaped output is redacted before posting, and anything
  redaction cannot remove stops the post. agy's own `--sandbox` was verified not to confine
  reads.
- `.gitignore` excludes device backups, firmware images, captures (`*.qmdl`, `*.qmdl.gz`,
  `*.ndjson`, `*.pcap`), Ghidra projects, extracted firmware, `wpa_sta.conf`, `.env` files and
  downloaded papers whose licenses do not permit redistribution.
- Device identifiers are kept out of the repository; test fixtures use a synthetic USB serial.
- `upstream-watch.yml` validates upstream tag names against strict SemVer and passes them to
  the shell through `env` instead of expression interpolation; every `actions/checkout` sets
  `persist-credentials: false`.
- Antigravity reviewer re-synced from the hardened template: agy runs from a private sandbox
  directory outside the checkout (large-diff handoff included), with an allowlisted environment
  (`env -i` plus the session variables its keyring-held login needs, so no job token or
  workflow `env:` value reaches it under any name), and post-agy `git` calls ignore hooks. The interim
  `AGY_DIFF_MODE: inline` workaround is removed, and with it the unused `/.agy-review-work/`
  ignore line.

### Added (CI)

- Antigravity PR reviewer (`antigravity-review.yml`, `scripts/agy-review*.sh`, `scripts/_agy_*.sh`,
  `.github/AGY-REVIEWER.md`), vendored from the `antigravity-pr-review` template: reviews every
  same-repository PR on open, reopen and push, and on `/agy-review`, using the self-hosted `agy`
  runner and the `agy` CLI's OAuth session. Project review rules in `.github/agy-review.md`.
  Fork PR workflows now require approval for all outside contributors.
- The reviewer's offline self-test runs in the `shellcheck` CI job.

### Changed

- CI is path-aware: `ci`, `docs` and `security` each begin with a `detect changes` job
  (`dorny/paths-filter`) and skip jobs whose inputs did not change, using job-level `if:` so
  required checks still report as passing. `gitleaks` always runs; scheduled and manual runs
  run every job. The detection jobs (`detect changes (ci|docs|security)`) are themselves
  required checks, so a detection failure blocks the merge instead of silently skipping every
  gated check (fail closed). See `docs/CI.md`.
- CI caching: Rust caches saved only from `main` (restored by PRs and releases) for the host
  crates and the patched upstream's third-party dependencies, rustup toolchain plus armv7
  target, npm, the SHA-256-verified gitleaks binary and lychee link results. Pull-request runs cancel superseded runs; every job has a timeout;
  build artifacts are retained 14 days.
- `scripts/apply-patches.sh` stages upstream plus patches in a scratch directory and syncs it
  into `build/rayhunter` by content (`rsync --checksum --delete`), never touching `target/` or
  `node_modules/`: incremental local builds and restored CI caches survive `scripts/build.sh`,
  and only changed files get a fresh mtime so Cargo never reuses a stale patched artifact.
  Requires `rsync`.
- Non-PR workflow runs get a per-run concurrency group, so a pending run on `main` is never
  replaced (and its changes never left unvalidated) by a later push.
- `cargo-audit` runs the pinned `cargo-audit` 0.23.0 CLI (installed by `taiki-e/install-action`)
  with `--deny warnings` instead of `rustsec/audit-check`, whose latest release targets the
  deprecated Node.js 20 runtime and required `checks`/`issues` write permissions.
- The docs `links` job also runs on any deletion or rename, since local link targets are not
  only Markdown.
- Rust caches use a `shared-key` so `release.yml` restores the caches `ci.yml` saves.
- `docs.yml` gains a weekly link-rot run.
- `main` protection moved from a classic branch protection rule to the `main` repository ruleset:
  same required checks (now pinned to the GitHub Actions app), linear history, no force pushes or
  deletions, PRs with resolved threads and squash merges; repository admins keep bypass.

### Fixed

- `orx doctor` printed `serial=?` for the RC400L in normal mode, which exposes no `serial` sysfs
  attribute and carries the serial in its product string (`MDM9207-MTP _SN:<serial>`). It now
  falls back to the `_SN:` token. The token is accepted only directly after a word-start `_SN:`
  marker, as 1-64 ASCII alphanumerics; a real `serial` attribute still takes precedence. The
  product string is split once when the device is read (`split_product()`): `product` keeps only
  the model text and the serial lives only in `serial`, so neither the doctor output nor a `Debug`
  print carries the serial twice (T-OR-106). Measured on the unit during the T-OR-012
  host-side recon.
- `scripts/apply-patches.sh` silently skipped every patch when staging inside this repository
  (the default `build/` layout): `git apply` discovered the superproject's `.git` and ignored
  patched paths outside its subdirectory while exiting 0. It now runs with
  `GIT_CEILING_DIRECTORIES` so it acts as plain `patch(1)`. Found by the Antigravity review; the
  series was still empty, so no build was affected. New regression test `tests/apply-patches.sh`
  (patch applied in and outside the repo, removal restores upstream with a fresh mtime,
  `target/` survives, missing and non-applying patches fail) runs in CI before every build.
- Change-detection jobs fetch full history, so on a push `dorny/paths-filter` can diff against
  `github.event.before` instead of treating every file as added in a shallow clone.
- `markdownlint` and `links` now cover every Markdown file, including `.github/` and the
  subdirectory READMEs; `lychee.toml` changes trigger only `links`; CodeQL also runs on
  `Cargo.lock` and `rust-toolchain.toml` changes.
- The armv7 build installs the upstream toolchain and target before `rust-cache` probes `rustc`;
  `release.yml` restores the rustup cache and no longer restores the dev-profile host cache.
- The reviewer's first-install bootstrap steps are removed (CodeQL `actions/untrusted-checkout`).
- The `review` job skips with a visible warning, instead of failing red, while the reviewer
  scripts are not yet on the default branch (the PR that installs it); any failure inside the
  reviewer still fails the job.
- `scripts/apply-patches.sh` canonicalizes the destination and patch directory: git ignores
  relative `GIT_CEILING_DIRECTORIES` entries, so a relative `$1` would again have skipped every
  patch. Tests now cover relative paths and assert that unchanged files keep their mtime.
- The patched-upstream Rust cache is no longer keyed on `patches/**` (rust-cache stores only
  third-party dependencies, so a patch edit discarded it for nothing); the lychee cache uses a
  per-run key and the scheduled run re-checks every link; scheduled and manual runs skip the
  unused full-history checkout; the exec-bit gate covers `tests/*.sh`.

- Scripts are committed with mode `100755`; the first CI run failed with `Permission denied`
  because the repository uses `core.fileMode=false`. CI now fails early if a script loses its
  executable bit.
