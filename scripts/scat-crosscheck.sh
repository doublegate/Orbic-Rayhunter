#!/usr/bin/env bash
# T-OR-093: cross-decode a sample of QMDL recordings with SCAT and compare the
# message count against our patched rayhunter-check parser (a regression check
# that catches our parser silently dropping or mis-framing DIAG messages).
#
# Usage: scripts/scat-crosscheck.sh <qmdl-or-dir> [options]
#   <qmdl-or-dir>        a .qmdl file, or a directory of them (e.g. a pull archive)
#   --scat <cmd>         SCAT command (default: auto-detect scat / scat.py / python3 -m scat)
#   --check-bin <path>   rayhunter-check binary (default: dist/rayhunter-check)
#   --tolerance <pct>    max allowed count divergence, percent (default: 5)
#
# SCAT: fgsect/scat, offline replay `scat -t qc -d <dump.qmdl> -F <out.pcap>`.
# The pcap packet count (via tshark or capinfos) is compared to the number of
# analysis rows rayhunter-check emits for the same QMDL.
#
# Degrades gracefully: if SCAT, rayhunter-check, or a pcap counter is not
# installed, the script prints a SKIP line and exits 0 (so CI stays green where
# the external tools are unavailable, e.g. this workstation has no SCAT).
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

target=""
scat_cmd=""
check_bin=""
tolerance=5

need_arg() { [ "$2" -ge 2 ] || { echo "error: $1 needs a value" >&2; exit 2; }; }
while [ $# -gt 0 ]; do
  case "$1" in
    --scat) need_arg "$1" "$#"; scat_cmd="$2"; shift 2 ;;
    --check-bin) need_arg "$1" "$#"; check_bin="$2"; shift 2 ;;
    --tolerance) need_arg "$1" "$#"; tolerance="$2"; shift 2 ;;
    -*) echo "unknown option: $1" >&2; exit 2 ;;
    *) target="$1"; shift ;;
  esac
done

if [ -z "$target" ]; then
  echo "usage: scripts/scat-crosscheck.sh <qmdl-or-dir> [--scat <cmd>] [--check-bin <path>] [--tolerance <pct>]" >&2
  exit 2
fi
# --tolerance must be a non-negative integer; otherwise `[ "$pct" -gt "$tolerance" ]`
# inside an `if` would error (exit 2) and be read as false, silently passing a
# real divergence.
case "$tolerance" in
  ''|*[!0-9]*) echo "error: --tolerance must be a non-negative integer (got: $tolerance)" >&2; exit 2 ;;
esac

# Resolve SCAT into an argv ARRAY (so "python3 -m scat" word-splits correctly
# and a path with spaces stays intact -- never an unquoted expansion).
scat_argv=()
if [ -n "$scat_cmd" ]; then
  read -r -a scat_argv <<< "$scat_cmd"
elif command -v scat >/dev/null 2>&1; then
  scat_argv=(scat)
elif command -v scat.py >/dev/null 2>&1; then
  scat_argv=(scat.py)
elif python3 -c "import scat" >/dev/null 2>&1; then
  scat_argv=(python3 -m scat)
fi

# Resolve rayhunter-check (same locations as `orx reanalyze`).
if [ -z "$check_bin" ]; then
  if [ -x "$root/build/rayhunter/target/release/rayhunter-check" ]; then
    check_bin="$root/build/rayhunter/target/release/rayhunter-check"
  elif [ -x "$root/dist/rayhunter-check" ]; then
    check_bin="$root/dist/rayhunter-check"
  elif command -v rayhunter-check >/dev/null 2>&1; then
    check_bin="rayhunter-check"
  fi
fi

# Resolve a pcap packet counter.
pcap_count() {
  local pcap="$1"
  if command -v tshark >/dev/null 2>&1; then
    tshark -r "$pcap" 2>/dev/null | wc -l | tr -d ' '
  elif command -v capinfos >/dev/null 2>&1; then
    # -M = machine-readable (plain integer); WITHOUT it capinfos SI-formats large
    # counts (e.g. "181 k"), which would parse to a bogus value.
    capinfos -M -c "$pcap" 2>/dev/null \
      | awk 'tolower($0) ~ /number of packets/ {v=$NF; gsub(/[^0-9]/,"",v); print v; exit}'
  else
    echo "NOCOUNTER"
  fi
}

if [ "${#scat_argv[@]}" -eq 0 ]; then
  echo "SKIP: SCAT not installed (fgsect/scat); install it to run the cross-decode regression check."
  exit 0
fi
if [ -z "$check_bin" ]; then
  echo "SKIP: rayhunter-check not found; build it with 'cargo build --release -p rayhunter-check --manifest-path build/rayhunter/Cargo.toml' (after scripts/apply-patches.sh) or pass --check-bin <path>."
  exit 0
fi
if [ "$(pcap_count /dev/null 2>/dev/null || true)" = "NOCOUNTER" ]; then
  echo "SKIP: no pcap packet counter (install wireshark/tshark or capinfos)."
  exit 0
fi

# Collect QMDL targets.
qmdls=()
if [ -d "$target" ]; then
  while IFS= read -r f; do qmdls+=("$f"); done < <(find "$target" -maxdepth 1 -type f -name '*.qmdl' | sort)
elif [ -f "$target" ]; then
  qmdls+=("$target")
else
  echo "error: $target is not a file or directory" >&2
  exit 2
fi

if [ "${#qmdls[@]}" -eq 0 ]; then
  echo "SKIP: no .qmdl files under $target"
  exit 0
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

echo "scat-crosscheck: SCAT='${scat_argv[*]}' check='$check_bin' tolerance=${tolerance}%"
printf '%-32s %12s %12s %8s %s\n' "recording" "rayhunter" "scat" "delta%" "verdict"

fails=0
for q in "${qmdls[@]}"; do
  name="$(basename "$q")"
  nd="$tmp/report.ndjson"
  pcap="$tmp/out.pcap"
  # Clear per-iteration outputs so a tool failure can never be scored against a
  # previous recording's stale file (no fail-open on stale data).
  rm -f "$nd" "$pcap"

  # Our parser: analysis rows = report lines minus the 1 metadata line. A failed
  # run is an explicit error for this recording, not a silent zero.
  if ! "$check_bin" -p "$q" -j "$nd" -q >/dev/null 2>&1 || [ ! -s "$nd" ]; then
    printf '%-32s %12s %12s %8s %s\n' "$name" "-" "-" "-" "ERROR(rayhunter-check)"
    fails=$(( fails + 1 ))
    continue
  fi
  lines="$(wc -l < "$nd" | tr -d ' ')"
  our=$(( lines > 0 ? lines - 1 : 0 ))

  # SCAT: decode to pcap, count packets.
  if ! "${scat_argv[@]}" -t qc -d "$q" -F "$pcap" >/dev/null 2>&1 || [ ! -s "$pcap" ]; then
    printf '%-32s %12s %12s %8s %s\n' "$name" "$our" "-" "-" "ERROR(scat)"
    fails=$(( fails + 1 ))
    continue
  fi
  scat="$(pcap_count "$pcap")"
  # An empty/non-numeric count is a COUNTER error, not a real zero -- flag it
  # rather than coercing to 0 (which would fabricate a bogus comparison).
  case "$scat" in
    ''|*[!0-9]*)
      printf '%-32s %12s %12s %8s %s\n' "$name" "$our" "?" "-" "ERROR(pcap-count)"
      fails=$(( fails + 1 ))
      continue
      ;;
  esac

  # Divergence as a percentage of the larger count.
  max=$(( our > scat ? our : scat ))
  delta=$(( our > scat ? our - scat : scat - our ))
  pct=0
  if [ "$max" -gt 0 ]; then pct=$(( delta * 100 / max )); fi

  verdict="ok"
  # Flag only a meaningful divergence (ignore 1-2 msg noise on tiny captures).
  if [ "$delta" -gt 2 ] && [ "$pct" -gt "$tolerance" ]; then
    verdict="MISMATCH"
    fails=$(( fails + 1 ))
  fi
  printf '%-32s %12s %12s %7s%% %s\n' "$name" "$our" "$scat" "$pct" "$verdict"
done

if [ "$fails" -gt 0 ]; then
  echo "scat-crosscheck: $fails recording(s) diverged beyond ${tolerance}% -- possible parser regression."
  exit 1
fi
echo "scat-crosscheck: all recordings within ${tolerance}%."
exit 0
