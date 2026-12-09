#!/usr/bin/env bash
# RustSec audit of the staged daemon workspace (T-OR-197), run by the
# `daemon-audit` job in .github/workflows/security.yml and runnable locally.
#
#   scripts/daemon-audit.sh list  [IGNORE_FILE]
#       Validate the ignore list and print "ID CRATE VERSION" per entry.
#   scripts/daemon-audit.sh guard [IGNORE_FILE] [WORKSPACE | --tree-file F]
#       Fail if any ignored CRATE VERSION is in the shipped firmware daemon's
#       dependency tree (the invariant every exception relies on).
#   scripts/daemon-audit.sh audit [IGNORE_FILE] [LOCKFILE]
#       cargo audit with the ignore list, denying yanked crates as well as
#       vulnerabilities.
#
# Defaults: .github/daemon-audit-ignore.txt, the workspace build/rayhunter
# (stage it first with scripts/apply-patches.sh) and its Cargo.lock.
#
# Ignore-list format: blank lines and lines starting with '#' are comments;
# every other line must be
#     RUSTSEC-YYYY-NNNN <crate> <version>: <reason>
# A malformed line fails the run instead of being skipped, so a typo cannot
# silently drop (or silently add) an exception. The last line counts whether
# or not it ends in a newline.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
default_ignore="$root/.github/daemon-audit-ignore.txt"
default_ws="$root/build/rayhunter"
entry_re='^(RUSTSEC-[0-9]{4}-[0-9]{4}) ([A-Za-z0-9_-]+) ([0-9][0-9A-Za-z.+-]*): [^[:space:]].*$'

die() {
  echo "daemon-audit: $*" >&2
  exit 1
}

# Print "ID CRATE VERSION" for every entry; fail on any malformed line.
parse() {
  local file=$1 line n=0 bad=0 count=0
  [ -r "$file" ] || die "cannot read ignore list $file"
  while IFS= read -r line || [ -n "$line" ]; do
    n=$((n + 1))
    line=${line%$'\r'}
    case "$line" in
      '' | '#'*) continue ;;
    esac
    if [[ $line =~ $entry_re ]]; then
      echo "${BASH_REMATCH[1]} ${BASH_REMATCH[2]} ${BASH_REMATCH[3]}"
      count=$((count + 1))
    else
      echo "daemon-audit: $file:$n: not 'RUSTSEC-YYYY-NNNN <crate> <version>: <reason>': $line" >&2
      bad=1
    fi
  done <"$file"
  [ "$bad" -eq 0 ] || exit 1
  echo "daemon-audit: $count ignore entr$([ "$count" -eq 1 ] && echo y || echo ies) in $file" >&2
}

# "name vX.Y.Z" per package in the firmware daemon's tree (normal and build
# edges: build scripts do not ship, but a wider tree only makes the guard
# stricter).
firmware_tree() {
  local ws=$1
  [ -f "$ws/Cargo.lock" ] || die "no staged workspace at $ws (run scripts/apply-patches.sh)"
  (cd "$ws" && cargo tree --locked -q -p rayhunter-daemon --no-default-features \
    --features pq-tls --target armv7-unknown-linux-musleabihf \
    -e normal,build --prefix none --format '{p}') | sed 's/ (.*//' | sort -u
}

guard() {
  local ignore=$1 tree_src=$2 tree entries id crate version hits=0
  entries=$(parse "$ignore")
  if [ "${tree_src%%:*}" = file ]; then
    tree=$(sort -u "${tree_src#file:}")
  else
    tree=$(firmware_tree "${tree_src#ws:}")
  fi
  # A failed or empty `cargo tree` must not read as "nothing ignored is
  # present": require the daemon itself in the listing.
  grep -q '^rayhunter-daemon v' <<<"$tree" ||
    die "firmware dependency tree is empty or lacks rayhunter-daemon; refusing to pass"
  while read -r id crate version; do
    [ -n "$id" ] || continue
    if grep -qxF "$crate v$version" <<<"$tree"; then
      echo "daemon-audit: $id ignores $crate $version, which IS in the firmware daemon (pq-tls, armv7); the exception no longer holds" >&2
      hits=1
    fi
  done <<<"$entries"
  [ "$hits" -eq 0 ] || exit 1
  echo "daemon-audit: none of the ignored crates is in the firmware daemon ($(wc -l <<<"$tree") packages)"
}

audit() {
  local ignore=$1 lock=$2 entries id ignores=()
  [ -f "$lock" ] || die "no lockfile $lock (run scripts/apply-patches.sh)"
  entries=$(parse "$ignore")
  while read -r id _; do
    [ -n "$id" ] && ignores+=(--ignore "$id")
  done <<<"$entries"
  # Vulnerabilities and yanked crates fail. `unsound` stays a warning while an
  # unsound advisory remains in the workspace (glib 0.18, installer-gui only);
  # `unmaintained` is informational.
  cargo audit --file "$lock" --deny yanked "${ignores[@]}"
}

cmd=${1:-}
shift || true
case "$cmd" in
  list) parse "${1:-$default_ignore}" ;;
  guard)
    ignore=${1:-$default_ignore}
    if [ "${2:-}" = --tree-file ]; then
      [ -n "${3:-}" ] || die "--tree-file needs a path"
      guard "$ignore" "file:$3"
    else
      guard "$ignore" "ws:${2:-$default_ws}"
    fi
    ;;
  audit)
    ignore=${1:-$default_ignore}
    audit "$ignore" "${2:-$default_ws/Cargo.lock}"
    ;;
  *) die "usage: $0 list|guard|audit [IGNORE_FILE] [...]" ;;
esac
