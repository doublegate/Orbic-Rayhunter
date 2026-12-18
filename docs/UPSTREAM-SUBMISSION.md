# Upstream submission (T-OR-166)

How the `[UPSTREAM]` patches are staged for EFF, and a summary of each generic heuristic a
submission would carry. **Opening the pull requests is the human's step** (EFF's policy on
AI-generated contributions); this project only prepares them.

## Staging

```sh
python3 -I scripts/upstream-prep.py            # into build/upstream-prep (gitignored)
python3 -I scripts/upstream-prep.py --selftest # the cleaning rules
```

The script clones the pinned upstream (`upstream/`, v0.13.0) and applies a cleaned copy of every
`[UPSTREAM]` patch in `patches/series` on the branch `upstream-ready/series`. Cleaning removes what
means nothing upstream: this project's ticket IDs, its PR and review-round references, the
`Ref: Orbic-Rayhunter ...` trailers and its patch numbers, and `git am` drops the `[UPSTREAM]`
subject tag. Sentences that pointed at a ticket are
reworded by a fixed table in the script (for example "tracked as T-OR-115" becomes "left for
follow-up"). The same rules run on every diff line, so text one patch adds and a later patch quotes
changes identically and the series still applies. `patches/` itself is never changed.

Checks, as run for v2.4.3:

- 74 `[UPSTREAM]` patches apply cleaned; 0 references remain in messages or diffs (the script
  lists any it cannot reword, for a hand edit);
- the cleaned tree differs from the plain `PATCH_SET=upstream` tree in comment lines only (0 code
  lines);
- the cleaned tree builds (`cargo check --all-targets` of `rayhunter`, `rayhunter-daemon` and
  `rayhunter-check`; the script exits 1 and prints cargo's output if not) and its
  `rayhunter` and `rayhunter-check` tests pass (298).

## The series is a stack

The analyzer harness patches (0006, 0011, 0012, 0017, 0018, 0051, 0052, 0058, 0059) build on the
first detectors, so no heuristic applies alone on the tag. Each group below therefore has a branch
`upstream-ready/<group>` at the series commit of its last patch: the natural submission is a stack
of PRs in series order, each reviewed against the one before. Splitting a group out on its own
needs the harness rebased first.

Before any submission:

1. **Rebase** the series onto upstream's current `main` (T-OR-165); the branches are on v0.13.0.
2. **Evidence:** each heuristic goes upstream only after its live-carrier false-positive baseline
   (T-OR-167) and its lab true-positive rate (T-OR-157) are recorded (ROADMAP, T-OR-166). The lack
   of a lab does not waive the second; only a corroborator a lab cannot exercise (for example the
   Informational measurement records) may go without it, and the PR must say so. Today every detector below has a false-positive spot check on this unit's recordings
   and synthetic or real-capture test vectors; **none has a measured true-positive rate**.
3. **Upstream issues:** cite the upstream issue each one answers (#756, #1013, #1129, #1139 and
   #1185 appear in the messages).

## Heuristic groups

In stack order (commits on the tag at the group's last patch):

| Group (branch) | Patches | Detector keys | What it flags | Default | Evidence today |
|---|---|---|---|---|---|
| `rat-downgrade` (14) | 0014 | `rat_downgrade` | MobilityFromEUTRACommand to GERAN/UTRA/CDMA2000; a SIB8 CDMA2000 advert (Informational) | off | 0 warnings, 52 recordings; synthetic vectors |
| `imsi-paging` (15) | 0015 | `imsi_paging` | a paging record addressing a UE by IMSI rather than S-TMSI | off | 0 warnings over 16,450 paging records (all S-TMSI) |
| `null-integrity` (16) | 0009, 0016 | `null_integrity`, `rrc_null_integrity` | NAS or RRC Security Mode Command (or handover) selecting EIA0 | off | 0 warnings; no trigger traffic seen |
| `reject-cause` (57) | 0007, 0008, 0022, 0053, 0062 | `nas_reject_identity`, `auth_failure` | the EMM cause of every Attach/TAU/Service Reject (identity-forcing #9, implicit detach #10, the Marlin downgrade/denial causes); Authentication Failure #20/#21/#26 and Authentication Reject; an Attach Reject after an attach by IMSI before security labelled pre-security | off | real-capture vectors (reject causes #8/#11/#13/#15 recorded, never warned) |
| `pre-security-ueinfo` (59) | 0064 | `pre_security_ue_info` | an RRC UEInformationRequest before the RRC Security Mode Command | off | 0 warnings |
| `measurement-anomalies` (63) | 0066, 0069 | `propagation_fingerprint`, `rach_timing_advance` | a serving-cell change to a cell 20 dB or more stronger; a random access with timing advance at most 1 from a strong serving cell (both Informational corroborators) | off | 0 records on a stationary unit |
| `identity-exposure` (64) | 0013, 0020, 0070, 0085 | `identity_disclosure`, `identity_exposure_ratio` | Identity Response with IMSI/IMEI (an IMEI rated by how it was sent), IMSI attach; the share of RRC connections carrying a Marlin identity-exposing message (Marlin, NDSS 2025) | off | high FP on an unactivated SIM (every attach discloses); ratio uncalibrated |
| `catcher-score` (65) | 0071 | `catcher_score` | the other detectors' events within 10 min, weighted and summed; warns at 4 from two or more detectors | off | weights and threshold are a first guess |
| `legacy-2g3g` (67) | 0072, 0073 | `legacy_rat_l3` | 2G/3G: unciphered or A5/1-A5/2 ciphering, identity requests, reject causes, Type-0 SMS; plus 2G/3G L3 in the pcap export | off | LTE-only modem: synthetic logs only |
| `cell-consistency` (71) | 0019, 0023, 0063, 0067, 0077 | `cell_consistency` | one ECGI with two TACs in a recording; each new cell after the initial search (recorded); a SIB2 change without a new `systemInfoValueTag` | off | 0 SIB2 warnings on 2026-12 trip recordings after 0077 |

Detail per detector (indicator, DIAG source, severity, FP risk): [DETECTION-HEURISTICS.md](DETECTION-HEURISTICS.md)
and [ANALYZERS.md](ANALYZERS.md).

## Outside the heuristic groups

The stack also carries generic non-detector `[UPSTREAM]` work (notification sinks, recording
retention and re-dating, HTTP Basic Auth, the raw DIAG tap, the config merge, the GPS intake
login rule, display and web fixes, the `--cells` export). Each is a candidate PR of its own once
rebased; T-OR-166 covers the heuristics only.
