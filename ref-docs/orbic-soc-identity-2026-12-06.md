# Erratum: the Orbic RC400L SoC is MDM9207 (2026-12-06)

Dated correction to the research corpus, resolving a long-standing MDM9207-vs-MDM9607 inconsistency
in the project's own notes. **The device self-identifies as Qualcomm MDM9207.** A same-day attempt
to "correct" the label to MDM9607 (PR #62, based on the kernel `uname` and device-tree names) was
**reverted** after on-device verification; this erratum records the authoritative evidence and the
standardization decision, and supersedes the withdrawn `orbic-soc-mdm9607-errata` note.

## On-device authoritative evidence (read 2026-12-06 over the `:24` root shell)

`/sys/devices/soc0/` (Qualcomm `socinfo`, populated from the hardware SoC-ID register by the boot
firmware):

```text
soc_id   = 297
machine  = MDM9207
family   = Snapdragon
vendor   = Qualcomm
raw_id   = 72
build_id = 9x07A-LAATANAZA-40000000
```

Plus the USB product descriptor (set by the modem firmware): `05c6:f626 "MDM9207-MTP _SN:<serial>"`.

**Two independent device-firmware sources (socinfo `machine` + USB descriptor) report MDM9207.**

## The counter-evidence (weaker; software build labels)

- `uname -a` -> `Linux mdm9607 3.18.48 ... armv7l` (the kernel's machine/CONFIG label).
- Device tree: model `Qualcomm Technologies, Inc. MDM 9607 MTP`, compatible
  `qcom,mdm9607-mtp qcom,mdm9607 qcom,mtp` (the dtb author's label).

## Analysis and decision

MDM9207 and MDM9607 are the same Qualcomm **9x07** family (the firehose loader
`prog_nand_firehose_9x07.mbn` and `build_id 9x07A...` name only the family). The `socinfo` `machine`
string is derived from the chip's hardware SoC-ID register (the device's own self-identification);
`uname`/DT strings are build-time software labels that this vendor BSP left on the generic
"mdm9607" platform name. When the hardware self-ID disagrees with a build label, the hardware
self-ID wins.

**The project standardizes on "MDM9207"** (matching the socinfo `machine`, the USB descriptor, and
the project's original convention). The literal USB string `MDM9207-MTP` is, and always was,
correct. This reverts the 2026-12-06 rename to MDM9607.

## Scope / known residual references to reconcile

The following still say "MDM9607"; they refer to the same 9x07-family part and are reconciled to
"MDM9207" at their next regeneration/rewrite (immutable `ref-docs/` are not edited in place):

- immutable RE corpus: `orbic-rc400l-hardware.md`, `orbic-firmware-v1.2.0.md`,
  `orbic-nand-deep-re-2026-11-28.md` (the 2026-11-28 RE concluded "MDM9607" from `uname`/DT);
- the merged v1.7.0 `patches/0033-*` (`daemon/src/auth.rs` comment) -- a cosmetic comment, to be
  corrected when that patch is next regenerated.

No functional impact: kernel (Linux 3.18.48 armv7l), toolchain target
(`armv7-unknown-linux-musleabihf`) and all on-device behaviour are unchanged; this concerns only the
chip's part-number label.
