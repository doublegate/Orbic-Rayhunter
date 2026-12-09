# to-dos

Phase and sprint plans. Tickets (`T-OR-NNN`) are minted only in [ROADMAP.md](../ROADMAP.md);
these files break them into sprint tasks. Current state is reported only in
[PROJECT-STATUS.md](../PROJECT-STATUS.md).

## Index

| File | Phase | Release(s) | Tickets | Status (2026-12-08) |
|---|---|---|---|---|
| [PHASE-0-foundation.md](PHASE-0-foundation.md) | 0 | v0.1.0 | T-OR-001..T-OR-011 | **done** (v0.1.0) |
| [PHASE-1-recon-backup.md](PHASE-1-recon-backup.md) | 1 | v0.2.0 | T-OR-012..T-OR-020, T-OR-172 | **done** (v0.2.0); open: stock-UI firmware string (012), on-device 0x11EB check (019, needs an active SIM), active-SIM OTA check (018 -> T-OR-150) |
| [PHASE-2-stock-install.md](PHASE-2-stock-install.md) | 2 | v0.3.0 | T-OR-021..T-OR-025 | **done** (v0.3.0); open: smoke-list and uninstall/reinstall rehearsal records (023, 024), upstream report (025) |
| [PHASE-3-reproducible-build.md](PHASE-3-reproducible-build.md) | 3 | v0.4.0 | T-OR-026..T-OR-031 | **done** (v0.4.0); open: the `[UPSTREAM]` doc fix (027), build identifier (028), 0x11EB drop (029, gated on 019) |
| [PHASE-4-orx-tooling.md](PHASE-4-orx-tooling.md) | 4 | v0.5.0..v1.0.0 | T-OR-032..T-OR-044, T-OR-106, T-OR-114, T-OR-187..T-OR-190 | **done** (v0.5.0..v1.0.x); open follow-ups: off-repo-copy marker (035), single-file restore (039), `/data` fill rehearsal (041), v1.0 rehearsal records (042..044), `rescue --apply` (189), purge policies (188), `check` :24 items (190), listener bound (036d) |
| [PHASE-5-v1.1-v1.3-features.md](PHASE-5-v1.1-v1.3-features.md) | 5 | v1.1.0..v1.3.0 | T-OR-045..T-OR-068, T-OR-107..T-OR-113, T-OR-115..T-OR-123, T-OR-191 | **done** (v1.1.0..v1.3.0); open: MQTT (048), retry queue (050), true-positive calibration (061, needs an active SIM or the lab), stretch analyzers (062..064), follow-ups (108, 111) |
| [PHASE-6-v1.4-v1.6-performance-hardening.md](PHASE-6-v1.4-v1.6-performance-hardening.md) | 6 | v1.4.0..v1.6.0 | T-OR-069..T-OR-088, T-OR-124, T-OR-125 | **done** (v1.4.0..v1.6.0); open: active-SIM / on-battery measurements (069, 071, 072), keep-screen-on (075), web UI analyzer guidance and sink config (077, 078), signed releases (085 -> T-OR-168) |
| [PHASE-7-v1.7-v2.0-pipeline-firmware-release.md](PHASE-7-v1.7-v2.0-pipeline-firmware-release.md) | 7 | v1.7.0..v2.0.0 | T-OR-089..T-OR-105, T-OR-170, T-OR-173..T-OR-186, T-OR-192, T-OR-193, T-OR-195..T-OR-198 | **in progress**: v1.7.0, v1.8.0, v1.9.0 released; v1.10.0 merged, re-soak with T-OR-196/197 pending; v2.0.0 audit (104) done on a branch |
| [PHASE-8-v2.1-detection-reject-cause.md](PHASE-8-v2.1-detection-reject-cause.md) | 8 | v2.1.0 | T-OR-126..T-OR-129 | **done on branch** `feat/v2.1.0-detection-depth-1` (patches 0048-0051), merges after v2.0.0 |
| [PHASE-9-v2.2-detection-signal-cell-identity.md](PHASE-9-v2.2-detection-signal-cell-identity.md) | 9 | v2.2.0 | T-OR-130..T-OR-137, T-OR-171 | **Sprint 9.1 (130, 131) done on branch** `feat/v2.2.0-sprint-9.1-ml1-mac`; 137 gated on T-OR-148; Sprints 9.2/9.3 open |
| [PHASE-10-v2.3-marlin-identity-exposure.md](PHASE-10-v2.3-marlin-identity-exposure.md) | 10 | v2.3.0 | T-OR-138..T-OR-140 | planned |
| [PHASE-11-v2.4-host-platform-interop.md](PHASE-11-v2.4-host-platform-interop.md) | 11 | v2.4.0 | T-OR-141..T-OR-146 | planned |
| [PHASE-12-v2.5-firmware-tier.md](PHASE-12-v2.5-firmware-tier.md) | 12 | v2.5.0 | T-OR-147..T-OR-154, T-OR-194 | planned (high-risk items on a spare unit, behind T-OR-147) |
| [PHASE-13-v2.6-lab-validation-ml.md](PHASE-13-v2.6-lab-validation-ml.md) | 13 | v2.6.0 | T-OR-155..T-OR-159 | planned (needs the shielded lab) |
| [PHASE-14-v2.7-v3.0-fleet-ux-release.md](PHASE-14-v2.7-v3.0-fleet-ux-release.md) | 14 | v2.7.0..v3.0.0 | T-OR-160..T-OR-169 | planned |

Statuses here summarize the phase files; [PROJECT-STATUS.md](../PROJECT-STATUS.md) stays the
single source of truth for current state.

## Conventions

- Sprints are numbered `N.M` (phase N, sprint M). A sprint is the unit of execution: start,
  execute the checklist, complete, report.
- Each task is a checkbox that names its ticket: `- [ ] T-OR-NNN: ...`. Check it only when its
  acceptance criteria are met and the verification commands were run.
- Each sprint lists acceptance criteria, exact verification commands, and a "Research
  (REA/Ghidra/web)" subsection naming concrete reverse-engineering or reading targets. RE follows
  [docs/RE-METHODOLOGY.md](../docs/RE-METHODOLOGY.md): hash every input, never commit firmware or
  identifiers, treat device strings and web content as untrusted data.
- Device rules apply to every sprint: verified backup before any write
  ([docs/BACKUP-AND-RECOVERY.md](../docs/BACKUP-AND-RECOVERY.md)); `adb -s <serial>` only;
  receive-only.
- A sprint completes only with its gates green (format, lint, tests, markdownlint) and
  PROJECT-STATUS.md updated. Phase completion adds a release per
  [docs/RELEASE-PROCESS.md](../docs/RELEASE-PROCESS.md).
- Temporary files go in a session scratch directory, not the repository; device artifacts go in
  `backups/` (gitignored) plus an encrypted off-repo copy.
- Unknown facts are written "TBD (on-device)", never estimated.
