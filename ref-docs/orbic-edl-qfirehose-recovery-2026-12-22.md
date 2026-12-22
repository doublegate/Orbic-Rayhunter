# Orbic RC400L — EDL boot brick and QFirehose recovery (2026-12-22)

Immutable dated record. The living spec/procedure is [`../docs/EDL-NAND-RECOVERY.md`](../docs/EDL-NAND-RECOVERY.md);
tool provenance is [`../re/edl-nand-write/QFIREHOSE-AND-LOADERS.md`](../re/edl-nand-write/QFIREHOSE-AND-LOADERS.md).
Corrections to this file go in a new dated supplement, not here.

## What happened

During the T-OR-147 Step-3 drill (induce a `boot`-class failure → restore → cold-boot), run on the
**primary** (serial redacted) rather than a spare at the owner's direction, the hardened streaming
writer (`program_linout`, qtools `w_linout` port) wrote the factory `boot.bin` back to `boot` (blocks
95–125). The write and controller read-back were self-consistent, but after `edl reset` the unit hung
at the "WELCOME" splash through repeated power cycles. The primary was soft-bricked but remained fully
reachable in EDL (`05c6:9008`) via Reset-pinhole+Power. It was recovered the same day.

## Root cause

The bkerler-`edl` streaming/peek-poke writer emits **4-bit BCH ECC** (7-byte parity) on this chip;
the factory wrote the boot-class partitions with **8-bit BCH** (13-byte parity). aboot reads `boot`
with 8-bit ECC and could not correct the 4-bit-encoded pages → kernel load failed. Proven on the
unused `scrub` partition by writing identical ELF data and comparing page-0 OOB to the untouched
factory `aboot`:

- Factory `aboot`: user-spare `0090a0b3` + `a5fb12f9250d763b8b8ed33a4c` (13 ECC bytes).
- Streaming write: user-spare `ffffffff` + `9d5773c253f230`+zeros (7 ECC bytes).

bkerler's `nand_setup` ended up with `ecc_bit = 4`. For Toshiba it picks 8-bit only when
`nandid == 0x2690AC98`; the device's own dmesg reports `0x2690ac98`, so why detection fell back to
4-bit here was not established. Forcing 8-bit
made `nand_setup` compute the correct `NAND_DEV0_ECC_CFG = 0x42040D10`, and a direct `mempoke` of that
register **stuck** on read-back — but the controller's `PRG_PAGE_ALL` still wrote 4-bit parity, and a
`CFG0` geometry poke was partially rejected. Four host-side attempts to force 8-bit all failed: the
streaming/nandprg path cannot produce 8-bit BCH on this chip from the host.

## The fix

Write boot-class partitions over the **firehose** protocol, where the programmer *firmware* configures
the controller for 8-bit BCH. The HWID-matched factory firehose programmer `fhprg_9x07_factory.mbn`
does this; **QFirehose** drives it correctly. bkerler-`edl`'s own firehose client does not (NAND
`program` mis-commits — bkerler/edl #522), which is why earlier notes called firehose a dead end.

Confirmed on `scrub` first: a QFirehose `<program>` write produced 13-byte (8-bit) ECC
(`013cf80dc59fb93b8e9b598aea`). Then QFirehose wrote the factory `boot.bin` to `boot`
(`start_sector 6080`, `num 1984`): `100% 8126464/8126464`, `Upgrade module successfully`. The unit
cold-booted to normal mode (`05c6:f626`); stock UI → 302; **Rayhunter `:8080` → 308 (it lives in
rootfs, untouched by the `boot` rewrite)**. Fully recovered.

## External references that guided the recovery

- `defencore/tech_documentation` doc `002-quectel-ec25-firmware-flashing.md` — confirmed the exact
  chip (Toshiba `KSLCMBL2VA2M2A`, 8-bit BCH, 2-byte spare, BBM spare+6) and the factory QFirehose +
  `prog_nand_firehose_9x07.mbn` procedure for this MDM9607/9x07 NAND.
- `wiki.pine64.org/wiki/PineModems` — confirmed `qfirehose -f <dir>` with the device in EDL is the
  recovery procedure for this SoC family, and that LK/aboot "allows flashing unsigned images but won't
  boot them, soft-bricking the modem until you enter EDL mode" (exactly this incident's behaviour).
- `github.com/nippynetworks/qfirehose` (pinned `fbbb4fee`) — the QFirehose build used.
  `github.com/Biktorgj/qfirehose` — fallback fork.

## Decisions / lessons

- The streaming "EDL NAND write PROVEN" result (T-OR-147 Step 2) is valid **only** for partitions the
  bootROM never reads with 8-bit ECC (e.g. `scrub`). Boot-class writes require QFirehose/firehose.
- Operational: QFirehose needs **fresh PBL Sahara** and must be the first tool after each EDL entry
  (bkerler leaves a resident loader); every flash auto-resets.
- A raw capture of all 17 partitions (data plus parity, ECC off) was taken afterwards. It is not the
  complete OOB, and restoring from it is not proven: a raw write/read round trip matched on `scrub`,
  but the ECC-on read afterwards failed. Details: `../docs/EDL-NAND-RECOVERY.md`.
- Owner decision stands that T-OR-147 drills may run on the primary; the spare-first policy remains the
  documented default and would have contained this to a spare.
