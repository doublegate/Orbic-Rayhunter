#!/usr/bin/env bash
# edl-backup-oob.sh -- EXPERIMENTAL: read every NAND partition raw (ECC off, data plus BCH parity),
# one <name>.rawoob.bin per partition. Read-only. There is no tested way to restore from the result:
# the logical images (docs/NAND-BACKUP.md) are the restore source. See docs/EDL-NAND-RECOVERY.md for
# the format and its limits.
#
# Needs a bkerler/edl clone with re/edl-nand-write/edl-streaming-rawoob-read.patch applied, and the
# device in EDL (05c6:9008).
set -euo pipefail
umask 077   # the dumps hold identifiers, calibration data and credentials
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=scripts/edl-lib.sh
. "$REPO/scripts/edl-lib.sh"

if [ $# -gt 1 ] || [[ "${1:-}" == -* ]]; then
  echo "Usage: ORX_EDL_CLONE=<edl clone> $0 [output-dir]" >&2; exit 2
fi
EDL="${ORX_EDL_CLONE:-}"
LOADER="${ORX_EDL_LOADERS:-$REPO/backups/edl-loaders}/enprg_peek.bin"
OUT="${1:-$REPO/backups/$(date +%Y-%m-%d)-nand-rawoob}"

# Small and boot-critical partitions first, the slow large ones last.
ORDER=(SBL MIBIB aboot boot SCRUB recovery sec RPM misc dynamic_nv efs2_bak TZ EFS2 modem usrdata
  recoveryfs system)
[ ${#ORDER[@]} -eq ${#EDL_PART[@]} ] || edl_die "ORDER and EDL_PART list different partitions"

[ -n "$EDL" ] || edl_die "set ORX_EDL_CLONE to a patched bkerler/edl clone"
grep -qs 'ORX_RAWOOB' "$EDL/edlclient/Library/streaming_client.py" \
  || edl_die "$EDL is not an edl clone with edl-streaming-rawoob-read.patch applied"
edl_verify_sha "$LOADER" "$EDL_SHA_STREAMING"
[ ! -e "$OUT" ] || edl_die "output already exists: $OUT"
edl_require_edl
mkdir -p "$OUT"

python3 "$EDL/edl.py" printgpt --loader="$LOADER" --memory=nand > "$OUT/partition-map.txt" 2>&1 \
  || edl_die "printgpt failed; see $OUT/partition-map.txt"
for name in "${ORDER[@]}"; do
  IFS=: read -r start count <<<"${EDL_PART[$name]}"
  offset="$(printf '%08X' $((start * EDL_BLOCK_BYTES)))"
  length="$(printf '%08X' $((count * EDL_BLOCK_BYTES)))"
  awk -v n="$name" -v o="$offset" -v l="$length" \
    '$1 == n && toupper($2) == o && toupper($3) == l { found = 1 } END { exit !found }' \
    "$OUT/partition-map.txt" || edl_die "the device's map does not match the built-in one for $name; see $OUT/partition-map.txt"
done

failed=()
for name in "${ORDER[@]}"; do
  IFS=: read -r start count <<<"${EDL_PART[$name]}"
  file="$OUT/$name.rawoob.bin"
  want=$((count * EDL_RAW_BLOCK_BYTES))
  echo "reading $name (blocks $start:$count)"
  # edl.py can exit 0 after a failed command, so also require its completion line and the exact size.
  if ORX_RAWOOB=1 python3 -u "$EDL/edl.py" r "$start:$count" "$file" --loader="$LOADER" --memory=nand 2>&1 \
      | tee "$OUT/$name.log" \
    && grep -q 'RAWOOB done' "$OUT/$name.log" && [ -f "$file" ] && [ "$(stat -c%s "$file")" -eq "$want" ]; then
    echo "  $want B"
  else
    echo "  FAILED: $name (see $OUT/$name.log)" >&2
    failed+=("$name")
  fi
done

[ ${#failed[@]} -eq 0 ] || edl_die "incomplete capture, no SHA256SUMS written; failed: ${failed[*]}"
(cd "$OUT" && sha256sum ./*.rawoob.bin > SHA256SUMS)
echo "captured ${#ORDER[@]} partitions in $OUT; copy the directory off this machine"
