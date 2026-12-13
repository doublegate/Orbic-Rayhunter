#!/bin/bash
# Tests the daemon supervisor in dist/scripts/rayhunter_daemon (T-OR-074):
# its __supervise mode must restart a crashing daemon with capped quadratic
# backoff, give up after RH_MAX_FAILS consecutive rapid failures, stop on a
# clean exit, and on a stop wait for the daemon to exit before it does. Also
# covers the start/stop/restart entry points. Runs the real init script with a fake
# daemon (and a fake start-stop-daemon) via the RH_* env overrides, so it
# exercises the shipped logic, not a copy.
set -euo pipefail

# The patched init script lives in the staged tree after scripts/apply-patches.sh.
# upstream/ is never patched in place, so there is no fallback to it.
here="$(cd "$(dirname "$0")/.." && pwd)"
init="$here/build/rayhunter/dist/scripts/rayhunter_daemon"
if [ ! -f "$init" ] || ! grep -q '__supervise' "$init"; then
    # In CI a missing staged tree is a failure, never a silent pass.
    if [ -n "${CI:-}" ] || [ "${1:-}" = "--require" ]; then
        echo "FAIL: no patched rayhunter_daemon with __supervise at $init" >&2
        exit 1
    fi
    echo "SKIP: no patched rayhunter_daemon with __supervise found (run scripts/apply-patches.sh)" >&2
    exit 0
fi

work="$(mktemp -d)"
# On ANY exit (a failed assertion included), kill what this test started -- the
# background supervisors and stand-ins (`jobs -p`) and the fake daemons they
# spawned (pids published in $work) -- so a failure never leaves processes
# looping behind it. The fake daemons publish their pid only after installing
# their TERM trap, so KILL (not TERM) is used here.
cleanup() {
    local p f
    for p in $(jobs -p); do kill -KILL "$p" 2>/dev/null || true; done
    for f in "$work"/dpid "$work"/*.pid; do
        [ -s "$f" ] || continue
        # A supervisor may remove its pidfile between the test and the read.
        p="$(cat "$f" 2>/dev/null)" || continue
        case "$p" in ''|*[!0-9]*) continue ;; esac
        # Only this test's processes: a stale pidfile may name an unrelated pid.
        # Fixed-string match (the tag is not a regex). Linux-only (/proc,
        # GNU grep -z), like the supervisor this test exercises.
        if grep -qFxz "TEST_TAG=$test_tag" "/proc/$p/environ" 2>/dev/null; then
            kill -KILL "$p" 2>/dev/null || true
        fi
    done
    rm -rf "$work"
}
test_tag="supervise-respawn-$$"
export TEST_TAG="$test_tag"
trap cleanup EXIT
# bash runs the EXIT trap on a plain `exit`, but not when a signal kills it:
# turn a CI cancel (TERM) or Ctrl-C (INT) into an exit so cleanup still runs.
trap 'exit 130' INT
trap 'exit 143' TERM
log="$work/rayhunter.log"
count="$work/count"
pidfile="$work/rayhunter.pid"
# Every supervisor run refreshes a boot-clock timestamp (T-OR-207); keep it in
# the work dir so no test ever writes the host's /etc/timestamp.
export RH_TIMESTAMP_FILE="$work/timestamp"

fail() {
    echo "FAIL: $1" >&2
    exit 1
}

# Wait up to ~3 s for pid $1 to exit; succeed if it did.
gone_within() {
    local _
    for _ in $(seq 1 30); do
        kill -0 "$1" 2>/dev/null || return 0
        sleep 0.1
    done
    return 1
}

# A fake daemon that records each invocation. It exits with $FAKE_CODE, or,
# when FAKE_OK_AFTER=N, crashes on the first N-1 runs and exits 0 on run N.
fake="$work/fake-daemon"
cat >"$fake" <<'EOF'
#!/bin/sh
echo run >>"$FAKE_COUNT"
sleep "${FAKE_DELAY:-0}"
if [ -n "${FAKE_OK_AFTER:-}" ]; then
    [ "$(wc -l <"$FAKE_COUNT")" -ge "$FAKE_OK_AFTER" ] && exit 0
    exit 1
fi
exit "${FAKE_CODE:-1}"
EOF
chmod +x "$fake"

supervise() {
    RH_DAEMON="$fake" RH_CONFIG=/dev/null RH_LOG="$log" RH_PIDFILE="$pidfile" \
        FAKE_COUNT="$count" sh "$init" __supervise
}

# 1. A daemon that always crashes is restarted, then the supervisor gives up
#    after RH_MAX_FAILS consecutive rapid failures and exits non-zero.
: >"$count"
: >"$log"
rc=0
RH_BACKOFF=0 RH_MAX_FAILS=3 FAKE_CODE=1 supervise || rc=$?
runs=$(wc -l <"$count")
[ "$rc" -ne 0 ] || fail "supervisor should exit non-zero after giving up (got $rc)"
[ "$runs" -eq 3 ] || fail "expected 3 daemon runs before giving up, got $runs"
grep -q "3 consecutive rapid failures, giving up" "$log" || fail "expected a 'giving up' log line"

# 1b. A daemon killed by a signal (status above 128, no stop pending) counts
#     as a crash: it is restarted, and the supervisor gives up as in 1 rather
#     than treating the status as an interrupted wait for a stop.
sigfake="$work/sig-daemon"
cat >"$sigfake" <<'EOF'
#!/bin/sh
echo run >>"$FAKE_COUNT"
kill -KILL $$
EOF
chmod +x "$sigfake"
: >"$count"
: >"$log"
rc=0
RH_DAEMON="$sigfake" RH_CONFIG=/dev/null RH_LOG="$log" RH_PIDFILE="$pidfile" \
    FAKE_COUNT="$count" RH_BACKOFF=0 RH_MAX_FAILS=2 sh "$init" __supervise 2>/dev/null || rc=$?
[ "$rc" -ne 0 ] || fail "signal-killed daemon: supervisor should give up non-zero (got $rc)"
[ "$(wc -l <"$count")" -eq 2 ] || fail "signal-killed daemon must be restarted once, got $(wc -l <"$count") runs"
grep -q "daemon exited 137" "$log" || fail "expected the signal exit status 137 in the log"

# 2. A daemon that exits cleanly (0) is not restarted, and the supervisor
#    removes its own pidfile on the way out.
: >"$count"
: >"$log"
rc=0
RH_BACKOFF=0 RH_MAX_FAILS=5 FAKE_CODE=0 FAKE_DELAY=0.5 RH_DAEMON="$fake" RH_CONFIG=/dev/null \
    RH_LOG="$log" RH_PIDFILE="$pidfile" FAKE_COUNT="$count" sh "$init" __supervise &
sup=$!
echo "$sup" >"$pidfile"
wait "$sup" || rc=$?
runs=$(wc -l <"$count")
[ "$rc" -eq 0 ] || fail "supervisor should exit 0 on a clean daemon exit (got $rc)"
[ "$runs" -eq 1 ] || fail "a clean exit must not be restarted, got $runs runs"
if grep -q "giving up" "$log"; then fail "clean exit must not log 'giving up'"; fi
[ ! -e "$pidfile" ] || fail "supervisor left its pidfile behind"

# 3. The backoff is quadratic (RH_BACKOFF * n^2) and capped at RH_MAX_DELAY:
#    with RH_BACKOFF=1 and RH_MAX_DELAY=2 the delays are 1 s then 2 s (not 4 s).
: >"$count"
: >"$log"
rc=0
RH_BACKOFF=1 RH_MAX_DELAY=2 RH_MAX_FAILS=3 FAKE_CODE=1 supervise || rc=$?
grep -q "restart #1 in 1s" "$log" || fail "expected a 1 s first backoff"
grep -q "restart #2 in 2s" "$log" || fail "expected the second backoff capped at 2 s"

# 4. A crash after a healthy run counts as the first failure again (backoff
#    #1, not #0 and not a step towards giving up). RH_HEALTHY_SECS=0 makes every
#    run healthy: three crashes then a clean exit must not give up at 2 fails.
: >"$count"
: >"$log"
rc=0
RH_BACKOFF=0 RH_MAX_FAILS=2 RH_HEALTHY_SECS=0 FAKE_OK_AFTER=4 supervise || rc=$?
runs=$(wc -l <"$count")
[ "$rc" -eq 0 ] || fail "healthy-run reset: expected exit 0, got $rc"
[ "$runs" -eq 4 ] || fail "healthy-run reset: expected 4 runs, got $runs"
[ "$(grep -c "restart #1 in" "$log")" -eq 3 ] || fail "each post-healthy crash must be restart #1"
if grep -q "restart #0" "$log"; then fail "logged a meaningless 'restart #0'"; fi

# 5. A stop (TERM) while the daemon is running waits for the daemon, which may
#    take a while to shut down, before the supervisor exits -- so a restart
#    can never overlap two daemons -- and the daemon is not orphaned.
slowfake="$work/slow-daemon"
cat >"$slowfake" <<'EOF'
#!/bin/sh
trap 'sleep 1; echo stopped >>"$DSTOPPED"; exit 0' TERM
echo "$$" >"$DPID"
while :; do sleep 0.1; done
EOF
chmod +x "$slowfake"
dpid_file="$work/dpid"
stopped="$work/stopped"
: >"$log"
rm -f "$stopped"
RH_DAEMON="$slowfake" RH_CONFIG=/dev/null RH_LOG="$log" RH_PIDFILE="$pidfile" \
    RH_BACKOFF=0 RH_MAX_FAILS=5 DPID="$dpid_file" DSTOPPED="$stopped" \
    sh "$init" __supervise &
sup=$!
for _ in $(seq 1 30); do [ -s "$dpid_file" ] && break; sleep 0.1; done
[ -s "$dpid_file" ] || fail "fake daemon never started under the supervisor"
dpid=$(cat "$dpid_file")
kill -TERM "$sup"
gone_within "$sup" || { kill "$sup" 2>/dev/null; fail "supervisor did not exit after TERM"; }
wait "$sup" 2>/dev/null || true
[ -s "$stopped" ] || fail "supervisor exited before the daemon finished shutting down"
if kill -0 "$dpid" 2>/dev/null; then
    kill "$dpid" 2>/dev/null
    fail "daemon $dpid orphaned after stop"
fi

# 5b. A second TERM during the stop wait (an impatient second stop) must not end
#     the supervisor early: the trap makes `wait` return, but the supervisor
#     keeps waiting until the (slow-exiting) daemon is really gone.
slower="$work/slower-daemon"
cat >"$slower" <<'EOF'
#!/bin/sh
trap 'sleep 2; echo stopped >>"$DSTOPPED"; exit 0' TERM
echo "$$" >"$DPID"
while :; do sleep 0.1; done
EOF
chmod +x "$slower"
rm -f "$dpid_file" "$stopped"
RH_DAEMON="$slower" RH_CONFIG=/dev/null RH_LOG="$log" RH_PIDFILE="$pidfile" \
    RH_BACKOFF=0 RH_MAX_FAILS=5 RH_STOP_TIMEOUT=10 DPID="$dpid_file" \
    DSTOPPED="$stopped" sh "$init" __supervise &
sup=$!
for _ in $(seq 1 30); do [ -s "$dpid_file" ] && break; sleep 0.1; done
[ -s "$dpid_file" ] || fail "fake daemon never started (second-TERM test)"
dpid=$(cat "$dpid_file")
kill -TERM "$sup"
sleep 0.5
kill -TERM "$sup" 2>/dev/null || true
# The supervisor is still there while the daemon finishes its 2 s shutdown...
sleep 0.3
if ! kill -0 "$sup" 2>/dev/null; then
    [ -s "$stopped" ] || {
        kill "$dpid" 2>/dev/null
        fail "a second TERM ended the supervisor while the daemon was still running"
    }
fi
# ...and exits once the daemon has.
for _ in $(seq 1 50); do kill -0 "$sup" 2>/dev/null || break; sleep 0.1; done
if kill -0 "$sup" 2>/dev/null; then
    kill -KILL "$sup" "$dpid" 2>/dev/null
    fail "supervisor did not exit after the daemon stopped (second-TERM test)"
fi
wait "$sup" 2>/dev/null || true
[ -s "$stopped" ] || fail "supervisor exited before the daemon finished shutting down (second TERM)"
if kill -0 "$dpid" 2>/dev/null; then
    kill "$dpid" 2>/dev/null
    fail "daemon $dpid orphaned after a second stop"
fi

# 6. A daemon that ignores TERM is killed after RH_STOP_TIMEOUT.
stubborn="$work/stubborn-daemon"
cat >"$stubborn" <<'EOF'
#!/bin/sh
trap '' TERM
echo "$$" >"$DPID"
while :; do sleep 0.1; done
EOF
chmod +x "$stubborn"
rm -f "$dpid_file"
RH_DAEMON="$stubborn" RH_CONFIG=/dev/null RH_LOG="$log" RH_PIDFILE="$pidfile" \
    RH_BACKOFF=0 RH_MAX_FAILS=5 RH_STOP_TIMEOUT=1 DPID="$dpid_file" \
    sh "$init" __supervise &
sup=$!
for _ in $(seq 1 30); do [ -s "$dpid_file" ] && break; sleep 0.1; done
[ -s "$dpid_file" ] || fail "stubborn daemon never started"
dpid=$(cat "$dpid_file")
kill -TERM "$sup"
gone_within "$sup" || { kill -KILL "$sup" "$dpid" 2>/dev/null; fail "supervisor hung on a daemon ignoring TERM"; }
wait "$sup" 2>/dev/null || true
if kill -0 "$dpid" 2>/dev/null; then
    kill -KILL "$dpid" 2>/dev/null
    fail "daemon ignoring TERM was not killed after RH_STOP_TIMEOUT"
fi

# 6b. A clean stop leaves no stray watchdog sleep behind: the watchdog kills
#     its own RH_STOP_TIMEOUT sleep when the daemon exits in time. A distinctive
#     timeout makes the sleep findable by its command line.
rm -f "$dpid_file" "$stopped"
RH_DAEMON="$slowfake" RH_CONFIG=/dev/null RH_LOG="$log" RH_PIDFILE="$pidfile" \
    RH_BACKOFF=0 RH_MAX_FAILS=5 RH_STOP_TIMEOUT=47.31 DPID="$dpid_file" \
    DSTOPPED="$stopped" sh "$init" __supervise &
sup=$!
for _ in $(seq 1 30); do [ -s "$dpid_file" ] && break; sleep 0.1; done
[ -s "$dpid_file" ] || fail "fake daemon never started (watchdog test)"
kill -TERM "$sup"
gone_within "$sup" || { kill "$sup" 2>/dev/null; fail "supervisor did not exit after TERM (watchdog test)"; }
wait "$sup" 2>/dev/null || true
stray=1
for _ in $(seq 1 20); do
    pgrep -f "sleep 47.31" >/dev/null || { stray=0; break; }
    sleep 0.1
done
if [ "$stray" -ne 0 ]; then
    pkill -f "sleep 47.31" 2>/dev/null || true
    fail "a clean stop left the watchdog's sleep running"
fi

# 6c. A log the supervisor cannot read (so `wc -c` fails) is treated as size 0:
#     the supervisor neither aborts nor prints a shell error, and still runs
#     the daemon. Root can read a mode-0200 file, so this case needs non-root.
if [ "$(id -u)" -ne 0 ]; then
    : >"$count"
    : >"$log"
    chmod 200 "$log"
    errs="$work/supervise.err"
    rc=0
    RH_BACKOFF=0 RH_MAX_FAILS=3 RH_LOG_MAX_BYTES=0 FAKE_CODE=0 supervise 2>"$errs" || rc=$?
    chmod 600 "$log"
    [ "$rc" -eq 0 ] || fail "supervisor with an unreadable log exited $rc: $(cat "$errs")"
    [ "$(wc -l <"$count")" -eq 1 ] || fail "daemon did not run with an unreadable log"
    [ ! -s "$errs" ] || fail "supervisor printed errors for an unreadable log: $(cat "$errs")"
fi

# 7. A stop during a long backoff sleep is handled at once, not after it.
: >"$count"
: >"$log"
RH_DAEMON="$fake" RH_CONFIG=/dev/null RH_LOG="$log" RH_PIDFILE="$pidfile" \
    RH_BACKOFF=30 RH_MAX_FAILS=5 FAKE_COUNT="$count" FAKE_CODE=1 \
    sh "$init" __supervise &
sup=$!
for _ in $(seq 1 30); do grep -q "restart #1 in 30s" "$log" && break; sleep 0.1; done
grep -q "restart #1 in 30s" "$log" || fail "supervisor never entered the backoff"
kill -TERM "$sup"
gone_within "$sup" || { kill -KILL "$sup" 2>/dev/null; fail "stop waited out the backoff sleep"; }
wait "$sup" 2>/dev/null || true
[ "$(wc -l <"$count")" -eq 1 ] || fail "daemon restarted after a stop during backoff"

# The start/stop entry points call start-stop-daemon; replace it with a stub
# that records its arguments and fails like a missing/stale pidfile would.
mkdir -p "$work/bin"
cat >"$work/bin/start-stop-daemon" <<'EOF'
#!/bin/sh
printf '%s\n' "$*" >>"$SSD_ARGS"
# With SSD_KILL set, -K -p <pidfile> really signals the PID, like the real tool.
if [ "$1" = -K ] && [ -n "${SSD_KILL:-}" ]; then
    kill "$(cat "$3")" 2>/dev/null
fi
exit "${SSD_CODE:-0}"
EOF
chmod +x "$work/bin/start-stop-daemon"
ssd_args="$work/ssd-args"

# 8. stop with a missing or stale pidfile still completes (the stock-UI resume
#    must run) and exits 0, even though start-stop-daemon -K fails.
rc=0
out=$(PATH="$work/bin:$PATH" SSD_ARGS="$ssd_args" SSD_CODE=1 \
    RH_PIDFILE="$work/missing.pid" sh "$init" stop) || rc=$?
[ "$rc" -eq 0 ] || fail "stop must exit 0 when start-stop-daemon -K fails (got $rc)"
case "$out" in *done*) ;; *) fail "stop did not run to completion: $out" ;; esac

# 9. start launches the supervisor by an absolute path through sh, even when
#    the script is invoked by a relative path (start-stop-daemon -b chdirs to /).
: >"$ssd_args"
cp "$init" "$work/rayhunter_daemon"
(cd "$work" && PATH="$work/bin:$PATH" SSD_ARGS="$ssd_args" RH_LOG="$log" \
    RH_PIDFILE="$pidfile" sh ./rayhunter_daemon start >/dev/null)
grep -q -- "--startas /bin/sh -- $work/./rayhunter_daemon __supervise" "$ssd_args" \
    || fail "start must use an absolute script path: $(cat "$ssd_args")"

# 9b. start rotates the previous session's log at the RH_LOG override, not at
#     the hard-coded /data/rayhunter/rayhunter.log (agy #67 round 6).
rlog="$work/override.log"
echo "previous session" >"$rlog"
rm -f "$rlog.1"
: >"$ssd_args"
PATH="$work/bin:$PATH" SSD_ARGS="$ssd_args" RH_LOG="$rlog" \
    RH_PIDFILE="$pidfile" sh "$init" start >/dev/null
[ ! -e "$rlog" ] || fail "start must rotate RH_LOG away: $rlog still exists"
[ "$(cat "$rlog.1" 2>/dev/null)" = "previous session" ] \
    || fail "start must rotate RH_LOG to RH_LOG.1"

# 10. restart runs stop then start through sh, so it works when the script is
#     not executable (the installed copy need not carry the x bit).
#     A fake supervisor (its command line carries __supervise, like the real
#     one) stands in for a running instance, so stop really signals it.
: >"$ssd_args"
chmod 0644 "$work/rayhunter_daemon"
sh -c 'trap "exit 0" TERM; while :; do sleep 0.1; done' rayhunter_daemon __supervise &
fakesup=$!
echo "$fakesup" >"$work/live.pid"
rc=0
(cd "$work" && PATH="$work/bin:$PATH" SSD_ARGS="$ssd_args" SSD_KILL=1 RH_LOG="$log" \
    RH_PIDFILE="$work/live.pid" sh ./rayhunter_daemon restart >/dev/null) || rc=$?
kill "$fakesup" 2>/dev/null || true
wait "$fakesup" 2>/dev/null || true
[ "$rc" -eq 0 ] || fail "restart of a non-executable script must exit 0 (got $rc)"
grep -q -- "^-K -p $work/live.pid" "$ssd_args" \
    || fail "restart did not stop: $(cat "$ssd_args")"
grep -q -- "--startas /bin/sh -- $work/./rayhunter_daemon __supervise" "$ssd_args" \
    || fail "restart did not start the supervisor: $(cat "$ssd_args")"
[ "$(grep -c . "$ssd_args")" -eq 2 ] || fail "restart must stop once then start once: $(cat "$ssd_args")"
[ "$(grep -n -- '-K' "$ssd_args" | cut -d: -f1)" = 1 ] || fail "restart must stop before it starts"

# 11. A stale pidfile (the supervisor was SIGKILLed, so its EXIT trap never
#     removed it) whose PID now belongs to an unrelated live process: stop must
#     not signal that process; it removes the stale pidfile and completes.
sleep 30 &
unrelated=$!
echo "$unrelated" >"$work/stale.pid"
: >"$ssd_args"
rc=0
out=$(PATH="$work/bin:$PATH" SSD_ARGS="$ssd_args" SSD_KILL=1 \
    RH_PIDFILE="$work/stale.pid" sh "$init" stop) || rc=$?
alive=0
kill -0 "$unrelated" 2>/dev/null && alive=1
kill "$unrelated" 2>/dev/null || true
wait "$unrelated" 2>/dev/null || true
[ "$alive" -eq 1 ] || fail "stop signalled an unrelated process named by a stale pidfile"
[ "$rc" -eq 0 ] || fail "stop with a stale pidfile must exit 0 (got $rc)"
case "$out" in *done*) ;; *) fail "stop with a stale pidfile did not complete: $out" ;; esac
[ ! -s "$ssd_args" ] || fail "stop must not call start-stop-daemon -K on a stale pidfile: $(cat "$ssd_args")"
[ ! -e "$work/stale.pid" ] || fail "stop must remove a stale pidfile"

# 12. start with the same kind of stale pidfile removes it (so it cannot make
#     start-stop-daemon -S refuse) and still starts the supervisor, leaving the
#     unrelated process alone.
sleep 30 &
unrelated=$!
echo "$unrelated" >"$work/stale.pid"
: >"$ssd_args"
rc=0
PATH="$work/bin:$PATH" SSD_ARGS="$ssd_args" RH_LOG="$log" \
    RH_PIDFILE="$work/stale.pid" sh "$init" start >/dev/null || rc=$?
alive=0
kill -0 "$unrelated" 2>/dev/null && alive=1
kill "$unrelated" 2>/dev/null || true
wait "$unrelated" 2>/dev/null || true
[ "$alive" -eq 1 ] || fail "start signalled an unrelated process named by a stale pidfile"
[ "$rc" -eq 0 ] || fail "start with a stale pidfile must exit 0 (got $rc)"
[ ! -e "$work/stale.pid" ] || fail "start must remove a stale pidfile before -S"
grep -q -- "^-S .*__supervise" "$ssd_args" || fail "start with a stale pidfile did not start: $(cat "$ssd_args")"

# 13. A supervisor that outlives stop's 10 s wait (the daemon may still hold
#     the input grab): stop warns, does not resume the stock UI, and fails, so
#     a caller can tell the daemon may still be running.
sh -c 'trap "" TERM; while :; do sleep 0.1; done' rayhunter_daemon __supervise &
stuck=$!
echo "$stuck" >"$work/stuck.pid"
errs="$work/stop.err"
rc=0
out=$(PATH="$work/bin:$PATH" SSD_ARGS="$ssd_args" SSD_KILL=1 RH_PIDFILE="$work/stuck.pid" \
    sh "$init" stop 2>"$errs") || rc=$?
kill -KILL "$stuck" 2>/dev/null || true
wait "$stuck" 2>/dev/null || true
[ "$rc" -ne 0 ] || fail "stop with a stuck supervisor must exit non-zero"
case "$out" in *done*) fail "stop with a stuck supervisor must not report done: $out" ;; esac
grep -q "still running after 10s; not resuming the stock UI" "$errs" \
    || fail "stop must warn instead of resuming the stock UI: $(cat "$errs")"

# 13b. restart with such a stuck supervisor fails closed: the failed stop ends
#      it (set -e) before `start`, which would otherwise find the live pidfile,
#      spawn nothing and return 0, leaving the device unmonitored once the old
#      supervisor exits and its EXIT trap removes the pidfile.
sh -c 'trap "" TERM; while :; do sleep 0.1; done' rayhunter_daemon __supervise &
stuck=$!
echo "$stuck" >"$work/stuck.pid"
: >"$ssd_args"
rc=0
(cd "$work" && PATH="$work/bin:$PATH" SSD_ARGS="$ssd_args" SSD_KILL=1 RH_LOG="$log" \
    RH_PIDFILE="$work/stuck.pid" sh ./rayhunter_daemon restart >/dev/null 2>&1) || rc=$?
kill -KILL "$stuck" 2>/dev/null || true
wait "$stuck" 2>/dev/null || true
[ "$rc" -ne 0 ] || fail "restart with a stuck supervisor must exit non-zero"
grep -q -- "^-K -p $work/stuck.pid" "$ssd_args" \
    || fail "restart with a stuck supervisor did not try to stop it: $(cat "$ssd_args")"
if grep -q -- "^-S " "$ssd_args"; then
    fail "restart must not start after a failed stop: $(cat "$ssd_args")"
fi

# 14. start while a supervisor already runs does nothing: the running daemon's log is
#     not rotated away and start-stop-daemon -S is never called (T-OR-196).
sh -c 'trap "exit 0" TERM; while :; do sleep 0.1; done' rayhunter_daemon __supervise &
running=$!
echo "$running" >"$work/running.pid"
rlog="$work/running.log"
echo "current session" >"$rlog"
rm -f "$rlog.1"
: >"$ssd_args"
out=$(PATH="$work/bin:$PATH" SSD_ARGS="$ssd_args" RH_LOG="$rlog" \
    RH_PIDFILE="$work/running.pid" sh "$init" start)
kill "$running" 2>/dev/null || true
wait "$running" 2>/dev/null || true
case "$out" in *"already running"*) ;; *) fail "start over a live supervisor did not say so: $out" ;; esac
[ "$(cat "$rlog" 2>/dev/null)" = "current session" ] || fail "start over a live supervisor rotated its log"
[ ! -e "$rlog.1" ] || fail "start over a live supervisor created $rlog.1"
[ ! -s "$ssd_args" ] || fail "start over a live supervisor called start-stop-daemon: $(cat "$ssd_args")"

# 15. resume_stock_ui, with pidof stubbed: a stopped stock program is resumed and the
#     panel lit -- unless a daemon is still running (an orphan may hold the input
#     grab), when it is left paused. The panel path is a scratch directory.
mkdir -p "$work/stub" "$work/panel"
cat >"$work/stub/pidof" <<'EOF'
#!/bin/sh
case "$1" in
qt_daemon) [ -n "${QT_PID:-}" ] && echo "$QT_PID" ;;
fake-daemon) [ -n "${ORPHAN_PID:-}" ] && echo "$ORPHAN_PID" ;;
esac
exit 0
EOF
chmod +x "$work/stub/pidof"
proc_state() {
    sed -n 's/^State:[[:space:]]*\([A-Z]\).*/\1/p' "/proc/$1/status" 2>/dev/null
}
# 15a. An orphaned daemon is running: the stock program stays stopped.
sleep 300 &
qt=$!
kill -STOP "$qt"
for _ in $(seq 1 20); do [ "$(proc_state "$qt")" = T ] && break; sleep 0.05; done
: >"$work/panel/bl_gpio"
errs="$work/resume.err"
PATH="$work/stub:$work/bin:$PATH" SSD_ARGS="$ssd_args" QT_PID="$qt" ORPHAN_PID=1 \
    RH_DAEMON="$fake" RH_PANEL="$work/panel" RH_PIDFILE="$work/none.pid" \
    sh "$init" stop >/dev/null 2>"$errs"
state=$(proc_state "$qt")
[ "$state" = T ] || { kill -KILL "$qt"; fail "stock UI resumed while a daemon still runs (state $state)"; }
[ ! -s "$work/panel/bl_gpio" ] || { kill -KILL "$qt"; fail "panel switched while a daemon still runs"; }
grep -q "still running; not resuming the stock UI" "$errs" \
    || { kill -KILL "$qt"; fail "no warning when leaving the stock UI paused: $(cat "$errs")"; }
# 15b. No daemon: it is resumed and the panel lit.
PATH="$work/stub:$work/bin:$PATH" SSD_ARGS="$ssd_args" QT_PID="$qt" \
    RH_DAEMON="$fake" RH_PANEL="$work/panel" RH_PIDFILE="$work/none.pid" \
    sh "$init" stop >/dev/null 2>&1
for _ in $(seq 1 20); do [ "$(proc_state "$qt")" != T ] && break; sleep 0.05; done
state=$(proc_state "$qt")
kill -KILL "$qt" 2>/dev/null || true
wait "$qt" 2>/dev/null || true
[ "$state" != T ] || fail "stock UI not resumed after the daemon exited"
[ "$(cat "$work/panel/bl_gpio")" = 1 ] || fail "panel not lit on resume"
[ "$(cat "$work/panel/sleep_mode" 2>/dev/null)" = 1 ] || fail "panel not woken on resume"

# 16. The supervisor writes the boot clock's fallback timestamp (T-OR-207): the
#     current UTC time as 14 digits, written atomically (no temp file left).
rm -f "$RH_TIMESTAMP_FILE"
: >"$count"
before=$(date -u +%Y%m%d%H%M%S)
RH_BACKOFF=0 FAKE_CODE=0 FAKE_DELAY=0.5 supervise >/dev/null 2>&1 || fail "clean supervisor run failed"
after=$(date -u +%Y%m%d%H%M%S)
stamp=$(cat "$RH_TIMESTAMP_FILE" 2>/dev/null) || fail "no timestamp written"
case $stamp in
    [0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9]) ;;
    *) fail "timestamp is not 14 digits: '$stamp'" ;;
esac
if [ "$stamp" -lt "$before" ] || [ "$stamp" -gt "$after" ]; then
    fail "timestamp $stamp not within $before..$after"
fi
[ ! -e "$RH_TIMESTAMP_FILE.tmp" ] || fail "temp timestamp file left behind"

# 17. A stored timestamp in the future (a clock once pushed forward) is replaced
#     by the current time, so it cannot be restored on every later boot.
echo 29991231235959 >"$RH_TIMESTAMP_FILE"
RH_BACKOFF=0 FAKE_CODE=0 FAKE_DELAY=0.5 supervise >/dev/null 2>&1 || fail "clean supervisor run failed"
stamp=$(cat "$RH_TIMESTAMP_FILE")
[ "$stamp" != 29991231235959 ] || fail "a future timestamp was kept"
[ "$stamp" -le "$(date -u +%Y%m%d%H%M%S)" ] || fail "timestamp $stamp is still in the future"

# 17b. A clock earlier than RH_TIMESTAMP_FLOOR (one reset to 1970 or 1980) is
#      never written: here the floor is set above the real time to simulate it.
echo 20261212000000 >"$RH_TIMESTAMP_FILE"
RH_TIMESTAMP_FLOOR=29990101000000 RH_BACKOFF=0 FAKE_CODE=0 FAKE_DELAY=0.5 supervise >/dev/null 2>&1 \
    || fail "clean supervisor run failed"
[ "$(cat "$RH_TIMESTAMP_FILE")" = 20261212000000 ] || fail "an implausibly old clock was written"

# The refresh loop's PID: the supervisor's child still running the init script
# (the fake daemon's command line names the fake daemon instead).
keeper_of() {
    local c
    for c in $(pgrep -P "$1" 2>/dev/null); do
        if grep -qa '__supervise' "/proc/$c/cmdline" 2>/dev/null; then
            echo "$c"
            return 0
        fi
    done
    return 1
}

# 18. The refresh is periodic, not only at start: with the supervisor still
#     running, a deleted timestamp is written again within the interval; after
#     a stop, it is never written again.
rm -f "$RH_TIMESTAMP_FILE"
RH_TIMESTAMP_INTERVAL=1 RH_TIMESTAMP_POLL=1 RH_BACKOFF=0 FAKE_CODE=0 FAKE_DELAY=30 \
    RH_DAEMON="$fake" RH_CONFIG=/dev/null RH_LOG="$log" RH_PIDFILE="$pidfile" FAKE_COUNT="$count" \
    sh "$init" __supervise >/dev/null 2>&1 &
sup=$!
for _ in $(seq 1 30); do [ -s "$RH_TIMESTAMP_FILE" ] && break; sleep 0.1; done
[ -s "$RH_TIMESTAMP_FILE" ] || fail "no timestamp written at supervisor start"
rm -f "$RH_TIMESTAMP_FILE"
for _ in $(seq 1 40); do [ -s "$RH_TIMESTAMP_FILE" ] && break; sleep 0.1; done
[ -s "$RH_TIMESTAMP_FILE" ] || fail "the timestamp was not refreshed while the supervisor ran"
kill -TERM "$sup"
wait "$sup" 2>/dev/null || true
rm -f "$RH_TIMESTAMP_FILE"
sleep 2.5
[ ! -e "$RH_TIMESTAMP_FILE" ] || fail "the timestamp refresh loop outlived the supervisor"

# 18b. If the refresh loop dies first, the supervisor still exits cleanly: its
#      EXIT trap still removes the pidfile. Under dash a stop occasionally takes
#      the full RH_STOP_TIMEOUT (T-OR-210, also in v2.1.0), so the timeout is
#      short here and the wait allows for it.
RH_STOP_TIMEOUT=1 RH_TIMESTAMP_INTERVAL=1 RH_TIMESTAMP_POLL=1 RH_BACKOFF=0 FAKE_CODE=0 FAKE_DELAY=30 \
    RH_DAEMON="$fake" RH_CONFIG=/dev/null RH_LOG="$log" RH_PIDFILE="$pidfile" FAKE_COUNT="$count" \
    sh "$init" __supervise >/dev/null 2>&1 &
sup=$!
for _ in $(seq 1 30); do keeper=$(keeper_of "$sup") && break; sleep 0.1; done
[ -n "${keeper:-}" ] || fail "no refresh loop found under the supervisor"
kill -KILL "$keeper"
sleep 0.3
kill -TERM "$sup"
gone_within "$sup" || gone_within "$sup" || fail "supervisor did not exit after its refresh loop died"
wait "$sup" 2>/dev/null || true
[ ! -e "$pidfile" ] || fail "pidfile left behind when the refresh loop died first"

# 18c. A SIGKILLed supervisor (its EXIT trap never runs) does not leave the
#      refresh loop behind for a whole interval: it checks every
#      RH_TIMESTAMP_POLL seconds.
RH_TIMESTAMP_INTERVAL=1800 RH_TIMESTAMP_POLL=1 RH_BACKOFF=0 FAKE_CODE=0 FAKE_DELAY=30 \
    RH_DAEMON="$fake" RH_CONFIG=/dev/null RH_LOG="$log" RH_PIDFILE="$pidfile" FAKE_COUNT="$count" \
    sh "$init" __supervise >/dev/null 2>&1 &
sup=$!
keeper=
for _ in $(seq 1 30); do keeper=$(keeper_of "$sup") && break; sleep 0.1; done
[ -n "$keeper" ] || fail "no refresh loop found under the supervisor"
daemon=$(pgrep -P "$sup" -f fake-daemon | head -n 1)
kill -KILL "$sup"
wait "$sup" 2>/dev/null || true
gone_within "$keeper" || fail "the refresh loop outlived a SIGKILLed supervisor by more than 3 s"
# The fake daemon is orphaned by the SIGKILL; do not leave it running.
if [ -n "$daemon" ]; then kill -KILL "$daemon" 2>/dev/null || true; fi
rm -f "$pidfile"

echo "PASS: supervisor give-up, signal crash, clean exit, capped backoff, healthy reset, stop waits/kills, second stop waits, no stray watchdog, unreadable log, stop during backoff, stop/start/restart entry points, stuck-stop fails closed, start over a live supervisor, stock-UI resume guard, boot-clock timestamp refresh (current time, plausibility floor, periodic, survives a dead loop, ends with a killed supervisor)"
