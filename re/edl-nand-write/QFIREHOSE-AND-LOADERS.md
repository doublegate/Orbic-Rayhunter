# QFirehose + EDL loaders — provenance, build, and why they are not committed

The EDL loaders and the QFirehose tool are **not committed to this repository**. They live in
gitignored `backups/edl-loaders/` (mirror to the off-repo backup). This file is the committed record
of what they are, where they come from, how to rebuild them, and their verification hashes, so the
recovery capability is reproducible without redistributing restricted/signed binaries.

Method and restore procedure: [`../../docs/EDL-NAND-RECOVERY.md`](../../docs/EDL-NAND-RECOVERY.md).

## Why not committed

- **Signed loaders** (`enprg_peek.bin`, `fhprg_9x07_factory.mbn`) are Qualcomm/OEM-signed `.mbn`/ELF
  images — proprietary blobs. The project rule is "no proprietary blobs / never commit firmware."
- **QFirehose** is **not open source.** Its `NOTICE` and every source header (Quectel Wireless
  Solutions) grant a license to "use, modify, distribute and publish the Software in **binary form**"
  to "customers of Quectel," and state: "Under no circumstances may customers … disclose any portion
  of the Software **in source code form**." So we must not commit or publish its source, and binary
  redistribution is customer-limited. We keep a locally-built copy for our own recovery use only.

## Files (in gitignored `backups/edl-loaders/`)

| File | SHA256 | Source / how to re-obtain |
|---|---|---|
| `enprg_peek.bin` | `8cd89982f77721021572d05aad0d9b1c5e822e8c8f4828abc5aaeb23fa4f5fcd` | bkerler **Loaders** repo, `qualcomm/patched/mdm9x07/` (HWID `000480e1…`, `…enprg_peek.bin`). Streaming/peek-poke loader: NAND read + 4-bit-ECC write. |
| `fhprg_9x07_factory.mbn` | `5bfdaffeac9d308f02da146cf04e671e157ccfaf20875d4b702697cc0a3b3a31` | HWID-matched factory **firehose programmer** (Sahara image id 0x7; firehose XML protocol; `[FLASH_INFO]`, `INSIDE HANDLE PROGRAM`). Configures the QPIC controller for **8-bit BCH** internally. This is the one that recovered the unit via QFirehose. |
| `prog_nand_firehose_9x07.mbn` (if present) | `2e32df166a2d67facf500db19e1b741d11d1f183aa8decb2c944319da88a41b6` | Generic 9x07 firehose programmer (from an EC25/MDM9607 firmware package). Alternative to the HWID-matched one. |
| `QFirehose_nippynetworks_fbbb4fee` | `1de5b1bacd8fb24e8ab0d5fe16e91ffb8e4ca671cfd688fa56981cd52aed384e` | Built locally — see below. |
| `qfirehose-src/` | — | QFirehose source kept for offline rebuild only (not redistributable). |

> Hashes verify the *exact* artifacts used. A different build of QFirehose will hash differently; that
> is fine as long as it is built from the pinned upstream commit below.

## Building QFirehose (offline-capable)

Upstream (open mirror of Quectel's source): `https://github.com/nippynetworks/qfirehose`
Pinned commit: **`fbbb4feeea19c265a1ed01d5eedf72e33974bac5`** (2024-12-09).
Fallback fork (battle-tested on mdm9607 / PinePhone EG25): `https://github.com/Biktorgj/qfirehose`.

```sh
git clone https://github.com/nippynetworks/qfirehose
cd qfirehose && git checkout fbbb4feeea19c265a1ed01d5eedf72e33974bac5
# upstream Makefile uses -Werror and trips a const-qualifier warning; drop it:
gcc -Wall -O1 -Wno-discarded-qualifiers \
    firehose_protocol.c qfirehose.c sahara.c usb_linux.c \
    stream_download_protocol.c md5.c usb2tcp.c \
    -o QFirehose_nippynetworks_fbbb4fee -lpthread -ldl
```

Put the result in `backups/edl-loaders/` under that name, which is what `scripts/edl-restore.sh`
looks for, or point `ORX_QFIREHOSE` at it.

No sudo is required on this workstation (a udev rule grants access to `05c6:9008`). Do **not** run the
prebuilt `QFirehose` binary shipped in the upstream repo — build from source.

## QFirehose invocation notes (see the recovery doc for full procedure)

- `QFirehose -f <pkgdir> -n` — `-f` package dir, `-n` skip MD5. Default storage is NAND.
- Package layout it discovers: `<pkgdir>/update/firehose/` containing `prog_nand_firehose_*.mbn`
  (or `prog_*.mbn`) + `rawprogram_*.xml` + the image(s) the rawprogram names.
- It handles a device already in `:9008`; the Quectel module-version check is non-fatal.
- It needs **fresh PBL Sahara** — run it first after each hardware EDL entry (a resident bkerler
  loader makes its Sahara time out). It auto-resets the device after flashing.
