# Analyzers

Specification of the detection heuristics in our build: the nine upstream analyzers we ship
unchanged, and the new analyzers planned for v1.2 (T-OR-051..T-OR-064, [ROADMAP.md](../ROADMAP.md)).
The research behind every entry is
[ref-docs/lte-imsi-catcher-detection.md](../ref-docs/lte-imsi-catcher-detection.md); upstream
internals are in [ref-docs/rayhunter-upstream-overview.md](../ref-docs/rayhunter-upstream-overview.md)
section 5.

> The advanced v2.1.0->v3.0.0 detection suite -- reject-cause/bidding-down, the Marlin
> Identity-Exposure Ratio, cell-identity consistency, RSRP/SIB/paging/RACH-TA heuristics, the
> weighted "catcher score", and the ML fusion layer (T-OR-126..140, T-OR-158, T-OR-171) -- is catalogued with
> its calibration status (the lab **true-positive** rates are pending Phase 13 / T-OR-157; the
> live-carrier **false-positive** baseline is pending the T-OR-167 field soak -- a detector is
> `calibrated` only with both) in [DETECTION-HEURISTICS.md](DETECTION-HEURISTICS.md), on the research in
> [ref-docs/css-detection-sota-2026-12-06.md](../ref-docs/css-detection-sota-2026-12-06.md). This
> file remains the spec for the shipped v1.2.x suite.

## How analyzers work upstream

- Each analyzer implements the `Analyzer` trait in `lib/src/analysis/analyzer.rs`
  (`get_name`, `get_description`, `get_version`, `analyze_information_element`) and is toggled by
  an `[analyzers]` key ([CONFIGURATION.md](CONFIGURATION.md)).
- Input is an `InformationElement` decoded from DIAG: LTE RRC from log code 0xB0C0 and plain LTE
  NAS (EMM/ESM) from 0xB0EC/0xB0ED/0xB0E2/0xB0E3. GSM, UMTS and 5G variants exist but nothing
  decodes into them
  ([ref-docs/lte-imsi-catcher-detection.md](../ref-docs/lte-imsi-catcher-detection.md) section 1.1).
- Logged but not reaching analyzers: ML1 serving and neighbor measurements (0xB17F, 0xB180), MAC
  RACH response with timing advance (0xB062), LL1 timing, 2G/3G signalling, and 0x11EB user-plane
  data (section 1.2 of the same file). Signal, PCI and timing-advance heuristics therefore need
  plumbing first (T-OR-058).
- **Skipped vs intentionally-ignored frames (T-OR-124).** A message that does not decode into an
  analyzable `InformationElement` is dropped and counted as *skipped* by `rayhunter-check`; the
  skip histogram (`--show-skipped`) exists to surface parser *coverage gaps*. LTE MAC frames are a
  deliberate exception: a complete RACH attempt (0xB062) is turned into a `GsmtapType::LteMacFramed`
  GSMTAP message (carried into `--pcapify` output for Wireshark) but is not an RRC/NAS information
  element, so `InformationElement::try_from` rejects it. Rather than record that as an
  "unsupported" skip (it is not a gap — MAC is simply not an analyzer input today), both the QMDL
  and PCAP analysis paths drop `LteMac`/`LteMacFramed` **without** a `skipped_message_reason`, the
  same way an `Ok(None)` parse is handled. A future LTE-MAC analyzer (T-OR-117, TA-outlier) could
  decode these instead; the DIAG-layer MAC decoder already exists.
- Severity (`EventType`): `Informational`, `Low`, `Medium`, `High`. Anything above Informational
  turns the display red and triggers a `Warning` notification (5 minute debounce).
- Results are stored per recording as ndjson (`REPORT_VERSION = 2`) with each analyzer's version,
  and can be recomputed with `POST /api/analysis/{name}` or `rayhunter-check`.
- **Several events per analyzer per message (T-OR-126, patch 0051).** The harness calls one
  trait method, `analyze_events(&HeuristicInput, packet_num, timestamp) -> Vec<Event>`, whose
  default routes to the single-event methods above, so an analyzer that raises at most one event
  per packet needs no change. In a report row, `events` keeps one slot per analyzer (its index
  names the analyzer) holding that analyzer's most severe event; any further events go in
  `additional_events` as `{ "analyzer": <index>, "event": {...} }`. The field is omitted when
  empty, so reports from single-event analyzers are byte-identical and `REPORT_VERSION` stays 2;
  older readers still see each analyzer's most severe event. `rayhunter-check`, the daemon's live
  status, the web UI and `orx archive` count additional events.
- **Non-DIAG input (T-OR-127, patch 0052).** `Harness::analyze_external` hands an
  `ExternalObservation` (a position fix, or a Wi-Fi access point reduced to its OUI) to every
  analyzer through the same dispatch. It does not advance the DIAG packet counter, so DIAG rows
  are unchanged; DIAG analyzers ignore it. Nothing feeds it yet (GPS intake is T-OR-144, the
  Wi-Fi OUI heuristic T-OR-159).

## Upstream analyzers shipped (v0.13.0)

| Config key | File | Version | Default | Ours | Detects |
|---|---|---|---|---|---|
| `imsi_requested` | `imsi_requested.rs` | 5 | on | on | NAS Identity Request for IMSI/IMEI in a suspicious sequence (new cell, identity request, no authentication, release); home PLMN from the SIM since v0.13.0 |
| `connection_redirect_2g_downgrade` | `connection_redirect_downgrade.rs` | 1 | on | on | `RRCConnectionRelease` redirecting to GERAN (High); other targets Informational |
| `lte_sib6_and_7_downgrade` | `priority_2g_downgrade.rs` | 2 | on | on | SIB6/SIB7 giving 3G/2G higher reselection priority than LTE |
| `null_cipher` | `null_cipher.rs` | 1 | on | on | RRC security mode or reconfiguration selecting EEA0 |
| `nas_null_cipher` | `nas_null_cipher.rs` | 1 | on | on | NAS security mode command selecting EEA0 |
| `incomplete_sib` | `incomplete_sib.rs` | 2 | on | on | SIB1 scheduling without the full SIB chain (Informational) |
| `diagnostic_analyzer` | `diagnostic.rs` | 1 | on | on | Informational list of identity-exposing messages (Marlin-derived) |
| `no_nas_messages` | `no_nas_messages.rs` | 1 | off | off | five minutes of DIAG traffic with no NAS message (missing or inactive SIM) |
| `test_analyzer` | `test_analyzer.rs` | 1 | off | off | every SIB1; smoke test only |

Known upstream gaps and false-positive notes:

- `imsi_requested` does not use the requested identity type, does not check the UE's uplink
  Identity Response or IMSI-type Attach Request (`epsid` is not parsed), and times out by message
  count rather than time (section 3.1 of the research file). Spurious warnings in weak signal are
  reported on the Orbic (#543).
- `connection_redirect_2g_downgrade` ignores `idleModeMobilityControlInfo` and
  `MobilityFromEUTRACommand` (section 3.4).
- `lte_sib6_and_7_downgrade` does not check SIB8 (CDMA2000) and resets at each SIB1 (section 3.5).
- No analyzer checks EIA0 or "security never activated" (section 3.6).
- Devilray (arXiv 2605.19232) shows Rayhunter misses IMSI catching through NAS Reject without an
  Identity Request (section 2).
- `doc/heuristics.md` misdescribes SIB6 as CDMA2000 and labels IMSI Requested "v3" while the code
  returns 5; fixed by T-OR-027.

## Severity policy for new analyzers

High is reserved for causal events that a legitimate network should not produce (EEA0/EIA0
outside emergency, identity exposure without authentication, unauthenticated rejects that only
make sense as attacks). A single correlated anomaly (cell parameters, signal, timing) is
Informational or Low and may only raise the severity of a causal alert on the same cell
([ref-docs/lte-imsi-catcher-detection.md](../ref-docs/lte-imsi-catcher-detection.md) section 2;
[ref-docs/legal-and-ethics.md](../ref-docs/legal-and-ethics.md) section 4 on false-alarm harm).
New analyzers ship off in the daemon's code defaults until negative baselines on US carriers
(T-OR-061) support the chosen severities. The project's Orbic config template may enable some
earlier, as v1.10.0 does for seven (see Field calibration below).

Implementation rules (section 5 of the research file):

- One `Analyzer` per heuristic, with its own `get_version()`, `AnalyzerConfig` flag and a
  `doc/heuristics.md` entry.
- Timeouts use packet timestamps, not message counts, so re-analysis is reproducible.
- Never place IMSI, IMEI, GUTI or S-TMSI values in `Event.message`; compare identities through a
  salted hash held in memory.
- Since T-OR-110 (patch 0012) the decoded mobile identity is in memory in cleartext. Its `Debug`
  and `Serialize` redact digits, the M-TMSI and the TMSI (identity type, digit count and the
  GUTI's MCC/MNC/MME parts only). The explicit accessors (`digit_string()`, `digits()`,
  `guti().m_tmsi()`, `tmsi()`) return the real values: use them only for an in-memory comparison
  or a salted hash, and never interpolate them into an `Event`, a notification, a log line or a
  report.
- Golden vectors per analyzer ([TESTING.md](TESTING.md)).

## Planned analyzers (v1.2)

Ranked as in [ref-docs/lte-imsi-catcher-detection.md](../ref-docs/lte-imsi-catcher-detection.md)
section 5 by causal strength, false-positive risk on US carriers, data availability, evidence from a
commercial cell-site simulator, and upstreamability.

| Rank | Ticket | Analyzer (proposed key) | Key observable | Data today? | Proposed severity | FP risk | Flag |
|---|---|---|---|---|---|---|---|
| 1 | T-OR-052, T-OR-128 | NAS Reject cause classifier -- **Landed** (patch 0007; full LTE cause catalog in patch 0053, analyzer version 2 since patch 0062 (T-OR-171: pre-security label for an Attach Reject after an attach by IMSI/IMEI with no Security Mode Command), key `nas_reject_identity`) | the EMM cause of every Attach/TAU/Service Reject: #9 (identity-forcing: the UE deletes its GUTI and re-attaches with its IMSI) or #10 (implicit detach: forces a re-attach but is **not** identity-forcing); the downgrade/denial causes #3, #6, #7, #12, #14, #35; every other cause (including the routine #8, #11, #13, #15) recorded as Informational. Security phase recorded as unknown (T-OR-171) | yes (NAS) | **Medium** #9; **Low** #10 and the downgrade/denial causes; **Informational** (no warning) for every other cause; configurable per cause (`nas_reject_cause_severity`) | medium until calibrated: keying on the cause alone, #9/#10 also occur benignly (MME restart, GUTI/MME-pool mismatch, idle-timer implicit detach) | [UPSTREAM] |
| 2 | T-OR-053 | Authentication failure / reject -- **Landed** (patch 0008, key `auth_failure`) | UE `AuthenticationFailure` #20/#21/#26 (#26 = non-EPS authentication unacceptable); network `AuthenticationReject`. Matches plain/decrypted EMM only: an integrity-protected `AuthenticationFailure` wrapper on a raw GSMTAP/PCAP feed would be skipped (the decrypted DIAG feed is not expected to carry one; unverified on-device) | yes (NAS) | **High** #20 / **Low** #21 / **Medium** #26 / **High** reject (stateless; stateful suppression T-OR-109) | low for failures; reject can storm High on an inactive/unprovisioned SIM until T-OR-109 dedup | [UPSTREAM] |
| 3 | T-OR-054 | Own permanent-identity disclosure -- **Landed** (patch 0013, `identity_disclosure`) | UE `IdentityResponse` with IMSI (Medium) or IMEI/IMEISV (rated by how it was sent since patch 0085); `AttachRequest` using an IMSI as its EPS mobile identity (Low) | yes -- `EPSID`/`ID` decode since T-OR-110 (patch 0012) | IMSI response Medium / IMEI response High, Medium or Informational by protection (analyzer version 1) / IMSI attach Low (home-PLMN/no-auth escalation stays in stateful `imsi_requested`) | low | [UPSTREAM] (request side already covered by upstream `imsi_requested`) |
| 4 | T-OR-055 | Null integrity (NAS) -- **NAS half landed** (patch 0009, key `null_integrity`) | NAS Security Mode Command with EIA0 (RRC SMC and handover half landed separately, patch 0016; DRB-before-SMC deferred to T-OR-111). **Blind-spot caveat:** it matches only an unwrapped SMC in the plain NAS log; a compliant UE must reject a non-emergency EIA0 SMC (TS 24.301 5.4.3.5), and if the modem drops it before logging the plain PDU, only the security-header-wrapped frame is logged and this analyzer never sees the attack. Unverified on-device (needs an active SIM, T-OR-061) | yes (NAS) | **High** EIA0 in NAS SMC (the event names the selected cipher by its 3GPP name, e.g. EEA0 (null) or 128-EEA2) | low (emergency attach uses EIA0) | [UPSTREAM] |
| 4b | T-OR-111a | RRC null integrity -- **Landed** (patch 0016, key `rrc_null_integrity`; the first part of T-OR-111) | RRC EIA0 selection -- Security Mode Command or handover reconfiguration (`securityConfigHO`, intra-LTE or inter-RAT). An intra-LTE handover that omits `securityAlgorithmConfig` (algorithms inherited) is not flagged. The "security never activated" case (a DRB set up with no prior SMC) is **not** covered; it is T-OR-111 (i) | yes (RRC) | **High** EIA0 in an RRC SMC or a handover reconfiguration | low (emergency call uses EIA0) | [UPSTREAM] |
| 5 | T-OR-056 | IMSI paging -- **Landed** (patch 0015, `imsi_paging`) | PCCH `PagingRecord` with `ue-Identity` = IMSI (normal paging uses S-TMSI). Analyzer version 1: further IMSI pages within 60 s of a report are counted, not reported again (the count is carried into the next report), and the message names the CN domain (CS or PS) | yes (PCCH) | Medium (any IMSI paging; MME restoration is a benign cause) | low | [UPSTREAM] (self-IMSI salted-hash compare raises it = T-OR-116) |
| 6 | T-OR-057 | Inter-RAT downgrade -- **Landed** (patch 0014, `rat_downgrade`; SIB8 demoted in 0023, T-OR-122) | `MobilityFromEUTRACommand` CellChangeOrder or Handover to GERAN (High); Handover to UTRA (Informational); Handover/e-CSFB to CDMA2000 (Low); NR/E-UTRA ignored; SIB8 broadcast (Informational -- diagnostic, 1096 real-capture FPs on Verizon; since analyzer version 2 reported once per analysis run, not on every BCCH repeat) | yes (RRC) | GERAN move High / UTRA move + SIB8 advert Informational / CDMA2000 move Low | low in US | [UPSTREAM] (dedicated-priority + per-MCC sunset policy table = T-OR-115) |
| 7 | T-OR-059 | Cell identity consistency -- **Landed** (patch 0019, `cell_consistency`; v1 in patch 0063, T-OR-132: initial-search grace window and Informational new-cell records; v2 in patch 0067, T-OR-134: SIB2 changed without a new value tag) | same E-UTRAN cell identity (ECGI = PLMN + cellIdentity, SIB1) advertised with two different tracking area codes in one recording; fires once per cell. Keys only on the first PLMN of a RAN-shared (MOCN) list. Tracks at most 4096 cells per recording: past that it stops tracking new cells for the rest of the recording and emits one Informational "saturated" event (ECGI<->PCI correlation, GPS-stationary TAC change, MCC mismatch, short-lived cells, all-PLMN keying and bounded eviction are T-OR-118). Compares identifiers, never logs them. v2 also warns once per cell when its SIB2 radio parameters change while the SIB1 `systemInfoValueTag` does not: a SIB2 is attributed only to the SIB1 decoded within 2 s before it (at most once), nothing is learned in the 5 min initial search, and a baseline older than 3 h is relearned (TS 36.331 5.2.1.3) | SIB1, SIB2 (`SystemInformation`) | Low alone (TAC mismatch; SIB2 change); corroborates 1-6 on the same cell; Informational on saturation and for new cells | low-medium until calibrated (keying on the full ECGI avoids cross-PLMN collisions; carrier TAC re-homing can still fire it); through v2.4.1 the SIB2 check fingerprinted debug text that includes a memory address, so identical SIB2s could fire it, and since it fires once per cell a false alert also hid a later real change on that cell; from v2.4.2 it compares the SIB2's UPER encoding (T-OR-224, patch 0077) | [UPSTREAM] |
| 8 | T-OR-058 | **Measurement plumbing landed** (patch 0018): since T-OR-135 (patch 0069) the LTE MAC RACH attempt log (`0xb062`) also reaches `report_measurement` as `RachAttempt` (success and the Msg2 timing advance, 0..=1282 or none), used by `rach_timing_advance`; ML1 serving/neighbor PCI/EARFCN/RSRP reach analyzers via `report_measurement`; since T-OR-130 (patch 0059) also RSRQ/RSSI, with `rsrp_in_range`/`rsrq_in_range`/`rssi_in_range` (TS 36.133 reporting ranges) to tell a garbled value from a real one; a neighbour report listing more than 32 cells (`maxCellMeas`) is a parse error (patch 0048, T-OR-197) | 0xB17F/0xB180 (RRC_IDLE cell-reselection) PCI/EARFCN/RSRP; connected-mode logs + RACH TA + the RSRP/TA outlier feature are T-OR-117 | yes (via `report_measurement`, not an `InformationElement`) | n/a (plumbing only) | n/a | [UPSTREAM] (additive trait method, no enum change) |
| 9 | T-OR-062 | SIB reselection-parameter anomalies (stretch) | SIB3 priority 7 with empty SIB5, low `q-RxLevMin`, small `q-Hyst`, missing SIB4/SIB5 | yes | Informational / corroborative | high | [UPSTREAM] (maybe) |
| 10 | T-OR-060 | Identity-exposure summary -- **Landed** (patch 0020, `rayhunter-check`) | per-recording count of permanent-identity-exposure events (identity disclosure / IMSI requested / IMSI paging), in the summary log and the JSON `identity_exposure` map (raw counts; the per-connection rate is T-OR-119). The IMSI-paging count is a lower bound: repeats suppressed in a recording's final 60 s window are never reported, because the analyzer API has no end-of-recording hook (the first page of a burst always is) | yes (report-side aggregate) | report only | n/a | [UPSTREAM] |
| 11 | T-OR-063 | Emergency-alert spoofing context (stretch) | PCCH etws/cmas indication plus SIB10-12 from an already flagged cell | yes | Low | low (conditional) | [UPSTREAM] (maybe) |
| 12 | T-OR-064 | RRC Connection Reject DoS context (stretch) | `waitTime` at maximum, `deprioritisationReq` | yes | Informational | medium | [UPSTREAM] (maybe) |

T-OR-052 landed deliberately narrowed to the two identity-forcing causes (#9 "UE identity cannot be
derived", #10 "implicitly detached") that Devilray found reliable, keying on the cause alone at a
calibrated severity (#9 Medium, #10 Low). Two more precise signals were considered and are NOT in
this version because the parser does not yet support them: confirming the reject was
integrity-unprotected (the NAS security-header type is not preserved through the decrypted-NAS log)
and confirming an IMSI re-attach followed (the EPS mobile identity in an Attach Request was an
empty generated struct in `pycrate-rs` until T-OR-110, patch 0012). The broader cause tiers
were folded in by T-OR-128 (patch 0053): the downgrade/denial causes (#3, #6, #7, #12, #14,
and #35) warn at Low (cause-based), every other cause is recorded as Informational. Over the 52
recordings pulled 2026-12-08 (567,729 messages, inactive SIM) this records 37 real Attach
Rejects -- #8 x27, #15 x5, #13 x4, #11 x1 -- and adds no warning. Adding the two
confirmations once the parser supports them is tracked as T-OR-108
(the mobile-identity parsing it needs is T-OR-110, which also unblocks T-OR-054; the
integrity-protection check overlaps T-OR-061).

The remaining proposed config keys are placeholders until the upstream PR discussion settles names.
The test harness all of these depend on is T-OR-051; severity calibration is T-OR-061. EFF has been
given Devilray; asking whether its attack profiles can be run against candidates 1-6 before
release is part of T-OR-061.

## Field calibration (T-OR-061)

New detectors ship off in the daemon's code defaults and are enabled only after
their false-positive rate is measured on real carrier traffic. **v1.10.0:** seven are now on in
our template, on the evidence below where it exists and, for three of them, on the anomaly of the
trigger message alone (`nas_reject_identity`, `auth_failure`, `null_integrity`,
`rrc_null_integrity`, `imsi_paging`, `rat_downgrade`, `cell_consistency`): 0 warnings across all
25 recordings on this unit with every detector forced on. Zero hits is a baseline only where the
trigger traffic exists: the recordings carry SIB, paging and RRC/NAS reject traffic, so
`nas_reject_identity`, `imsi_paging`, `rat_downgrade` and `cell_consistency` have a measured
false-positive baseline; the inactive SIM is refused before authentication, so `auth_failure`,
`null_integrity` and `rrc_null_integrity` never saw an Authentication or Security Mode message
and have **no** baseline. They are on because each fires only on a message that is itself
anomalous; the per-detector caveats are in [CONFIGURATION.md](CONFIGURATION.md), and true-positive
calibration remains T-OR-061. `no_nas_messages` stays off (3 Low hits, all inactive-SIM artifacts).
`identity_disclosure` was off for the same reason (24 Low) and is on since v2.4.6 (T-OR-232); see
[CONFIGURATION.md](CONFIGURATION.md). The code defaults are unchanged.

> **Project-specific note (the development unit, not a property of the method):** that unit's SIM
> is not activated ([DEVICE-PROFILE.md](DEVICE-PROFILE.md)): the modem hears real cells but every
> attach is refused (EMM cause #8 in every capture, verified from the raw bytes; earlier notes
> said #7, see [the 2026-12-08 errata](../ref-docs/orbic-reject-cause-errata-2026-12-08.md)), so its captures are broadcast-only --
> real SIBs and paging, plus one Attach Request -> Attach Reject per boot, and never an
> authentication, Security Mode Command or identity exchange. That gives the broadcast-driven
> detectors and `nas_reject_identity` a false-positive baseline on one carrier and one location
> only -- it does not calibrate them -- and `auth_failure`, `null_integrity` and
> `rrc_null_integrity` need an active SIM.

The loop:

1. **Capture normal use.** Install the build and let the device record on a real-carrier SIM for as
   long as is practical. The detectors do **not** need to be enabled on the device for the
   measurement -- the offline re-score below applies them -- but you may enable them on the device
   (`POST /api/config` with the `[analyzers]` flags true, which the daemon persists to
   `/data/rayhunter/config.toml` and restarts to apply; the POST **replaces the whole config**, so
   send the full object `GET /api/config` returned with only the flags changed, as the web UI form
   and `orx alert set` do, never a partial body) if you also want the daemon's live alerts
   during the soak; turn them back off the same way, or reinstall, afterwards.

2. **Measure.** `scripts/calib-run.sh [<captures-dir>]` pulls the recordings (`orx pull-logs`) and
   re-scores every message offline with `rayhunter-check --config scripts/calib-analyzers.toml`
   (**T-OR-113**; that config enables all eight v1.2.0 default-off NAS/RRC detectors plus the
   upstream ones, leaving only `test_analyzer` and `no_nas_messages` off), then prints a per-detector
   false-positive table (`scripts/calib-snapshot.py`). It needs the patched tree staged
   (`scripts/apply-patches.sh` into `build/rayhunter`), and it refuses `.pcap`/`.pcapng` files in
   the captures directory. `calib-snapshot` exits 0 only when every tracked detector is covered and
   none fired; partial coverage is `verdict: PARTIAL`, exit 2. `rayhunter-check --config` rejects
   an unknown key inside `[analyzers]` (a misspelled analyzer name) instead of silently ignoring it
   (unknown top-level keys are ignored, so a whole device `config.toml` works); it skips a
   `.pcap`/`.pcapng` that sits next to its own `.qmdl`/`.qmdl.gz` so a recording is not counted
   twice; and when no identity analyzer is enabled it prints a "permanent-identity exposure: not
   monitored" summary line rather than a zero count.

   Offline re-scoring is used rather than the daemon's live analysis NDJSON because the daemon only
   writes an analysis row for a *skipped* or *firing* message (`if !row.is_empty()`), so its NDJSON
   has no count of cleanly-analyzed messages -- no denominator for a rate. `rayhunter-check`
   processes every message and records `total_messages`, which the snapshot uses as the denominator.

3. **Decide.** A firing over normal traffic is a false positive; every firing should be explained
   before a detector is proposed for default-on. The snapshot fails closed (no CLEAN verdict) if the
   detectors were not enabled for the run or no messages were analyzed.

Captures contain real traffic and are never committed (keep them outside the repo, e.g.
`~/orbic-captures`).

## Out of scope on this hardware

2G A5/x and 3G UEA0 checks, MM-level 2G identity requests and other 2G/3G message analysis: the
analyzer input has no GSM/UMTS decoding, US 2G/3G networks are shut down, and the RC400L's actual
legacy-RAT support is TBD (on-device) from its own `UECapabilityInformation`
([ref-docs/lte-imsi-catcher-detection.md](../ref-docs/lte-imsi-catcher-detection.md) sections 1.3,
3.14). Overshadowing attacks that do not create a new cell (SigOver, AdaptOver) are not detectable
by cell-based heuristics (section 3.11).
