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
  'RUSTSEC-2026-0001 -x 1.2.3: leading dash in the crate name' \
  '  # an indented comment is not a comment'; do
  printf 'RUSTSEC-2026-0002 ok 1.0.0: fine\n%s\n' "$bad" >"$tmp/bad"
  check "reject: $bad" 1 "$tool" list "$tmp/bad"
done

# Guard: passes when no ignored crate@version is in the tree, including a
# different version of an ignored crate name.
printf 'RUSTSEC-2026-0001 webpki 0.102.8: devel only\n' >"$tmp/ig"
printf 'rayhunter-daemon v0.13.0 (/src/daemon)\nwebpki v0.103.17\ntokio v1.54.1\n' >"$tmp/tree-ok"
check "guard passes (other version present)" 0 "$tool" guard "$tmp/ig" --tree-file "$tmp/tree-ok"
# ...fails when the exact ignored version is in the tree...
# (Raw cargo tree output: annotations are stripped before matching.)
printf 'rayhunter-daemon v0.13.0 (/src/daemon)\nwebpki v0.102.8 (*)\n' >"$tmp/tree-hit"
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

# Audit: cargo audit reports are matched by exact (ID, crate, version).
report() { # report OUT [ID CRATE VERSION]... ; YANKED=crate@ver adds a yanked warning
  local out=$1
  shift
  python3 -I - "$out" "$@" <<'PY'
import json, os, sys
out, rest = sys.argv[1], sys.argv[2:]
vulns = [{"advisory": {"id": rest[i], "title": "t"}, "package": {"name": rest[i + 1], "version": rest[i + 2]}}
         for i in range(0, len(rest), 3)]
warnings = {"unsound": [{"advisory": {"id": "RUSTSEC-2024-0429"}, "package": {"name": "glib", "version": "0.18.5"}}]}
y = os.environ.get("YANKED")
if y:
    n, v = y.split("@")
    warnings["yanked"] = [{"advisory": None, "package": {"name": n, "version": v}}]
json.dump({"vulnerabilities": {"found": bool(vulns), "count": len(vulns), "list": vulns}, "warnings": warnings}, open(out, "w"))
PY
}
printf 'RUSTSEC-2026-0382 rustls-webpki 0.102.8: devel only\nRUSTSEC-2026-0194 quick-xml 0.38.3: gui only\n' >"$tmp/aig"
report "$tmp/real.json" RUSTSEC-2026-0382 rustls-webpki 0.102.8 RUSTSEC-2026-0194 quick-xml 0.38.3
check "audit: every vulnerability excepted exactly" 0 "$tool" audit "$tmp/aig" --json-file "$tmp/real.json"
# The excepted ID also reported for the firmware's crate version: not excepted.
report "$tmp/other.json" RUSTSEC-2026-0382 rustls-webpki 0.102.8 RUSTSEC-2026-0382 rustls-webpki 0.103.13 \
  RUSTSEC-2026-0194 quick-xml 0.38.3
check "audit: excepted ID in another version fails" 1 "$tool" audit "$tmp/aig" --json-file "$tmp/other.json"
grep -q 'VULNERABLE RUSTSEC-2026-0382 rustls-webpki 0.103.13' "$tmp/err" || {
  echo "FAIL: other-version vulnerability not named"
  fail=1
}
# A typo'd version in the list: the real one is unexcepted and the entry stale.
printf 'RUSTSEC-2026-0382 rustls-webpki 0.102.9: typo\nRUSTSEC-2026-0194 quick-xml 0.38.3: gui only\n' >"$tmp/typo"
check "audit: typo'd version fails" 1 "$tool" audit "$tmp/typo" --json-file "$tmp/real.json"
grep -q 'STALE      RUSTSEC-2026-0382 rustls-webpki 0.102.9: cargo audit reports it for rustls-webpki 0.102.8' "$tmp/err" || {
  echo "FAIL: typo not reported against the real version"
  fail=1
}
# A stale entry: the advisory is no longer reported at all.
report "$tmp/fixed.json" RUSTSEC-2026-0194 quick-xml 0.38.3
check "audit: stale entry fails" 1 "$tool" audit "$tmp/aig" --json-file "$tmp/fixed.json"
grep -q 'no longer reports it' "$tmp/err" || {
  echo "FAIL: stale entry not reported"
  fail=1
}
# An unlisted vulnerability, a yanked crate, and an unreadable report fail.
report "$tmp/new.json" RUSTSEC-2026-0382 rustls-webpki 0.102.8 RUSTSEC-2026-0194 quick-xml 0.38.3 \
  RUSTSEC-2026-0500 tokio 1.54.1
check "audit: unlisted vulnerability fails" 1 "$tool" audit "$tmp/aig" --json-file "$tmp/new.json"
YANKED=foo@1.0.0 report "$tmp/yanked.json" RUSTSEC-2026-0382 rustls-webpki 0.102.8 RUSTSEC-2026-0194 quick-xml 0.38.3
check "audit: yanked crate fails" 1 "$tool" audit "$tmp/aig" --json-file "$tmp/yanked.json"
# (An empty list, so no stale entry can be what fails it.)
printf '# no exceptions\n' >"$tmp/none"
printf '{"vulnerabilities": {}}' >"$tmp/broken.json"
check "audit: incomplete report fails" 1 "$tool" audit "$tmp/none" --json-file "$tmp/broken.json"
grep -q 'unreadable cargo audit report' "$tmp/err" || {
  echo "FAIL: incomplete report not rejected as unreadable"
  fail=1
}
report "$tmp/clean.json"
check "audit: clean report with no exceptions passes" 0 "$tool" audit "$tmp/none" --json-file "$tmp/clean.json"

if [ "$fail" -ne 0 ]; then
  exit 1
fi
echo "all daemon-audit tests passed"
