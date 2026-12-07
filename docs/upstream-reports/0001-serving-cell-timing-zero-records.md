# Upstream report 0001 — ServingCellTiming (0xB114) rejects valid `num_records == 0`

Draft bug report for [EFForg/rayhunter](https://github.com/EFForg/rayhunter).
Filing to upstream is a maintainer action (see `docs/PATCH-POLICY.md`); this file
is the ready-to-post text. Fixed locally by patch `0021` (ticket T-OR-120).

- **Component:** `lib` (diag log parser)
- **File:** `lib/src/diag/diaglog/ll1.rs`
- **Affected versions:** observed on v0.13.0; the assertion predates it.
- **Severity:** low (no crash; a class of log is silently dropped).

## Summary

`ServingCellTiming` (LTE ML1 serving-cell timing, DIAG log code `0xB114`) asserts
`num_records` is in `1..=20`:

```rust
#[deku(bits = 5, assert = "(1..=20).contains(num_records)")]
pub num_records: u8,
```

`num_records == 0` is valid: a serving-cell-timing log can legitimately carry
**zero** timing-adjustment records (the `timing_adjustment` vector is then empty,
which `#[deku(count = "num_records")]` already handles). The lower bound of `1`
makes the parser return `MessageParsingError(Assertion(...))` for every such log,
so they are counted as skipped and never decoded.

## Observed impact

On an Orbic RC400L (Qualcomm MDM9207, `ORB400L_V1.2.0_BVZRT`) camped on an LTE
cell, **every** `0xB114` log in the capture set examined carried `version = 1,
num_records = 0`. Across that ~1.05 M-message set, this was 224 skipped messages
— all of its `0xB114` logs (other states, such as connected mode, were not
captured, so "every" is limited to that set). The log is not consumed by any
analyzer today, so there is no detection impact, but it inflates the skipped
count and loses the serving-cell timing stream for any future consumer.

## Reproduction

A real 28-byte DIAG message pulled from the device (header + body), which the
current parser rejects and the fix accepts. The 8-byte log timestamp (offsets
8..16) is zeroed here to avoid publishing the device wall-clock; the body
(offsets 16..) is the untouched capture:

```text
10 00 18 00 18 00 14 b1 00 00 00 00 00 00 00 00 01 00 00 00 6e 42 04 00 5c 42 0c 00
```

Decoded body (after the 8-byte timestamp): `01 00 00 00 6e 42 04 00 5c 42 0c 00`
→ `version = 1`, `num_records = 0`, no timing-adjustment records. All 28 bytes
are consumed: the 8 non-header body bytes decode to the fixed frame-timing
fields (`starting_dl_frame_timing_offs = 279150`,
`starting_ul_frame_timing_offs = 279132`, both `< 307200 Ts`), so accepting
`num_records == 0` fixes the parse without leaving any bytes unparsed.

## Proposed fix

Widen the lower bound to accept zero records:

```rust
#[deku(bits = 5, assert = "(0..=20).contains(num_records)")]
pub num_records: u8,
```

An empty `timing_adjustment` list then parses cleanly. A regression test built
from the exact bytes above is included in patch `0021`.
