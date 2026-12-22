# Project Status

Single source of truth for the current state of Orbic-Rayhunter. Other files point here instead
of restating status. Updated at every sprint and phase boundary.

- Last updated: 2026-12-21 (**v2.5.1 released and installed**; tag v2.5.1 on 259f02e, PR #110;
  the device runs the tested v2.5.1 daemon `b93d6b47...`, config kept across the install).
  - **Release:** <https://github.com/doublegate/Orbic-Rayhunter/releases/tag/v2.5.1>. Assets (the
    device-tested binaries, replacing the CI rebuild per RELEASE-PROCESS step 10): daemon (sha256
    `b93d6b4705a2bf203ce1057bf8429e08cb80de3b6bf5fcbce713994951806441`), `rootshell`
    (byte-identical `c5eb9fe3...`), `orx-x86_64-linux` (`7d51fbef...`), `SHA256SUMS`. Review: agy
    ("none found" after two rounds), Codex and CodeRabbit (two rounds; all findings fixed or
    adjudicated, all threads resolved).
  - **v2.5.1** (patches 0090-0091 + host): a **review-backlog cleanup**, no new features -- the
    unfinished non-blocking review comments from v2.4.7 (PR #105, T-OR-234) and v2.5.0 (PR #107,
    T-OR-235) plus older follow-ups (T-OR-211, T-OR-213). **Host:** `orx services` single-`awk`
    process probe + `S*`-start-link boot-enabled marking on the boot runlevels (rcS.d + rc5.d),
    `orx check --shell` single `:24` probe that still audits when `:8080` is down, `orx uninstall`
    rmdir-failure wording, `record_recordings` non-object refusal. **Daemon/lib:**
    `identity_disclosure` reordered-copy handling (readable-only, no ciphered downgrade; classified
    at stash), `run_diag_read_thread` close-on-any-exit (no stream-end panic), `menu_press_due`
    `Option<u16>`, `grab_device` `BorrowedFd`, re-date half-done + checked clock offset + marker,
    harness observer-flag cache, `Harness::finish` observer decision documented. **Deferred
    (ticketed):** T-OR-236 (poll_sys/fb0 one-pass race), T-OR-237 (test-18c flake), T-OR-238
    (`legacy_rat_l3` upstream edge cases), T-OR-213 #1 (calibration-gated) and #4 (`catcher_score`
    unbuilt, owner-deferred to its lab-calibrated slot).
  - **On the unit (v2.5.1):** installed without `--config` over the verified backup
    `2026-12-21-pre-v2.5.1-install` (NAS-mirrored); config kept (incl. `stock_ui_takeover=true`,
    `capture_profile=full`); on-device daemon hash matches the RC (`b93d6b47...`); `orx check
    --shell` confirmed the hash and boot hook; reboot-persistent; `:24` closed after. **Device
    session (T-OR-235/151/154/019/200/201):** `orx services` `awk` probe verified on busybox and
    the corrected boot-enabled inventory (**44 of 76**, halt/reboot and K-links excluded);
    T-OR-151 a reversible init.d stop/start measured (miniupnpd ~556 KiB) and reverted, and no
    non-essential service runs at boot (little to reclaim; ~74 MiB used / ~101 MiB available);
    T-OR-154 the daemon holds `/dev/diag`, so a live NV/EFS2 read stays out of scope (documented
    only); T-OR-019 `capture_profile=full` on the active Fi SIM (home PLMN 310-260) records
    user-plane (0x11EB); T-OR-201 one clean boot, no unexplained reboot (stays a watch item);
    T-OR-200 (white-screen-on-dark-restart) needs a dedicated framebuffer repro, deferred as a
    watch item. **D EDL drill -- Step 2 (write path) PROVEN on the primary's `scrub` (2026-12-21):**
    a direct, ECC-regenerating EDL NAND write now round-trips **byte-identically** (two distinct
    images written and read back verbatim; `scrub` then restored to its pristine original; unit
    cold-booted healthy) via the HWID-matched **streaming** loader (`…_enprg_peek.bin`) + a direct
    block program -- **not** firehose. Root cause of the long block was the **firehose write path**
    (the firehose loaders' NAND-program/ECC config is wrong for this chip *and* bkerler/edl's firehose/
    streaming write code is incomplete), not the device; the fix drives the loader's low-level controller directly (qtools-`qwdirect`
    style), block-bounded. Patch in `re/edl-nand-write/edl-streaming-direct-write.patch`; full record
    [ref-docs/orbic-edl-nand-write-2026-12-21.md](ref-docs/orbic-edl-nand-write-2026-12-21.md). The
    **full hardened writer** (bad-block pre-scan, per-codeword OP_ERR/MPU_ERR/DEVICE_STS_ERR +
    erase-status + `memwrite()`-return aborts, per-block ECC re-assert, try/finally ECC re-assert) was
    the production EDL writer until 2026-12-22 (never use it for boot-class partitions); its write
    mechanism was **PROVEN on-device 2026-12-21** by running
    the patch as committed that day (its bad-block pre-scan never read the flash; it was replaced on
    2026-12-22, and the replacement is simulated only) on the primary's `scrub` with a **distinct marker image** -- the marker read back byte-identical
    (flash actually changed, not a silent no-op), `scrub` was restored pristine, the unit cold-booted
    healthy, and verbose characterization showed `FS_ERR=0x10110` never fires on a good write; so
    **Step 3 precondition (a)'s write mechanism is satisfied** (two gaps remain before a `boot` write:
    bad-block *detection* unverified on this layout + mandatory whole-partition read-back; see the
    ref-doc "Known limitations"). Hardened patch
    `re/edl-nand-write/edl-streaming-direct-write-hardened.patch`;
    record [ref-docs/orbic-edl-nand-write-hardened-2026-12-21.md](ref-docs/orbic-edl-nand-write-hardened-2026-12-21.md). **Step 3
    ran on the primary on 2026-12-22** (owner-gated): the streaming write bricked `boot`, and QFirehose
    with the firehose programmer recovered it (T-OR-239). The streaming writer must not be used on
    boot-class partitions; see [docs/EDL-NAND-RECOVERY.md](docs/EDL-NAND-RECOVERY.md).
- Last updated: 2026-12-19 (**v2.5.0 released and installed**; tag v2.5.0 on 418f4df, PR #107;
  the device runs the tested v2.5.0 daemon `e2b423f9...`, config kept across the install).
  - **Release:** <https://github.com/doublegate/Orbic-Rayhunter/releases/tag/v2.5.0>. Assets: orx
    (`e6af4ccf...`), the daemon (sha256 `e2b423f97f8cf4234522d2934a048beb7837570a4478711be2c9caa37be69d4b`,
    built from the tag's 89-patch series, installed on the unit) and `rootshell` (byte-identical,
    `c5eb9fe3...`). Review: agy (two rounds -- the first's blocking docs/behaviour contradiction,
    fixed; the second "none found"), Codex ("no major issues") and CodeRabbit (Low merge risk, all
    threads resolved).
  - **v2.5.0** (patch 0089 + host + docs): the **non-destructive subset** of the Phase 12 firmware /
    low-level tier. **Deferred by decision** (the destructive EDL/boot write-class cluster -- the
    T-OR-147 drill deliberately induces a non-booting state over an EDL restore verb never run on
    this hardware, with no proven offline unbrick path): T-OR-147, T-OR-149, T-OR-153, T-OR-194.
    Shipped: **T-OR-152** opt-in `power_profile` daemon config (patch 0089; default `stock` no-op;
    `battery` prefers a power-saving CPU governor, else caps the peak frequency on the RC400L
    `scaling_max_freq` 1.306->0.998 GHz; runtime sysfs only, reverts on reboot); **T-OR-151**
    `orx services` read-only process-footprint + `/etc/init.d` inventory over `:24` (device strings
    sanitised); **T-OR-154** read-only NV/EFS2 enumeration documented (never live values); **T-OR-150**
    OTA-suppression persistence re-confirmed under the active SIM; **T-OR-148** assessed not needed
    (T-OR-099 contention RE suffices). Follow-ups ticketed (T-OR-235: `PROC_CMD` single-`awk` probe,
    `/etc/rc*.d` boot-enabled state).
  - **On the unit (v2.5.0):** installed without `--config` over the verified backup
    `2026-12-19-pre-v2.5.0-install` (mirrored to the NAS); config kept unchanged; on-device daemon
    hash matches the RC (`e2b423f9...`); `orx check --shell` confirmed the daemon hash and boot hook;
    OTA block persists across the reboot; `:24` closed after.
  - **T-OR-223 closed on hardware (2026-12-20, v2.5.0 daemon `e2b423f9`):** the last open validation
    (a real pause of 6 h or more) is confirmed. After ~38 h paused, a Menu press produced the designed
    long-pause behavior: the daemon log (2026-12-20T20:46) records it killing the stale `qt_daemon`,
    the vendor watchdog relaunching it (pid 196 -> 21521 in 2 s -- the brief "partial reboot" on the
    display), one replayed Menu press opening the stock menu in ~7 s, hand-back, then the idle-timeout
    sleep. It was not a device reboot (uptime 138424 s; running recording entry unchanged). With the
    real-warning path already seen (v2.4.6), both halves of T-OR-223/T-OR-226/T-OR-230 are now
    validated on the unit. Captures pulled and the 5 completed recordings purged (running capture
    kept); no catcher signal, 2 Medium IMSI-paging alerts (benign MME-restoration baseline on the
    active Fi SIM).
  - **v2.4.7** (patches 0086-0088 + host): a polish release. Host -- `orx install` keeps a device's
    existing config (T-OR-173, `--reset-config` forces the template), `orx uninstall` removes only
    what it deployed (T-OR-174), `orx check --shell` compares the daemon hash and boot hook (T-OR-190),
    `orx pull-logs` collects the daemon log (T-OR-192), bundle hardening (T-OR-228). Daemon/lib --
    an end-of-recording analyzer hook so `identity_disclosure` reports a disclosure whose copy never
    arrives and reads the null cipher from the copy (T-OR-233, offline check matches the daemon); the
    final QMDL size is written before the entry closes on shutdown (T-OR-183); takeover review
    follow-ups (idempotent grab, bounded menu-press give-up) and a `keep_screen_on` option
    (T-OR-229/231/075). The firmware tier (v2.5.0) stays reserved for a spare unit.
  - **On the unit:** installed without `--config` over the verified backup
    `2026-12-18-pre-v2.4.7-install`; config kept unchanged; on-device daemon hash matches the RC;
    `orx check --shell` confirmed the daemon hash and boot hook; `:24` closed after.
- Last updated: 2026-12-18 (**v2.4.6 released and installed**; tag v2.4.6 on fa78530, PR #103; the
  device runs the tested v2.4.6 daemon `6b7aa16b...` with 15 detectors, `identity_disclosure` now
  among them, and `stock_ui_takeover` on for the multi-day run).
  - **Release:** <https://github.com/doublegate/Orbic-Rayhunter/releases/tag/v2.4.6>. Assets: orx,
    the RC3 daemon (sha256
    `6b7aa16b91afb62bd829e1ab46c9cd74a2028025dc0209922502ad1296f6574e`, built from 45acfc6, whose
    patches, version and device files match the tag; it replaced the workflow's build) and
    `rootshell` (byte-identical). Review: agy (one blocking finding, fixed; then two rounds with
    none) and Codex (the same finding); the rest is ticketed (T-OR-233).
  - **v2.4.6** (patch 0085): an IMEI disclosure is rated by how it was sent (T-OR-232). On the
    recordings with an active SIM all 119 former High alerts become Informational and the 65 Low and
    9 Medium IMSI alerts are unchanged. On the unit, over the verified backup
    `2026-12-18-pre-v2.4.6-install`, a live IMEI check
    after the reboot raised no IMEI alert (the Medium below is another detector's). The High and
    Medium ratings are tested with synthetic messages only.
  - **T-OR-223:** one Menu press opened the stock menu over a real Medium warning on 2026-12-18, seen
    in the framebuffer. What is left for the run to confirm is a real pause of 6 h or more.
- 2026-12-18 (**v2.4.5 released and installed**; tag v2.4.5 on 33af936, PR #101; the device ran the
  tested v2.4.5 daemon `4016f913...` until v2.4.6).
  - **Release:** <https://github.com/doublegate/Orbic-Rayhunter/releases/tag/v2.4.5>. Assets: orx,
    the RC4 daemon (sha256
    `4016f913b2ca33b9b4c69c9b63cfc8aae36dfecc149e615ca142f97c68c97fb4`, built from 6eb24cc, whose
    patches, version and device files match the tag; it replaced the workflow's build) and
    `rootshell` (byte-identical). Review: agy (two blocking findings, fixed; then two rounds with
    none), Codex and CodeRabbit; the rest is ticketed (T-OR-231).
  - **v2.4.5** (patch 0084): the v2.4.4 run ended with a frozen screen and dead buttons (T-OR-230).
    The stock message pipe, read only by the paused stock program, had filled and hung its writers;
    after more than 6 h paused, Menu restarted the stock program, which hung on the same pipe. The
    daemon now keeps the pipe from filling, empties it before a restart, and makes one Menu press
    open the stock menu (T-OR-226). Tested on the unit over the verified backup
    `2026-12-18-pre-v2.4.5-install`, with real button events and framebuffer captures: an ordinary
    pause, the pipe completely full with a blocked writer, a pipe emptied by the daemon, and a config
    restart with the pipe full. Not yet seen: a real pause of 6 h or more, and Menu over a real
    warning. T-OR-223 closes when the run confirms both.
- 2026-12-18 (**v2.4.4 released and installed**; tag v2.4.4 on dfca130, PR #99; the device ran the
  tested v2.4.4 daemon `195f6007...` until v2.4.5).
  - **Release:** <https://github.com/doublegate/Orbic-Rayhunter/releases/tag/v2.4.4>. Assets: orx,
    the RC4 daemon (sha256
    `195f6007da51f1e8d4ef48b0fbfd8dd86600334e63ef0a5e88223fb48f6ed950`, built from 7666b2e, whose
    patches, version and device files match the tag; it replaced the workflow's build) and `rootshell` (byte-identical).
    Review: agy (three blocking findings over two rounds, all in the new Menu rule and fixed
    before release; the last rounds had none), Codex and CodeRabbit; the rest is ticketed
    (T-OR-229).
  - **v2.4.4** (patches 0082-0083): the root cause of T-OR-223. While a detection warning showed,
    Menu only woke the screen, and a warning stays until the next recording starts, so any warning
    made the stock menu unreachable for the rest of the recording. Found on 2026-12-18 when a Medium
    IMSI-paging warning (04:11 UTC) locked the menu during the v2.4.3 run. Menu now opens the stock
    menu over a warning, under the takeover and the ordinary button handling. Installed over the
    verified backup `2026-12-18-pre-v2.4.4-install`; on the unit, RC4 was checked for its
    hash, start-up, takeover start and health; Menu presses were checked only on the first release
    candidate, with no warning showing. Menu over a warning is unit-tested only until a real
    detection occurs in the run. T-OR-223 closes when the run confirms it.
  - **Recordings pulled 2026-12-18**, then purged from the unit: 62 alerts on re-analysis, none
    High. Most are tracking-area rejects and identity requests from other carriers' cells, the SIM's
    known roaming pattern; three are IMSI-paging alerts on a long-seen serving cell.
- 2026-12-18 (**v2.4.3 released and installed**; tag v2.4.3 on 3f9c55f, PR #97; the device ran the
  tested v2.4.3 daemon `b18e5e7b...` until v2.4.4).
  - **Release:** <https://github.com/doublegate/Orbic-Rayhunter/releases/tag/v2.4.3>. Assets: orx,
    the tested daemon (RC3, `b18e5e7b...`, built from 78c56eb, whose patches, version and device
    files match the tag; it replaced the workflow's build) and `rootshell` (byte-identical). Review: agy (four rounds of findings, one
    blocking, then none), Codex, CodeRabbit and the commit security review, which across seven
    passes tightened the evidence-bundle checks (signature structure, fail-closed without
    `ssh-keygen`, separator and coordinate-span scanning). Every finding fixed or ticketed
    (T-OR-226, T-OR-227, T-OR-228).
  - **v2.4.3** (patches 0079-0081): T-OR-215 host follow-ups (cell-database neighbours, RSRQ,
    broadcast band, SIB2 fingerprint and per-recording metadata; live phone GPS over the hotspot
    behind a required `[api_auth]` login, an owner-approved exception to the TLS rule; per-recording
    GPS pulled and imported; QCSuper interop, every LTE RRC and NAS kind exact on 8 recordings;
    database lock; bundle hardening). T-OR-223 hardening (liveness watch on the paused stock UI,
    restart after 6 h paused, pause lengths logged). T-OR-166 preparation (`scripts/upstream-prep.py`,
    docs/UPSTREAM-SUBMISSION.md; submission stays the owner's step). Device test on 2026-12-17 over
    the verified backup `2026-12-17-pre-v2.4.3-install` (also copied, with every earlier backup, to
    the NAS share, hash-verified): the installed daemon's hash matched, version and recording
    checked, a `gps_mode = 2` write without a login refused (`400`), GPS records streamed, a full
    pull with GPS files and metadata, `:24` closed.
  - **T-OR-223 long run:** `stock_ui_takeover` was turned on 2026-12-18 02:42 UTC (full-config
    POST; 14 detectors and the storage cap kept). The owner checks the Menu button over several
    days; the daemon log records each hand-back and release with its pause length.
- 2026-12-17 (**v2.4.2 released and installed**; tag v2.4.2 on c143d68, PR #96; the device ran the
  tested v2.4.2 daemon `a84b797d...` until v2.4.3).
  - **Release:** <https://github.com/doublegate/Orbic-Rayhunter/releases/tag/v2.4.2>. Assets: orx,
    the tested daemon (`a84b797d...`, built from a93454f, whose patches, version and device files
    match the tag; the workflow's rebuild differed and was replaced) and `rootshell`
    (byte-identical). Review: agy (two rounds of findings, then none blocking), Codex, CodeRabbit
    and the commit security review, which with agy and Codex caught a credential-forwarding
    regression in the first T-OR-222 fix before release.
  - **v2.4.2** (patches 0077-0078): T-OR-224 SIB2 fingerprint by UPER encoding, T-OR-222 config
    merge (secrets stay URL-bound; 422 for bad bodies, 503 during a restart), T-OR-225 `[webdav]`
    config-file-only and its password no longer returned by `GET` (a pre-existing hole: any API
    client could redirect capture uploads), T-OR-223 mitigation (the Orbic template turns
    `stock_ui_takeover` off), T-OR-221 visible verdicts in the `:24` procedures. Device test on
    2026-12-17 over the verified backup `2026-12-17-pre-v2.4.2-install`: version and recording
    checked, a one-key POST kept all 14 detectors and the storage cap, a `[webdav]` POST was
    ignored, the trip recordings gave no SIB2 alert with the release's parser (v2.4.1's code gave
    two). T-OR-223 stays open: after 44 minutes with the takeover on, Menu handed over correctly,
    so the trip failure (after days) is not yet reproduced. Soak not yet run (owner decision).
- 2026-12-17 (**v2.4.1 released and installed**; tag v2.4.1 on c0332a0, PRs #89-#94; the device
  ran the tested v2.4.1 daemon `cf5a9a36...` until v2.4.2).
  - **Release:** <https://github.com/doublegate/Orbic-Rayhunter/releases/tag/v2.4.1>. Assets: orx,
    the tested daemon (`cf5a9a36...`; the workflow's rebuild differed by 128 bytes and was replaced,
    as RELEASE-PROCESS step 10 requires) and `rootshell` (byte-identical). Review: agy (PR #94, six
    rounds; the last had no blocking issues), Codex and CodeRabbit; every finding fixed or ticketed.
  - **v2.4.1** (daemon half of Phase 11; patches 0075-0076): T-OR-141 raw DIAG tap and T-OR-214
    GSMTAP EARFCN fix, plus follow-ups T-OR-216..T-OR-220. Device test on 2026-12-16 (installed over
    the verified backup `2026-12-16-pre-v2.4.1-install`): version and recording checked, the tap
    enabled through `config.toml` and reached over `adb forward` after the temporary mode-9 USB
    switch, auth and the two-client cap confirmed, the capture decoded with our parser and with SCAT
    2.1.2 (every LTE RRC and NAS kind matched), daemon RSS 3.6 MB with two clients, then the tap
    disabled and the normal USB mode restored. The unit now runs with `stock_ui_takeover = false`
    (owner decision, T-OR-223).
  - **Known issues, addressed in v2.4.2:** T-OR-224 (false SIB2 alerts from `cell_consistency`),
    T-OR-222 (`POST /api/config` resets omitted settings), T-OR-223 (the takeover can leave the
    stock menu button dead; mitigated), T-OR-221 (restore-step wording).
  - **Trip recordings (pulled 2026-12-16, 4 recordings):** 59 alerts, none High. Almost all are
    tracking-area update rejects (#9, #10) and identity requests on other carriers' cells, consistent
    with the Fi SIM roaming across networks during the drive. The one "SIB2 changed without a new
    value tag" alert was traced to T-OR-224: the two SIB2s it compared were byte-identical.
- 2026-12-13 (**v2.4.0 released**, host-only; tag v2.4.0 on 13d8ef6, PR #87; the device ran the
  v2.3.0 release daemon, which is also the daemon v2.4.0 ships).
  - **Release:** <https://github.com/doublegate/Orbic-Rayhunter/releases/tag/v2.4.0>. Assets: orx
    2.4.0 (new build), and the tested v2.3.0 daemon (`925ba9aa...`) and `rootshell`, both
    byte-identical to v2.3.0. Review: agy (final round: no blocking issues), Codex and CodeRabbit;
    every finding fixed or ticketed (T-OR-214, T-OR-215).
  - **v2.4.0** (host data platform, Phase 11 host half; patch 0074, check crate only): T-OR-142
    cell database, T-OR-143 known-cell cross-check, T-OR-144 GPS import and maps (offline), T-OR-145
    capture-free signed evidence bundles (delivers T-OR-092, supersedes T-OR-091), T-OR-146
    per-type SCAT cross-decode. Built while the device is away on a trip (owner decision): the
    release ships the tested v2.3.0 daemon (`925ba9aa...`) unchanged, so no device test is needed
    and the web UI keeps showing v2.3.0. Verified on real data from the 2026-12-13 pull (7
    recordings): cell import 1,836 observations / 39 cells, bundles for all 7 recordings (chain,
    tamper, signature), SCAT 2.1.2 matching every LTE RRC and NAS kind exactly. T-OR-141 (raw-DIAG
    tap) and T-OR-214 (GSMTAP EARFCN truncation, found by the cross-decode) are v2.4.1, on the
    device. Follow-ups: T-OR-215.
  - **SIM:** the inactive Verizon SIM was replaced by a Google Fi SIM (2026-12-13, not yet
    activated in the Fi account). The unit is not SIM-locked: it registers and authenticates on
    T-Mobile, and data passes. The firmware-update block still holds (`orx harden`). Recordings
    before the trip were pulled and cleared; the trip recordings start at `1797178378`.
- 2026-12-13 (**v2.3.0 released and installed**; tag v2.3.0 on 742ddff, PR #85).
  - **v2.3.0** (PR #85, patches 0069-0073): T-OR-135 RACH timing advance (calibrated on the corpus
    without an active SIM), T-OR-138 identity-exposure ratio, T-OR-139 catcher score, T-OR-140
    2G/3G export and checks. All four are off by default; the last three are untested on a live
    network (owner decision: the SIM is not activated, the modem is LTE-only). Follow-ups: T-OR-213.
  - **RC:** daemon `925ba9aa643abeda275bfb84d097f4d231acfc3e455173d4dd46715fd3775212` installed
    2026-12-13 09:30 EST from the verified backup `backups/2026-12-13-pre-v2.3.0-rc-install`; the
    smoke list passed, including check 16 (header v2.3.0). Evidence:
    `backups/2026-12-13-v2.3.0-rc/RC-CHECK.md`. No soak. The release ships this daemon:
    <https://github.com/doublegate/Orbic-Rayhunter/releases/tag/v2.3.0>.
  - **Before:** the unit ran the v2.2.0 release daemon, which is the tested release candidate
    (patches 0001-0068; daemon
    sha256 `d0a6688ba4080200aac3f9d9e680a241ecdd9d70fe5a65c66bf34051f67bcd13`), installed 2026-12-13
    00:43 EST from the verified backup `backups/2026-12-13-pre-v2.2.0-rc-install`. Later commits
    on the PR changed only tests and docs (the patched trees differ only in test code), so the
    release ships this daemon: <https://github.com/doublegate/Orbic-Rayhunter/releases/tag/v2.2.0>.
  - **Checks:** the smoke list passed: hashes, recording, log clean, reboot persistence, :24 closed
    afterwards, and check 16 (the header shows v2.2.0, the API reports `release_version` 2.2.0).
    The serving and neighbour cells appear in System Information. No soak for this release (owner
    decision). Evidence: `backups/2026-12-13-v2.2.0-rc/RC-CHECK.md`.
  - **Review:** four rounds. Fixes: `cell_consistency` v2 SIB2 pairing, grace and baseline expiry
    (0 warnings over 89 recordings), synthetic cells in tests, `build.sh` version checks.
    Non-blocking detector suggestions are T-OR-212.
  - **Known issues:** T-OR-200 and T-OR-201 are unchanged; the hourly reboot watch has seen no
    unexplained drop. T-OR-210, T-OR-211 and T-OR-212 are open.

## Status history

Dated snapshots of the "Last updated" line, newest first. They record what was true on that date
and are not updated afterwards.

- **2026-12-13, v2.2.0 released and installed:** tag v2.2.0 (PR #83, 44ec772) with the tested
  daemon `d0a6688b...`; the header showed v2.2.0; no soak (owner decision).
- **2026-12-13, v2.2.0 RC installed and checked:** daemon `d0a6688b...` from PR #83; the smoke
  list passed, including the version label (v2.2.0); no soak (owner decision).
- **2026-12-12, v2.1.1 released and installed; v2.2.0 rebased:** the unit ran the v2.1.1 release
  daemon `3170f0a8...`; v2.2.0's patches moved to 0059-0068 and its version to 2.2.0 before its
  release candidate.
- **2026-12-12, v2.1.1 released:** tag v2.1.1 (PR #82, 03b55b0) with the tested daemon `3170f0a8...`.
  The RC passed the smoke list and the on-device clock-jump check (a recording started two days
  behind was re-dated in place); no soak (owner decision). Four review fix rounds, then a final
  clean round under the owner's stop rule.
- **2026-12-12, v2.1.0 released:** tag v2.1.0 (PR #80, release docs PR #81) with the tested daemon
  `b30c670f...` after a 3 h RC soak (RSS 3.3 MiB, CPU 0.38-0.43%); the capture analysis found
  T-OR-206/207, and 71 pulled recordings were purged from the unit.
- **2026-12-12, v2.0.0 released and installed:** tag v2.0.0 (PR #78) with the tested daemon
  `cd53cb97...` after the uninstall/restore rehearsal and a 3 h soak; installed from the release
  asset at 12:28 EST.

- **2026-12-12, v1.10.0 released and installed:** tag v1.10.0 (PR #79) with the tested daemon
  `23708040...`; known issues T-OR-200 and T-OR-201 found in the release checks.

- **2026-12-08, re-soak planned:** the T-OR-104 audit found the daemon's lockfile advisories
  (T-OR-197), so the v1.10.0 release build became `main` + T-OR-196 + T-OR-197 (patches 0001-0049)
  with a new 72 h soak; the `06c7833b...` soak was superseded and kept as a baseline.

- **2026-12-08, v1.10.0 release PR merged** (#70, 6cd512b: host-side review leftovers T-OR-195,
  draft releases with a daemon fingerprint check); the build `06c7833b...` installed and in its
  72 h soak, resumed after a host reboot.

- **2026-12-07, v1.10.0 merged to `main`** as d104378 (PR #66, carrying the review-backlog PR #67,
  T-OR-193); the merged build (daemon `06c7833b...`) installed with the device's own config from
  a verified backup, `orx check` healthy, `:24`/`:8081` closed; the 72 h soak started 08:29 EST.
- **2026-12-07, v1.10.0 in review**: development build with patches 0001-0039 installed, `orx check`
  healthy; the review-backlog PR #67 (T-OR-193) merged into #66 (976e6cd). Remaining then: merge
  #66, install the merged build, re-run the 72 h soak.
- **2026-12-06, v1.10.0 in progress** on `feat/v1.10.0-ui-screens`: development build installed on
  the unit (patches 0001-0039, `orx check` healthy; stock-UI takeover T-OR-186, patch 0039, verified
  on hardware). Three new display modes, glyph rain / live status / three-page technical status
  that the device button pages (T-OR-176..178, patches 0035-0036); a press on a dark screen only
  wakes it (T-OR-184); web UI Auto / Light / Dark theme (T-OR-185, patch 0037); `/api/gps` no
  longer polled while GPS is off (T-OR-182, patch 0038); seven detectors on by default in the
  shipped config, chosen from a re-analysis of all 25 recordings with every detector on
  (T-OR-180); upstream still v0.13.0 (T-OR-100/101 no-op). T-OR-179 is done (single boot-hook
  warning, CLI flag tests, `.bak` cleanup doc). Button, wake and takeover behaviour confirmed on
  the unit (Live Status levels; the Menu handover on the image levels 2-4 was still to check).
- **2026-12-06, v1.9.0 released + installed** (tag v1.9.0, PR #65; on-device daemon SHA
  `3d189359...` = released asset, `misc-daemon` `dc8a6e99...` = boot-verified hook, device config
  preserved, `orx check` healthy) -- firmware-level tier, first pass: `orx install` derives
  `misc-daemon` from the stock script plus a minimal boot hook, byte-identical on this firmware and
  boot-verified on hardware (T-OR-095); read-only RE shows aboot enforces boot-image signatures
  regardless of the fuse (T-OR-094), stock recovery cannot repair rootfs so the T-OR-170 drill was
  not run (closed negative), `diagchar` has one global logging mode (T-OR-099); OTA block
  persistence and reversal documented, goahead local-upload gap minted as T-OR-175 (T-OR-096);
  service inventory measured, disables deferred to T-OR-151 (T-OR-097). Display fix: full-screen
  `ui_level` modes no longer cover the stock button menu (20 s yield after a button press,
  proximity sensor excluded; T-OR-172, patch 0034, verified on hardware). Series now 0001-0034. A
  crash into Qualcomm crash-dump mode on the first boot after install was traced via RAM dump to a
  stock modem-firmware exception before the daemon starts (unrelated; recovery documented). The
  entry also recorded an install on 2026-12-06 with daemon SHA `4d6efedf...` (`orx check`
  healthy), a different SHA from the released-asset install above.
- **2026-12-06, v1.8.0 released** -- host data pipeline (read/catalog/verify side): `pull-logs`
  now writes `archive-index.json` (T-OR-089); `orx reanalyze` re-scores with the patched
  `rayhunter-check`, atomically all-or-nothing (T-OR-090); `scripts/scat-crosscheck.sh` regression
  harness (T-OR-093). Host tool only; no device/daemon change. Series still 0001-0033.
  **Identifier scrubbing / share bundles (T-OR-091/092) were deferred out of v1.8.0**: a
  byte-matching scrubber cannot guarantee removing IMSI/IMEI/TMSI (NAS/RRC pack them at arbitrary
  bit offsets; a 7-round review surfaced genuine leaks), so the privacy-critical public-sharing
  tool is split into a dedicated follow-up aligned with the NAS/RRC decoder (T-OR-145, v2.4.0).
- **2026-12-06, v1.7.0 released + installed** -- API authentication: optional HTTP Basic Auth for
  the Rayhunter API and web UI via a new `[api_auth]` config section (T-OR-081, patch 0033,
  `[UPSTREAM]`); off by default (serde-default, startup warning when unset), enforced by an axum
  middleware on all API + UI routes when a non-empty password is set; constant-time byte
  comparison (length not hidden), password redacted from `GET /api/config` and from `Debug`, an
  `Origin`-based CSRF check rejecting cross-origin writes, and `[api_auth]` is config-file-only
  (never settable via `POST /api/config`, so an unauthenticated client cannot enable auth or
  change the credential); `orx` sends it from `ORX_API_PASSWORD_FILE`/`ORX_API_PASSWORD` (never
  argv). Series now 0001-0033. Bearer-token alternative deferred to T-OR-125; signed artifacts
  (T-OR-085) still carried forward. Host pipeline shifted to v1.8.0. Installed and verified on the
  device 2026-12-06 (on-device daemon SHA `6d89ba60...` = released asset; config active-settings
  preserved, `[api_auth]` left unset; `:24`/`:8081` closed, `orx check` healthy). All 12
  recordings re-analyzed on v1.7.0
  ([ref-docs/orbic-capture-analysis-2026-12-06.md](ref-docs/orbic-capture-analysis-2026-12-06.md)):
  181,599 msgs, 0 warnings / 0 skipped; four distinct EMM reject causes, none identity-forcing.
- **2026-11-28, v1.6.0 released + installed** -- security hardening: `orx harden` assesses the
  stock-firmware exposure an install can leave behind (setuid `/bin/rootshell`, stale `:8081`,
  carrier OTA state), failing closed; its `--apply` remediates only the setuid bit (the listeners
  are transient and the OTA block is T-OR-018's) and is gated on a verified backup
  (T-OR-083/086); `orx doctor` OTA advisory;
  [docs/STOCK-HARDENING.md](docs/STOCK-HARDENING.md) (T-OR-084) and a NAND-RE-grounded
  [docs/SECURITY-MODEL.md](docs/SECURITY-MODEL.md) pre-release threat-model review (T-OR-088);
  analyzer confirm-and-ignore for LTE MAC frames so they stop counting as unsupported skips
  (T-OR-124, patch 0032). Series now 0001-0032. T-OR-081 (HTTP API auth) and T-OR-085 (signed
  artifacts) carried forward. Installed and verified on the device 2026-11-28 (on-device daemon
  SHA `feab2b84...` = released asset; config preserved; the read-only `orx harden` assessment run
  on real hardware).
- **2026-11-28, v1.5.0** -- UI/UX + operational visibility: `orx status` live snapshot (T-OR-079,
  host-side, no daemon patch); on-device framebuffer geometry probed from sysfs, cached, and
  bounds-checked instead of a hardcoded 128x128 (T-OR-080, patch 0030); charge-only-boot display
  suppression that keeps detector warnings visible (T-OR-076, patch 0031, charge reasons
  `USB`/`Reset_POFF_CHG` verified from the stock boot scripts on-device). Two v1.6.0 security items
  landed early and ship here: configurable HTTP `bind_address` (T-OR-082, patch 0028) and
  `config.toml` secrets-at-rest `0600` (T-OR-087, patch 0029). Series now 0001-0031. v1.4.0
  earlier shipped performance profiling + daemon supervision.
- **2026-11-28, v1.2.0 / v1.2.1 calibration context**: v1.2.1 real-capture calibration pass over
  ~1.05 M real messages pulled from the device: ServingCellTiming 0xB114 parser fix (T-OR-120,
  recovered 224/238 skips), first non-synthetic golden vector -- NAS Attach Reject cause #8
  (T-OR-121), and a SIB8/CDMA2000 false-positive fix in rat_downgrade (T-OR-122, demoted
  Low->Informational after 1096 FPs on Verizon). v1.2.0 shipped the detector suite -- sinks +
  hardening + harness + NAS-Reject + auth-failure + null-integrity + identity-disclosure +
  inter-RAT-downgrade + IMSI-paging + RRC-null-integrity + ML1-measurement-plumbing +
  cell-identity-consistency + identity-exposure summary; patches 0001-0023; T-OR-110
  mobile-identity parsing landed (patch 0012, pycrate-rs fork pin); host tooling adds
  rayhunter-check --config (T-OR-113, patch 0010) + RRC golden-vector harness (T-OR-112, patch
  0011). Real-capture baseline (all detectors on, ~1.05 M msgs, SIM inactive): after the SIB8 fix,
  20 Low warnings -- all expected inactive-SIM artifacts (14 IMSI-in-first-attach, 6
  no-NAS-in-5-min); no spurious IMSI-catcher signal. The built-in Verizon SIM is not activated, so
  this is broadcast + rejected-attach traffic only (attach refused with EMM cause #8 in the newer
  captures; no Auth/SMC/Identity NAS ever), so the detectors are validated on the false-positive
  side only; true-positive calibration still needs an active SIM (T-OR-061).

## Executive summary

Phases 0-6 are released, and Phase 7 is under way: v1.7.0 (API auth), v1.8.0 (host data
pipeline) and v1.9.0 (firmware-level tier, first pass) are released, and v1.10.0 (display modes,
web theme, detector defaults, stock-UI takeover, review backlog) is merged to `main` with its
build installed on the unit and the 72 h soak running. Our reproducible build has run on the real `ORB400L_V1.2.0_BVZRT`
since v1.0.0 (2026-11-23), behind a verified device backup with an encrypted off-repo copy and a
reversible OTA block. The detectors are validated on the false-positive side only: the built-in
SIM is inactive, so true-positive calibration waits for an active SIM or the Phase 13 lab
(T-OR-061, T-OR-157). Firmware writes beyond the shipped boot hook stay spare-only until the EDL
write-restore proof (T-OR-147). Phases 8-14 (v2.1.0-v3.0.0) are planned in
[ROADMAP.md](ROADMAP.md).

## Phase matrix

| Phase | Release(s) | Theme | Status | Plan |
|---|---|---|---|---|
| 0 | v0.1.0 | Foundation | **released 2026-11-23** (T-OR-001..T-OR-011 done) | [to-dos/PHASE-0-foundation.md](to-dos/PHASE-0-foundation.md) |
| 1 | v0.2.0 | Device recon + verified backup + OTA block | **released 2026-11-23** (recon, verified backup, off-repo copy, reversible OTA block; empirical 0x11EB deferred -- no active plan) | [to-dos/PHASE-1-recon-backup.md](to-dos/PHASE-1-recon-backup.md) |
| 2 | v0.3.0 | Stock upstream install | installed & validated on-device 2026-11-23 (web UI, recording, reboot-persistent, rayhunter-check); released 2026-11-23 | [to-dos/PHASE-2-stock-install.md](to-dos/PHASE-2-stock-install.md) |
| 3 | v0.4.0 | Reproducible patched build | **released 2026-11-23** (firmware build reproduces upstream to within 384 B; releases now ship it) | [to-dos/PHASE-3-reproducible-build.md](to-dos/PHASE-3-reproducible-build.md) |
| 4 | v0.5.0..v1.0.0 | orx tooling + v1.0.0 baseline | **v1.0.0 released 2026-11-23** (install milestone: our build installed + validated on the unit); core orx ops done (doctor, transport, backup, verify, install, uninstall); the follow-ups `check`/`pull-logs`/`purge`/`rescue` (T-OR-037..T-OR-041) landed in v1.0.x; purge selection policies (T-OR-188, formerly cited as T-OR-040b) and rescue delete (T-OR-189, formerly T-OR-041b) stay open | [to-dos/PHASE-4-orx-tooling.md](to-dos/PHASE-4-orx-tooling.md) |
| 5 | v1.1.0..v1.3.0 | Alerting, analyzers, storage | v1.1.x alerting + v1.2.x detectors/calibration + v1.3.0 storage & retention all RELEASED (patches 0001-0026); remaining Phase-5 items are calibration-gated follow-ups (T-OR-061 active-SIM, detector follow-ups) | [to-dos/PHASE-5-v1.1-v1.3-features.md](to-dos/PHASE-5-v1.1-v1.3-features.md) |
| 6 | v1.4.0..v1.6.0 | Performance, UI/UX, security | v1.4.0 (perf profiling + supervision), v1.5.0 (UI/UX: `orx status`, framebuffer probe, charge-boot display; + early security: bind_address, config 0600), and **v1.6.0 (security hardening: `orx harden`, STOCK-HARDENING.md, threat-model review, LTE-MAC skip fix) released 2026-11-28**; T-OR-081/085 carried forward | [to-dos/PHASE-6-v1.4-v1.6-performance-hardening.md](to-dos/PHASE-6-v1.4-v1.6-performance-hardening.md) |
| 7 | v1.7.0..v2.0.0 | API auth, host pipeline, firmware RE, soak, release | **v1.7.0 released + installed** (API auth, T-OR-081); **v1.8.0 released** (host data pipeline, T-OR-089/090/093; scrub/bundle T-OR-091/092 deferred to T-OR-145); **v1.9.0 released + installed** (firmware RE tier first pass, T-OR-094/095/096/097/099/170, plus the display menu fix T-OR-172); v1.10.0 merged to `main` (PR #66 with #67: display modes, web theme, detector defaults, stock-UI takeover, review backlog; merged to `main`; its release build added T-OR-196/197; **v1.10.0 released + installed** 2026-12-12 after a 72 h soak); **v2.0.0 released + installed** 2026-12-12 (T-OR-104 audit, T-OR-198 `wpa_sta.conf` 0600, T-OR-199, RC rehearsal T-OR-103, release T-OR-105); **Phase 7 closed** | [to-dos/PHASE-7-v1.7-v2.0-pipeline-firmware-release.md](to-dos/PHASE-7-v1.7-v2.0-pipeline-firmware-release.md) |
| 8 | v2.1.0 | Detection depth I: multi-event reports, non-DIAG harness input, reject-cause classification | **in review** (PR #80, `feat/v2.1.0-detection-depth-1`, T-OR-126..129, patches 0051-0054 on v2.0.0) | [to-dos/PHASE-8-v2.1-detection-reject-cause.md](to-dos/PHASE-8-v2.1-detection-reject-cause.md) |
| 9 | v2.2.0 | Detection depth II: signal, cell identity, measurement | **v2.2.0 (PR #83): Sprint 9.1 done, T-OR-133 and T-OR-209 done, first steps of T-OR-132/134/136/137/171** (T-OR-130/131: ML1 serving/neighbour measurements, LTE MAC pcap export, patches 0059-0061; detectors 0062-0067; version label 0068); T-OR-137 gated on T-OR-148; Sprints 9.2/9.3 open | [to-dos/PHASE-9-v2.2-detection-signal-cell-identity.md](to-dos/PHASE-9-v2.2-detection-signal-cell-identity.md) |
| 10-14 | v2.3.0..v3.0.0 | Advanced detection, host platform, firmware tier, lab+ML, fleet/UX | **planned** (research-backed arc; T-OR-126..169 plus T-OR-171 in Phase 9; T-OR-170, minted with them, belongs to Phase 7): reject-cause/Marlin detection, signal/cell-identity, host data platform, firmware tier (the v2.5.0 high-risk tier is gated on the T-OR-147 write-restore proof on a spare unit and carries only the net-new scope beyond the v1.9.0 low/medium firmware rather than re-doing it), shielded lab + true-positive calibration + ML, fleet + power-user UX, v3.0.0 | [to-dos/](to-dos/) PHASE-8..14 |

## Capability matrix

| Capability | Status | Ticket | Notes |
|---|---|---|---|
| Upstream pinned as submodule | present | T-OR-001 | v0.13.0 |
| Patch series pipeline | present; 39 patches on `main` (see Metrics snapshot) | T-OR-004 | `scripts/apply-patches.sh` |
| armv7 daemon build | present, built locally and in CI | T-OR-004 | `scripts/build.sh devel` produced `dist/` |
| `orx doctor` | present | T-OR-003, T-OR-106 | USB f626/f601/9008 with the serial read from the `_SN:` product suffix, TCP :80 and :8080; f622 not classified |
| CI workflows | green on `main` | T-OR-002, T-OR-010 | ci, docs, security, upstream-watch, release (has published every tag since v0.1.0) |
| Specification docs | present | T-OR-007 | `docs/` |
| Device profile | host-side and on-device facts measured (partitions, UBI, mounts, tools, processes, sockets) | T-OR-012, T-OR-013, T-OR-014 | [docs/DEVICE-PROFILE.md](docs/DEVICE-PROFILE.md) |
| Verified device backup | on-device `tar` archives of every writable fs captured and verified (`backups/2026-11-23-V1.2.0/fs/`, two-pass + tar-exit-status + readable); encrypted off-repo copy on the DS-1621+ (GPG to the owner's key) | T-OR-015..T-OR-017 done | gates every device write |
| OTA block | applied & reboot-persistent (oma_dm/dmclient/mdm-daemon disabled) | T-OR-018 | reversible; undo manifest in backups/ |
| Rayhunter on device | **our reproducible build installed & validated** (reboot-persistent, capturing; device-side SHA-256 verified at install) | T-OR-022, T-OR-036 | replaced upstream v0.13.0 on 2026-11-23 |
| `orx` ops: doctor/backup/verify/install/uninstall/pull-logs/check/purge/rescue/alert/harden/status/reanalyze | present (zero-dep; device writes are gated: install/uninstall/harden `--apply` on a verified backup, purge on a verified pull or `--force`, alert set on a config snapshot; the rest are read-only; `reanalyze` works on a pulled directory, never the device) | T-OR-032 (partial, see ROADMAP), T-OR-033..T-OR-036, T-OR-037 (check), T-OR-038 (pull-logs), T-OR-039, T-OR-040 (purge), T-OR-041 (rescue), T-OR-187 (alert status/test, first minted as a duplicate T-OR-044), T-OR-107 (alert set), T-OR-083/086 (harden), T-OR-079 (status), T-OR-089/090 (archive index, reanalyze) | rescue is read-only (destructive `--apply` = T-OR-189); purge policies (T-OR-188) remain; test counts: see Metrics snapshot |
| New analyzers | harness (0006, T-OR-051) + 4 NAS detectors landed: NAS Reject identity-forcing (0007, T-OR-052), auth failure/reject (0008, T-OR-053), null integrity EIA0 (0009, T-OR-055), permanent-identity disclosure (0013, T-OR-054); + 3 RRC detectors: inter-RAT downgrade (0014, T-OR-057), IMSI paging (0015, T-OR-056), RRC null integrity (0016, T-OR-111a); + ML1 measurement plumbing (0018, T-OR-058) + cell-identity consistency (0019, T-OR-059, SIB1 ECGI<->TAC; ECGI<->PCI deferred to T-OR-118) + identity-exposure summary (0020, T-OR-060). **Off-device v1.2.0 tranche complete.** Remaining follow-ups: T-OR-117/118 (realized in v2.2.0 as T-OR-135/132) | T-OR-051..T-OR-064 | off in the daemon's code defaults pending calibration (T-OR-061/157); seven of them (all but identity disclosure, which stays off) on in the project's Orbic template since v1.10.0 (T-OR-180), see [docs/ANALYZERS.md](docs/ANALYZERS.md) |

## Metrics snapshot

| Metric | Value | Source |
|---|---|---|
| Commits | see `git rev-list --count main` (a count here drifts with every merge) | `git log` |
| Tickets | 201 minted on `main` and in PR #78 (T-OR-201 = unexplained device reboots during the v1.10.0 checks, open; T-OR-200 = screen stuck white after a daemon restart while dark, `stock_ui_takeover`, a v1.10.0 known issue; T-OR-199 = patch-series order, `[UPSTREAM]`-only apply and build check, v2.0.0, done; T-OR-198 = `wpa_sta.conf` 0600 from creation, v2.0.0, done as patch 0050; T-OR-198 = `wpa_sta.conf` 0600 from creation, v2.0.0; T-OR-197 = daemon dependency advisories + CI daemon audit, with the DIAG-parser bounds, v1.10.0 re-soak build; T-OR-196 = the daemon / web-UI / reviewer-template items split from T-OR-195, moved into the v1.10.0 re-soak build; T-OR-195 = the non-blocking review leftovers of PRs #66, #67 and #69, host part done in the v1.10.0 release PR; T-OR-194 = EDL UBI-rootfs recovery drill on a spare, after T-OR-147, Phase 12 / v2.5.0; T-OR-193 is the review-backlog remediation itself; T-OR-187..192 minted 2026-12-07 from the PR #1-#65 review audit: 187 re-mints the duplicate T-OR-044 used for `orx alert status`/`test` (done v1.1.0), 188 purge policies + pull-dir follow-ups (was cited as "T-OR-040b"), 189 `orx rescue --apply` (was "T-OR-041b"), 190 `orx check` deferred :24 checks, 191 T-OR-054/110 deferred tests (done, patches 0012/0013), 192 collect `rayhunter.log` in `orx pull-logs`; T-OR-176..186 minted in v1.10.0: display modes 176-178, review deferrals 179, detector defaults 180, technical-screen radio fields 181, GPS poll 182, shutdown NoCurrentEntry 183, wake press 184, web theme 185, stock-UI takeover 186; T-OR-126..169 added 2026-12-06 for the planned v2.1.0->v3.0.0 arc, Phases 8-14; T-OR-170 = v1.9.0 offline rootfs/init recovery proof, closed negative; T-OR-171 = v2.2.0 pre/post-security reject gating deferred from T-OR-128; T-OR-172..175 minted in v1.9.0: display menu fix (done), install config preservation, uninstall helper removal, goahead upload path); v1.10.0 done: T-OR-102, T-OR-176..T-OR-186, T-OR-193, T-OR-195, T-OR-196 (template items pending), T-OR-197; v1.9.0 done: T-OR-094, T-OR-095, T-OR-096, T-OR-099, T-OR-170, T-OR-172 (T-OR-097 inventory done, disables deferred); done: T-OR-001..T-OR-022, T-OR-030, T-OR-032..T-OR-041, T-OR-187, T-OR-045, T-OR-046, T-OR-047, T-OR-049, T-OR-051, T-OR-052, T-OR-053, T-OR-055, T-OR-081, T-OR-106, T-OR-107, T-OR-110, T-OR-112, T-OR-113, T-OR-114, T-OR-054, T-OR-057, T-OR-056, T-OR-111a, T-OR-058, T-OR-059, T-OR-060, T-OR-089, T-OR-090, T-OR-093 (v1.8.0 host data pipeline: archive index, reanalyze, SCAT cross-check; T-OR-091/092 scrub/bundle deferred to the T-OR-145 decoder follow-up), T-OR-120, T-OR-121, T-OR-122 (v1.2.1 real-capture calibration: 0xB114 fix 120 + NAS cause-8 vector 121 + SIB8 FP fix 122; T-OR-123 end-to-end DIAG-frame NAS vector open; v1.2.0 sinks 045/046/047/049 + analyzer harness 051 + detectors 052/053/054/055/056/057/111a + ML1 plumbing 058 + cell-consistency 059 + identity-exposure summary 060 + check --config 113 + RRC harness 112 + mobile-identity parsing 110 done at patch level, on-device validation/calibration pending; 0x11EB-empirical part of T-OR-019, MQTT T-OR-048, queue T-OR-050, analyzers T-OR-061..064, T-OR-052 precision follow-ups T-OR-108, T-OR-053 stateful follow-up T-OR-109, T-OR-055 RRC/emergency follow-up T-OR-111, T-OR-057 dedicated-priority/sunset-policy follow-up T-OR-115, T-OR-056 self-IMSI compare T-OR-116, T-OR-058 RACH-TA/RSRP-outlier follow-up T-OR-117, T-OR-059 connected-mode/GPS/MCC follow-ups T-OR-118, T-OR-060 per-connection-rate follow-up T-OR-119, rescue delete T-OR-189, purge policies T-OR-188 open) | [ROADMAP.md](ROADMAP.md) |
| Patches in series | 50 for v2.0.0 (0050 `wpa_sta.conf` owner-only from creation, T-OR-198; the 46 `[UPSTREAM]` patches apply and build without the 4 `[LOCAL]` ones, T-OR-199); 49 in the v1.10.0 release (T-OR-196 and T-OR-197): 0040-0047 daemon / web-UI review follow-ups -- config read through the tightened descriptor, `ntfy_url` normalised, retention by index that never deletes a namesake's shared files, bind-retry warning rate limit, old-WebKit theme fallback, status-screen layout fixes, supervisor start/stop, stock-UI takeover hardening; 0048 DIAG-parser allocation bounds; 0049 daemon `Cargo.lock` refresh past its RustSec advisories; before that 39 (0035 status screens + glyph rain, 0036 button paging / wake press / redraw / 8 s handover, 0037 web theme, 0038 GPS poll fix, 0039 `[LOCAL]` Orbic stock-UI takeover); 34 released in v1.9.0 (`[UPSTREAM]`/`[LOCAL]` series 0001-0034, 0034 = display yields to the device menu (T-OR-172): notification sinks + review hardening + analyzer harness + 12 detectors + host check/harness + mobile-identity parsing + storage retention/log-rotation + daemon supervision + configurable bind address (0028) + config 0600 (0029) + framebuffer geometry probe (0030) + charge-only-boot display (0031) + LTE-MAC confirm-and-ignore (0032) + optional HTTP Basic Auth (0033, T-OR-081)) | `patches/series` |
| Host crates | 1 (`orx-cli`) | `Cargo.toml` workspace members |
| Host unit tests | 285 orx-cli tests (265 lib + 12 bin + 8 CLI integration against the built binary) plus 1 env-gated golden test; 7 Python tool self-tests in CI (incl. `scripts/soak.py` and `scripts/calib-snapshot.py`), the supervisor test (`tests/supervise-respawn.sh`, fails rather than skips in CI) and the vendored reviewer self-test | `cargo test` (local and CI) |
| CI runs | `ci` run 48233116981 green on `main` at `4e3741e` (PR #74 merge; `docs` and `security` incl. `daemon-audit` also green); the `main` ruleset requires 12 checks since 2026-12-09, when `daemon-audit` was added (see docs/CI.md) | GitHub Actions |
| Latest release | v2.1.0 (2026-12-12, detection depth I: multi-event reports T-OR-126 0051, non-DIAG harness input T-OR-127 0052, reject-cause classification T-OR-128 0053, LTE-only doc T-OR-129 0054). Before it v2.0.0 (2026-12-12, security audit T-OR-104, `wpa_sta.conf` 0600 T-OR-198, `[UPSTREAM]`-only check T-OR-199) and v1.10.0 (2026-12-12) | `gh release list` |
| Local devel daemon build | not tracked here: local `dist/` builds change with every build; the installed build's SHA-256 is in the Device firmware row (the 2026-11-22 entry, 16291376 bytes unstripped, `1bad88b8...a091c`, is historical) | `ls -l dist/`, `dist/SHA256SUMS` |
| Device firmware | `ORB400L_V1.2.0_BVZRT`; **now: the v2.1.0 release candidate** (patches 0001-0054 from `main` 63ef5fc, daemon SHA `b30c670f...`, installed 2026-12-12 16:36 EST; 3 h soak PASS, see the header); before it the v2.0.0 release asset (`cd53cb97...`, installed 12:28 EST) | [docs/DEVICE-PROFILE.md](docs/DEVICE-PROFILE.md) |
| Device backup | latest: `backups/2026-12-12-pre-v2.1.0-rc-install/` (verified before the v2.1.0 RC install: `/`, `/data`, `/usrdata`, `/cache` all `ok`; `MANIFEST.txt` sha256 `5b48c6c9ff7393b6dc354004a44aebfc839f2408867d5649b7c2a8479bd13faf`); recordings: all 72 pulled to `backups/2026-12-12-purge-pull/` (verified `PULL-MANIFEST.txt`) before the 71 completed ones were purged; before it `backups/2026-12-12-pre-v2.0.0-rc-install/` (verified on the stock state left by the uninstall rehearsal: `/`, `/data`, `/usrdata`, `/cache` all `ok`; `MANIFEST.txt` sha256 `dfbedee87a937da62e15e1134559add6b578b9116ad041d893a01931f4e48709`); before it `backups/2026-12-12-pre-v1.10.0-release-install/` (verified) and `backups/2026-12-09-pre-v1.10.0-resoak/` (verified before the re-soak install: `/`, `/data`, `/usrdata`, `/cache` all `ok`; `MANIFEST.txt` sha256 `118847c3957c6abdaf0321a58e93676314c850506b34ad6e417c4c884b572a64`); before it `backups/2026-12-07-pre-v1.10.0-install/` (verified before the v1.10.0 install: `/`, `/data`, `/usrdata`, `/cache` all `ok`; `MANIFEST.txt` sha256 `60ed728bc4965ee926bd5058c18230ce44807d0b0bb741276994df629a80fa04`; no off-repo copy, by the owner's decision of 2026-12-07); the rollback to stock stays the original verified `backups/2026-11-23-V1.2.0/fs/` with its encrypted off-repo copy | `backups/` |
| Performance baseline | measured on the unit from v1.4.0 (T-OR-069) onward, plus the v1.10.0 display CPU figures; runs, conditions and open cells are in the table there | [docs/PERFORMANCE.md](docs/PERFORMANCE.md) |

## Timeline

| Date | Event |
|---|---|
| 2026-09-16 | Upstream Rayhunter v0.13.0 released (pinned) |
| 2026-11-22 | Research corpus retrieved (`ref-docs/`), scaffold, `orx doctor`, CI definitions, first local devel build; GitHub repository created |
| 2026-11-22 | Specification docs, ROADMAP, PROJECT-STATUS and `to-dos/` written (Sprint 0.2) |
| 2026-11-22 | First commit and push (`12a7679`); CI fix for script modes and workflow input hardening (`b982d00`); all CI green; branch protection on `main` |
| 2026-11-23 | Releases v0.1.0 through v0.8.0; our reproducible build installed on the unit via `orx install` and v1.0.0 cut (documented, reproducible, reversible install validated on ORB400L_V1.2.0_BVZRT) |

## Known issues and risks

| Risk | Impact | Mitigation |
|---|---|---|
| Offline unbrick is proven for `boot` only (T-OR-239, 2026-12-22): the streaming writer (4-bit BCH) bricked the primary's `boot`, and **QFirehose + the firehose programmer** (8-bit) recovered it | restoring any other partition is untested; `modem` and `system` appear to have bad blocks, so their logical images must not be written whole; the streaming writer bricks boot-class partitions | `scripts/edl-restore.sh` needs a verified full backup and writes only `boot` or `SCRUB`; raw captures are experimental and not restorable yet (T-OR-240); [docs/EDL-NAND-RECOVERY.md](docs/EDL-NAND-RECOVERY.md) |
| No public report of the current network installer on V1.2.0 | install may fail; fallback `orbic-usb` has bricked units | Phase 2 rehearsal with restore; USB only with warnings |
| A root shell is needed to take the backup | the first device action precedes the backup | use the least invasive network shell; check what it persists (T-OR-013) |
| Verizon OTA (newer builds up to V1.3.2) with an active SIM | may remove the install or close the root path; not reversible | OTA block before the SIM goes in (T-OR-018) |
| Rayhunter API on `0.0.0.0:8080` (unauthenticated by default) | any LAN client can read captures and change config unless `[api_auth]` is set | **v1.7.0: optional HTTP Basic Auth (`[api_auth]`, T-OR-081)**; also strong Wi-Fi key, client mode off, `bind_address` (T-OR-082); plaintext HTTP so the Wi-Fi key stays primary |
| 0x11EB may record hotspot users' IP traffic | privacy and wiretap exposure | verify on device (T-OR-019), drop in our build if so (T-OR-029) |
| `/data` full wedges daemon and hotspot (#1192) | loss of access | raised free-space thresholds; retention (T-OR-040, T-OR-065) |
| Upstream replaces the stock `misc-daemon` wholesale | stock boot steps on V1.2.0 could be lost | diff before install (T-OR-021); minimal hook later (T-OR-095) |
| Rayhunter misses NAS-Reject IMSI catching (Devilray) | false sense of safety | T-OR-052 |
| `release.yml` has never run | the first tag may fail to publish | dry-run with `workflow_dispatch` on a test tag before T-OR-011 |

## Prioritized remaining work

1. v2.4.0 (Phase 11, host data platform), and the open parts of T-OR-132/134/136/137/171
   (Phase 9) and of T-OR-138/140 (Phase 10); follow-ups T-OR-213.
2. Follow-ups T-OR-210 (dash stop race) and T-OR-211 (re-date review follow-ups). T-OR-200 and
   T-OR-201 stay open until someone is at the device; the 2026-12-12 tests did not reproduce a
   reboot (see `to-dos/PHASE-8-v2.1-detection-reject-cause.md`).
3. Leftover Phase 7 items (see [ROADMAP.md](ROADMAP.md)), including install config
   preservation (T-OR-173).
4. Active-SIM work as soon as a SIM is activated: T-OR-019 (0x11EB), T-OR-061 (true-positive
   calibration), T-OR-150 (OTA suppression under an active SIM).
5. T-OR-240: prove a raw-OOB restore on `SCRUB` (raw write, then an 8-bit ECC read through the
   firehose programmer) before any raw write to another partition. T-OR-147 Step 3 closed on 2026-12-22 (`boot` recovered via
   QFirehose, T-OR-239).

## Next steps

Current next steps are the header and the list above. The
block below is the 2026-11-28 snapshot taken at v1.2.1, kept for its calibration record; its
"Next" paragraph was carried out in v1.3.0-v1.4.0 (see [CHANGELOG.md](CHANGELOG.md)).

### Snapshot 2026-11-28 (v1.2.1)

**v1.2.1 RELEASED and installed (2026-11-28).** The full detector suite (patches 0006-0020) plus
the real-capture calibration pass (patches 0021-0023) are on `main`, released on GitHub, and the
stripped release daemon is running on the device. State:

- DONE (v1.2.0): analyzer harness + 11 detectors + identity-exposure summary, patches 0006-0020,
  shipped OFF by default (still off in the daemon's code defaults; since v1.10.0 the Orbic
  template turns seven on, T-OR-180); host tooling `rayhunter-check --config` (T-OR-113) + RRC golden-vector
  harness (T-OR-112) + pycrate-rs mobile-identity parsing (T-OR-110).
- DONE (v1.2.1): real-capture calibration over ~1.05 M real messages pulled from the device ->
  ServingCellTiming 0xB114 parser fix (T-OR-120, recovered 224/238 skips), first non-synthetic
  golden vector (T-OR-121, NAS Attach Reject cause #8), and the SIB8/CDMA2000 false-positive fix
  (T-OR-122, Low->Informational after 1096 FPs on Verizon). Draft upstream report for 0xB114 in
  `docs/upstream-reports/0001-*` (filing is the maintainer's call).
- REAL-CAPTURE BASELINE (all detectors on, ~1.05 M msgs, SIM inactive): 20 Low warnings after the
  SIB8 fix -- all expected inactive-SIM artifacts (14 IMSI-in-first-attach via `identity_disclosure`,
  6 no-NAS-in-5-min); no spurious IMSI-catcher signal. Validated on the FALSE-POSITIVE side only.
- T-OR-061 device session LIVE: device runs the v1.2.1 release daemon (patches 0001-0023) with a
  calibration config enabling ALL 16 detectors; prior recordings purged for a fresh capture. The
  built-in Verizon SIM is NOT activated, so every attach is rejected (EMM cause #8) and there is no
  Auth/SMC/Identity NAS -- true-positive calibration still needs an active SIM.

**Next (as of 2026-11-28; done in v1.3.0): "Storage and retention" (Sprint 5.5, T-OR-065..T-OR-068 + T-OR-069).** Recommended
order (data-first): T-OR-068 measure on-device growth -> T-OR-067 configurable DIAG log-code
subscription (trims the ML1 firehose: 0xB114/ML1 was ~96% of logged messages) -> T-OR-065 retention
caps from the measured numbers -> T-OR-066 #1192 disk-full guard root cause + `rayhunter.log`
rotation -> T-OR-069 re-baseline PERFORMANCE.md. Parallel/unblocked: let the live capture accrue the
FP baseline; detector follow-ups T-OR-115/116/117/118/119/123; upstream PRs for the v1.2.1 patches.

## Readiness checklist (v0.1.0)

- [x] Scaffold, license, overlay layout, submodule pinned (T-OR-001)
- [x] CI workflows authored (T-OR-002)
- [x] `orx doctor` implemented with tests (T-OR-003)
- [x] Build and sync scripts (T-OR-004)
- [x] Research corpus (T-OR-005)
- [x] GitHub repository created (T-OR-006)
- [x] Specification docs, ROADMAP, PROJECT-STATUS, to-dos (T-OR-007)
- [x] `markdownlint-cli2 '**/*.md' '.github/**/*.md'` clean on the full tree
- [x] First commit and push (T-OR-008)
- [x] Branch protection on `main` (T-OR-009; classic rule converted to the `main` ruleset, see [docs/CI.md](docs/CI.md))
- [x] First CI run green with every job executing its real gate (T-OR-010)
- [x] CHANGELOG `[Unreleased]` renamed to `[0.1.0]`, tag v0.1.0 (T-OR-011)
