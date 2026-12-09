#!/usr/bin/env bash
# Offline tests for scripts/daemon-audit.sh: ignore-list parsing and the
# firmware-tree guard (fed a tree listing, so no cargo or network is needed).
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tool="$root/scripts/daemon-audit.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail=0

check() { # check NAME EXPECTED_STATUS COMMAND...
  local name=$1 want=$2 got=0
  shift 2
  "$@" >"$tmp/out" 2>"$tmp/err" || got=$?
  if [ "$got" -ne "$want" ]; then
    echo "FAIL: $name (exit $got, want $want)"
    sed 's/^/  | /' "$tmp/out" "$tmp/err"
    fail=1
  fi
}

# The real list parses, with no malformed line.
check "repository ignore list parses" 0 "$tool" list

# Last entry without a trailing newline still counts.
printf '# c\n\nRUSTSEC-2026-0001 foo 1.2.3: reason one\nRUSTSEC-2026-0002 bar-baz 0.1.0-alpha: reason two' >"$tmp/nonl"
check "list without final newline" 0 "$tool" list "$tmp/nonl"
[ "$(wc -l <"$tmp/out")" -eq 2 ] || {
  echo "FAIL: last line dropped"
  fail=1
}
grep -qx 'RUSTSEC-2026-0002 bar-baz 0.1.0-alpha' "$tmp/out" || {
  echo "FAIL: last entry not parsed"
  fail=1
}

# CRLF line endings are tolerated.
printf 'RUSTSEC-2026-0001 foo 1.2.3: reason\r\n' >"$tmp/crlf"
check "CRLF entry" 0 "$tool" list "$tmp/crlf"

# Malformed non-comment lines are rejected, never skipped.
for bad in \
  'RUSTEC-2026-0001 foo 1.2.3: typo in the prefix' \
  'RUSTSEC-2026-0001' \
  'RUSTSEC-2026-0001 foo 1.2.3:' \
  'RUSTSEC-2026-0001 foo: no version' \
  'RUSTSEC-2026-01 foo 1.2.3: short number' \
  'rustsec-2026-0001 foo 1.2.3: lower case' \
  '  # an indented comment is not a comment'; do
  printf 'RUSTSEC-2026-0002 ok 1.0.0: fine\n%s\n' "$bad" >"$tmp/bad"
  check "reject: $bad" 1 "$tool" list "$tmp/bad"
done

# Guard: passes when no ignored crate@version is in the tree, including a
# different version of an ignored crate name.
printf 'RUSTSEC-2026-0001 webpki 0.102.8: devel only\n' >"$tmp/ig"
printf 'rayhunter-daemon v0.13.0\nwebpki v0.103.17\ntokio v1.54.1\n' >"$tmp/tree-ok"
check "guard passes (other version present)" 0 "$tool" guard "$tmp/ig" --tree-file "$tmp/tree-ok"
# ...fails when the exact ignored version is in the tree...
printf 'rayhunter-daemon v0.13.0\nwebpki v0.102.8\n' >"$tmp/tree-hit"
check "guard fails (ignored version present)" 1 "$tool" guard "$tmp/ig" --tree-file "$tmp/tree-hit"
grep -q 'RUSTSEC-2026-0001 ignores webpki 0.102.8' "$tmp/err" || {
  echo "FAIL: guard did not name the advisory"
  fail=1
}
# ...and refuses an empty or daemon-less listing (a failed cargo tree).
: >"$tmp/tree-empty"
check "guard refuses empty tree" 1 "$tool" guard "$tmp/ig" --tree-file "$tmp/tree-empty"
# ...and a malformed ignore list.
check "guard refuses malformed list" 1 "$tool" guard "$tmp/bad" --tree-file "$tmp/tree-ok"

if [ "$fail" -ne 0 ]; then
  exit 1
fi
echo "all daemon-audit tests passed"
