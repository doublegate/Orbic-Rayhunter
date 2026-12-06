# Rayhunter upstream + ecosystem survey (2026-12-06)

Research synthesis for the v2.1.0->v3.0.0 program: what EFForg/rayhunter has in flight, which
branches/forks to adopt or track, and which ecosystem capabilities map to our tickets. Untrusted
third-party data, reference only. Upstream pinned here at v0.13.0; this surveys `main` + branches
ahead of it **as of 2026-12-06**. Unmerged branches (`jacklund-wifi-based-heuristics`, `fix-81-2`,
`fix-457`) and fork ahead-counts (`holdTheDoorHoid`) drift or disappear after rebases -- **record the
exact surveyed commit SHA when a branch is actually adopted** (T-OR-130/131/159/165) so the adoption
is reproducible; the names below are pointers, not pins.

## Upstream `main` recent direction

New/merged on main beyond v0.13.0: `sim-home-plmn` (home PLMN from SIM to cut `imsi_requested` FPs),
`lte_lpp` info-only analyzer (#1184), post-auth IMEISV handling (#1193), GUI installer, bulk
recording actions (#1205). Pinned roadmap issue is **#990**.

## Unmerged branches (adopt / track)

| Branch | PR | What | For us |
|---|---|---|---|
| `jacklund-wifi-based-heuristics` | #1185 OPEN | Wi-Fi scan + `wifi_oui_analyzer` (BSSID OUI vs known IMSI-catcher vendors); **refactors the heuristic harness into a single `main` harness that can be fed non-DIAG messages** | **Adopt the harness refactor (T-OR-127)**; Wi-Fi OUI itself -> T-OR-159 (needs `nl80211` scan on RC400L) |
| `fix-81` / `fix-81-2` | #81 | LTE RSRP/RSRQ/RSSI/PCI/EARFCN from ML1; `fix-81-2` adds **0xB17F/0xB180** (serving+neighbour) and modularizes `lib/diag` | **Adopt `fix-81-2` (T-OR-130)** -- raw inputs for the signal heuristics |
| `fix-457` | #457 | LTE MAC DL/UL parsing -> GSMTAP/PCAP (foxhunting) | **Adopt (T-OR-131)** |
| `wifi-station-replacement` | #1125 CLOSED | Replace `iw`/`wpa_cli`/`wpa_supplicant` with in-process netlink (shrinks payload) | Track; adopt the netlink parts (armv7-friendly), avoid the `shuli`/aws-lc path |
| `inseego` | #615 | Inseego MiFi X Pro via FFS-Diag (different SoC class) | Track only |
| `no-adb-auth` | #586 | Spike: drop ADB auth during install | Low; informs installer posture |
| `auto-fb` | -- | Dynamic framebuffer / `generic_framebuffer` refactor | Medium for platform; very stale |
| `faq-sim-update` | #1182 OPEN | Docs (no-NAS heuristic FAQ) | Mirror into our FAQ |

## Open issues -> our tickets

- #1139 "refactor analysis format to permit >1 event per (analyzer,msg)" -> **T-OR-126** (structural
  blocker for scoring + multi-flag).
- #756 Timing-Advance abnormality (>2 sigma) -> **T-OR-135**.
- #1072 -> PR #1184 LPP location-tracking info heuristic -> adopt in T-OR-136 area.
- #1013 push 2G/3G into PCAP via GSMTAP -> **T-OR-140**.
- #984 opt-in HTTP tap of raw `/dev/diag` for concurrent QCSuper/SCAT (avoids single-consumer EBUSY)
  -> **T-OR-141**.
- #971/#1047 GPS intake + #1133 per-recording metadata -> **T-OR-144**; #736 finder/proximity mode ->
  **T-OR-161**.
- #1129 "RC400L docs wrongly claim 5G -- it is not 5G" -> **T-OR-129** (and corrected in our docs).
- #1202/#1205 bulk recording retention/rotation/download; #903/#1198 i18n/old-browser; #914 UI
  levels/custom PNGs; #916 keep-screen-on; #880 full Wi-Fi disable -> **T-OR-163** (and T-OR-152 for
  keep-screen-on). #990 plugin architecture -> **T-OR-164**.

## Notable forks

- **holdTheDoorHoid/rayhunter** (231 ahead): plain-language explanation per heuristic (compile error
  if missing), analyzer-settings UX, framebuffer bug fixes, and a `start()` wrapper that emits
  `Paused` when the analyzer fn fails (fail-visible). **Mine for T-OR-162** (explanation + fail-visible
  patterns). <https://github.com/holdTheDoorHoid/rayhunter>
- **m0veax/rayhunter-tplink-m7350** (24*): TP-Link porting fork, mostly upstreamed -- historical
  device-port reference. Other forks are PR-staging clones with no forward divergence.

## Related detection projects (capabilities Rayhunter lacks)

See [css-detection-sota-2026-12-06.md](css-detection-sota-2026-12-06.md) for the detection detail.
Tooling parity targets: **SCAT** (Qualcomm/Samsung/HiSilicon DIAG -> GSMTAP/PCAP, incl. 5G NR and LTE
MAC/PDCP) and **QCSuper** (`--wireshark-live`) define the parsing/interop frontier -> T-OR-141/146.
**MobileInsight** (cross-layer analyzer taxonomy) is a reference catalog, not portable to MDM9207.

## Sources

- EFForg/rayhunter branches/PRs/issues cited inline (#990, #1000/#1185, #1139, #1013, #984, #756,
  #1072/#1184, #1129, #615, #457, #81, #736, #1202/#1205, #903/#1198, #914, #916, #880, #1125).
- SCAT -- <https://github.com/fgsect/scat> ; QCSuper -- <https://github.com/P1sec/QCSuper>
- SnoopSnitch -- <https://opensource.srlabs.de/projects/snoopsnitch> ; Crocodile Hunter (archived) --
  <https://github.com/EFForg/crocodilehunter>
