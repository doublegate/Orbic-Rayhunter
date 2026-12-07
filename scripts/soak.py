#!/usr/bin/env python3
"""Soak sampler for the T-OR-102 continuous-recording soak.

Samples the device once per interval (default hourly) for a given duration and appends one
row per sample to a CSV, plus a Markdown table for docs/PERFORMANCE.md at the end.

Per sample:

- from the daemon's HTTP API (no shell): reachability, the current recording entry and its
  QMDL size, free space on the recording partition, battery level;
- through a short root-shell window: the daemon's PID (a change means it restarted), its CPU
  share over the interval and RSS, and MemAvailable. The :24 shell is an unauthenticated root
  shell, so it is opened with scripts/orbic-open-shell.py (password from the secrets file,
  never argv), used only for `cat`/`pidof`, and closed again (its `nc` listener killed) before
  the sample ends. Use --no-shell to sample from the API only.

Exit criteria checked at the end: no daemon restart, no failed API sample, free space never
below --min-free-mb. Output never contains identifiers (only counts, sizes, times, PIDs).

    scripts/soak.py --hours 72 --out backups/<date>-soak
    scripts/soak.py --selftest
"""

from __future__ import annotations

import argparse
import csv
import json
import socket
import subprocess
import sys
import time
import urllib.request
from dataclasses import dataclass, field
from pathlib import Path

CLK_TCK = 100  # Linux USER_HZ on the RC400L kernel
SCRIPTS = Path(__file__).resolve().parent


@dataclass
class Sample:
    hour: float
    api_ok: bool = False
    entry: str = ""
    qmdl_bytes: int | None = None
    disk_free_bytes: int | None = None
    battery: int | None = None
    pid: int | None = None
    cpu_ticks: int | None = None
    cpu_pct: float | None = None
    rss_kb: int | None = None
    mem_available_kb: int | None = None
    notes: list[str] = field(default_factory=list)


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


def cpu_percent(prev_ticks: int, ticks: int, seconds: float) -> float | None:
    if seconds <= 0 or ticks < prev_ticks:
        return None
    return 100.0 * (ticks - prev_ticks) / CLK_TCK / seconds


def get_json(ip: str, path: str) -> dict:
    with urllib.request.urlopen(f"http://{ip}:8080{path}", timeout=15) as r:
        return json.load(r)


def shell(ip: str, cmd: str) -> str:
    """Run one read-only command on the :24 shell and return its output."""
    marker = "__SOAK_END__"
    with socket.create_connection((ip, 24), timeout=10) as s:
        s.sendall(f"{cmd}; echo {marker}\n".encode())
        out = b""
        while marker.encode() not in out:
            chunk = s.recv(65536)
            if not chunk:
                break
            out += chunk
    return out.decode(errors="replace").replace(marker, "").strip()


def close_shell(ip: str) -> None:
    """Kill the :24 `nc` listener so the root shell does not stay open."""
    ps = shell(ip, "ps")
    for line in ps.splitlines():
        if "nc -ll -p 24" in line and "grep" not in line:
            pid = line.split()[0]
            try:
                with socket.create_connection((ip, 24), timeout=10) as s:
                    s.sendall(f"kill {pid}\n".encode())
                    time.sleep(1)
            except OSError:
                pass


def sample(
    ip: str, hour: float, use_shell: bool, prev: Sample | None, elapsed: float
) -> Sample:
    s = Sample(hour=hour)
    try:
        stats = get_json(ip, "/api/system-stats")
        manifest = get_json(ip, "/api/qmdl-manifest")
        s.api_ok = True
        s.disk_free_bytes = stats.get("disk_stats", {}).get("available_bytes")
        s.battery = stats.get("battery_status", {}).get("level")
        current = manifest.get("current_entry") or {}
        s.entry = str(current.get("name", ""))
        s.qmdl_bytes = current.get("qmdl_size_bytes")
        if not current:
            s.notes.append("not recording")
    except (OSError, ValueError) as e:
        s.notes.append(f"API failed: {type(e).__name__}")
    if not use_shell:
        return s
    opened = subprocess.run(
        [sys.executable, str(SCRIPTS / "orbic-open-shell.py"), "--ip", ip],
        check=False,
        capture_output=True,
        text=True,
        timeout=120,
    )
    if opened.returncode != 0:
        s.notes.append("shell open failed")
        return s
    try:
        pid = int(shell(ip, "pidof rayhunter-daemon").split()[0])
        s.pid = pid
        s.cpu_ticks = parse_proc_stat_ticks(shell(ip, f"cat /proc/{pid}/stat"))
        s.rss_kb = parse_status_rss_kb(shell(ip, f"cat /proc/{pid}/status"))
        s.mem_available_kb = parse_meminfo_available_kb(shell(ip, "cat /proc/meminfo"))
        if prev and prev.pid is not None:
            if prev.pid != pid:
                s.notes.append(f"daemon restarted (pid {prev.pid} -> {pid})")
            elif prev.cpu_ticks is not None:
                s.cpu_pct = cpu_percent(prev.cpu_ticks, s.cpu_ticks, elapsed)
    except (OSError, ValueError, IndexError) as e:
        s.notes.append(f"shell sample failed: {type(e).__name__}")
    finally:
        try:
            close_shell(ip)
        except OSError:
            s.notes.append("could not close :24")
    return s


def mb(v: int | None, unit: int) -> str:
    return "" if v is None else f"{v / unit:.1f}"


def row(s: Sample) -> list[str]:
    return [
        f"{s.hour:.1f}",
        "" if s.cpu_pct is None else f"{s.cpu_pct:.2f}%",
        mb(s.rss_kb, 1024),
        mb(s.mem_available_kb, 1024),
        mb(s.disk_free_bytes, 1024 * 1024),
        "" if s.battery is None else f"{s.battery}%",
        "; ".join(s.notes),
    ]


HEADER = [
    "Hour",
    "CPU",
    "RSS (MiB)",
    "Free RAM (MiB)",
    "/data free (MiB)",
    "Battery",
    "Notes",
]


def markdown(samples: list[Sample]) -> str:
    lines = ["| " + " | ".join(HEADER) + " |", "|" + "---|" * len(HEADER)]
    lines += ["| " + " | ".join(row(s)) + " |" for s in samples]
    return "\n".join(lines) + "\n"


def verdict(samples: list[Sample], min_free_mb: float) -> list[str]:
    """Exit-criteria failures; empty means the soak passed."""
    problems = []
    if any(not s.api_ok for s in samples):
        problems.append("daemon API unreachable in at least one sample")
    if any(any(n.startswith("daemon restarted") for n in s.notes) for s in samples):
        problems.append("daemon restarted during the soak")
    low = [
        s
        for s in samples
        if s.disk_free_bytes is not None and s.disk_free_bytes / 2**20 < min_free_mb
    ]
    if low:
        problems.append(f"free space fell below {min_free_mb} MiB")
    return problems


def run(args: argparse.Namespace) -> int:
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    csv_path = out / "soak.csv"
    samples: list[Sample] = []
    start = time.monotonic()
    count = int(args.hours * 3600 // args.interval) + 1
    with csv_path.open("a", newline="") as f:
        writer = csv.writer(f)
        if f.tell() == 0:
            writer.writerow(HEADER)
        for i in range(count):
            if i:
                time.sleep(max(0.0, start + i * args.interval - time.monotonic()))
            now = time.monotonic()
            prev = samples[-1] if samples else None
            elapsed = now - start - (i - 1) * args.interval if prev else 0.0
            s = sample(args.ip, (now - start) / 3600, not args.no_shell, prev, elapsed)
            samples.append(s)
            writer.writerow(row(s))
            f.flush()
            print(" | ".join(row(s)), flush=True)
    (out / "soak.md").write_text(markdown(samples))
    problems = verdict(samples, args.min_free_mb)
    print("PASS" if not problems else "FAIL: " + "; ".join(problems))
    return 0 if not problems else 1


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
    ok = Sample(hour=0, api_ok=True, disk_free_bytes=180 * 2**20, pid=5)
    restarted = Sample(
        hour=1,
        api_ok=True,
        disk_free_bytes=180 * 2**20,
        pid=6,
        notes=["daemon restarted (pid 5 -> 6)"],
    )
    assert verdict([ok], 32) == []
    assert verdict([ok, restarted], 32) == ["daemon restarted during the soak"]
    assert (
        "fell below"
        in verdict([Sample(hour=0, api_ok=True, disk_free_bytes=10 * 2**20)], 32)[0]
    )
    assert verdict([Sample(hour=0)], 32)[0].startswith("daemon API unreachable")
    table = markdown([ok])
    assert table.startswith("| Hour | CPU |") and table.count("\n") == 3
    print("soak.py selftest: ok")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    ap.add_argument("--selftest", action="store_true")
    ap.add_argument("--ip", default="192.168.1.1")
    ap.add_argument("--hours", type=float, default=72.0)
    ap.add_argument(
        "--interval", type=float, default=3600.0, help="seconds between samples"
    )
    ap.add_argument(
        "--out", help="output directory (keep it under backups/, gitignored)"
    )
    ap.add_argument("--min-free-mb", type=float, default=32.0)
    ap.add_argument("--no-shell", action="store_true", help="API only: no CPU/RSS/RAM")
    args = ap.parse_args()
    if args.selftest:
        return selftest()
    if not args.out:
        ap.error("--out is required (or use --selftest)")
    return run(args)


if __name__ == "__main__":
    sys.exit(main())
