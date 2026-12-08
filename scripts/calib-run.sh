#!/usr/bin/env bash
# T-OR-061 one-command calibration false-positive snapshot.
#
# Pulls recordings from the device, re-analyzes every message offline with
# rayhunter-check (the v1.2.0 detectors enabled via --config, T-OR-113), and
# prints a per-detector FP table with a real per-message denominator. The
# offline path is used rather than the daemon's live NDJSON because the daemon
# only logs skipped/firing messages, so its NDJSON has no denominator.
#
# Captures hold real traffic and must never be committed. This script refuses a
# <captures-dir> that resolves inside the repo unless git ignores it.
#
# Usage: scripts/calib-run.sh [<captures-dir>] [--ip <addr>]
#   <captures-dir> default: ~/orbic-captures

set -euo pipefail
# Resolve physically (pwd -P) so the repo-containment check below is not fooled
# by a symlinked repo path.
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"

# Print the leading comment block (up to the first non-comment line), so --help
# can never leak code however the header is edited.
usage() {
    local code="${1:-0}"
    if [ "$code" -eq 0 ]; then
        awk 'NR == 1 { next } /^#/ { sub(/^# ?/, ""); print; next } { exit }' "$0"
    else
        awk 'NR == 1 { next } /^#/ { sub(/^# ?/, ""); print; next } { exit }' "$0" >&2
    fi
    exit "$code"
}

cap=""
ip_args=()
while [ $# -gt 0 ]; do
    case "$1" in
        -h|--help) usage 0 ;;
        --ip)
            if [ $# -lt 2 ]; then echo "error: --ip needs a value" >&2; usage 2; fi
            ip_args+=(--ip "$2"); shift 2 ;;
        -*) echo "unknown flag: $1" >&2; usage 2 ;;
        *)
            # One captures dir only: a second positional is a mistake, not an
            # override (it used to replace the first silently).
            if [ -n "$cap" ]; then
                echo "error: more than one <captures-dir> ('$cap' and '$1')" >&2
                usage 2
            fi
            cap="$1"; shift ;;
    esac
done
cap="${cap:-${HOME}/orbic-captures}"

# Canonicalise WITHOUT creating anything, so the repo-containment check runs
# BEFORE any mkdir -- a rejected path must not leave a directory behind inside the
# repo. python3 (already required for step 3) rather than the GNU-only
# `realpath -m`, which BSD/macOS lack.
cap="$(python3 -c 'import os, sys; print(os.path.realpath(sys.argv[1]))' "$cap")"

# Fail closed: never let real captures land in a tracked path inside the repo.
case "$cap/" in
    "$root"/*)
        if ! git -C "$root" check-ignore -q "$cap"; then
            echo "refusing: captures dir '$cap' is inside the repo and not gitignored." >&2
            echo "Use a path outside the repo (e.g. ~/orbic-captures) -- captures are never committed." >&2
            exit 2
        fi
        ;;
esac

# rayhunter-check --config comes from the patch series (patch 0010): the staged
# tree must exist, and a patch edited after the last staging is warned about
# (warn only: a message-only patch edit changes no staged file).
staged="$root/build/rayhunter"
if [ ! -f "$staged/Cargo.toml" ]; then
    echo "error: $staged is not staged; run scripts/apply-patches.sh first." >&2
    exit 2
fi
if ! python3 - "$root/patches" "$staged" <<'PY'
import os
import sys

patches, staged = sys.argv[1], sys.argv[2]
# lstat, not getmtime: a dangling symlink in the staged tree must not raise.
newest_patch = max(
    (os.lstat(os.path.join(patches, f)).st_mtime for f in os.listdir(patches)), default=0.0
)
newest_staged = 0.0
for d, dirs, files in os.walk(staged):
    dirs[:] = [x for x in dirs if x not in ("target", "node_modules", ".git")]
    for f in files:
        newest_staged = max(newest_staged, os.lstat(os.path.join(d, f)).st_mtime)
sys.exit(1 if newest_patch > newest_staged else 0)
PY
then
    echo "warning: patches/ changed after $staged was last staged;" \
        "re-run scripts/apply-patches.sh if the report looks wrong." >&2
fi

# rayhunter-check analyzes .pcap/.pcapng as well as .qmdl, so a pcap export left
# beside the QMDL would be counted twice in the denominator and the firings.
# (`| head -n 1` rather than GNU-only `-quit`.)
if [ -d "$cap" ] && [ -n "$(find "$cap" -type f \( -name '*.pcap' -o -name '*.pcapng' \) -print | head -n 1)" ]; then
    echo "refusing: '$cap' contains .pcap/.pcapng files, which rayhunter-check would" >&2
    echo "analyze in addition to the QMDL (double counting). Move them elsewhere." >&2
    exit 2
fi
# Captures hold device identifiers: everything from here on is created private
# (umask first, so no new directory is ever briefly world-readable). Only a
# directory this script creates is chmod'ed; an existing one (possibly shared, or
# a parent the operator pointed at) keeps its permissions, with a warning when
# they are wider than owner-only.
umask 077
if [ -d "$cap" ]; then
    # Portable mode test (`find -perm /077` is GNU-only; BSD/macOS find lacks it).
    if python3 -I -c 'import os, sys; sys.exit(0 if os.stat(sys.argv[1]).st_mode & 0o077 else 1)' "$cap" 2>/dev/null; then
        echo "warning: '$cap' is readable by group/others; the report written there is private (0600), but the captures beside it are not." >&2
    fi
else
    mkdir -p "$cap"
    chmod 700 "$cap"
fi

report="$cap/calib-report.json"
# A report left by an earlier (or interrupted) run must never be scored.
rm -f "$report"

# Run a step in a directory quietly: on success show only its last line, on
# failure show its whole output (compile, clap or device errors) and stop. A
# `| tail -1` pipeline used to hide everything but the last line.
log="$(mktemp)"
trap 'rm -f "$log"' EXIT
step_in() {
    local dir="$1"
    shift
    if (cd "$dir" && "$@") >"$log" 2>&1; then
        tail -n 1 "$log"
    else
        local rc=$?
        echo "error: step failed (exit $rc); full output:" >&2
        cat "$log" >&2
        exit "$rc"
    fi
}

echo "[1/3] pull-logs -> $cap"
step_in "$root" cargo run -q -p orx-cli -- pull-logs --to "$cap" ${ip_args[@]+"${ip_args[@]}"}

echo "[2/3] rayhunter-check (detectors enabled via --config)"
step_in "$staged" cargo run -q -p rayhunter-check -- \
    -p "$cap" --config "$root/scripts/calib-analyzers.toml" -j "$report" -q

echo "[3/3] snapshot"
python3 "$root/scripts/calib-snapshot.py" "$report"
