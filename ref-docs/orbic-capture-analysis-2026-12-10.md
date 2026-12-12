# Capture analysis 2026-12-10 (delta over the 2026-12-08 corpus)

Retrieved and analyzed 2026-12-10. Read-only: the device's recording manifest, recordings and
analysis reports were fetched with HTTP GETs while the v1.10.0 re-soak kept recording; no
configuration was written and no recording was started or stopped. The raw downloads stay in
`backups/` (gitignored; they carry IMSI-bearing NAS). This file holds aggregates only. Two
checkers were built for it: one from `main`'s patches 0001-0049 and one from the
`feat/v2.2.0-sprint-9.1-ml1-mac` series, both run with every detector on
(`scripts/calib-analyzers.toml`).

## What was new

- **Older entries:** 51 older entries report different sizes than on 2026-12-08 only because the
  device now stores every entry gzip-compressed and the manifest gives the stored size. Their
  content is unchanged (a small entry downloads byte-identical, and the 12-08 copy of the old
  soak entry is an exact prefix of today's).
- **New or changed recordings:**
  - the previous soak entry, now closed at 39.7 h;
  - two short recordings (2 and 3.5 min) from the 2026-12-09 install and its daemon restarts;
  - the live re-soak entry, analyzed as a partial snapshot at 42.6 h.

## Results

- **Detectors:**
  - The parsers skipped 0 messages and reported 0 errors.
  - The seven template detectors raised 0 warnings, so the corpus is still free of false
    positives.
  - The only warnings came from the off-by-default `identity_disclosure` detector: 5 in all,
    one per IMSI attach.
  - The v2.2-branch checker produced the same warnings. With its reject-cause classifier, every
    reject now carries a cause.
- **Rejects:**
  - One install boot holds three Attach Request/Reject pairs within 12 s: cause #13, then #15
    twice, each on a different tracking area. The re-soak boot ended on #8.
  - The modem therefore retries after #13 and #15 (TS 24.301 lets it try another TA) and stops
    only after #8. The note "never retries" from 2026-12-08 applies to #8 alone.
  - Cause totals over the corpus: #8 x28, #15 x7, #13 x5, #11 x1.
- **Boot cell scan:**
  - In the first ~2 min after a restart, SIB1 shows 9 distinct cells over 6 TACs on bands 2,
    4, 13 and 66.
  - The device then stays on one band-66 carrier for the whole soak, with 0 serving-EARFCN
    switches after hour 0.
  - The serving cell's PCI is also used on a band-2 carrier.
  - The band-66 cell signals `freqBandIndicator = 64` in SIB1, with the real band in
    `freqBandIndicator-v9e0` / `multiBandInfoList-v9e0`.
- **ML1 (the T-OR-130 fields):**

  | | Old soak | Re-soak |
  |---|---|---|
  | Serving RSRP median | -108.1 dBm | -105.4 dBm |
  | Serving RSRQ median | -10.8 dB | -10.3 dB |
  | Serving RSSI median | -79.8 dBm | -77.8 dBm |
  | Neighbour reports (`0xB180`) per hour | 666 | 34 |

  - Every ML1 record is version 5.
  - Neighbour reports list 1 cell in 97-99% of cases and never more than 3, well under the
    32-cell cap.
  - The 15 serving samples below -19.5 dB RSRQ, down to about -26 dB, all came from weak cells
    during the boot scan and fall inside the accepted range.
- **MAC export (T-OR-131):**
  - The re-soak pcap holds 19,415 MAC-LTE frames, with 0 malformed and 0 expert errors in
    tshark.
  - 99.6% of them are P-RNTI paging. The remainder: 46 SI-RNTI, 25 C-RNTI and 2 RA-RNTI frames.
- **Volume:**

  | | Raw growth | `0xB17F` | `0xB114` | `0xB063` | `0xB0C0` | `0xB180` |
  |---|---|---|---|---|---|---|
  | Re-soak | 0.284 MB/h | 58% | 26% | 7.6% | 7.2% | 0.8% |
  | Old soak | 0.337 MB/h | 49% | 27% | 5.8% | 5.5% | 12.5% |

  - Compression averages 0.50 over the 39 entries of 10 kB or more (per entry 0.22-0.63), so
    the live entry grows about 0.15 MB/h on disk.
  - Restart recordings are 90-93% `0xB114` during cell search.
- **Paging:** 454-505 records per hour (414-454 messages), 100% S-TMSI, 0 IMSI paging. This
  matches the 2026-12-08 baseline (median 447/h).

## Implications (recorded on the tickets in ROADMAP.md)

1. **T-OR-171 (reject security phase):** no corpus reject has an Authentication Request or
   Security Mode Command between it and its Attach Request. A sequence rule ("no SMC since the
   attach this recording saw") can label such rejects pre-security without `0xB0EA`.
2. **T-OR-128 / T-OR-136:** a burst of #13/#15 rejects across several TAs at boot is benign.
   Make it a synthetic benign-sequence vector (test PLMN 001/01).
3. **T-OR-132:** the stationary grace window must cover the first-attach and cell-search phase
   (minutes, not 0.5 s). Key cells on (EARFCN, PCI) or the ECGI, never on PCI alone.
4. **T-OR-132 / T-OR-134:** band logic must read `freqBandIndicator-v9e0` /
   `multiBandInfoList-v9e0`.
5. **T-OR-137:**
   - In idle, `0xB063` duplicates the RRC paging log (6-8% of bytes).
   - `0xB17F` is the largest share of bytes.
   - `0xB180` volume swings 20x with serving strength, so size profiles across RSRP regimes.
6. **PERFORMANCE.md (v1.10.0 soak write-up, T-OR-167):** idle storage growth is about
   0.15 MB/h on disk (0.28-0.34 MB/h raw), so the device's free `/data` would last more than
   40 days at this rate.

Nothing in these recordings points to a fix needed in patches 0040-0049.
