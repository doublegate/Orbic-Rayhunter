#!/usr/bin/env bash
# edl-lib.sh -- shared constants and helpers for edl-restore.sh and edl-backup-oob.sh.
# Source it; do not execute it. See docs/EDL-NAND-RECOVERY.md.
# shellcheck disable=SC2034  # the constants are used by the scripts that source this file

if [ "${BASH_SOURCE[0]}" = "$0" ]; then echo "source this file; do not run it" >&2; exit 2; fi

EDL_PAGE_BYTES=4096
EDL_PAGES_PER_BLOCK=64
EDL_BLOCK_BYTES=$((EDL_PAGE_BYTES * EDL_PAGES_PER_BLOCK))      # 262144 logical bytes per block
EDL_RAW_BLOCK_BYTES=$((544 * 8 * EDL_PAGES_PER_BLOCK))         # 278528 raw bytes per block

# ORB400L_V1.2.0_BVZRT partition map, NAME=START_BLOCK:NBLOCKS (block = 256 KiB).
declare -A EDL_PART=(
  [SBL]=0:10 [MIBIB]=10:10 [EFS2]=20:48 [dynamic_nv]=68:5 [efs2_bak]=73:5 [TZ]=78:9 [RPM]=87:3
  [aboot]=90:5 [boot]=95:31 [SCRUB]=126:3 [modem]=129:223 [misc]=352:3 [recovery]=355:31
  [usrdata]=386:99 [recoveryfs]=485:99 [sec]=584:2 [system]=586:1462
)

EDL_SHA_STREAMING=8cd89982f77721021572d05aad0d9b1c5e822e8c8f4828abc5aaeb23fa4f5fcd
EDL_SHA_FIREHOSE=5bfdaffeac9d308f02da146cf04e671e157ccfaf20875d4b702697cc0a3b3a31

edl_die() { echo "error: $*" >&2; exit 1; }

edl_require_edl() {
  local usb count
  command -v lsusb >/dev/null 2>&1 || edl_die "lsusb not found (install usbutils)"
  usb="$(lsusb)" || edl_die "lsusb failed"
  count="$(grep -ci '05c6:9008' <<<"$usb" || true)"
  [ "$count" -ne 0 ] || edl_die "device not in EDL (05c6:9008)"
  [ "$count" -eq 1 ] || edl_die "$count devices are in EDL; attach only the one you mean"
}

edl_verify_sha() {   # <file> <expected-sha256>
  local got
  [ -f "$1" ] || edl_die "file not found: $1"
  got="$(sha256sum "$1")" || edl_die "cannot hash $1"
  [ "${got%% *}" = "$2" ] || edl_die "SHA256 mismatch for $1: got ${got%% *}, want $2"
}

# Print the lowercase checksum recorded for <partition>.bin in <dir>/SHA256SUMS; fail if there is none.
edl_manifest_sha() {   # <dir> <partition>
  local line
  line="$(grep -m 1 -E "^[0-9a-fA-F]{64} [ *](\./)?${2,,}\.bin\$" "$1/SHA256SUMS")" || return 1
  line="${line:0:64}"
  echo "${line,,}"
}

# A complete backup directory: SHA256SUMS has a checksum record for <partition>.bin (lowercase) for
# every partition in the map, each file has the partition's exact size, and every record verifies.
edl_verify_full_backup() {   # <dir>
  local name file size want
  [ -f "$1/SHA256SUMS" ] || edl_die "no SHA256SUMS in $1; a verified full backup is required"
  for name in "${!EDL_PART[@]}"; do
    file="${name,,}.bin"
    edl_manifest_sha "$1" "$name" >/dev/null \
      || edl_die "backup is incomplete: no checksum record for $file in $1/SHA256SUMS"
    [ -f "$1/$file" ] || edl_die "backup is incomplete: $1/$file is missing"
    size="$(stat -c%s "$1/$file")"
    want=$((${EDL_PART[$name]#*:} * EDL_BLOCK_BYTES))
    [ "$size" -eq "$want" ] || edl_die "$1/$file is $size B, expected $want B"
  done
  (cd -- "$1" && sha256sum --strict --quiet -c SHA256SUMS >&2) || edl_die "backup failed verification: $1"
}
