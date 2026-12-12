# Errata — the inactive-SIM Attach Reject is EMM cause #8, not #7 (2026-12-08)

Dated correction to [`orbic-capture-analysis-2026-11-28.md`](orbic-capture-analysis-2026-11-28.md)
(section 2, "every attach in the set is rejected at EMM cause #7") and to
[`orbic-capture-analysis-errata-2026-12-07.md`](orbic-capture-analysis-errata-2026-12-07.md)
(Erratum 2, "the attach is refused (EMM cause #7)"). Per the `ref-docs/` immutability rule both
originals are left intact; this supplement replaces the cause number they give.

## The correction

The Attach Reject this unit receives on every attach is **EMM cause #8, "EPS services and non-EPS
services not allowed"** (3GPP TS 24.301, Annex A), not #7 ("EPS services not allowed").

`rayhunter-check` labels the cause `EPSServicesAndNonEPSServicesNotAllowed`, which is #8; the
earlier analyses wrote the label down as #7. Checked on 2026-12-08 against the raw bytes: every
recording on the unit (52, from 2026-11-28 through the live 2026-12-07 recording) was converted to
pcap with `rayhunter-check -P` and decoded with tshark's NAS-EPS dissector (`nas-eps.emm.cause`).
Every Attach Reject carrying that label has cause byte `0x08`; no `0x07` occurs anywhere in the set.

## What changes, and what does not

- **Unchanged:** every count and conclusion that does not name the number. The reject still
  arrives before authentication or a security-mode command, so the identity, authentication and
  null-integrity detectors still see none of their trigger messages, and the 0-warning results
  stand. `nas_reject_identity` keys on #9/#10, so it was right not to fire on either number.
- **Cause #8 is a benign/operational cause** in the T-OR-128 catalogue (with #11, #13 and #15): it
  is recorded without a warning. The other causes seen in this set are #15 (5), #13 (4) and #11 (1),
  alongside #8 (27).
- **Read "#7" as "#8"** wherever the two documents above, or project notes derived from them,
  describe this unit's per-boot Attach Reject.
