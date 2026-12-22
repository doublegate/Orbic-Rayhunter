# EDL NAND recovery: QFirehose, ECC and raw captures

Status: current. This is the spec for restoring the Orbic RC400L's NAND over EDL. It supersedes the
"streaming write is sufficient" implication in [`NAND-BACKUP.md`](NAND-BACKUP.md) and in the
write-path notes of [`FIRMWARE-MODIFICATION.md`](FIRMWARE-MODIFICATION.md). The dated incident record
is `ref-docs/orbic-edl-qfirehose-recovery-2026-12-22.md`.

| Capability | Evidence |
|---|---|
| QFirehose restore of `boot` | **Proven**: the bricked primary cold-booted afterwards (2026-12-22) |
| QFirehose write of `SCRUB` | Ran successfully; nothing boots from `SCRUB` |
| QFirehose restore of any other partition | Never tested |
| Raw capture (data + parity) of all 17 partitions | Captured; experimental, read-only |
| Restore from a raw capture | **Not available.** Not proven, so no tool is shipped (T-OR-240) |

The current `edl-restore.sh` is a hardened rewrite of the script used on the device. It is tested
against stub tools (`tests/edl-scripts.sh`) but has not itself run against the unit yet (T-OR-240). It
sends the same `<erase>` and `<program>` elements, with the same attributes, as the two successful runs
of 2026-12-22; only the file names in the package differ.

## TL;DR

- The device's bootROM/SBL/aboot read the **boot-class** partitions (`sbl`, `mibib`, `aboot`, `boot`,
  `recovery`) with **8-bit BCH ECC**. The NAND is a Toshiba `KSLCMBL2VA2M2A`, 512 MiB, 4096-B page
  (8×512-B sectors), 256-B OOB, 2-byte user-spare, BBM at spare+6, QPIC controller @ `0x079b0000`.
- The bkerler-`edl` **streaming/peek-poke writer** (`program_linout`, ported from qtools `w_linout`)
  emits **4-bit BCH ECC** on this chip and **cannot be forced to 8-bit from the host**: poking
  `NAND_DEV0_ECC_CFG = 0x42040D10` (13-parity-byte / 8-bit) sticks on read-back, but the controller's
  `PRG_PAGE_ALL` still writes 4-bit parity. Writing a boot-class partition this way **soft-bricks** the
  unit (aboot can't read the kernel → stuck at the "WELCOME" splash).
- **The fix is to write boot-class partitions over the Qualcomm firehose protocol, using a firehose
  programmer** (`*_fhprg_9x07*.mbn` / `prog_nand_firehose_9x07.mbn`). The programmer *firmware*
  configures the controller for 8-bit BCH internally, so logical images round-trip bootably.
- **QFirehose** (Quectel's tool) drives that correctly and **recovered the primary on 2026-12-22**.
  bkerler-`edl`'s own firehose client does **not** (its NAND `program` mis-commits — bkerler/edl #522),
  which is why earlier notes wrongly concluded "firehose is a dead end."
- A soft-bricked unit is **not** a dead unit: EDL (PBL, `05c6:9008`) is always reachable via the
  hardware combo regardless of boot state, `boot` *data* can be rewritten, and the filesystem/rootfs
  (where Rayhunter lives) is untouched by a `boot` rewrite.

## Why SCRUB "worked" but boot did not

`scrub` (blocks 126–128) is never read by the bootROM, so its wrong-strength ECC never mattered — the
streaming controller reads back its *own* 4-bit ECC fine, which made the write look proven. `boot`
(blocks 95–125) **is** read by aboot with 8-bit ECC, so the 4-bit parity is uncorrectable there. The
only safe use of the streaming writer is partitions that are never boot-ROM-read with 8-bit ECC.

## Diagnosis evidence (per-codeword page-0 OOB, same ELF data)

| Source | user-spare | ECC bytes | Strength |
|---|---|---|---|
| Factory `aboot` (untouched) | `0090a0b3` | `a5fb12f9250d763b8b8ed33a4c` (13 B) | 8-bit BCH |
| Streaming `program_linout` write | `ffffffff` | `9d5773c253f230` + zeros (7 B) | 4-bit BCH |
| QFirehose write (SCRUB marker) | `ffffffff` | `013cf80dc59fb93b8e9b598aea` (13 B) | **8-bit BCH** |

The 13-byte parity width (not the value, which is data-dependent) is the proof QFirehose writes the
factory strength.

## The 8-bit BCH ECC configuration (the "key")

The 8-bit config is **not** in the QFirehose host source — it sends only
`<configure MemoryName="nand" …/>` and `<program … SECTOR_SIZE_IN_BYTES/start_sector/num …/>` (page
geometry, no ECC). Nor is it a literal in the programmer `.mbn`: the programmer **probes the flash**
(`flash_get_info` / `[FLASH_INFO]` / `TargetCfg`, and supports `ecc_disabled`/`get_spare`) and derives
the config from its internal NAND table. The register set below (QPIC base `0x079b0000`) is what
bkerler `nand_setup` computes with `ecc_bit=8`; its `ECC_CFG` matches the factory example
(`m 79b0028 42040d10`). It was not read back from the controller while the programmer was running.

| Register | Offset | 8-bit BCH value | Meaning |
|---|---|---|---|
| `NAND_DEV0_CFG0` | `+0x20` | `0x290409C0` | 8 CW/page, UD_SIZE 516, 5 addr cycles, spare_size |
| `NAND_DEV0_CFG1` | `+0x24` | `0x08045D5C` | BAD_BLOCK_BYTE_NUM, recovery cycles, BCH enabled |
| `NAND_DEV0_ECC_CFG` | `+0x28` | `0x42040D10` | **ECC_MODE=1 (8-bit), PARITY=13 bytes**, UD 516 |
| `NAND_EBI2_ECC_BUF_CFG` | `+0xF0` | `0x203` | for UD_SIZE_BYTES=516 |

Geometry: 4096-B page, 8×512-B sectors, 2-byte user-spare, 13-byte BCH-8 parity, 256-B OOB total,
BBM at spare+6. **The `0x..0D..` nibble (13 = 0x0D parity bytes) is the 8-bit signature; 4-bit is
`0x..07..` (7 bytes).** Note: on this chip, *host* pokes of these registers do not make the streaming
`PRG_PAGE_ALL` path write 8-bit (the programmer firmware's write sequence is what honours them) — which
is exactly why the firehose programmer, not the streaming writer, is required.

## Tools and where they live (reproducible, in-project)

Signed Qualcomm/OEM loaders and the QFirehose binary/source are **not committed** — the project's
"no proprietary blobs / never commit firmware" rule, and QFirehose's license (binary-only,
customer-limited; source redistribution prohibited). They live in **gitignored `backups/edl-loaders/`**
(mirror to the off-repo backup):

| File (in `backups/edl-loaders/`) | SHA256 (16) | What |
|---|---|---|
| `enprg_peek.bin` | `8cd89982f7772102` | Streaming/peek-poke loader (bkerler Loaders, `mdm9x07`). Read + 4-bit write. |
| `fhprg_9x07_factory.mbn` | `5bfdaffeac9d308f` | **Firehose programmer** (HWID-matched). Does 8-bit BCH. Used for recovery. |
| `QFirehose_nippynetworks_fbbb4fee` | `1de5b1bacd8fb24e` | QFirehose built from source (see below). |
| `qfirehose-src/` | — | QFirehose source for offline rebuild (not redistributable). |

Provenance + build + license detail: [`../re/edl-nand-write/QFIREHOSE-AND-LOADERS.md`](../re/edl-nand-write/QFIREHOSE-AND-LOADERS.md).

Committed, open, in-repo tooling:

- `re/edl-nand-write/edl-streaming-direct-write*.patch` — the streaming 4-bit writer (SCRUB/non-boot only).
- `re/edl-nand-write/edl-streaming-rawoob-read.patch` — read-only raw capture for bkerler/edl (GPLv3;
  its README adds a no-commercial-use condition). Made against commit
  `2ce7cf2d8e7767e0d7f1bba9b25905a5095f85c4`; it also applies on top of either direct-write patch.
- `scripts/edl-restore.sh` — one-partition restore via QFirehose.
- `scripts/edl-backup-oob.sh` — raw capture of all 17 partitions (experimental).
- `scripts/edl-lib.sh` — the partition map, loader hashes and checks both scripts share.

## Recovery / restore procedures

### Operational facts that shape every procedure

- **EDL entry:** Reset-pinhole + Power until `lsusb` shows `05c6:9008`. This forces **fresh PBL
  Sahara** regardless of boot state.
- **QFirehose needs fresh PBL.** bkerler-`edl` leaves its loader **resident** and re-attaches to it;
  a device in that state makes QFirehose's Sahara time out. So **QFirehose must be the first tool to
  touch the device after each fresh EDL entry.** If its Sahara times out in ~10 s, re-enter EDL.
- **Every flash ends in a reset.** QFirehose issues `<power reset>`; with a broken `boot` the device
  then hangs at WELCOME → re-enter EDL for the next step. A healthy `boot` boots normally.
- **Sector math:** rawprogram XML uses `SECTOR_SIZE_IN_BYTES=4096` (= page). `start_sector =
  byte_offset / 4096 = block × 64`; `num_partition_sectors = length / 4096`. Known boot-class:
  `sbl` start 0 num 640 · `mibib` 640/640 · `aboot` 5760/320 · `boot` 6080/1984 ·
  `recovery` 22720/1984. (`scrub`, not boot-class: 8064/192.)

### Restore a partition with QFirehose

This writes a logical (no-OOB) image, and the programmer generates the 8-bit parity.

1. Have a verified full logical backup: every `<partition>.bin` plus `SHA256SUMS`.
2. Enter EDL fresh (`05c6:9008`) and run nothing else first.
3. `scripts/edl-restore.sh boot <backup-dir>`. It checks the programmer hash, and that every
   partition's image is present, has the right size and verifies. Then it asks before writing. Only
   the named partition is in the package.
4. The unit resets. For `boot`, confirm a cold boot (`05c6:f626`), the stock UI (302) and Rayhunter
   on `:8080`.

The script writes only `boot` and `SCRUB`, the targets
[`FIRMWARE-MODIFICATION.md`](FIRMWARE-MODIFICATION.md) allows and the only ones ever tested. It cannot
check two things, and says so before asking for confirmation: that the unit runs
`ORB400L_V1.2.0_BVZRT` (the block ranges are fixed), and that the target has no bad blocks. A logical
dump skips a bad block, so the image then ends with data from beyond the partition while still having
the right size.

On the primary, `modem` (block 42) and `system` (blocks 695, 950, 951; all partition-relative) have
blocks that read as all zeros in the raw capture, which looks like bad blocks. In `modem` the logical
image is shifted by one block from that point. Do not write those images back whole with any tool. No
such block was seen in the other partitions. (`TZ` and `efs2_bak` were listed here at first; that was
wrong, their images match the raw capture exactly.)

## Raw captures

`scripts/edl-backup-oob.sh` writes `backups/<date>-nand-rawoob/`: one `<name>.rawoob.bin` per
partition and, only if all 17 succeed, a `SHA256SUMS`. Set `ORX_EDL_CLONE` to a patched edl clone. The
2026-12-22 capture was made with an earlier version of the script and patch; the versions here add
checks and have not been re-run on the device.

Format: 8 codewords of 544 B per page (4352 B), read with ECC off. Codewords 0-6 hold 516 B of
logical data and codeword 7 holds 484 B; spare and parity follow.

Limits:

- **Not the complete OOB.** The last 13 B of every codeword are the same constant, even on erased
  pages, so they are not flash content. 531 B per codeword is real: 516 data, 13 parity, 2 spare. On
  flash a codeword is 532 B: the controller strips one bad-block marker byte and reports it separately.
- **Not ECC-corrected.** Expect scattered single-bit differences from the logical images.
- **Checkable offline.** The parity is BCH-8 over the 516 data bytes: `data * x^104 mod g(x)`, GF(2^13)
  with primitive polynomial `0x201b`, most significant bit first, no inversion.
- **Bad blocks are included**, while logical dumps skip them, so offsets differ after a bad block.

How the 2026-12-22 capture compares with the logical images of 2026-11-28:

- Every codeword in all 17 files passes the parity check or is correctable (at most 2 wrong bits), or
  is erased. All-zero codewords have all-zero parity, so the zero-reading blocks of `modem` and `system`
  pass too: a pass does not show that a block is good.
- `SBL`, `MIBIB`, `aboot`, `boot`, `SCRUB`, `recovery`, `sec`, `RPM`, `misc`, `dynamic_nv`, `efs2_bak`
  and `TZ`: identical after ECC correction.
- `modem` and `recoveryfs`: every UBI block matches to within 64 bits.
- `system` and `usrdata`: UBI blocks have moved and been rewritten since November, so they must be
  compared by UBI block number. Nearly all blocks with an unchanged sequence number match; two in
  `system` do not, which later in-place UBIFS appends could explain (not confirmed). Rewritten blocks
  cannot be checked this way.
- `boot`, `SCRUB`, `aboot`: identical data always has identical parity, apart from blank (all-FF)
  codewords in `aboot`, which occur both erased and programmed.

Whether a raw write restores correctly is **untested**. A raw write/read round trip matched on `SCRUB`,
but `SCRUB` held scrambled data by then, and the normal read that followed stopped at the partition
table without reading `SCRUB`. The streaming loader could not have settled it anyway: its normal read
only logs ECC errors at debug level. The deciding test is an 8-bit ECC read through the firehose
programmer. Until that passes, use the logical images for any restore.

### Bad-block check in the streaming writers

`check_block()` in bkerler/edl never reads the flash: it sets `NAND_FLASH_EXEC`, which is not a mapped
register (qtools, its origin, writes `nand_exec`). It would also look only at the first codeword, while
the marker on this layout is in the last. The hardened patch used it until 2026-12-22, so its pre-scan
could not detect anything. It now uses its own `block_is_bad()`, which works like the Linux driver for
this controller: ECC off, the read's status checked, the marker of the last codeword, first and second
page (where Linux expects markers on Toshiba SLC parts). It refuses to write if a register read fails or
if the controller is not set to this chip's 8-bit layout. That layout is what the 2026-12-22 captures
imply: they only decode with 532-byte codewords. If the check refuses on the device, the registers it
prints show the actual setup.

`tests/edl-bad-block.py` runs it against a simulated controller. It counts as proven once it flags a block
that is really bad on a device (T-OR-240).

The minimal `edl-streaming-direct-write.patch` is kept as it was run and still has the old check. Do not
use it to write anything but `SCRUB`.

## Do not re-derive

- Streaming writer = 4-bit only; **never** use it for `sbl`/`mibib`/`aboot`/`boot`/`recovery`.
- bkerler-`edl` firehose client NAND `program` is broken on this chip; use **QFirehose**.
- Never commit the loaders / QFirehose binary / QFirehose source to the public repo.
