# Erratum: the Orbic RC400L SoC is MDM9607, not MDM9207 (2026-12-06)

Dated correction to the research corpus. Several earlier `ref-docs/` notes identify the Orbic
RC400L's modem SoC as **Qualcomm MDM9207**. That is wrong: the SoC is **Qualcomm MDM9607**. Per the
immutable-corpus policy ([AGENTS.md](../AGENTS.md), module 40), this is landed as a new dated
erratum rather than by editing the earlier notes in place.

## Evidence

- **Kernel:** `uname -a` on the device reports `Linux mdm9607 3.18.48 ... armv7l` -- the machine
  name is `mdm9607`.
- **Device tree:** the board is `qcom,mdm9607-mtp` (recorded in
  [docs/DEVICE-PROFILE.md](../docs/DEVICE-PROFILE.md)).
- Both are authoritative for the running silicon. MDM9607 is a Cortex-A7 ARMv7 modem SoC; MDM9207 is
  a related but distinct part.

## Where "MDM9207" came from

The device's **USB product descriptor string** is the literal `MDM9207-MTP` (e.g.
`05c6:f626 ... "MDM9207-MTP _SN:<serial>"`). That string is a Qualcomm MTP reference-design label,
not the SoC part number. Early project notes took the chip name from that descriptor before the
on-device `uname` and device tree were read during the firmware RE.

## Scope of the correction

- The **literal USB descriptor string `MDM9207-MTP` is correct and unchanged** everywhere it
  documents the USB product string (e.g. `crates/orx-cli/src/usb.rs`, the USB-ID rows in
  `docs/DEVICE-PROFILE.md` and `docs/INSTALL.md`, and the `_SN:` note in `CHANGELOG.md`). Only the
  standalone SoC label `MDM9207` is wrong.
- The **project docs are not immutable**, so the standalone SoC label was corrected in place
  (README badge + support matrix, `AGENTS.md`, `docs/ARCHITECTURE.md`, `docs/DEVICE-PROFILE.md`,
  `docs/NAND-BACKUP.md`, the architecture/pipeline SVGs, `docs/upstream-reports/0001-*`, `ROADMAP.md`,
  `CHANGELOG.md`, and the comment/commit-message text in patches 0019/0021/0022/0030).
- The following **immutable `ref-docs/` notes still contain the standalone `MDM9207` SoC label**;
  read "MDM9607" wherever they say the SoC is MDM9207 (their `MDM9207-MTP` USB-string mentions stay
  literal): `orbic-rc400l-hardware.md`, `orbic-firmware-v1.2.0.md`, `qualcomm-diag-qmdl.md`,
  `rayhunter-install-orbic.md`, `rayhunter-upstream-overview.md`, `related-tools.md`,
  `community-installs.md`.

No functional impact: the kernel, toolchain target (`armv7-unknown-linux-musleabihf`) and every
on-device behaviour are unchanged; this corrects only the chip's part-number label.
