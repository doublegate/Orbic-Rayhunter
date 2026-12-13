#!/usr/bin/env bash
# T-OR-093: cross-decode a sample of QMDL recordings with SCAT and compare the
# message count against our patched rayhunter-check parser (a regression check
# that catches our parser silently dropping or mis-framing DIAG messages).
#
# Usage: scripts/scat-crosscheck.sh <qmdl-or-dir> [options]
#   <qmdl-or-dir>        a .qmdl file, or a directory of them (e.g. a pull archive)
#   --scat <cmd>         SCAT command: an executable path (spaces allowed) or a
#                        command line such as "python3 -m scat" (default:
#                        auto-detect scat / scat.py / python3 -m scat)
#   --check-bin <path>   rayhunter-check binary (default: the patched build,
#                        build/rayhunter/target/release/rayhunter-check, then
#                        dist/rayhunter-check; never an unpatched one from $PATH)
#   --tolerance <pct>    max allowed count divergence, percent (default: 5)
#   --per-type           compare per GSMTAP type/sub-type instead (T-OR-146): our
#                        --pcapify output vs SCAT's pcap via `orx interop compare`.
#                        This is the meaningful check since v2.2.0: the total
#                        below counts every DIAG message, including the ML1
#                        measurement logs the capture profiles record, which never
#                        become GSMTAP -- so the totals then diverge by design and
#                        are shown for context only.
#   --orx <path>         orx binary for --per-type (default: target/release/orx,
#                        then target/debug/orx)
#
# Exit: 0 all within tolerance (or SKIP), 1 a divergence or a per-recording tool
# error (counted and reported separately), 2 usage error.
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
per_type=0
orx_bin=""

need_arg() { [ "$2" -ge 2 ] || { echo "error: $1 needs a value" >&2; exit 2; }; }
while [ $# -gt 0 ]; do
  case "$1" in
    --scat) need_arg "$1" "$#"; scat_cmd="$2"; shift 2 ;;
    --check-bin) need_arg "$1" "$#"; check_bin="$2"; shift 2 ;;
    --tolerance) need_arg "$1" "$#"; tolerance="$2"; shift 2 ;;
    --per-type) per_type=1; shift ;;
    --orx) need_arg "$1" "$#"; orx_bin="$2"; shift 2 ;;
    -*) echo "unknown option: $1" >&2; exit 2 ;;
    *)
      # One target only: a second positional is a mistake, not an override.
      if [ -n "$target" ]; then
        echo "error: more than one <qmdl-or-dir> ('$target' and '$1')" >&2
        exit 2
      fi
      target="$1"; shift ;;
  esac
done

if [ -z "$target" ]; then
  echo "usage: scripts/scat-crosscheck.sh <qmdl-or-dir> [--scat <cmd>] [--check-bin <path>] [--tolerance <pct>] [--per-type [--orx <path>]]" >&2
  exit 2
fi
# --tolerance must be a non-negative integer; otherwise the integer comparison of
# the divergence inside an `if` would error (exit 2) and be read as false, silently
# passing a real divergence.
case "$tolerance" in
  ''|*[!0-9]*) echo "error: --tolerance must be a non-negative integer (got: $tolerance)" >&2; exit 2 ;;
esac
# Force base 10: bash arithmetic reads a leading zero as octal, and `08` would
# error inside the later `if` (which `set -e` does not catch), passing silently.
tolerance=$((10#$tolerance))
if [ "$tolerance" -gt 100 ]; then
  echo "error: --tolerance must be 0-100 (got: $tolerance)" >&2
  exit 2
fi

# Resolve SCAT into an argv ARRAY, never an unquoted expansion. An executable
# path is taken whole (so a path with spaces stays intact); anything else is a
# command line split on whitespace (so "python3 -m scat" works).
scat_argv=()
if [ -n "$scat_cmd" ] && [ -f "$scat_cmd" ] && [ -x "$scat_cmd" ]; then
  scat_argv=("$scat_cmd")
elif [ -n "$scat_cmd" ]; then
  read -r -a scat_argv <<< "$scat_cmd"
  # A whitespace-only --scat splits to NOTHING: running "${scat_argv[@]}" would
  # then execute the first SCAT option as a command. Refuse it.
  if [ "${#scat_argv[@]}" -eq 0 ]; then
    echo "error: --scat is empty or whitespace only" >&2
    exit 2
  fi
elif command -v scat >/dev/null 2>&1; then
  scat_argv=(scat)
elif command -v scat.py >/dev/null 2>&1; then
  scat_argv=(scat.py)
elif python3 -c "import scat" >/dev/null 2>&1; then
  scat_argv=(python3 -m scat)
fi

# Resolve rayhunter-check from the same locations as `orx reanalyze`. There is
# deliberately no $PATH fallback: a `rayhunter-check` there may be an unpatched
# upstream build, whose counts would not test OUR parser. An explicit
# --check-bin is validated up front rather than failing once per recording.
if [ -n "$check_bin" ]; then
  if [ ! -f "$check_bin" ] || [ ! -x "$check_bin" ]; then
    echo "error: --check-bin '$check_bin' is not an executable file" >&2
    exit 2
  fi
elif [ -x "$root/build/rayhunter/target/release/rayhunter-check" ]; then
  check_bin="$root/build/rayhunter/target/release/rayhunter-check"
elif [ -x "$root/dist/rayhunter-check" ]; then
  check_bin="$root/dist/rayhunter-check"
fi

# The orx binary for --per-type: explicit, or the workspace build. Never $PATH.
if [ "$per_type" -eq 1 ]; then
  if [ -n "$orx_bin" ]; then
    if [ ! -f "$orx_bin" ] || [ ! -x "$orx_bin" ]; then
      echo "error: --orx '$orx_bin' is not an executable file" >&2
      exit 2
    fi
  elif [ -x "$root/target/release/orx" ]; then
    orx_bin="$root/target/release/orx"
  elif [ -x "$root/target/debug/orx" ]; then
    orx_bin="$root/target/debug/orx"
  else
    echo "error: --per-type needs orx (cargo build -p orx-cli) or --orx <path>" >&2
    exit 2
  fi
elif [ -n "$orx_bin" ]; then
  echo "error: --orx is only used with --per-type" >&2
  exit 2
fi

# Count the packets in a pcap. Prints the count and returns 0, or returns
# non-zero on a counter failure -- a failing tshark/capinfos must never be read
# as a count (`wc -l` would happily print 0 for a tshark that died).
pcap_count() {
  local pcap="$1" out
  if command -v tshark >/dev/null 2>&1; then
    # Stream one short field per frame into wc instead of holding the whole
    # decode in a shell variable. `set -o pipefail` (inherited by the command
    # substitution) makes a tshark failure fail the pipeline even though wc
    # succeeds.
    out="$(tshark -r "$pcap" -T fields -e frame.number 2>/dev/null | wc -l)" \
      || return 1
    printf '%s\n' "$out" | tr -d ' '
  elif command -v capinfos >/dev/null 2>&1; then
    # -M = machine-readable (plain integer); WITHOUT it capinfos SI-formats large
    # counts (e.g. "181 k"), which would parse to a bogus value.
    out="$(capinfos -M -c "$pcap" 2>/dev/null)" || return 1
    printf '%s\n' "$out" \
      | awk 'tolower($0) ~ /number of packets/ {v=$NF; gsub(/[^0-9]/,"",v); print v; exit}'
  else
    echo "NOCOUNTER"
  fi
}

if [ "${#scat_argv[@]}" -eq 0 ]; then
  echo "SKIP: SCAT not installed (fgsect/scat); install it to run the cross-decode regression check."
  exit 0
fi
# The rayhunter-check JSON report is read with python3; without it every
# recording would fail with a misleading per-recording report error.
if ! command -v python3 >/dev/null 2>&1; then
  echo "error: python3 is required to read rayhunter-check reports" >&2
  exit 2
fi
if [ -z "$check_bin" ]; then
  echo "SKIP: patched rayhunter-check not found (a \$PATH copy is not used); build it with 'cargo build --release -p rayhunter-check --manifest-path build/rayhunter/Cargo.toml' (after scripts/apply-patches.sh) or pass --check-bin <path>."
  exit 0
fi
if [ "$(pcap_count /dev/null 2>/dev/null || true)" = "NOCOUNTER" ]; then
  echo "SKIP: no pcap packet counter (install wireshark/tshark or capinfos)."
  exit 0
fi

# Collect QMDL targets.
qmdls=()
if [ -d "$target" ]; then
  # -L: follow a symlinked directory and symlinked recordings; NUL-delimited so
  # an unusual filename cannot split. A file named just `.qmdl` (no stem) is not a
  # recording, as in orx's own scan.
  while IFS= read -r -d '' f; do qmdls+=("$f"); done \
    < <(find -L "$target" -maxdepth 1 -type f -name '?*.qmdl' -print0 | sort -z)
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

mismatches=0
errors=0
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
    errors=$(( errors + 1 ))
    continue
  fi
  # rayhunter-check -j writes ONE JSON object ({"path","metadata","reports":[...]}), not
  # NDJSON, with one report PER INPUT FILE; the analysed-message count is the sum of each
  # report's `total_messages` (one per analysed row, the same count the old one-row-per-line
  # layout gave). An unparsable report or a missing count is an error, not a zero.
  # No report at all (the checker skipped the file) is an error, not a count of 0.
  # The count must be a real non-negative JSON integer: int() would also take
  # `true` (1), `"5"` and `5.7`, silently fabricating a count.
  our="$(python3 -I -c '
import json, sys
with open(sys.argv[1], encoding="utf-8") as f:
    d = json.load(f)
r = d["reports"]
assert r
counts = [x["total_messages"] for x in r]
assert all(type(c) is int and c >= 0 for c in counts)
print(sum(counts))
' "$nd" 2>/dev/null)" || our=""
  case "$our" in
    ''|*[!0-9]*)
      printf '%-32s %12s %12s %8s %s\n' "$name" "?" "-" "-" "ERROR(rayhunter-check report)"
      errors=$(( errors + 1 ))
      continue
      ;;
  esac

  # SCAT: decode to pcap, count packets.
  if ! "${scat_argv[@]}" -t qc -d "$q" -F "$pcap" >/dev/null 2>&1 || [ ! -s "$pcap" ]; then
    printf '%-32s %12s %12s %8s %s\n' "$name" "$our" "-" "-" "ERROR(scat)"
    errors=$(( errors + 1 ))
    continue
  fi
  # Guarded: under `set -e` a bare `scat="$(pcap_count ...)"` would abort the
  # whole batch silently when tshark/capinfos fails on a malformed pcap. A
  # failure, or an empty/non-numeric count, is a COUNTER error for this
  # recording -- never coerced to 0 (which would fabricate a comparison).
  scat="$(pcap_count "$pcap")" || scat=""
  case "$scat" in
    ''|*[!0-9]*)
      printf '%-32s %12s %12s %8s %s\n' "$name" "$our" "?" "-" "ERROR(pcap-count)"
      errors=$(( errors + 1 ))
      continue
      ;;
  esac

  # Divergence as a percentage of the larger count.
  max=$(( our > scat ? our : scat ))
  delta=$(( our > scat ? our - scat : scat - our ))
  # Shown with one decimal; the comparison itself is exact integer arithmetic
  # (delta/max > tolerance/100), so 5.9% never rounds down to pass a 5% tolerance.
  pct=0
  if [ "$max" -gt 0 ]; then
    pct="$(( delta * 100 / max )).$(( (delta * 1000 / max) % 10 ))"
  fi

  verdict="ok"
  if [ "$per_type" -eq 1 ]; then
    # Context only: the per-type comparison below decides.
    verdict="(totals)"
  # Flag only a meaningful divergence (ignore 1-2 msg noise on tiny captures).
  elif [ "$delta" -gt 2 ] && [ $(( delta * 100 )) -gt $(( tolerance * max )) ]; then
    verdict="MISMATCH"
    mismatches=$(( mismatches + 1 ))
  fi
  printf '%-32s %12s %12s %7s%% %s\n' "$name" "$our" "$scat" "$pct" "$verdict"

  # Per GSMTAP type: our pcapng (written beside a private copy of the QMDL in
  # $tmp) against SCAT's pcap. Counts only; no payload is printed.
  if [ "$per_type" -eq 1 ]; then
    rm -f "$tmp/rec.qmdl" "$tmp/rec.pcapng"
    cp -- "$q" "$tmp/rec.qmdl"
    if ! "$check_bin" -q --pcapify -p "$tmp/rec.qmdl" >/dev/null 2>"$tmp/pcapify.err" \
        || [ ! -s "$tmp/rec.pcapng" ]; then
      echo "    per-type: ERROR(rayhunter-check --pcapify)"
      sed 's/^/      /' "$tmp/pcapify.err" | tail -5
      errors=$(( errors + 1 ))
    else
      # orx interop: 0 within tolerance, 1 divergence, 2 usage, 3 unreadable
      # capture. Only 1 is a decoder mismatch; anything else is a tool error.
      rc=0
      "$orx_bin" interop compare --ours "$tmp/rec.pcapng" --theirs "$pcap" \
        --tolerance "$tolerance" > "$tmp/types.txt" 2>&1 || rc=$?
      sed 's/^/    /' "$tmp/types.txt"
      if [ "$rc" -eq 1 ]; then
        mismatches=$(( mismatches + 1 ))
      elif [ "$rc" -ne 0 ]; then
        echo "    per-type: ERROR(orx interop, exit $rc)"
        errors=$(( errors + 1 ))
      fi
    fi
  fi
done

# Tool errors and divergences are different findings: an error means the
# recording was NOT compared, so it must not be reported as a divergence.
if [ "$mismatches" -gt 0 ]; then
  echo "scat-crosscheck: $mismatches recording(s) diverged beyond ${tolerance}% -- possible parser regression."
fi
if [ "$errors" -gt 0 ]; then
  echo "scat-crosscheck: $errors recording(s) could not be compared (tool error; see ERROR rows)."
fi
if [ "$mismatches" -gt 0 ] || [ "$errors" -gt 0 ]; then
  exit 1
fi
echo "scat-crosscheck: all recordings within ${tolerance}%."
exit 0
