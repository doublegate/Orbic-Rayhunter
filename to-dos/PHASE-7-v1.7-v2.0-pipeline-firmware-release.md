# Phase 7: API auth, host pipeline, firmware level, soak, release (v1.7.0..v2.0.0)

Goal: a host-side data pipeline for captures, the aggressive firmware-level tier (only with a
verified backup and a documented reversal for every write), a rebase onto current upstream with a
72 h soak, and v2.0.0. Tickets T-OR-089..T-OR-105 ([ROADMAP.md](../ROADMAP.md)).

> Note: **v1.7.0 shipped API authentication (T-OR-081)** -- one of the two carried-forward v1.6
> security items -- in Phase 6 (Sprint 6.4), so the version line in this phase shifts up by one:
> host pipeline is **v1.8.0**, firmware **v1.9.0**, upstream-sync **v1.10.0**, release **v2.0.0**.

## Sprint 7.1: Host data pipeline (v1.8.0)

- [x] T-OR-089: incremental `orx pull-logs` with a local `archive-index.json` (per recording: QMDL
      hash + size, report presence, report-format version, analyzer set, alert tally). **Done**
      (`crates/orx-cli/src/archive.rs`; auto-refreshes after `pull-logs`).
- [x] T-OR-090: batch re-analysis with `rayhunter-check` from our patched build -- `orx reanalyze`
      (`crates/orx-cli/src/reanalyze.rs`; one invocation per QMDL to keep per-recording reports, then refresh the
      index). **Done.**
- [ ] T-OR-091: `orx scrub` -- remove IMSI/IMEI/IMEISV/ICCID/TMSI from a capture. **DEFERRED out of
      v1.8.0 to a dedicated follow-up aligned with T-OR-145 (v2.4.0).** A prototype byte-matching
      scrubber went through 7 review rounds of genuine identifier-leak bugs; byte-matching cannot
      *guarantee* sanitization (NAS/RRC pack identifiers at arbitrary bit offsets), so a tool for the
      privacy-critical public-sharing path requires the NAS/RRC decoder (T-OR-145). Not shipped
      best-effort.
- [ ] T-OR-092: `orx bundle` -- sanitized share bundle for EFF submission. **DEFERRED with T-OR-091**
      to the T-OR-145-aligned follow-up (depends on a guaranteed scrubber).
- [x] T-OR-093: SCAT cross-decode regression check -- `scripts/scat-crosscheck.sh` (compares SCAT's
      pcap packet count to our parser's analysis-row count; skips cleanly when SCAT absent). **Done.**

v1.8.0 ships T-OR-089, T-OR-090, T-OR-093 (the read/catalog/verify side); T-OR-091/092 are the
privacy-critical write/share side, deferred to T-OR-145.

Acceptance criteria: scrubber unit tests prove no original identifier survives (search for the
original byte patterns); re-analysis is reproducible (same input, same output).

Verification:

```sh
cargo test -p orx-cli scrub
cargo run -p orx-cli -- scrub <in>.qmdl -o <out>.qmdl --report scrub.txt
grep -c -a '<original-imsi-digits>' <out>.qmdl     # must print 0
```

### Research (REA/Ghidra/web)

- SCAT (`parsers/qualcomm/diagcmd.py`, `diagltelogparser.py`) and MobileInsight decoders as
  references; behavior with gzip QMDL input (unverified,
  [ref-docs/qualcomm-diag-qmdl.md](../ref-docs/qualcomm-diag-qmdl.md) section 7).
- Upstream `doc/faq.md` (what EFF wants in a submission).

## Sprint 7.2: Boot chain and init (v1.9.0, part 1)

> **Write-restore gate.** v1.9.0 is the first release that writes device firmware. **Any**
> **raw-partition/boot/kernel** write **anywhere -- primary or spare** -- is gated on the EDL
> write-restore proof (T-OR-147, see [PHASE-12](PHASE-12-v2.5-firmware-tier.md) and
> [docs/FIRMWARE-MODIFICATION.md](../docs/FIRMWARE-MODIFICATION.md)). The **only** exception is
> T-OR-147's own controlled rehearsal (which IS the proof -- no circular dependency); every other such
> write, including on a spare, waits for the proof.
> **NV/EFS2 writes are out of scope entirely** (not merely deferred): boot/raw recovery does not
> establish NV restore. Until the proof lands, v1.9.0 performs only reversible, backup-gated
> **file/config-level** writes (the `misc-daemon` hook, the `.orx-disabled` OTA block, service toggles)
> and defers raw-partition/boot/kernel writes to v2.5.0. Every write has a verified backup + tested
> reversal. **These rootfs/init writes are also spare-unit-first** (rehearse on a spare, confirm boot +
> `:24`/ADB) because a bad init edit can break boot, and **there is no proven offline rootfs/init
> unbrick path yet** (on-device cannot rewrite a mounted rootfs; EDL UBI-rootfs restore and stock
> recovery are unproven -- see [docs/FIRMWARE-MODIFICATION.md](../docs/FIRMWARE-MODIFICATION.md)); a
> rootfs/init write **to the primary** waits on **T-OR-170** (the offline rootfs/init recovery proof,
> also in v1.9.0), which is the ticket that establishes that path -- so this is a deferral with a
> concrete unblocking ticket, not a deadlock.

- [x] T-OR-094: read-only RE of `aboot`, `boot` and kernel command line from the backup images;
      document signing (test key) and boot order
- [x] T-OR-095: `[LOCAL]` replace the whole-file `misc-daemon` overwrite with a minimal hook that
      preserves the stock script (design from the Phase 2 diff); reversal documented
- [x] T-OR-099: `diagchar` driver RE: ioctl conventions, peripheral masks, interaction with other
      DIAG clients on this kernel

Acceptance criteria: findings in `re/notes/` with hashes and confidence; the new hook survives a
reboot and the uninstall restores the stock file byte for byte.

Verification:

```sh
sha256sum backups/<date>-V1.2.0/mtd*-aboot.img backups/<date>-V1.2.0/mtd*-boot.img
# device shell after install with the new hook: the boot-verified HOOKED value
sha256sum /etc/init.d/misc-daemon     # dc8a6e99... (= insert_hook(stock) on ORB400L_V1.2.0_BVZRT)
# after orx uninstall: back to the stock value
sha256sum /etc/init.d/misc-daemon     # 8f9bb4ce... (the stock backup value)
```

### Research (REA/Ghidra/web)

- REA `extract_firmware`, `inspect_firmware_regions`, `binary_overview` on `aboot` (Little Kernel)
  and `boot` (kernel 3.18 image, ramdisk); Ghidra on LK for fastboot commands and boot-mode
  selection.
- Kernel `drivers/char/diag/` behavior: Android MSM kernel `diagchar.h` and, if extractable, the
  kernel image symbols; QCSuper "The Diag protocol" document.
- mjg59 posts on aboot and test-key signing ([ref-docs/orbic-firmware-v1.2.0.md](../ref-docs/orbic-firmware-v1.2.0.md)
  section 7).

## Sprint 7.3: OTA suppression, services, recovery research (v1.9.0, part 2)

- [x] T-OR-096: permanent OTA suppression from the T-OR-018 findings, with exact reversal
      (**done v1.9.0**: persistence verified, reversal documented; local-upload gap -> T-OR-175)
- [~] T-OR-097 (**inventory done v1.9.0, disables deferred to T-OR-151**; see docs/PERFORMANCE.md):
      disable stock services not needed for the hotspot or Rayhunter, one at a time,
      each with a before/after RAM, CPU and battery measurement and a reversal
- [x] T-OR-098 (**done 2026-11-28**, read-only full NAND dump; see docs/NAND-BACKUP.md): EDL/firehose research: identify a loader candidate for HWID `000480e1`, prove it
      read-only (enumerate, read a partition, compare with the backup) before any write is
      considered; hardware test point documented with photos of our unit
- [x] T-OR-170 (**closed v1.9.0, negative: no stock path exists**; drill not run per the
      prerequisite clause; see ref-docs/orbic-t-or-170-recovery-drill-assessment-2026-12-06.md):
      **establish & test an offline rootfs/init recovery path on a spare, via stock
      `recovery`/`recoveryfs` only** -- **no EDL/NAND write in v1.9.0** (consistent with this sprint's
      "no NAND write over EDL" rule). **Prerequisite -- prove a restore mechanism EXISTS before
      breaking anything:** first a **read-only offline RE of the T-OR-098 `recovery`/`recoveryfs` dump**
      (already captured) to establish that stock recovery actually has a `ubi0:rootfs` restore path (not
      just a `usrdata` wipe). Only if that inspection shows a plausible rootfs-restore mechanism does
      the destructive drill proceed. **Pass criteria (induced-failure drill, like T-OR-147):** verified
      spare-backup first (`orx backup` + a read-only EDL dump); then **deliberately break the spare's
      rootfs/init** (e.g. corrupt `/etc/init.d` so it will not boot); confirm the device no longer
      boots; then invoke stock recovery and confirm it **restores `ubi0:rootfs`/`system` and the device
      cold-boots**. Verify restoration at the **logical content level, not a raw-partition SHA** -- a
      UBI volume is re-laid-out on write (erase counters, wear-leveling, bad-block remap), so the raw
      partition is NOT byte-identical to the backup even on a correct restore; compare the **extracted
      volume contents** (`ubireader`) / per-file hashes of the key rootfs + `/etc/init.d` files against
      the backup. **The spare starts from a clean STOCK backup**, so a successful stock restore brings
      back the stock `/etc/init.d` (Rayhunter is NOT running) -- the functional check is therefore
      **stock boot + USB/ADB/hotspot up, NOT Rayhunter recording** (re-installing Rayhunter and
      confirming recording is a separate step after recovery). **Undo path:** the drill runs **only on
      an expendable spare** -- if recovery fails, that spare may be lost (acceptable; 3 spares exist),
      and the read-only recovery-RE prerequisite above is what keeps the loss-probability low. The
      primary is never exposed to this drill. A restore that boots
      but whose **extracted volume contents / per-file hashes** do not match the backup, or that only
      partially restores, is a FAIL (the check is logical-content, never a raw-partition SHA -- see
      above). **Caveat:** a stock
      *factory reset* typically wipes only `usrdata` and does NOT rewrite `ubi0:rootfs`, so it will NOT
      fix a broken `/etc/init.d` -- a factory-reset-only "recovery" does not pass this gate.
      **This satisfies the Medium-tier recovery gate**: only on a genuine pass do the `misc-daemon`
      hook / OTA suppression / service-disable writes (T-OR-095/096/097) become eligible for the
      primary; until then they stay spare-only. If stock recovery does NOT pass, the **EDL
      UBI-rootfs-write fallback is deferred to v2.5.0 behind T-OR-147** (spare-backup + a UBI-aware
      `ubinize` image, never a raw write). Receive-only; no primary write during this research.

Acceptance criteria: OTA client absent after reboot with the active SIM for an extended period;
each disabled service has a measured benefit or is reverted; no NAND write over EDL in this
sprint.

Verification:

```sh
# device shell
ps w; ls -l /etc/rc*.d
# host, in EDL only, read-only
lsusb -d 05c6:9008
```

### Research (REA/Ghidra/web)

- Ghidra on the FOTA client and its init script (from T-OR-020) for the cleanest disable point.
- bkerler/edl and Loaders (`prog_nand_firehose_9x07.mbn`), Biktorgj/quectel_eg25_recovery
  (`NPRG9x07.mbn`, `ENPRG9x07.mbn`), qualcomm/qdlrs; Rayhunter discussion #993 (Moxee attempts)
  ([ref-docs/orbic-rc400l-hardware.md](../ref-docs/orbic-rc400l-hardware.md) section 4).
- XDA "Resetting Verizon Orbic Speed RC400L" thread (test point, Sahara IDs).

## Sprint 7.4: Upstream sync and soak (v1.10.0)

- [x] T-OR-100: `scripts/sync-upstream.sh <latest>`; re-create failing patches on the new tag
      (**checked 2026-12-06: upstream latest is still the pinned v0.13.0, nothing to rebase**;
      re-check before v2.0.0-rc.1)
- [x] T-OR-101: drop `[UPSTREAM]` patches merged upstream; CHANGELOG entry per dropped patch
      (**none merged upstream as of 2026-12-06**)
- [x] T-OR-102: 72 h continuous recording soak; hourly samples into the PERFORMANCE.md soak table
      (done 2026-12-12 on the v1.10.0 release build; see the re-soak item below)
- [x] T-OR-103: v2.0.0-rc.1; full uninstall/restore rehearsal on the RC (2026-12-12: uninstall to
      stock verified, RC `cd53cb97...` installed, smoke list passed, `wpa_sta.conf` written 0600 on
      the device and removed again)

Added to v1.10.0 during the sprint (user requests and v1.9.0 review follow-ups):

- [x] T-OR-176/177/178: three new display modes (glyph rain, live status, technical status),
      patch 0035; layouts unit-tested with PNG previews; installed and checked on the unit
- [x] T-OR-184 and display follow-ups, patch 0036: the button pages the technical screen (30 s hold); a press
      on a dark screen only wakes it (backlight GPIO, measured); live screens redraw every 1 s
      and re-read system data every 2 s; H:MM:SS times; 10 fps rain
- [x] T-OR-185: Web UI Auto / Light / Dark theme, patch 0037 (verified in a browser against the unit)
- [x] T-OR-182: stop polling `/api/gps` while GPS is disabled, patch 0038
- [x] T-OR-186: Orbic stock-UI takeover (`stock_ui_takeover`, patch 0039): grab `qt_daemon`'s
      inputs, pause it, own the backlight, 8 s Menu handover; blinking `HH:MM` clock; verified
      on hardware; hardened after review (every input grabbed or no takeover, exact-PID
      resume, ordinary button handling when the takeover cannot start or ends)
- [x] T-OR-180: seven detectors on by default in the shipped config (0 warnings across all 25
      recordings with every detector on; four have a measured false-positive baseline, while
      auth_failure, null_integrity and rrc_null_integrity have none yet: inactive SIM)
- [x] T-OR-179: v1.9.0 review deferrals: `AsyncFd` read interest and shutdown-biased `select!`
      (patch 0034); boot-hook gate warns once; CLI tests for `--allow-unverified-hook`;
      `[api_auth]` `.bak` cleanup documented
- [x] Measured display-mode CPU cost (docs/PERFORMANCE.md)
- [x] T-OR-193: review-backlog remediation (all open bot findings on PRs #1-#66, one PR stacked
      on #66): scripts and CI hardening, orx-cli fail-closed fixes, daemon/lib patch fixes,
      docs/roadmap reconciliation with dated ref-docs errata, reviewer re-sync; comments on every
      original PR
- [x] T-OR-195 (host part): the non-blocking review leftovers of PRs #66, #67 and #69 that live
      in orx-cli, `scripts/` and `tests/`: stricter HTTP framing and status lines, clipped device
      tokens in errors, per-subcommand `--help` parsing, `purge --apply` verifies every copy
      before deleting any, no-follow reads in `archive`/`purge`, one transfer deadline in
      `TcpShell::put`, `check` names the network error, `rescue` steps over multi-line TOML and
      refuses a duplicate key, `alert set --clear` clears a blank URL, `reanalyze` reuses its
      staging file; `soak.py`, `orbic-shell.py`, `orbic-backup.py`, `scat-crosscheck.sh`,
      `calib-run.sh` and `supervise-respawn.sh` fixes; the `TestDir` round-3 items. The daemon
      and template items are T-OR-196 (first held out of v1.10.0, then moved into its re-soaked
      build on 2026-12-08)
- [x] Merge #67 into #66 and #66 to `main` (d104378, 2026-12-07); install the merged build with the
      device's own config from a verified backup; `orx check` healthy
- [~] Re-run the 72 h soak (T-OR-102) on the merged build: the takeover hardening of review
      rounds 3-5 changed the firmware the 2026-12-06 soak was testing. **Running** since
      2026-12-07 08:29 EST, ending 2026-12-10 08:29 EST. A host reboot stopped the sampler
      after 10.3 h of clean samples (`backups/2026-12-07-soak-v1.10.0`); the device kept
      recording without a restart, and sampling resumed 2026-12-08 13:27 to the same end time
      under a reboot-surviving user unit, one segment per start
      (`backups/2026-12-08-soak-v1.10.0-resume/segment-*`). The superseded 2026-12-06 run
      stopped at 11 h with steady figures. **Superseded 2026-12-08** (owner decision): the
      T-OR-104 audit found the daemon's inherited dependency advisories (T-OR-197), so v1.10.0
      gets a new build -- `main` + T-OR-196 + T-OR-197 + the DIAG-parser bounds -- and a new
      soak; this run's data stays as a baseline
- [x] T-OR-196: the daemon / web-UI items split from T-OR-195 (patches 0005, 0025, 0027, 0028,
      0029, 0035-0037, 0039), done as follow-up patches 0040-0047; moved into v1.10.0 on
      2026-12-08 (re-soaked together with T-OR-197)
- [x] T-OR-197 (v1.10.0): daemon `Cargo.lock` refreshed past its RustSec vulnerabilities
      (patch 0049), remaining non-firmware advisories listed with reasons in
      `.github/daemon-audit-ignore.txt`, `daemon-audit` CI job; with it the DIAG-parser
      allocation bounds (patch 0048)
- [x] Re-soak (T-OR-102) the v1.10.0 release build (the 49-patch build): stop the old sampler
      unit, fresh verified backup, install, 72 h soak; send `orx alert test` right after install
      and near the end, so the upgraded TLS stack (rustls) actually runs on the device (with the
      inactive SIM no warning fires, so nothing else would exercise it); then the verdict, the
      paging check and the tag. Done 2026-12-12: 72 h, every sample met the PASS criteria (sampler stopped by SIGTERM after hour 72; RSS 4.0-4.1 MiB flat, CPU
      1.2%, 0.164 MB/h on disk; `docs/PERFORMANCE.md`); `orx alert test` against a host TLS
      listener: the device's rustls completed a TLS 1.3 handshake and rejected the untrusted
      certificate, as it should
- [x] T-OR-198 (v2.0.0): create `wpa_sta.conf` 0600 from the start (patch 0050, 2026-12-10:
      daemon-side `write_wpa_conf`, per-write temp file 0600 + `O_NOFOLLOW` + flush + rename; 6 tests)
- [x] After the soak: confirm technical-screen paging after the press debounce (`ui_level` 7).
      Confirmed on hardware 2026-12-12: pages rotate, a press turns the page at once and holds
      it, the screen sleeps after 30 s and OK wakes it
- [ ] T-OR-200 (moved to v2.1.0): screen stuck white after a daemon restart while the screen is dark
      (`stock_ui_takeover`); found in the same session, shipped in v1.10.0 as a known issue
- [ ] T-OR-201 (moved to v2.1.0): unexplained device reboots (4 in 17 min, 2026-12-12); capture the
      kernel log across a recurrence, test with the takeover off

Acceptance criteria: soak with no daemon exit, no storage exhaustion, hotspot reachable
throughout; restore rehearsal passes.

Verification:

```sh
scripts/sync-upstream.sh
scripts/apply-patches.sh && scripts/build.sh firmware
cargo run -p orx-cli -- verify
```

### Research (REA/Ghidra/web)

- Upstream release notes between v0.13.0 and the new tag; any Orbic-affecting issues opened since.

## Sprint 7.5: v2.0.0

- [ ] T-OR-196 remainder: the two reviewer-template items (`agy-review.sh` bracket-expression
      check, `agy_jail_rt` guard), fixed in `antigravity-pr-review` and then re-synced
- [x] T-OR-104: final security audit (SECURITY-MODEL.md walked end to end) and docs sweep
      (2026-12-08; results in SECURITY-MODEL.md "Audit 2026-12-08")
- [x] Mint the T-OR-104 follow-ups: T-OR-197 (daemon `Cargo.lock` + CI daemon audit; done in
      v1.10.0, Sprint 7.4 above) and T-OR-198 (`wpa_sta.conf` 0600 from the start; done, patch 0050)
- [x] T-OR-199: patch-series order -- `PATCH-POLICY.md` now states release order plus an
      `[UPSTREAM]`-only apply check (`PATCH_SET=upstream`) and compile check, both in CI; 0045 regenerated so that set
      applies and builds without the `[LOCAL]` patches; full-series tree byte-identical
- [x] T-OR-105: release v2.0.0 per [docs/RELEASE-PROCESS.md](../docs/RELEASE-PROCESS.md) (2026-12-12)

Acceptance criteria: every `[UPSTREAM]` ticket merged upstream, open as a PR, or declined with
the reason recorded; release checklist passes.

Verification:

```sh
cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo test
markdownlint-cli2 '**/*.md' '.github/**/*.md'
git tag -l v2.0.0 && gh release view v2.0.0
```

### Research (REA/Ghidra/web)

- None new; confirm no firmware, capture or identifier entered the repository history
  (`gitleaks detect` over the full history).

## Unscheduled backlog (open tickets without a sprint yet)

- [ ] T-OR-173: `orx install` preserves an existing device `config.toml` instead of writing the
      template over it (today `--config` is the workaround)
- [ ] T-OR-174: `orx uninstall` removes only what install deployed (not upstream's Wi-Fi client
      helpers in `/data/rayhunter/bin`)
- [ ] T-OR-181: technical screen radio fields (serving PLMN, ECGI/TAC, PCI, EARFCN, RSRP/RSRQ);
      the data source exists once the v2.2.0 Sprint 9.1 ML1 work (T-OR-130) lands
- [ ] T-OR-183: daemon shutdown logs `NoCurrentEntry` when closing the QMDL entry (upstream
      v0.13.0 behaviour: the entry is closed before its final size update)
- [ ] T-OR-192: collect `rayhunter.log` and `rayhunter.log.1` in `orx pull-logs`
