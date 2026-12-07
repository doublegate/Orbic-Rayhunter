# Errata — orbic-nand-image-re-2026-11-28 (2026-12-07)

Dated corrections to [`orbic-nand-image-re-2026-11-28.md`](orbic-nand-image-re-2026-11-28.md),
raised in the PR #49 review and not fixed before that file merged. Per the `ref-docs/` immutability
rule the original is left intact; this supplement supersedes the parts named below. The partition
table itself stands: its 17 offsets and lengths were re-added on 2026-12-07 and are contiguous and
sum to exactly `0x20000000` (512 MiB).

## Erratum 1 — `du` size (supersedes the parenthesis on original line 33)

The original says `du` reports ~513 MiB "due to 4 KiB block rounding of 17 files". Every partition
length is a whole number of 256 KiB blocks, so file-block rounding adds nothing. `du -sh` prints
`513M` because its human-readable output rounds 512 MiB plus a few KiB (`SHA256SUMS` and the
directory entry) up to the next MiB.

## Erratum 2 — "secure-boot not enforced" (supersedes the `tz` row note, original line 61)

The original cites the `tz` string "APPS_MSA Secure status is not set" as showing secure boot is not
enforced. That string was found by static `strings` over the image; it exists in the binary whatever
the fuse state, so it is not evidence of anything. The evidence that does hold for EDL is the
unblown secure-boot fuse together with Sahara accepting a generic 9x07 loader (see
[`docs/NAND-BACKUP.md`](../docs/NAND-BACKUP.md)). And for the boot chain the conclusion was later
reversed: `aboot` enforces the boot-image signature regardless of the fuse (T-OR-094,
[`orbic-aboot-secure-boot-enforcement-2026-12-06.md`](orbic-aboot-secure-boot-enforcement-2026-12-06.md)).
Read "secure-boot not enforced" as "the EDL loader is not restricted by a blown fuse", nothing more.

## Erratum 3 — EFS2/NV partitions are not UBI (supersedes the heading on original line 67)

The section "Modem + filesystems (UBI partitions)" lists `efs2`, `efs2_bak` and `dynamic_nv`. On the
MDM9x07 those are raw NAND partitions holding the modem's EFS2 / NV data (the modem's own flash
filesystem), not UBI volumes; only the partitions the Linux side attaches with UBI (for
example `modem`, `usrdata` and `system`; see [`docs/DEVICE-PROFILE.md`](../docs/DEVICE-PROFILE.md))
are UBI. Treat the heading as "Modem + filesystems".

## Erratum 4 — `port-bridge(?)` (original line 84)

The `(?)` marks an unconfirmed binary name that was never resolved before the file merged. Treat
`port-bridge` as unverified; nothing in the project depends on it.

## Erratum 5 — "nothing phones home" (supersedes original lines 124-127)

The original says there is "no standalone FOTA daemon" and "nothing phones home unless the web flow
is invoked". The first part is wrong for this build: the OMA-DM updater binaries `oma_dm`,
`dmclient` and `mdm-daemon` are present, which is why the T-OR-018 block renames them to
`.orx-disabled` ([`docs/STOCK-HARDENING.md`](../docs/STOCK-HARDENING.md)). The `fota_cfg.xml`
settings described in the original do keep the web-driven FOTA flow idle by default, but that is
one path, not the device's whole update surface; the carrier can also push an OMA-DM session under
an active SIM (unverified here; T-OR-150), and the web UI's local firmware upload is a separate gap
(T-OR-175).
