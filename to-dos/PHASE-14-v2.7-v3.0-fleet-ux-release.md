# Phase 14: Fleet + power-user UX (v2.7.0), then upstream convergence, soak, release (v3.0.0)

Goal: multi-unit coverage and the power-user surface (v2.7.0), then converge with upstream, submit
the generic heuristics, soak with an active SIM, and ship **v3.0.0**. Tickets T-OR-160..169
([ROADMAP.md](../ROADMAP.md)).

## Sprint 14.1: Fleet + power-user UX (v2.7.0)

- [ ] T-OR-160: fleet aggregation endpoint merging multi-unit observations into one cell-DB/map
      (approximates the coverage a single modem lacks) + pluggable alert sinks (MQTT/Matrix/syslog/
      email). **Boundary:** the collector is a **host-side** service (orx/companion, not on the armv7
      device); each unit's host-side `orx` pushes its already-scrubbed observations to it. **Transport:**
      loopback by default; **whenever the collector binds off-loopback it requires TLS** (or an
      SSH/WireGuard tunnel) so observations + credentials never cross a network in cleartext
      (SECURITY-MODEL). Fulfilling **T-OR-050 requires a persistent retry queue that survives backhaul
      loss AND a restart of the host-side collector/forwarder** (durable, not in-memory) -- include it,
      not just the sinks (T-OR-048). The queue lives **on the host** with the collector (mode-0600
      files under the repository's gitignored `data/` working tree, size-bounded with oldest-first drop), not in
      the on-device daemon, so it adds no NAND wear or `/data` pressure on the device. The on-device
      daemon's own notifications keep their existing in-memory retry.
      **Privacy:** fleet upload + external sinks are new OUTBOUND paths, opt-in. Scrubbing removes
      **subscriber** identifiers (IMSI/IMEI/ICCID). **Exact cell identity (ECGI/PCI/EARFCN) is sent only
      to the opted-in, authenticated fleet collector** (aggregation needs it) -- note exact cell IDs
      can themselves approximate location, so **external alert sinks (MQTT/Matrix/syslog/email) always
      receive a coarsened summary** (detector + severity, not raw ECGI or fine GPS) -- there is no
      config switch to send exact IDs to an external sink. Precise GPS is never egressed raw: the
      fleet collector receives GPS only coarsened (or none, if the unit has no GPS fix), at a
      precision T-OR-160 fixes and records in CELL-DATABASE.md before any upload ships; external
      sinks receive no GPS. See
      [CELL-DATABASE.md](../docs/CELL-DATABASE.md), [SECURITY-MODEL.md](../docs/SECURITY-MODEL.md).
- [ ] T-OR-161: finder / foxhunt "proximity mode" after an alert (RSRP-trend UI to home in on an
      emitter; receive-only; upstream #736).
- [ ] T-OR-162: plain-language per-heuristic explanations enforced at compile time (an analyzer
      without an explanation fails to build) + fail-visible harness (emit `Paused` when an analyzer
      dies so it cannot look alive) -- mined from fork `holdTheDoorHoid` -- + per-analyzer UI
      descriptions; realizes T-OR-077.
- [ ] T-OR-163: bulk recording retention/rotation/download (upstream #1202/#1205), i18n + old-browser
      (non-JS) support (#903/#1198), configurable UI detection levels / custom PNGs (#914), full Wi-Fi
      disable (#880). **The Wi-Fi disable is a device write** (`[UPSTREAM]` + device): opt-in, gated
      on a verified backup, reversible over USB (confirm USB tether + ADB stay reachable before and
      after, so a disabled AP cannot lock the owner out), and reconciled with T-OR-151's "keep the
      hotspot functional" rule -- it is an explicit user choice to give up the AP, never a default.
- [ ] T-OR-164: plugin architecture for heuristics (upstream #990) -- only if the refactor is
      warranted after Phases 8-10; otherwise defer and record why.

Acceptance: fleet aggregation merges two units' observations without duplicating cells; every
analyzer has a compile-enforced explanation; a deliberately-broken analyzer surfaces as Paused;
UX items have web tests.

## Sprint 14.2: Upstream convergence + soak + v3.0.0 release

- [ ] T-OR-165: rebase the patch series onto the latest upstream tag; adopt what merged upstream
      (wifi-heuristics harness, GUI installer, fix-81-2/fix-457 if merged); drop `[UPSTREAM]` patches
      merged upstream, noting each in CHANGELOG.
- [ ] T-OR-166: submit the generic heuristics (reject-cause/Marlin family, cell-identity, RACH-TA,
      SIB-distribution, scoring) as PRs to EFForg/rayhunter -- **the human's step** (AI policy: the
      maintainer writes the description + comments and discloses AI assistance). **Ordered after
      T-OR-167:** each heuristic goes upstream only once its live-carrier false-positive baseline
      from the T-OR-167 soak (and its lab TP rate, T-OR-157) is recorded, so EFF receives calibrated
      detectors, not uncalibrated ones. **Prepared in v2.4.3:** `scripts/upstream-prep.py` stages
      the series with local references stripped and a branch per heuristic group;
      [docs/UPSTREAM-SUBMISSION.md](../docs/UPSTREAM-SUBMISSION.md) summarizes each group.
- [ ] T-OR-167: extended multi-day soak with an active SIM; hourly PERFORMANCE.md samples; confirm no
      regression in CPU/RSS/battery/storage with the full detector set on. **This soak also produces
      the real-carrier false-positive baseline** that completes T-OR-061 (the half T-OR-157's lab
      calibration does not cover). The soak report MUST **count false alerts per detector**, record the
      **per-detector exposure** (how many trigger-opportunities each detector actually saw -- a 0-FP
      result is meaningless for a detector whose trigger never occurred in the soak), and state the
      **observation window** (duration + message volume) and **carrier/RAT coverage** -- a
      resources-only pass does not satisfy T-OR-167. **Tuning and evaluation use separate
      sessions:** any threshold set from soak data (for example the T-OR-138 per-operator exposure
      threshold) is chosen on designated tuning sessions and **frozen** before the false-positive
      rate is measured on different, held-out sessions; measuring on the sessions used to choose a
      threshold understates the FP rate. The report names which sessions served which role.
- [ ] T-OR-168: final security audit + threat-model refresh (document the 5G/SUCI/overshadow blind
      spots honestly) + signed release artifacts and `orx` signature verification before install --
      realizes T-OR-085.
- [ ] T-OR-169: release **v3.0.0** per [docs/RELEASE-PROCESS.md](../docs/RELEASE-PROCESS.md); gitleaks
      over full history; full uninstall/restore rehearsal.

Acceptance: `git tag -l v3.0.0 && gh release view v3.0.0`; every `[UPSTREAM]` ticket merged /
open-as-PR / declined-with-reason; signed artifacts verify; soak report in PERFORMANCE.md; the
primary device runs v3.0.0, recording, `orx check` clean.

## Verification

- Full release ceremony: clean tree, host gate green, markdownlint/shellcheck/actionlint, docs build,
  CHANGELOG updated, no advisories, CI green, versions consistent, signed artifacts, multi-day soak.
