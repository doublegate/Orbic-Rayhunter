#!/usr/bin/env bash
# edl-restore.sh -- restore ONE NAND partition from a verified full logical backup, over EDL, using
# QFirehose and the firehose programmer. Proven by a cold boot on `boot` (2026-12-22) and also run on
# SCRUB; nothing else has been restored this way. See docs/EDL-NAND-RECOVERY.md.
#
# Enter EDL fresh (Reset pinhole + Power) and run this first: a loader left resident by bkerler/edl
# makes QFirehose time out. QFirehose resets the unit when it finishes.
set -euo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=scripts/edl-lib.sh
. "$REPO/scripts/edl-lib.sh"

LOADERS="${ORX_EDL_LOADERS:-$REPO/backups/edl-loaders}"
QFIREHOSE="${ORX_QFIREHOSE:-$LOADERS/QFirehose_nippynetworks_fbbb4fee}"
PROGRAMMER="$LOADERS/fhprg_9x07_factory.mbn"

usage() {
  cat >&2 <<EOF
Usage: $0 <partition> <backup-dir> [--unproven] [--yes]
  <backup-dir>  full logical backup (all partitions + SHA256SUMS); every file is verified first and
                <backup-dir>/<partition>.bin is written
  --unproven    allow a partition other than boot or SCRUB
  --yes         do not ask for confirmation
Env: ORX_EDL_LOADERS (loader directory), ORX_QFIREHOSE (QFirehose binary)
EOF
  exit 2
}

[ $# -ge 2 ] || usage
PART="$1"; BACKUP="$2"; shift 2
UNPROVEN=0; YES=0
while [ $# -gt 0 ]; do
  case "$1" in
    --unproven) UNPROVEN=1 ;;
    --yes) YES=1 ;;
    *) echo "unknown argument: $1" >&2; usage ;;
  esac
  shift
done

case "$PART" in
  boot | SCRUB) ;;
  EFS2 | dynamic_nv | efs2_bak | sec)
    edl_die "refusing $PART: NV/EFS2-class writes are out of scope" ;;
  TZ | modem | system)
    edl_die "refusing $PART: it appears to contain bad blocks, so its logical image runs past the partition end" ;;
  SBL | MIBIB | RPM | aboot | misc | recovery | usrdata | recoveryfs)
    [ "$UNPROVEN" -eq 1 ] || edl_die "restoring $PART has never been tested; pass --unproven to go ahead" ;;
  *) edl_die "unknown partition '$PART'; known: ${!EDL_PART[*]}" ;;
esac

IFS=: read -r START_BLOCK NBLOCKS <<<"${EDL_PART[$PART]}"
START=$((START_BLOCK * EDL_PAGES_PER_BLOCK))
NUM=$((NBLOCKS * EDL_PAGES_PER_BLOCK))
IMG="$BACKUP/${PART,,}.bin"

[ -x "$QFIREHOSE" ] || edl_die "QFirehose not found or not executable: $QFIREHOSE (see re/edl-nand-write/QFIREHOSE-AND-LOADERS.md)"
edl_verify_sha "$PROGRAMMER" "$EDL_SHA_FIREHOSE"
echo "verifying the full backup in $BACKUP ..."
edl_verify_full_backup "$BACKUP"
SIZE="$(stat -c%s "$IMG")"
[ "$SIZE" -eq $((NBLOCKS * EDL_BLOCK_BYTES)) ] \
  || edl_die "$IMG is $SIZE B, expected $((NBLOCKS * EDL_BLOCK_BYTES)) B"
edl_require_edl

echo "About to ERASE and write $PART: blocks $START_BLOCK..$((START_BLOCK + NBLOCKS - 1)) from $IMG"
if [ "$YES" -ne 1 ]; then
  read -r -p "Proceed? [y/N] " answer || answer=""
  case "$answer" in y | Y) ;; *) echo "aborted" >&2; exit 1 ;; esac
fi

PKG="$(mktemp -d)"
trap 'rm -rf "$PKG"' EXIT
FH="$PKG/update/firehose"
mkdir -p "$FH"
cp "$PROGRAMMER" "$FH/prog_nand_firehose_9x07.mbn"
cp "$IMG" "$FH/image.bin"
GEOMETRY="PAGES_PER_BLOCK=\"$EDL_PAGES_PER_BLOCK\" SECTOR_SIZE_IN_BYTES=\"$EDL_PAGE_BYTES\" num_partition_sectors=\"$NUM\" physical_partition_number=\"0\" start_sector=\"$START\""
cat > "$FH/rawprogram_nand_restore.xml" <<XML
<?xml version="1.0" ?>
<data>
  <erase $GEOMETRY/>
  <program filename="image.bin" $GEOMETRY/>
</data>
XML

"$QFIREHOSE" -f "$PKG" -n 2>&1 | tee "$PKG/qfirehose.log" || edl_die "QFirehose failed; $PART may be erased or partly written"
grep -q 'Upgrade module successfully' "$PKG/qfirehose.log" \
  || edl_die "QFirehose did not report success; $PART may be erased or partly written"
echo "QFirehose reported success for $PART. Confirm that the unit cold-boots (05c6:f626)."
