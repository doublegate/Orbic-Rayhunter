# Errata — rayhunter-upstream-ecosystem-2026-12-06 (2026-12-08)

Dated corrections to
[`rayhunter-upstream-ecosystem-2026-12-06.md`](rayhunter-upstream-ecosystem-2026-12-06.md), found
while doing T-OR-130/131. Per the `ref-docs/` immutability rule the original is left intact. The
facts below come from the upstream git history in the pinned submodule (`upstream/`, v0.13.0).

## `fix-81-2` is already merged (narrows the original's line 22)

The original lists `fix-81-2` as an unmerged branch to adopt for T-OR-130. Its content is already
in upstream releases: the `lib/diag` refactor (`04cf2cb`), the ML1 serving-cell measurement parse
(`8fe516c`) and the neighbour-cell parse (`5def0b3`) are all contained in tags v0.12.0 and
v0.13.0. v0.13.0's `lib/src/diag/diaglog/ml1.rs` is the branch's `measurement.rs` under a new name
(the same structs, getters and V4/V5 headers). The branch itself is a stale copy of that work cut
271 commits before v0.13.0. So T-OR-130 needed no adoption: it extended what v0.13.0 already
parses (RSRQ/RSSI to analyzers and the daemon and web display, patches 0054-0055; the
neighbour-count bound shipped earlier, in patch 0048).

## `fix-457` was merged, then removed, then partly re-added (narrows line 23)

The original recommends adopting `fix-457` for T-OR-131. History:

- Its MAC DL parse and GSMTAP writer (`f858155`, `9b60513`, `6b07b4e`, July 2025) entered
  upstream.
- `00eed6d` (2026-06-25) removed MAC UL/DL support: "These weren't parsing correctly despite the
  parser seemingly matching SCATs".
- `396cb58` (2026-06-26) re-added `LteMacDl`/`LteMacUl` to `LogBody`, parsed with the generic
  `mac::Packet`, and v0.13.0 captures `0xb063`/`0xb064` -- but nothing turns them into GSMTAP.

Measured on 40,634 MAC logs from the development unit (2026-12-08): v0.13.0's subpacket framing is
correct for this modem (the `size` field includes the 4-byte subpacket header); the part that did
not decode was the original writer, which wrote raw Qualcomm subpacket records as the GSMTAP MAC
payload. T-OR-131 (patch 0056) decodes the transport-block samples per SCAT's layouts instead.

## SCAT's MAC subpacket size convention does not match this modem

SCAT's `parse_lte_mac_subpkt_v1` treats a subpacket's `size` as the body length excluding the
4-byte header. On the RC400L (all logs packet version 1) every DL, UL and RACH record is consumed
exactly only when `size` includes the header, as v0.13.0's `mac.rs` assumes. SCAT's per-sample
layouts inside the body are right, with the body padded to a 4-byte boundary.
