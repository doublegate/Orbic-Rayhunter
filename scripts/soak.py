#!/usr/bin/env python3
"""Soak sampler for the T-OR-102 continuous-recording soak.

Samples the device once per interval (default hourly) for at least the given duration and
appends one row per sample to a CSV, plus a Markdown table for docs/PERFORMANCE.md at the end.

Per sample:

- from the daemon's HTTP API (no shell): reachability, the current recording entry and its
  QMDL size, free space on the recording partition, battery level. With `[api_auth]` set on
  the device, the credential comes from the same environment as `orx`: ORX_API_PASSWORD_FILE
  (preferred) or ORX_API_PASSWORD, and ORX_API_USER (default "admin"); never argv;
- through a short root-shell window: the daemon's PID (a change from the last known PID means
  it restarted), its CPU share between two counter reads, RSS, and MemAvailable. The :24 shell
  is an unauthenticated root shell, so it is opened with scripts/orbic-open-shell.py (password
  from the secrets file, never argv), used only for `cat`/`pidof`/`ps`, and closed again (its
  `nc` listener killed, then verified closed) in a `finally` before the sample ends. Use
  --no-shell to sample from the API only.

The run PASSES only if every sample reached the API, saw an active recording, never left free
space below --min-free-mb, never saw the daemon restart, saw the recording grow (overall,
and never flat across 3 consecutive samples), and (unless --no-shell) read the daemon's
figures and closed the root shell every time. Anything else is a FAIL with reasons.
Ctrl-C, SIGTERM and SIGHUP stop the run early but still close the shell, keep the
interrupted sample (a shell left open then is still a FAIL, also warned on stderr at
once) and write the report. Output never contains identifiers (only counts, sizes,
times, PIDs).

    scripts/soak.py --hours 72 --out backups/<date>-soak
    scripts/soak.py --selftest
"""

from __future__ import annotations

import argparse
import base64
import csv
import http.client
import ipaddress
import itertools
import json
import math
import os
import secrets
import signal
import socket
import stat
import subprocess
import sys
import time
import urllib.request
from dataclasses import dataclass, field
from pathlib import Path

CLK_TCK = 100  # Linux USER_HZ on the RC400L kernel
SCRIPTS = Path(__file__).resolve().parent
SHELL_PORT = 24
# One shell command's total time and output budget (the reads are a few KiB).
SHELL_DEADLINE = 30.0
SHELL_MAX_OUTPUT = 1 << 20
# After an open that was cut short, how long to wait before re-checking :24 for a
# listener the device bound late.
LATE_BIND_SETTLE = 5.0

# Notes that make a sample a failure for the verdict.
NOTE_API = "API failed"
NOTE_NOT_RECORDING = "not recording"
NOTE_RESTART = "daemon restarted"
NOTE_SHELL = "shell sample failed"
NOTE_OPEN_SHELL = ":24 left open"
PROBLEM_OPEN_SHELL = "the :24 root shell could not be confirmed closed"

# Signals that end the soak early. SIGTERM (kill, systemd stop) and SIGHUP (closed
# terminal/ssh session) are turned into KeyboardInterrupt by run(), so every one of
# them still closes the shell and writes the report.
STOP_SIGNALS = tuple(
    s
    for s in (
        signal.SIGINT,
        getattr(signal, "SIGTERM", None),
        getattr(signal, "SIGHUP", None),
    )
    if s
)

# The recording must keep growing. With hourly samples, STALL_SAMPLES = 3 means no
# growth across two consecutive intervals (2 h) fails the soak: one flat interval can
# be a quiet cell with a buffered writer, two in a row is a stalled DIAG writer. A soak
# that grew in hour 1 and then stalled would otherwise pass the first-vs-last check.
STALL_SAMPLES = 3


@dataclass
class Sample:
    hour: float
    api_ok: bool = False
    qmdl_bytes: int | None = None
    # Name of the current recording, so growth is only compared within one recording.
    entry: str | None = None
    disk_free_bytes: int | None = None
    battery: int | None = None
    pid: int | None = None
    cpu_ticks: int | None = None
    # time.monotonic() when cpu_ticks was read, for the CPU share between two reads.
    cpu_read_at: float | None = None
    cpu_pct: float | None = None
    rss_kb: int | None = None
    mem_available_kb: int | None = None
    notes: list[str] = field(default_factory=list)
    # An interrupt cut this sample short: it is kept (so a ":24 left open" note
    # still reaches the verdict) but its missing figures are not judged.
    partial: bool = False


def parse_proc_stat_ticks(stat: str) -> int:
    """utime + stime from /proc/<pid>/stat (fields 14 and 15; comm may contain spaces)."""
    rest = stat.rsplit(")", 1)[1].split()
    return int(rest[11]) + int(rest[12])


def parse_status_rss_kb(status: str) -> int | None:
    for line in status.splitlines():
        if line.startswith("VmRSS:"):
            return int(line.split()[1])
    return None


def parse_meminfo_available_kb(meminfo: str) -> int | None:
    for line in meminfo.splitlines():
        if line.startswith("MemAvailable:"):
            return int(line.split()[1])
    return None


def parse_pid(text: str) -> int | None:
    """The first token of `pidof`/`ps` output, only if it is a plain decimal PID."""
    token = text.split()[0] if text.split() else ""
    # isascii(): str.isdigit() also accepts e.g. superscript digits, which int() rejects.
    if not (token.isascii() and token.isdigit()):
        return None
    return int(token) if 0 < int(token) < 4_194_304 else None


def cpu_percent(prev_ticks: int, ticks: int, seconds: float) -> float | None:
    if seconds <= 0 or ticks < prev_ticks:
        return None
    return 100.0 * (ticks - prev_ticks) / CLK_TCK / seconds


def valid_ip(ip: str) -> str:
    """argparse type: an IP address literal, nothing else (it is used in URLs and sockets)."""
    try:
        # IPv4 only: the URL below is built without IPv6 brackets, and the unit is IPv4.
        return str(ipaddress.IPv4Address(ip))
    except ValueError as e:
        raise argparse.ArgumentTypeError(f"not an IP address: {ip!r}") from e


PASSWORD_FILE_MAX = 4096


def read_password_file(path: str) -> str:
    """First line of a private (owner-only, mode 0600) regular file, as orx reads it.

    One descriptor is opened (O_NONBLOCK, so a FIFO cannot hang it) and every check
    runs on it, so the file checked is the file read."""
    fd = os.open(path, os.O_RDONLY | os.O_NONBLOCK)
    try:
        st = os.fstat(fd)
        if not stat.S_ISREG(st.st_mode):
            raise ValueError("ORX_API_PASSWORD_FILE is not a regular file")
        if hasattr(os, "geteuid") and st.st_uid != os.geteuid():
            raise ValueError("ORX_API_PASSWORD_FILE is not owned by the current user")
        if stat.S_IMODE(st.st_mode) & 0o077:
            raise ValueError("ORX_API_PASSWORD_FILE lets others read it (chmod 600)")
        data = b""
        while len(data) <= PASSWORD_FILE_MAX:
            chunk = os.read(fd, PASSWORD_FILE_MAX + 1 - len(data))
            if not chunk:
                break
            data += chunk
        if len(data) > PASSWORD_FILE_MAX:
            raise ValueError("ORX_API_PASSWORD_FILE is too large")
    finally:
        os.close(fd)
    return data.decode("utf-8").split("\n", 1)[0].rstrip("\r")


def auth_header(env: dict[str, str]) -> str | None:
    """HTTP Basic credential from orx's environment variables, or None when unset."""
    password = None
    path = env.get("ORX_API_PASSWORD_FILE")
    if path:
        password = read_password_file(path)
        if not password.strip():
            raise ValueError("ORX_API_PASSWORD_FILE has an empty first line")
    elif env.get("ORX_API_PASSWORD"):
        password = env["ORX_API_PASSWORD"]
        # The same rules as orx: whitespace only is a mistake, not a password.
        if not password.strip():
            raise ValueError("ORX_API_PASSWORD is set but contains only whitespace")
    if password is None:
        return None
    user = env.get("ORX_API_USER", "admin")
    if ":" in user:
        # RFC 7617: the user-id cannot contain a colon (it would split wrongly).
        raise ValueError("ORX_API_USER must not contain ':'")
    token = base64.b64encode(f"{user}:{password}".encode()).decode()
    return f"Basic {token}"


# The daemon's JSON replies are a few KiB; a bigger one is refused, not buffered.
MAX_API_BYTES = 4 * 1024 * 1024


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def get_json(ip: str, path: str, auth: str | None) -> dict:
    req = urllib.request.Request(f"http://{ip}:8080{path}")
    if auth:
        # Unredirected: a 3xx never carries the credential to another location.
        req.add_unredirected_header("Authorization", auth)
    # No proxy: the unit is on a direct USB link, and an ambient HTTP_PROXY would
    # otherwise receive the Basic credential.
    # No redirects either: the daemon never sends one, so a 3xx is refused (an
    # HTTPError, i.e. an OSError) instead of followed somewhere else.
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), _NoRedirect())
    with opener.open(req, timeout=15) as r:
        body = r.read(MAX_API_BYTES + 1)
    if len(body) > MAX_API_BYTES:
        raise ValueError(f"{path}: response larger than {MAX_API_BYTES} bytes")
    data = json.loads(body)
    if not isinstance(data, dict):
        raise TypeError(f"{path}: expected a JSON object")
    return data


def obj(value: object) -> dict:
    """A JSON object field, treating null or a wrong type as empty."""
    return value if isinstance(value, dict) else {}


def int_or_none(value: object) -> int | None:
    return value if isinstance(value, int) and not isinstance(value, bool) else None


def shell(ip: str, cmd: str) -> str:
    """Run one read-only command on the :24 shell and return its output."""
    # A per-call nonce: device output can never contain it by accident.
    marker = f"__SOAK_END_{secrets.token_hex(8)}__"
    # Bounded in total time and size, not just per recv: a device that keeps trickling
    # output can neither hang the sampler nor grow `out` without limit.
    deadline = time.monotonic() + SHELL_DEADLINE
    with socket.create_connection((ip, SHELL_PORT), timeout=10) as s:
        s.sendall(f"{cmd}; echo {marker}\n".encode())
        out = b""
        while marker.encode() not in out:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError(f"shell output not complete in {SHELL_DEADLINE} s")
            s.settimeout(remaining)
            chunk = s.recv(65536)
            if not chunk:
                # A drop before the marker means truncated output: never parse a
                # partial /proc read as a valid measurement.
                raise OSError("shell closed before the end of its output")
            out += chunk
            if len(out) > SHELL_MAX_OUTPUT:
                raise OSError(f"shell output over {SHELL_MAX_OUTPUT} bytes")
    return out.decode(errors="replace").replace(marker, "").strip()


def shell_port_open(ip: str) -> bool:
    try:
        with socket.create_connection((ip, SHELL_PORT), timeout=3):
            return True
    except OSError:
        return False


def close_shell(ip: str, settle: float = 0.0) -> bool:
    """Kill the :24 `nc` listener; True only once the port is verified closed.

    Ctrl-C (and SIGTERM/SIGHUP, which run() turns into an interrupt) are ignored while
    this runs, so a second signal cannot abort the close and leave the root shell
    listening. With `settle` > 0 (an open that was cut short), wait that long and
    check again: the device may bind the listener AFTER the first check found the
    port closed.
    """
    previous = {sig: signal.signal(sig, signal.SIG_IGN) for sig in STOP_SIGNALS}
    try:
        closed = _close_shell(ip)
        if settle > 0:
            time.sleep(settle)
            # The later check is the verified state: it kills any listener that
            # bound late and confirms :24 is closed now, so it decides.
            closed = _close_shell(ip)
        return closed
    finally:
        for sig, handler in previous.items():
            signal.signal(sig, handler)


def _close_shell(ip: str) -> bool:
    if not shell_port_open(ip):
        return True
    # `ps w`: BusyBox `ps` cuts the command line at 80 columns.
    for line in shell(ip, "ps w").splitlines():
        if "nc -ll -p 24" in line and "grep" not in line:
            pid = parse_pid(line)
            if pid is None:
                continue
            try:
                with socket.create_connection((ip, SHELL_PORT), timeout=10) as s:
                    s.sendall(f"kill {pid}\n".encode())
                    time.sleep(1)
            except OSError:
                pass
    time.sleep(1)
    return not shell_port_open(ip)


def sample_api(ip: str, s: Sample, auth: str | None) -> None:
    try:
        stats = get_json(ip, "/api/system-stats", auth)
        manifest = get_json(ip, "/api/qmdl-manifest", auth)
    # http.client errors (BadStatusLine, IncompleteRead, ...) are not OSErrors: a
    # malformed reply must count as a failed sample, never end the soak.
    except (OSError, ValueError, TypeError, http.client.HTTPException) as e:
        s.notes.append(f"{NOTE_API}: {type(e).__name__}")
        return
    s.api_ok = True
    s.disk_free_bytes = int_or_none(obj(stats.get("disk_stats")).get("available_bytes"))
    s.battery = int_or_none(obj(stats.get("battery_status")).get("level"))
    current = obj(manifest.get("current_entry"))
    s.qmdl_bytes = int_or_none(current.get("qmdl_size_bytes"))
    name = current.get("name")
    s.entry = name if isinstance(name, str) else None
    if not current:
        s.notes.append(NOTE_NOT_RECORDING)


def sample_shell(ip: str, s: Sample) -> None:
    # True once the opener has run to completion; an open cut short (interrupt,
    # timeout) may still bind :24 on the device after we look.
    open_finished = False
    try:
        opened = subprocess.run(
            [sys.executable, str(SCRIPTS / "orbic-open-shell.py"), "--ip", ip],
            check=False,
            capture_output=True,
            text=True,
            timeout=120,
        )
        # Only a SUCCESSFUL open is final: a non-zero exit (its own wait timed
        # out after triggering the device) can still be followed by a late bind.
        open_finished = opened.returncode == 0
        if opened.returncode != 0:
            s.notes.append(f"{NOTE_SHELL}: could not open :24")
            return
        pid = parse_pid(shell(ip, "pidof rayhunter-daemon"))
        if pid is None:
            s.notes.append(f"{NOTE_SHELL}: daemon not running")
            return
        s.pid = pid
        s.cpu_ticks = parse_proc_stat_ticks(shell(ip, f"cat /proc/{pid}/stat"))
        s.cpu_read_at = time.monotonic()
        s.rss_kb = parse_status_rss_kb(shell(ip, f"cat /proc/{pid}/status"))
        s.mem_available_kb = parse_meminfo_available_kb(shell(ip, "cat /proc/meminfo"))
        if s.rss_kb is None or s.mem_available_kb is None:
            s.notes.append(f"{NOTE_SHELL}: RSS or MemAvailable missing")
    except (OSError, ValueError, IndexError, subprocess.TimeoutExpired) as e:
        s.notes.append(f"{NOTE_SHELL}: {type(e).__name__}")
    finally:
        try:
            closed = close_shell(ip, settle=0.0 if open_finished else LATE_BIND_SETTLE)
        except OSError:
            closed = False
        if not closed:
            s.notes.append(NOTE_OPEN_SHELL)
            # Say so NOW: if an interrupt is unwinding through here, the sample row
            # may never be printed, and an exposed root shell must not go unnoticed.
            print(
                f"WARNING: the :24 root shell on {ip} could not be confirmed closed; "
                "close it by hand (kill the `nc -ll -p 24` listener or reboot)",
                file=sys.stderr,
                flush=True,
            )


def compare(s: Sample, last: Sample | None) -> None:
    """Restart detection and CPU share against the last sample that read the daemon."""
    if last is None or s.pid is None:
        return
    if last.pid != s.pid:
        s.notes.append(f"{NOTE_RESTART} (pid {last.pid} -> {s.pid})")
    elif (
        last.cpu_ticks is not None
        and s.cpu_ticks is not None
        and last.cpu_read_at is not None
        and s.cpu_read_at is not None
    ):
        s.cpu_pct = cpu_percent(
            last.cpu_ticks, s.cpu_ticks, s.cpu_read_at - last.cpu_read_at
        )


def next_baseline(last: Sample | None, s: Sample) -> Sample | None:
    """The sample the NEXT one compares against (restart and CPU share).

    A sample that found the daemon but could not read its CPU ticks does not
    replace a baseline of the same pid: the next sample then measures CPU over two
    intervals instead of not at all. A new pid always becomes the baseline."""
    if s.pid is None:
        return last
    if (
        s.cpu_ticks is None
        and last is not None
        and last.pid == s.pid
        and last.cpu_ticks is not None
    ):
        return last
    return s


def mb(v: int | None, unit: int) -> str:
    return "" if v is None else f"{v / unit:.1f}"


HEADER = [
    "Hour",
    "CPU",
    "RSS (MiB)",
    "Free RAM (MiB)",
    "/data free (MiB)",
    "QMDL (MiB)",
    "Battery",
    "Notes",
]


def row(s: Sample) -> list[str]:
    return [
        f"{s.hour:.1f}",
        "" if s.cpu_pct is None else f"{s.cpu_pct:.2f}%",
        mb(s.rss_kb, 1024),
        mb(s.mem_available_kb, 1024),
        mb(s.disk_free_bytes, 1024 * 1024),
        mb(s.qmdl_bytes, 1024 * 1024),
        "" if s.battery is None else f"{s.battery}%",
        "; ".join(s.notes),
    ]


def markdown(samples: list[Sample]) -> str:
    lines = ["| " + " | ".join(HEADER) + " |", "|" + "---|" * len(HEADER)]
    lines += ["| " + " | ".join(row(s)) + " |" for s in samples]
    return "\n".join(lines) + "\n"


def verdict(samples: list[Sample], min_free_mb: float, use_shell: bool) -> list[str]:
    """Exit-criteria failures; empty means the soak passed. Fails closed."""
    if not samples:
        return ["no samples taken"]
    problems = []
    # An interrupted (partial) sample is judged ONLY on whether it left :24 open: its
    # other figures are missing because it was cut short, not because they failed.
    if any(s.partial and NOTE_OPEN_SHELL in s.notes for s in samples):
        problems.append(PROBLEM_OPEN_SHELL)
    samples = [s for s in samples if not s.partial]
    if not samples:
        return problems or ["no complete samples taken"]

    def any_note(prefix: str) -> bool:
        return any(n.startswith(prefix) for s in samples for n in s.notes)

    if any(not s.api_ok for s in samples):
        problems.append("daemon API unreachable in at least one sample")
    if any_note(NOTE_NOT_RECORDING):
        problems.append("not recording in at least one sample")
    if any_note(NOTE_RESTART):
        problems.append("daemon restarted during the soak")
    if any(s.api_ok and s.disk_free_bytes is None for s in samples):
        problems.append("free space could not be read in at least one sample")
    if any(
        s.disk_free_bytes is not None and s.disk_free_bytes / 2**20 < min_free_mb
        for s in samples
    ):
        problems.append(f"free space fell below {min_free_mb} MiB")
    if use_shell and any_note(NOTE_SHELL):
        problems.append("daemon figures could not be read in at least one sample")
    if any_note(NOTE_OPEN_SHELL) and PROBLEM_OPEN_SHELL not in problems:
        problems.append(PROBLEM_OPEN_SHELL)
    # A stalled DIAG writer keeps the API up and an entry open, but the file stops growing.
    recording = [
        s
        for s in samples
        if s.api_ok and not any(n == NOTE_NOT_RECORDING for n in s.notes)
    ]
    if any(s.qmdl_bytes is None for s in recording):
        problems.append("recording size could not be read in at least one sample")
    # Growth is judged within each run of consecutive samples on the SAME recording:
    # a new (smaller) recording started without a daemon restart is not a stall.
    segments: list[list[int]] = []
    prev_entry: object = object()
    for s in recording:
        if s.qmdl_bytes is None:
            continue
        if s.entry != prev_entry:
            segments.append([])
            prev_entry = s.entry
        segments[-1].append(s.qmdl_bytes)
    if any(b < a for seg in segments for a, b in itertools.pairwise(seg)):
        # The same recording got SMALLER: truncated or rewritten under the daemon.
        problems.append("the recording shrank between two samples")
    if not any_note(NOTE_RESTART):
        # "Did not grow" needs evidence: the only recording, or one sampled at least
        # STALL_SAMPLES times. A short earlier recording with one flat interval before a
        # rollover is the tolerated single flat interval, not a failure.
        measurable = [seg for seg in segments if len(seg) >= 2]
        if any(
            len(seg) >= 2
            and seg[-1] <= seg[0]
            and (len(segments) == 1 or len(seg) >= STALL_SAMPLES)
            for seg in segments
        ) or (measurable and not any(seg[-1] > seg[0] for seg in measurable)):
            # The second clause: recordings that roll over every couple of samples
            # each escape the per-segment test, but if NONE of them ever grew, the
            # writer was stalled for the whole soak.
            problems.append("the recording did not grow during the soak")
        elif not measurable and sum(len(seg) for seg in segments) >= 2:
            # Every sample landed on a different recording: growth was never
            # observed, so the soak cannot certify continuous recording.
            problems.append(
                "growth could not be verified: the recording changed between every sample"
            )
        elif any(
            seg[i + STALL_SAMPLES - 1] <= seg[i]
            for seg in segments
            for i in range(len(seg) - STALL_SAMPLES + 1)
        ):
            problems.append(
                f"the recording stopped growing for {STALL_SAMPLES} consecutive samples"
            )
    return problems


def sample_count(hours: float, interval: float) -> int:
    """Samples at t = 0, interval, ... up to and including the first at or past `hours`."""
    return math.ceil(hours * 3600 / interval) + 1


def run(args: argparse.Namespace) -> int:
    try:
        auth = auth_header(dict(os.environ))
    except (OSError, ValueError) as e:
        # A missing, unreadable or unsafe credential file is a usage error, not a
        # traceback (the messages name the variable or path, never the content).
        print(f"error: API credential: {e}", file=sys.stderr)
        return 2
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    csv_path = out / "soak.csv"
    for existing in (csv_path, out / "soak.md"):
        # One run per directory: appending would restart the Hour column
        # mid-file, and a stale soak.md would only be found after a 72 h run.
        if os.path.lexists(existing):
            print(
                f"error: {existing} exists; use a new --out directory",
                file=sys.stderr,
            )
            return 2
    samples: list[Sample] = []
    last_daemon: Sample | None = None
    start = time.monotonic()
    count = sample_count(args.hours, args.interval)
    aborted = None

    def stop(signum: int, _frame: object) -> None:
        raise KeyboardInterrupt(signal.Signals(signum).name)

    # SIGTERM/SIGHUP take the same path as Ctrl-C: close the shell, write the report.
    previous = {
        sig: signal.signal(sig, stop) for sig in STOP_SIGNALS if sig != signal.SIGINT
    }
    try:
        with csv_path.open("x", newline="") as f:
            writer = csv.writer(f)
            writer.writerow(HEADER)

            def record(s: Sample) -> None:
                samples.append(s)
                writer.writerow(row(s))
                f.flush()
                print(" | ".join(row(s)), flush=True)

            current: Sample | None = None
            try:
                for i in range(count):
                    if i:
                        time.sleep(
                            max(0.0, start + i * args.interval - time.monotonic())
                        )
                    current = Sample(hour=(time.monotonic() - start) / 3600)
                    sample_api(args.ip, current, auth)
                    if not args.no_shell:
                        sample_shell(args.ip, current)
                        compare(current, last_daemon)
                        last_daemon = next_baseline(last_daemon, current)
                    s, current = current, None
                    record(s)
                    if NOTE_OPEN_SHELL in s.notes:
                        # Never keep sampling with an unauthenticated root shell exposed.
                        aborted = "stopped early: the :24 root shell could not be confirmed closed"
                        break
            except KeyboardInterrupt as e:
                aborted = f"interrupted ({e})" if str(e) else "interrupted"
                if current is not None:
                    # The interrupt landed mid-sample: keep what it has -- above all a
                    # ":24 left open" note from sample_shell's cleanup -- so the
                    # verdict cannot miss an exposed root shell.
                    current.partial = True
                    current.notes.append("interrupted")
                    record(current)
    finally:
        for sig, handler in previous.items():
            signal.signal(sig, handler)
    problems = verdict(samples, args.min_free_mb, not args.no_shell)
    # Created exclusively, like soak.csv: never overwrite another run's report.
    try:
        with (out / "soak.md").open("x", encoding="utf-8") as md:
            md.write(markdown(samples))
    except OSError as e:
        problems.append(f"could not write soak.md: {e}")
    if aborted:
        problems.insert(0, aborted)
    print("PASS" if not problems else "FAIL: " + "; ".join(problems))
    return 0 if not problems else 1


def _selftest_interrupts() -> None:
    """An interrupt mid-sample (Ctrl-C or a converted SIGTERM) still records the
    open-shell failure, warns at once, and writes the report. Offline: the network
    helpers are replaced for the duration of the test."""
    import contextlib
    import io
    import tempfile
    import types

    g = globals()
    # Whatever SIGTERM handler the caller (a test harness, a service manager) had:
    # run() must restore exactly that, not necessarily SIG_DFL.
    sigterm_before = signal.getsignal(signal.SIGTERM)
    saved = {
        k: g[k]
        for k in ("sample_api", "sample_shell", "close_shell", "subprocess", "shell")
    }
    try:
        # 1) sample_shell: the open step is interrupted and the close fails -> the note
        #    is recorded and a warning printed before the interrupt propagates.
        def interrupted_run(*_a: object, **_k: object) -> None:
            raise KeyboardInterrupt

        g["subprocess"] = types.SimpleNamespace(
            run=interrupted_run, TimeoutExpired=subprocess.TimeoutExpired
        )
        settles: list[float] = []

        def failing_close(_ip: str, settle: float = 0.0) -> bool:
            settles.append(settle)
            return False

        g["close_shell"] = failing_close
        s = Sample(hour=0)
        err = io.StringIO()
        try:
            with contextlib.redirect_stderr(err):
                sample_shell("192.0.2.1", s)
            raise AssertionError("KeyboardInterrupt was swallowed")
        except KeyboardInterrupt:
            pass
        assert (
            NOTE_OPEN_SHELL in s.notes
            and "could not be confirmed closed" in err.getvalue()
        )
        # The open was cut short, so the close waits and re-checks for a late bind.
        assert settles == [LATE_BIND_SETTLE], settles
        # An opener that EXITS non-zero (its own wait timed out) also gets the
        # late-bind re-check; a successful one does not need it.
        for rc, want in ((1, LATE_BIND_SETTLE), (0, 0.0)):
            settles.clear()
            g["subprocess"] = types.SimpleNamespace(
                run=lambda *_a, rc=rc, **_k: types.SimpleNamespace(returncode=rc),
                TimeoutExpired=subprocess.TimeoutExpired,
            )
            g["shell"] = lambda _ip, _cmd: ""  # no daemon pid: sample ends early
            with contextlib.redirect_stderr(io.StringIO()):
                sample_shell("192.0.2.1", Sample(hour=0))
            assert settles == [want], (rc, settles)
        g["subprocess"] = saved["subprocess"]

        # 2) run(): the interrupted sample is kept and its open shell fails the run,
        #    for Ctrl-C and for SIGTERM alike.
        def api_ok(_ip: str, smp: Sample, _auth: object) -> None:
            smp.api_ok, smp.disk_free_bytes, smp.qmdl_bytes = True, 2**30, 1

        def shell_ctrl_c(_ip: str, smp: Sample) -> None:
            smp.notes.append(NOTE_OPEN_SHELL)
            raise KeyboardInterrupt

        def shell_sigterm(_ip: str, smp: Sample) -> None:
            smp.notes.append(NOTE_OPEN_SHELL)
            os.kill(os.getpid(), signal.SIGTERM)
            time.sleep(1)  # the handler raises before this returns
            raise AssertionError("SIGTERM was not converted to an interrupt")

        for shell_fn, why in (
            (shell_ctrl_c, "interrupted"),
            (shell_sigterm, "SIGTERM"),
        ):
            g["sample_api"], g["sample_shell"] = api_ok, shell_fn
            with tempfile.TemporaryDirectory() as td:
                ns = argparse.Namespace(
                    ip="192.0.2.1",
                    out=td,
                    hours=1.0,
                    interval=3600.0,
                    min_free_mb=32.0,
                    no_shell=False,
                )
                buf = io.StringIO()
                with contextlib.redirect_stdout(buf):
                    rc = run(ns)
                text = buf.getvalue()
                assert rc == 1, text
                assert why in text and PROBLEM_OPEN_SHELL in text, text
                assert NOTE_OPEN_SHELL in (Path(td) / "soak.csv").read_text()
                assert (Path(td) / "soak.md").exists()
        # run() restores the previous SIGTERM handler.
        assert signal.getsignal(signal.SIGTERM) is sigterm_before
    finally:
        g.update(saved)


def selftest() -> int:
    stat = "1234 (rayhunter-daemo) S 1 1 1 0 -1 4194560 100 0 0 0 250 50 0 0 20 0 9 0 99 1 2"
    assert parse_proc_stat_ticks(stat) == 300
    assert parse_proc_stat_ticks("7 (a b) S " + " ".join(["0"] * 10) + " 5 6") == 11
    assert parse_status_rss_kb("Name:\tx\nVmRSS:\t   3416 kB\n") == 3416
    assert parse_status_rss_kb("Name:\tx\n") is None
    assert (
        parse_meminfo_available_kb("MemTotal: 1 kB\nMemAvailable:  100776 kB\n")
        == 100776
    )
    assert cpu_percent(0, 100, 10.0) == 10.0
    assert cpu_percent(100, 50, 10.0) is None
    # PIDs from device output are validated before they reach a shell command.
    assert parse_pid("3106 root 0:00 nc -ll -p 24") == 3106
    assert (
        parse_pid("12;reboot") is None
        and parse_pid("") is None
        and parse_pid("0") is None
        and parse_pid(chr(0xB2)) is None  # superscript two: isdigit() but not int()
    )
    # IP literals only.
    assert valid_ip("192.168.1.1") == "192.168.1.1"
    for bad in ("192.168.1.1/x", "host:8080", "a b", "::1"):
        try:
            valid_ip(bad)
        except argparse.ArgumentTypeError:
            continue
        raise AssertionError(bad)
    # Credentials follow orx's environment variables.
    assert auth_header({}) is None
    assert (
        auth_header({"ORX_API_PASSWORD": "pw"})
        == "Basic " + base64.b64encode(b"admin:pw").decode()
    )
    assert (auth_header({"ORX_API_PASSWORD": "pw", "ORX_API_USER": ""}) or "").endswith(
        base64.b64encode(b":pw").decode()
    )
    import tempfile

    with tempfile.TemporaryDirectory() as td:
        pw = os.path.join(td, "pw")
        with open(pw, "w", encoding="utf-8") as f:
            f.write("secret\nignored\n")
        os.chmod(pw, 0o600)
        assert read_password_file(pw) == "secret"
        os.chmod(pw, 0o644)
        try:
            read_password_file(pw)
            raise AssertionError("a group/world-readable password file was accepted")
        except ValueError:
            pass
        fifo = os.path.join(td, "fifo")
        os.mkfifo(fifo, 0o600)
        try:
            read_password_file(fifo)  # must not block
            raise AssertionError("a FIFO was accepted as a password file")
        except ValueError:
            pass
    for bad_env in (
        {"ORX_API_PASSWORD": "   "},
        {"ORX_API_PASSWORD": "pw", "ORX_API_USER": "a:b"},
    ):
        try:
            auth_header(bad_env)
            raise AssertionError(f"accepted {bad_env}")
        except ValueError:
            pass
    # JSON nulls are empty, not crashes.
    assert obj(None) == {} and int_or_none(None) is None and int_or_none(True) is None
    # Restart detection compares with the last sample that read the daemon, even across a
    # sample whose shell failed.
    a = Sample(hour=0, api_ok=True, pid=5, cpu_ticks=0, cpu_read_at=0.0)
    b = Sample(
        hour=2,
        api_ok=True,
        disk_free_bytes=180 * 2**20,
        qmdl_bytes=1,
        pid=6,
        cpu_ticks=10,
        cpu_read_at=7200.0,
    )
    compare(b, a)
    assert any(n.startswith(NOTE_RESTART) for n in b.notes)
    c = Sample(hour=1, api_ok=True, pid=5, cpu_ticks=3600, cpu_read_at=3600.0)
    compare(c, a)
    assert c.cpu_pct == 1.0 and not c.notes
    # Verdict fails closed.
    ok = Sample(hour=0, api_ok=True, disk_free_bytes=180 * 2**20, qmdl_bytes=1, pid=5)
    assert verdict([ok], 32, True) == []
    assert verdict([], 32, True) == ["no samples taken"]
    assert verdict([ok, b], 32, True) == ["daemon restarted during the soak"]
    low = Sample(hour=0, api_ok=True, disk_free_bytes=10 * 2**20)
    assert "fell below" in verdict([low], 32, False)[0]
    assert verdict([Sample(hour=0, notes=[f"{NOTE_API}: URLError"])], 32, False)[
        0
    ].startswith("daemon API unreachable")
    free = 180 * 2**20
    unread_disk = Sample(hour=0, api_ok=True, qmdl_bytes=1, pid=5)
    assert verdict([unread_disk], 32, False) == [
        "free space could not be read in at least one sample"
    ]
    paused = Sample(
        hour=0, api_ok=True, disk_free_bytes=free, notes=[NOTE_NOT_RECORDING]
    )
    assert verdict([paused], 32, False) == ["not recording in at least one sample"]
    shell_failed = Sample(
        hour=0,
        api_ok=True,
        disk_free_bytes=free,
        qmdl_bytes=1,
        notes=[f"{NOTE_SHELL}: OSError"],
    )
    assert verdict([shell_failed], 32, True) == [
        "daemon figures could not be read in at least one sample"
    ]
    assert verdict([shell_failed], 32, False) == []
    left_open = Sample(
        hour=0, api_ok=True, disk_free_bytes=free, qmdl_bytes=1, notes=[NOTE_OPEN_SHELL]
    )
    assert verdict([left_open], 32, False) == [
        "the :24 root shell could not be confirmed closed"
    ]

    # The recording must be readable and must grow (a stalled DIAG writer fails).
    def rec(hour: int, size: int | None) -> Sample:
        return Sample(hour=hour, api_ok=True, disk_free_bytes=free, qmdl_bytes=size)

    assert verdict([rec(0, 0), rec(1, 200_000)], 32, False) == []
    assert verdict([rec(0, 500), rec(1, 500)], 32, False) == [
        "the recording did not grow during the soak"
    ]
    assert verdict([rec(0, 0), rec(1, None)], 32, False) == [
        "recording size could not be read in at least one sample"
    ]
    # Grew in hour 1, then flat for 3 consecutive samples: a stalled writer fails even
    # though last > first. One flat interval alone is tolerated.
    stalled = [rec(0, 0), rec(1, 100), rec(2, 100), rec(3, 100)]
    assert verdict(stalled, 32, False) == [
        f"the recording stopped growing for {STALL_SAMPLES} consecutive samples"
    ]
    assert verdict([rec(0, 0), rec(1, 100), rec(2, 100), rec(3, 200)], 32, False) == []
    # A new, smaller recording started without a daemon restart (a rollover) is not a
    # stall: growth is compared only within the same recording.
    a1, a2 = rec(0, 0), rec(1, 900)
    b1, b2 = rec(2, 10), rec(3, 400)
    a1.entry = a2.entry = "100"
    b1.entry = b2.entry = "200"
    assert verdict([a1, a2, b1, b2], 32, False) == []
    # A short earlier recording with one flat interval, then a healthy one: tolerated.
    a2.qmdl_bytes = 0
    assert verdict([a1, a2, b1, b2], 32, False) == []
    # The new recording itself stays flat over STALL_SAMPLES samples: a failure.
    b3 = rec(4, 10)
    b2.qmdl_bytes = 10
    b3.entry = "200"
    assert verdict([a1, a2, b1, b2, b3], 32, False) == [
        "the recording did not grow during the soak"
    ]
    # Recordings that roll over every two samples and NEVER grow: each segment is too
    # short for the per-segment test, but the whole soak saw no growth -- a failure.
    flat = [rec(h, 100) for h in range(4)]
    for s, e in zip(flat, ("1", "1", "2", "2")):
        s.entry = e
    assert verdict(flat, 32, False) == ["the recording did not grow during the soak"]
    # Same rollover pattern with growth in one segment: tolerated.
    flat[1].qmdl_bytes = 300
    assert verdict(flat, 32, False) == []
    # A different recording at every sample: nothing measurable, so not a pass.
    singles = [rec(h, 0) for h in range(3)]
    for h, s in enumerate(singles):
        s.entry = str(h)
    assert verdict(singles, 32, False) == [
        "growth could not be verified: the recording changed between every sample"
    ]
    # A single sample alone is not judged.
    assert verdict(singles[:1], 32, False) == []
    # The same recording getting smaller is a failure even though it grew overall.
    shrank = [rec(0, 0), rec(1, 500), rec(2, 300), rec(3, 900)]
    assert verdict(shrank, 32, False) == ["the recording shrank between two samples"]
    # A failed CPU read keeps the previous baseline of the same pid; a new pid
    # (or a first sample) always becomes the baseline.
    base = Sample(hour=0, pid=7, cpu_ticks=100, cpu_read_at=0.0)
    no_ticks = Sample(hour=1, pid=7)
    assert next_baseline(base, no_ticks) is base
    assert next_baseline(None, no_ticks) is no_ticks
    restarted = Sample(hour=1, pid=8)
    assert next_baseline(base, restarted) is restarted
    assert next_baseline(base, Sample(hour=1)) is base
    # An unusable credential file is a usage error (exit 2), not a traceback.
    import contextlib
    import io

    with tempfile.TemporaryDirectory() as td:
        keys = ("ORX_API_PASSWORD_FILE", "ORX_API_PASSWORD", "ORX_API_USER")
        env_before = {k: os.environ.get(k) for k in keys}
        for k in keys:
            os.environ.pop(k, None)
        os.environ["ORX_API_PASSWORD_FILE"] = str(Path(td) / "missing")
        try:
            ns = argparse.Namespace(out=str(Path(td) / "o"))
            err = io.StringIO()
            with contextlib.redirect_stderr(err):
                assert run(ns) == 2
            assert "API credential" in err.getvalue()
        finally:
            for k, v in env_before.items():
                if v is None:
                    os.environ.pop(k, None)
                else:
                    os.environ[k] = v
        # A leftover soak.md is refused before the run starts, not after it.
        for k in keys:
            os.environ.pop(k, None)
        try:
            o = Path(td) / "stale"
            o.mkdir()
            (o / "soak.md").write_text("old")
            err = io.StringIO()
            with contextlib.redirect_stderr(err):
                assert run(argparse.Namespace(out=str(o))) == 2
            assert "soak.md exists" in err.getvalue()
        finally:
            for k, v in env_before.items():
                if v is not None:
                    os.environ[k] = v
    # An interrupted (partial) sample counts only for a shell left open.
    cut = Sample(hour=1, partial=True, notes=[NOTE_OPEN_SHELL, "interrupted"])
    assert verdict([ok, cut], 32, True) == [PROBLEM_OPEN_SHELL]
    assert verdict([ok, Sample(hour=1, partial=True)], 32, True) == []
    _selftest_interrupts()
    # The run lasts at least the requested duration.
    assert sample_count(72, 3600) == 73
    assert sample_count(1.5, 3600) == 3
    table = markdown([ok])
    assert (
        table.startswith("| Hour | CPU |")
        and "QMDL" in table
        and table.count("\n") == 3
    )
    print("soak.py selftest: ok")
    return 0


def positive(value: str) -> float:
    v = float(value)
    if not math.isfinite(v) or v <= 0:
        raise argparse.ArgumentTypeError("must be a positive number")
    return v


def main() -> int:
    ap = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    ap.add_argument("--selftest", action="store_true")
    ap.add_argument("--ip", type=valid_ip, default="192.168.1.1")
    ap.add_argument("--hours", type=positive, default=72.0)
    ap.add_argument(
        "--interval", type=positive, default=3600.0, help="seconds between samples"
    )
    ap.add_argument(
        "--out", help="output directory (keep it under backups/, gitignored)"
    )
    ap.add_argument("--min-free-mb", type=positive, default=32.0)
    ap.add_argument("--no-shell", action="store_true", help="API only: no CPU/RSS/RAM")
    args = ap.parse_args()
    if args.selftest:
        return selftest()
    if not args.out:
        ap.error("--out is required (or use --selftest)")
    return run(args)


if __name__ == "__main__":
    sys.exit(main())
