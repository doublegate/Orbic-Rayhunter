#!/bin/bash
# Tests the daemon supervisor in dist/scripts/rayhunter_daemon (T-OR-074):
# its __supervise mode must restart a crashing daemon with capped backoff and
# give up after RH_MAX_FAILS rapid failures, and must stop immediately on a
# clean exit. Runs the real init script with a fake daemon via the RH_* env
# overrides, so it exercises the shipped supervision logic, not a copy.
set -euo pipefail

# The patched init script lives in the staged tree after scripts/apply-patches.sh;
# fall back to the submodule copy so the test runs pre-stage too.
here="$(cd "$(dirname "$0")/.." && pwd)"
init=""
for c in "$here/build/rayhunter/dist/scripts/rayhunter_daemon" \
    "$here/upstream/dist/scripts/rayhunter_daemon"; do
    if [ -f "$c" ] && grep -q '__supervise' "$c"; then
        init="$c"
        break
    fi
done
if [ -z "$init" ]; then
    echo "SKIP: no patched rayhunter_daemon with __supervise found (apply patches first)" >&2
    exit 0
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
log="$work/rayhunter.log"
count="$work/count"

# A fake daemon that records each invocation and exits with $FAKE_CODE.
fake="$work/fake-daemon"
cat >"$fake" <<'EOF'
#!/bin/sh
echo run >>"$FAKE_COUNT"
exit "${FAKE_CODE:-1}"
EOF
chmod +x "$fake"

run_supervise() {
    # Run the real __supervise case with overridden paths; no real sleeps.
    RH_DAEMON="$fake" RH_CONFIG="/dev/null" RH_LOG="$log" \
        RH_BACKOFF=0 RH_MAX_FAILS="$1" FAKE_COUNT="$count" FAKE_CODE="$2" \
        sh "$init" __supervise
}

fail() {
    echo "FAIL: $1" >&2
    exit 1
}

# 1. A daemon that always crashes (exit 1) is restarted, then the supervisor
#    gives up after RH_MAX_FAILS rapid failures and exits non-zero.
: >"$count"
rc=0
run_supervise 3 1 || rc=$?
runs=$(wc -l <"$count")
[ "$rc" -ne 0 ] || fail "supervisor should exit non-zero after giving up (got $rc)"
[ "$runs" -eq 3 ] || fail "expected 3 daemon runs before giving up, got $runs"
grep -q "giving up" "$log" || fail "expected a 'giving up' log line"

# 2. A daemon that exits cleanly (0) is not restarted.
: >"$count"
: >"$log"
rc=0
run_supervise 5 0 || rc=$?
runs=$(wc -l <"$count")
[ "$rc" -eq 0 ] || fail "supervisor should exit 0 on a clean daemon exit (got $rc)"
[ "$runs" -eq 1 ] || fail "a clean exit must not be restarted, got $runs runs"
! grep -q "giving up" "$log" || fail "clean exit must not log 'giving up'"

# 3. A stop (TERM) while the daemon is running exits promptly and takes the
#    daemon with it -- no orphan, no waiting out a backoff.
: >"$log"
longfake="$work/long-daemon"
cat >"$longfake" <<'EOF'
#!/bin/sh
echo "$$" >"$DPID"
exec sleep 100
EOF
chmod +x "$longfake"
dpid_file="$work/dpid"
RH_DAEMON="$longfake" RH_CONFIG="/dev/null" RH_LOG="$log" \
    RH_BACKOFF=0 RH_MAX_FAILS=5 DPID="$dpid_file" \
    sh "$init" __supervise &
sup=$!
# wait for the daemon child to come up (its pid file appears), then stop.
for _ in 1 2 3 4 5 6 7 8 9 10; do [ -s "$dpid_file" ] && break; sleep 0.3; done
[ -s "$dpid_file" ] || fail "fake daemon never started under the supervisor"
dpid=$(cat "$dpid_file")
kill -TERM "$sup"
# supervisor must exit within a couple of seconds (interruptible, no backoff wait).
gone=0
for _ in 1 2 3 4 5 6 7 8; do kill -0 "$sup" 2>/dev/null || { gone=1; break; }; sleep 0.3; done
[ "$gone" -eq 1 ] || { kill "$sup" 2>/dev/null; fail "supervisor did not exit promptly on TERM"; }
wait "$sup" 2>/dev/null || true
# the daemon child must have been killed, not orphaned.
kill -0 "$dpid" 2>/dev/null && { kill "$dpid" 2>/dev/null; fail "daemon $dpid orphaned after stop"; }

echo "PASS: supervise-respawn ($init)"
