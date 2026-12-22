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
Usage: $0 boot|SCRUB <backup-dir> [--yes]
  <backup-dir>  this unit's full logical backup (all partitions + SHA256SUMS). Every file is verified
                first, then boot.bin or scrub.bin is written
  --yes         do not ask for confirmation
Env: ORX_EDL_LOADERS (loader directory), ORX_QFIREHOSE (QFirehose binary)
EOF
  exit 2
}

[ $# -ge 2 ] || usage
PART="$1"; BACKUP="$2"; shift 2
[[ "$BACKUP" != -* ]] || BACKUP="./$BACKUP"
[ "$PART" != scrub ] || PART=SCRUB
YES=0
while [ $# -gt 0 ]; do
  case "$1" in
    --yes) YES=1 ;;
    *) echo "unknown argument: $1" >&2; usage ;;
  esac
  shift
done

# The only writable targets under docs/FIRMWARE-MODIFICATION.md, and the only ones ever tested.
case "$PART" in
  boot | SCRUB) ;;
  *)
    if [ -z "$PART" ] || [ -z "${EDL_PART[$PART]:-}" ]; then edl_die "unknown partition '$PART'"; fi
    edl_die "refusing $PART: only boot and SCRUB may be written (see docs/EDL-NAND-RECOVERY.md)" ;;
esac

IFS=: read -r START_BLOCK NBLOCKS <<<"${EDL_PART[$PART]}"
START=$((START_BLOCK * EDL_PAGES_PER_BLOCK))
NUM=$((NBLOCKS * EDL_PAGES_PER_BLOCK))
IMG="$BACKUP/${PART,,}.bin"

[ -x "$QFIREHOSE" ] || edl_die "QFirehose not found or not executable: $QFIREHOSE (see re/edl-nand-write/QFIREHOSE-AND-LOADERS.md)"
edl_verify_sha "$PROGRAMMER" "$EDL_SHA_FIREHOSE"
echo "verifying the full backup in $BACKUP ..."
edl_verify_full_backup "$BACKUP"
IMG_SHA="$(edl_manifest_sha "$BACKUP" "$PART")"
edl_require_edl

echo "About to ERASE and write $PART: blocks $START_BLOCK..$((START_BLOCK + NBLOCKS - 1)) from $IMG"
echo "This range is fixed for firmware ORB400L_V1.2.0_BVZRT and is not checked against the device."
echo "The image must come from this same unit, whose $PART must have no bad blocks."
if [ "$YES" -ne 1 ]; then
  read -r -p "Proceed? [y/N] " answer || answer=""
  case "$answer" in y | Y) ;; *) echo "aborted" >&2; exit 1 ;; esac
  edl_require_edl   # the attached devices may have changed while the prompt was open
fi

PKG="$(mktemp -d)"
trap 'rm -rf "$PKG"' EXIT
LOG="$(mktemp --tmpdir edl-restore-XXXXXX.log)"   # kept, for diagnosis
FH="$PKG/update/firehose"
mkdir -p "$FH"
cp "$PROGRAMMER" "$FH/prog_nand_firehose_9x07.mbn"
cp "$IMG" "$FH/image.bin"
# The files could have changed while the prompt was open, so check the staged copies too.
edl_verify_sha "$FH/prog_nand_firehose_9x07.mbn" "$EDL_SHA_FIREHOSE"
edl_verify_sha "$FH/image.bin" "$IMG_SHA"
GEOMETRY="PAGES_PER_BLOCK=\"$EDL_PAGES_PER_BLOCK\" SECTOR_SIZE_IN_BYTES=\"$EDL_PAGE_BYTES\" num_partition_sectors=\"$NUM\" physical_partition_number=\"0\" start_sector=\"$START\""
cat > "$FH/rawprogram_nand_restore.xml" <<XML
<?xml version="1.0" ?>
<data>
  <erase $GEOMETRY/>
  <program filename="image.bin" $GEOMETRY/>
</data>
XML

"$QFIREHOSE" -f "$PKG" -n 2>&1 | tee "$LOG" \
  || edl_die "QFirehose failed; $PART may be erased or partly written (log: $LOG)"
grep -q 'Upgrade module successfully' "$LOG" \
  || edl_die "QFirehose did not report success; $PART may be erased or partly written (log: $LOG)"
echo "QFirehose reported success for $PART. Confirm that the unit cold-boots (05c6:f626). Log: $LOG"
