# Performance

Metrics to baseline before any optimization (v1.4 rule: baseline first, T-OR-069), the method for
each, and the results tables. No result is entered without the command, build, date and
conditions that produced it. Empty cells mean "not measured yet"; nothing here is estimated.

## Why these metrics

The RC400L has a single Cortex-A7 core, very little free RAM (2-4 MB free was reported with
Rayhunter and Tailscale running), raw NAND flash, and a 3000 mAh battery whose telemetry is five
coarse buckets ([ref-docs/orbic-rc400l-hardware.md](../ref-docs/orbic-rc400l-hardware.md)
section 1, [ref-docs/rayhunter-upstream-overview.md](../ref-docs/rayhunter-upstream-overview.md)
section 3.1). Storage exhaustion has wedged the daemon and the hotspot (#1192). The metrics follow
those constraints.

## Storage exhaustion (#1192): root cause and mitigations

Measured on this unit (2026-11-28, v1.2.1, SIM inactive): rayhunter's own storage footprint is
small -- the compressed QMDL grows ~0.17 MB/hr at idle (~4 MB/day), and the analysis NDJSON and
`rayhunter.log` are negligible (single-digit KB). But `/data` (~214 MB total) is **shared with the
stock firmware**, which writes its own logs and state there, and on-device `du` showed `/data` free
space falling several MB/hr independent of rayhunter. **Provisional conclusion (one idle run, one
unit, inactive SIM):** the root cause of #1192 does not look like rayhunter growth alone: rayhunter
can only bound *its own* writes, and a shared `/data` can still be filled by the stock system.
Active-traffic growth and a multi-day soak (T-OR-102/T-OR-167) are needed before treating this as
settled. The layered mitigations:

- **Free-space guards** (`min_space_to_start/continue_recording_mb`, 64/32 MB on the Orbic): the
  daemon stops **recording** before `/data` is critically low, so QMDL growth cannot be what fills
  it. The guard does not cover the daemon's own `rayhunter.log` output (stdout/stderr), so a daemon
  logging in a fault loop could still add to `/data` until the next restart rotates the log.
- **Retention** (T-OR-065, patch 0025): `max_recording_store_size_mb` caps rayhunter's own store by
  deleting the oldest unflagged recordings, so long-term accumulation is self-limiting.
- **Log rotation** (T-OR-066, patch 0026): `rayhunter.log` rotates to `.1` on start instead of
  growing across sessions or being discarded, so at most two sessions' logs are kept and the last
  session survives for diagnosis. It has no byte cap within a session: a single long-running
  session's log is unbounded until the next restart.
- **Recovery** when the wedge comes from outside rayhunter: `orx rescue` reads `df` and recordings
  over the root shell when `:8080` is down ([BACKUP-AND-RECOVERY.md](BACKUP-AND-RECOVERY.md)).
  `orx pull-logs` saves the current `rayhunter.log` (from `GET /api/log`) into each pull as a dated
  `rayhunter-log-*.log` (T-OR-192, v2.4.7; [HOST-PIPELINE.md](HOST-PIPELINE.md)). `rayhunter.log.1`
  has no API route: read it over the `:24` shell (`/data/rayhunter/rayhunter.log.1`) when
  diagnosing.

## Daemon supervision (T-OR-074, patch 0027)

The init script runs the daemon under a supervisor (`rayhunter_daemon __supervise`) that restarts
it after a crash. Knobs (environment variables read by the init script, defaults shown):

| Variable | Default | Meaning |
|---|---|---|
| `RH_BACKOFF` | `2` | backoff base: the n-th rapid restart waits `RH_BACKOFF * n^2` s |
| `RH_MAX_DELAY` | `60` | upper bound on that wait, in seconds |
| `RH_MAX_FAILS` | `5` | rapid failures in a row before the supervisor gives up |
| `RH_HEALTHY_SECS` | `60` | a run at least this long counts as healthy and resets the failure count |
| `RH_STOP_TIMEOUT` | `8` | on stop, seconds to wait for the daemon after TERM before sending KILL |
| `RH_LOG_MAX_BYTES` | `10485760` (10 MiB) | before each (re)start, a larger `rayhunter.log` is rotated to `.1`, bounding the log across a crash loop |
| `RH_PIDFILE` | `/tmp/rayhunter.pid` | records the **supervisor's** PID, not the daemon's |
| `RH_TIMESTAMP_FILE` | `/etc/timestamp` | the boot clock's fallback time (T-OR-207, patch 0057); the stock `bootmisc.sh` restores it when the hardware clock is older |
| `RH_TIMESTAMP_INTERVAL` | `1800` | seconds between refreshes of that file while the supervisor runs; it is written at start and atomically, with the current time; the first refresh after start comes within 2 min. Both intervals take 1 to 999999 s; anything else falls back to the default |
| `RH_TIMESTAMP_FLOOR` | `20240101000000` | a clock earlier than this year (one reset to 1970 or 1980) is never written to that file; only the year is compared, since a 14-digit stamp can overflow a 32-bit BusyBox `test` |
| `RH_TIMESTAMP_POLL` | `5` | seconds between the refresh loop's checks that the supervisor is still alive, so it ends within seconds of a killed supervisor |

A clean exit (0) or a stop ends supervision. `stop` waits (up to `RH_STOP_TIMEOUT` + 2 s, 10 s with
the default 8, with or without the stock-UI takeover; patch 0046) for the supervisor, which exits
only after the daemon has (KILL after `RH_STOP_TIMEOUT`), even if a second stop signal arrives
meanwhile, so a restart never overlaps two daemons; the supervisor removes its pidfile on the way
out, and a backoff `sleep` it was in is reaped with it. If the supervisor is still running after that
wait, `stop` warns, exits 1 and leaves the stock UI stopped (the daemon may still hold the input
grab), and `restart` does not run `start`. `start` over a running supervisor does nothing: no log
rotation and no prestart. A pidfile whose PID is not a live `__supervise` process is removed,
never signalled. The log cap is checked only when the daemon (re)starts,
so it does not bound a single long-running session (see the log-rotation note above).
`tests/supervise-respawn.sh` exercises the shipped script; under CI (or with `--require`) a missing
staged tree is a failure, not a skip.

## v1.4.0 profiling conclusions (idle LTE)

The daemon was profiled on-device (2026-11-28, SIM inactive, all detectors enabled, 0 hotspot
clients). The build measured was the v1.2.1 release daemon (patches 0001-0023), as the results
table records, not a v1.3 build: the v1.3.0 patches (0024-0026) were not yet on the device. At idle the daemon is extremely light: **0.40% of one core** (p95 0.47%), **~3.03 MB RSS**
(flat, no leak), **~0.17 MB/hr** compressed QMDL (~48 B/s), and a negligible log. Two consequences,
following the "no optimization without a measured hot path" rule:

- **T-OR-071 (QMDL write batching / flash wear) is deferred, not done.** At ~48 B/s there is no
  measured write hot path and no CPU cost to the gzip writer worth optimizing; batching would be
  premature. It is revisited only under **active LTE** (a client passing traffic raises the write
  rate), which needs an active SIM.
- **T-OR-072 (battery drain) is unmeasurable in the cabled lab setup.** The device stays pinned at
  100% while USB-connected (the `/api/system-stats` `is_plugged_in` flag reads `false`, but it does
  not discharge). A real drain-by-`ui_level` profile needs the device running standalone on battery
  with an out-of-band telemetry path, a dedicated session.

All **active-LTE** rows below likewise need an active SIM (the built-in Verizon SIM is inactive;
[DEVICE-PROFILE.md](DEVICE-PROFILE.md)). They are left empty rather than estimated.

## Display mode cost (v1.10.0, patch 0035)

Measured on the unit 2026-12-06 (USB-connected, recording, SIM inactive): daemon CPU time
(`utime + stime` from `/proc/<pid>/stat`) over 30 s per mode, 15 s after each switch.

| `ui_level` | Daemon CPU (one core) |
|---|---:|
| 3 EFF logo (baseline) | 1.8% |
| 5 glyph rain | 2.1% |
| 6 live status | 1.8% |
| 7 technical status | 1.9% |

The rain was measured at 4 fps (its then battery rate; this unit's battery driver reports
`is_plugged_in = false` even on USB). Patch 0036 runs it at a steady 10 fps; extrapolated linearly
that is about +0.75 percentage points over the baseline, to be confirmed on hardware. The display's
CPU cost is small in every mode; battery drain itself is still unmeasured (T-OR-072).

## Stock service inventory (T-OR-097, v1.9.0)

Measured on the unit 2026-12-06, read-only, about a minute after boot (SIM inactive, Wi-Fi hotspot
up, no clients, Rayhunter recording; firmware `ORB400L_V1.2.0_BVZRT`, Rayhunter v1.8.0 build, patch
series `0001-0033`). Method: through the `:24` root shell (`scripts/orbic-shell.py`, read-only
allowlist), `cat /proc/meminfo` and `ps` for PIDs, then `cat /proc/<pid>/status` per service and
the `VmRSS` line read on the host. System memory: `MemTotal` 163,612 KiB, `MemAvailable`
100,776 KiB (about 98 MiB), `MemFree` 32,488 KiB; most of what `orx check` reports as "used" is
reclaimable page cache. Resident memory (`VmRSS`, KiB; shared libraries counted in every process
that maps them) of the userspace services:

The RSS figures are measured. The last column is an **assessment** from names, strings and init
scripts; none of these services was disabled to test it.

| Service | RSS (KiB) | Started by | Needed for hotspot / Rayhunter (assessed) |
|---|---:|---|---|
| `qt_daemon` | 9,828 | `start_qt_daemon` | no: stock on-screen UI only |
| `dialup` | 3,796 | `cpe_daemon` worker | yes: cellular data |
| `rayhunter-daemon` | 3,416 | `misc-daemon` hook | yes |
| `upgrade` | 3,060 | `cpe_daemon` worker | likely not: appears to back the stock firmware-upgrade pages |
| `goahead` | 2,996 | `cpe_daemon` worker | yes: stock web UI, also how `:24` is opened |
| `netmgrd` | 2,988 | rc5 | yes |
| `QCMAP_ConnectionManager` | 2,908 | init | yes |
| `qt_process` | 2,864 | `cpe_daemon` worker | likely not: appears to serve the stock screen UI |
| `cpe_route`, `wland`, `wireless_net` | 2,748 / 2,484 / 2,508 | `cpe_daemon` workers | yes: routing and Wi-Fi |
| `atfwd_daemon` | 2,524 | `misc-daemon` | no; also an unauthenticated root command path over USB (`AT+SYSCMD`, see SECURITY-MODEL) |
| `statistics`, `sms`, `dbm`, `devices_control`, `sntp` | 2,516 / 2,336 / 2,172 / 1,352 / 1,348 | `cpe_daemon` workers | partly |
| `cpe_daemon` | 2,184 | rc5 | yes: parent of the workers |
| `thermal-engine` | 2,068 | rc5 | **yes: thermal protection, never disable** |
| `mbimd` | 1,732 | `inittab` respawn | likely not while the USB composition is RNDIS |
| `psmd`, `qti`, `notifymgr`, `time_daemon`, `qmuxd`, `fs-scrub-daemon`, `hostapd` | 1,100-1,704 each | various | yes (modem, power, Wi-Fi, NAND scrub) |
| `diagrebootapp`, `qmi_shutdown_modem`, `syslogd`, `dnsmasq`, `reboot-daemon` | 328-872 each | various | yes |

Outcome: **no service was disabled in v1.9.0.** Reasons, in order:

1. **There is nothing to relieve.** About 98 MiB is available and the system is idle. The services
   a file-level toggle could stop (`qt_daemon`, `atfwd_daemon`, `mbimd`) have about 14 MiB of RSS
   together; the memory actually freed would be less, because shared pages stay resident for other
   processes. That saving was not measured.
2. **The largest non-essential consumers cannot be toggled on their own.** `upgrade`, `sms` and
   `qt_process` are workers forked by `cpe_daemon`, not separate init services.
3. **The ticket's battery measurement cannot be taken here.** The unit does not discharge while
   cabled (see T-OR-072), and battery is the only place a disable could plausibly pay off.
4. **There is no recovery path if a disable breaks boot.** Each change needs a reboot to verify,
   and a change that stops networking or the stock web UI cannot be undone without EDL
   (`ref-docs/orbic-t-or-170-recovery-drill-assessment-2026-12-06.md`).

Candidates for a later standalone-battery session, once a recovery path exists (T-OR-147):
`qt_daemon` (9.6 MiB RSS, so somewhat less freed; also leaves the display to Rayhunter, but removes
the stock screen),
`atfwd_daemon` (worth doing as hardening regardless of savings) and `mbimd`.

## Power profile (T-OR-152, v2.5.0)

The daemon's `power_profile` config (default `stock`, a no-op) can apply one runtime CPU-frequency
setting at start; it reverts on reboot and writes no partition, boot image or init script.

Measured on `ORB400L_V1.2.0_BVZRT` (2026-12-19, over the `:24` shell, `scaling_*` under
`/sys/devices/system/cpu/cpu0/cpufreq`):

| Fact | Value |
|---|---|
| `scaling_available_governors` | `interactive performance` (no `powersave`/`conservative`) |
| `scaling_governor` (stock) | `interactive` -- already power-aware (ramps with load) |
| `scaling_available_frequencies` (kHz) | 400000 800000 998400 1094400 1190400 1248000 1305600 |
| `scaling_min_freq` / `scaling_max_freq` (stock) | 806400 / 1305600 |

Because the kernel offers no power-saving governor, the `battery` profile falls back to a
**peak-frequency cap**: it writes `scaling_max_freq` to the highest bin at or below ~1 GHz, i.e.
**998400 kHz** here, trimming the top four turbo bins (1094-1306 MHz) while leaving `interactive` in
place. It only ever lowers the ceiling. The idle governor and ~800 MHz-1 GHz working range are
unchanged, so interactive behaviour is preserved; only the rarely-needed turbo headroom is removed,
which bounds peak power on load spikes (this is a receive-only logger, mostly idle).

**Honesty note (profile-before-optimising):** the *mechanism* and the cap are verified; a quantified
battery-life delta is **not** claimed here -- it needs a multi-day A/B soak (stock vs capped) on the
same SIM/signal conditions, deferred to the T-OR-167 soak. The profile ships off by default so the
stock behaviour is unchanged unless a user opts in.

### Service footprint (T-OR-151, v2.5.0)

`orx services` gives the read-only "before" picture for the one-at-a-time disable/measure/revert
procedure in [STOCK-HARDENING.md](STOCK-HARDENING.md). Measured 2026-12-19: 167 processes, 40 with a
measured RSS totalling ~76 MiB; the largest are `qt_daemon` (~9.5 MiB), `rayhunter-daemon`
(~4.0 MiB), then the stock data stack (`dialup`, `QCMAP_ConnectionManager`, `netmgrd`, `goahead`,
`qt_process`). A *persistent* service disable is a boot-affecting change deferred with the EDL
cluster (no proven offline recovery this release); only a reversible runtime stop/start measurement
is in scope on the primary.

## Metrics and method

| Metric | Unit | Method |
|---|---|---|
| Daemon CPU | percent of one core, mean and p95 over 10 min | `top -b -n 600 -d 1 \| grep rayhunter-daemon` in the shell, or sample `/proc/<pid>/stat` utime+stime once per second; report idle-LTE and active-LTE separately |
| Daemon RSS | KiB, steady state and peak | `grep -E 'VmRSS\|VmHWM' /proc/$(pidof rayhunter-daemon)/status` every 60 s for 1 h |
| Free RAM | KiB | `grep MemAvailable /proc/meminfo` (fall back to `MemFree` + `Cached` if absent) with and without the daemon running |
| Storage growth | MB per hour | `du -sk /data/rayhunter/qmdl` at t0 and t0+1 h, or sizes from `/api/qmdl-manifest`; also `df -k /data`; idle and active LTE separately |
| Log growth | KB per hour | `ls -l /data/rayhunter/rayhunter.log` at t0 and t0+1 h |
| Battery drain | percent per hour (bucketed) | unplugged from full; poll `/sys/kernel/chg_info/level` every 60 s and record the time of each bucket transition (100, 75, 50, 25, 10); drain per hour is derived from transition times, so report the bucket span used |
| Boot-to-recording | seconds | power button press to the first new `qmdl-manifest` entry; also `cat /proc/uptime` versus the daemon's first log line timestamp in `rayhunter.log` |
| Flash write volume | MB per hour | difference of `/sys/block/*/stat` or `/proc/diskstats` write sectors if UBI devices appear there (TBD (on-device)); otherwise storage growth as a lower bound |

Conditions recorded with every row: build (daemon SHA-256), config differences from
[CONFIGURATION.md](CONFIGURATION.md) (`ui_level`, `wifi_enabled`, analyzers), SIM state (none,
inactive, active data), number of hotspot clients, signal (RSRP from the recording if available),
ambient temperature if known.

Rules: three runs minimum per condition; report the median and the spread; change one variable at
a time; no optimization patch without a before and after row in the same change.

## Results: runtime

Baseline target: the v1.0.0 build (T-OR-043), then re-baselined for v1.4.0 (T-OR-069; the idle
rows below were measured on the v1.2.1 daemon, the boot and restart rows on v1.4.0).

| Metric | Condition | Build | Date | Runs | Result | Command / notes |
|---|---|---|---|---|---|---|
| Daemon CPU | idle LTE, 0 clients, SIM inactive, all detectors on | v1.2.1 daemon (patches 0001-0023) | 2026-11-28 | 1 (60 samples/15 min) | **0.40% mean, 0.47% p95** of one core | `/proc/<pid>/stat` utime+stime every 15 s (T-OR-070) |
| Daemon CPU | active LTE, 1 client | | | | | needs an active SIM + a client passing traffic |
| Daemon RSS | idle LTE, SIM inactive, all detectors on | v1.2.1 daemon | 2026-11-28 | 1 (60 samples/15 min) | **~3.03 MB steady** (VmHWM 3136 kB), flat (no leak) | `grep VmRSS/VmHWM /proc/<pid>/status` every 15 s |
| Daemon RSS | idle LTE, SIM inactive, all detectors on, 72 h | v1.10.0 re-soak daemon (patches 0001-0049) | 2026-12-12 | 1 (72 h) | **4.0-4.1 MiB**, flat (no leak) | `scripts/soak.py` hourly `VmRSS` (see "Results: soak") |
| Daemon RSS | active LTE | | | | | needs an active SIM + a client passing traffic |
| Free RAM | daemon stopped | | | | | |
| Free RAM | daemon running | v1.10.0 re-soak daemon | 2026-12-12 | 1 (72 h) | **98.2-99.1 MiB** `MemAvailable` | `scripts/soak.py` hourly samples (see "Results: soak") |
| Storage growth | idle LTE, 0 clients, SIM inactive | v1.2.1 daemon (patches 0001-0023, all detectors on) | 2026-11-28 | 1 (10 samples/27 min) | **~0.17 MB/hr (~4 MB/day)** compressed QMDL | `/api/qmdl-manifest` `qmdl_size_bytes` sampled every 3 min (T-OR-068); the rate is the slope of those samples over the 27 min window (0.17 MB/hr there is about 77 KB), not the recording's total size, so the 176 KB `du` figure below (the whole recording, including what it held before sampling) does not divide into it. `/data` free-space dropped faster (~8 MB/hr) but on-device `du` showed QMDL 176 KB + analysis NDJSON 8 KB + log 2 KB -- the rest is shared stock-firmware activity, not rayhunter |
| Storage growth | idle LTE, 0 clients, SIM inactive, 72 h | v1.10.0 re-soak daemon (patches 0001-0049, all detectors on) | 2026-12-12 | 1 (72 h) | **0.164 MB/hr (~3.9 MB/day)** stored, 0.315 MB/hr raw (over the recording's 72.0 h span) | `/api/qmdl-manifest` `qmdl_size_bytes` (stored, gzip) over the whole recording; raw from the downloaded QMDL. Rises when the serving cell is weak (see "Results: soak") |
| Storage growth | active LTE | | | | | needs a hotspot client passing traffic |
| Log growth | idle LTE, SIM inactive | v1.2.1 daemon | 2026-11-28 | 1 (~1 h) | ~2 KB/hr (`rayhunter.log`) | `du -sk`; rotated to `.1` on restart since patch 0026 (T-OR-066) |
| Battery drain | `ui_level = 1`, 0 clients | | | | | |
| Battery drain | `ui_level = 0`, 0 clients | | | | | |
| Battery drain | daemon not installed (stock reference) | | | | | |
| Boot-to-recording | software reboot (install) | v1.4.0 daemon (patches 0001-0027) | 2026-11-28 | 1 | **~19 s** (recording started at uptime 19 s) | device-intrinsic: `/proc/uptime` minus (device `date` - recording `start_time`), avoiding host clock skew (T-OR-073). Cold power-button boot not separately measured |
| Daemon restart (supervisor) | SIGKILL of the daemon after a healthy run | v1.4.0 daemon | 2026-11-28 | 1 | **< 0.1 s** respawn (restart #0, 0 s backoff) | `kill -9 $(pidof rayhunter-daemon)`; new daemon pid within one 0.1 s poll; log: `daemon exited 137 after 405s; restart #0 in 0s` (T-OR-074) |
| Flash write volume | active LTE | | | | | |

## Results: build artifacts

Reproducibility comparison for T-OR-026 ([BUILD.md](BUILD.md)). The first row is a local
measurement of the artifacts currently in `dist/`.

| Artifact | Profile | Source | Size (bytes) | Stripped | SHA-256 | Date |
|---|---|---|---|---|---|---|
| `rayhunter-daemon` | `firmware-devel` | this repo, empty patch series, v0.13.0 | 16291376 | no | `1bad88b8...a091c` | 2026-11-22 |
| `rootshell` | `firmware-devel` | this repo, empty patch series, v0.13.0 | 561124 | no | `754f9858...4b08d` | 2026-11-22 |
| `rayhunter-daemon` | `firmware` | this repo, empty patch series, v0.13.0 | | | | |
| `rayhunter-daemon` | `firmware` | upstream release v0.13.0 (from the installer zip) | | | | |

Method: `ls -l dist/`, `file dist/*`, `sha256sum dist/*`; for the comparison also
`arm-linux-musleabihf-readelf -S` (or `llvm-readelf -S`) section sizes and `cmp` for byte
identity. Byte identity is expected only if toolchain, flags, paths and the embedded web assets
match; any difference is explained in the T-OR-026 record.

## Results: soak

Filled by T-OR-102 (72 h continuous recording, hourly samples of every runtime metric), using
`scripts/soak.py`:

```sh
scripts/soak.py --hours 72 --out backups/<date>-soak     # writes soak.csv as it goes, soak.md at the end
```

Each sample reads the daemon API (reachability, current recording and its size, free space,
battery) and, in a short root-shell window that is closed again and verified closed within
seconds, the daemon's PID, CPU share between two counter reads, RSS and `MemAvailable`. With
`[api_auth]` set on the device, the sampler takes the credential from the same environment as
`orx` (`ORX_API_PASSWORD_FILE` or `ORX_API_PASSWORD`, plus `ORX_API_USER`). The run lasts at
least `--hours`, and it ends with PASS only if every sample reached the API, saw an active
recording, saw that recording grow (no growth across 3 consecutive samples fails), kept free space
at or above `--min-free-mb` (32 MiB), saw no daemon restart (PID compared with the last sample that
read it) and, unless `--no-shell`, read the daemon's figures and closed the root shell every time;
a `:24` close that cannot be confirmed fails the run. Ctrl-C, SIGTERM and SIGHUP end the run but
keep the partial sample. Anything else is a FAIL that names the reason.

### v2.1.0 release-candidate soak (2026-12-12): PASS

- **Build:** the v2.1.0 RC, patches 0001-0054 from `main` 63ef5fc (daemon sha256 `b30c670f...`). The
  daemon changes since v2.0.0 are the detection-depth-I analysis patches 0051-0054.
- **Install:** from a verified backup at 16:36 EST.
- **Soak:** `scripts/soak.py --hours 3`, 16:41-19:41 EST, sampler verdict **PASS**.
- **Conditions:** `ui_level` 6, takeover on, idle LTE, SIM inactive, all 71 completed recordings purged
  beforehand (`/data` about 196 MiB free at the start). The signal had improved to about -103 dBm
  after the unit was repositioned, so neighbour logging was low.

| Hour | CPU | RSS | Free RAM | `/data` free | QMDL | Battery |
|---|---|---|---|---|---|---|
| 0 | | 3.3 MiB | 99.7 MiB | 196.0 MiB | 0.0 MiB | 100% |
| 1 | 0.43% | 3.3 MiB | 99.6 MiB | 187.6 MiB | 0.3 MiB | 100% |
| 2 | 0.41% | 3.3 MiB | 99.5 MiB | 192.0 MiB | 0.6 MiB | 100% |
| 3 | 0.38% | 3.3 MiB | 99.4 MiB | 190.9 MiB | 0.8 MiB | 100% |

CPU is a third of the v2.0.0 RC soak's (1.22-1.38%), and the stored (gzip-compressed) QMDL grew
0.8 MiB in 3 h against 1.1 MiB. The 0.86 MB/h quoted below for that v2.0.0 run is the raw,
uncompressed DIAG rate over its weak-signal window, so the two figures measure different things. Both fit the stronger signal (about -103 dBm against -117 dBm, see
[ref-docs/orbic-capture-analysis-2026-12-12.md](../ref-docs/orbic-capture-analysis-2026-12-12.md))
rather than any change in the daemon.

### v2.0.0 release-candidate soak (2026-12-12): PASS

- **Build:** the v2.0.0 RC, patches 0001-0050 (daemon sha256 `cd53cb97...`). The only daemon change
  since v1.10.0 is patch 0050 (`wpa_sta.conf` written owner-only).
- **Install:** installed at 02:26 EST, after the uninstall/restore rehearsal (T-OR-103). It then ran
  6.3 h unsampled with no reboot.
- **Soak:** `scripts/soak.py --hours 3`, 08:42-11:42 EST, with the sampler's own verdict **PASS**.
- **Conditions:** same as the v1.10.0 re-soak below (`ui_level` 6, takeover on, idle LTE, SIM
  inactive).

| Hour | CPU | RSS | Free RAM | `/data` free | QMDL | Battery |
|---|---|---|---|---|---|---|
| 0 | | 3.8 MiB | 98.5 MiB | 159.2 MiB | 0.0 MiB | 100% |
| 1 | 1.22% | 3.7 MiB | 98.9 MiB | 164.3 MiB | 0.3 MiB | 100% |
| 2 | 1.28% | 3.7 MiB | 99.2 MiB | 163.1 MiB | 0.6 MiB | 100% |
| 3 | 1.38% | 3.7 MiB | 99.2 MiB | 161.0 MiB | 1.1 MiB | 100% |

The figures match the v1.10.0 72 h soak. The shorter soak is enough because the daemon differs only in
the Wi-Fi config writer, which runs on a config save and not during recording.

### v1.10.0 re-soak (2026-12-09 to 2026-12-12): every sample met the criteria

- **Build:** main `4e3741e`, patches 0001-0049; daemon sha256 `23708040...` (full hash in
  `PROJECT-STATUS.md`).
- **Conditions:** idle LTE, SIM inactive, all detectors on, 0 hotspot clients, USB-connected.
  The display was at `ui_level` 6 (live status) with `stock_ui_takeover` on, so the panel was
  dark (nothing drawn) except for the first 30 s and the few times it was woken.
- **Run:** 73 hourly samples (hours 0-72), 00:16 EST 12-09 to 00:42 EST 12-12. There were no
  gaps, and the sampler recorded no notes (the Notes column below is annotation).
- **Ending:** the sampler was stopped by SIGTERM after the hour-72 sample. A `--hours 72.005`
  restart margin had rounded its sample count up to hour 73. The sampler's own verdict is therefore
  `FAIL: interrupted (SIGTERM)`, not PASS. Its checks over the 73 samples found no other problem,
  so every sample met the PASS criteria.

Selected rows (the full CSV and report are in the gitignored
`backups/2026-12-09-soak-v1.10.0-resoak/`):

| Hour | CPU | RSS | Free RAM | `/data` free | QMDL | Battery | Notes |
|---|---|---|---|---|---|---|---|
| 0 | | 4.1 MiB | 99.0 MiB | 175.0 MiB | 0.0 MiB | 100% | CPU needs two samples |
| 12 | 1.23% | 4.1 MiB | 99.0 MiB | 169.4 MiB | 1.7 MiB | 100% | |
| 24 | 1.22% | 4.1 MiB | 98.6 MiB | 169.1 MiB | 3.4 MiB | 100% | |
| 36 | 1.22% | 4.1 MiB | 98.4 MiB | 161.1 MiB | 5.0 MiB | 100% | |
| 43 | 1.63% | 4.1 MiB | 98.3 MiB | 158.4 MiB | 6.0 MiB | 100% | host downloaded the recordings |
| 48 | 1.22% | 4.1 MiB | 98.3 MiB | 168.3 MiB | 6.9 MiB | 100% | |
| 60 | 1.24% | 4.1 MiB | 98.2 MiB | 157.4 MiB | 9.1 MiB | 100% | |
| 72 | 1.55% | 4.1 MiB | 98.2 MiB | 154.1 MiB | 11.3 MiB | 100% | host downloaded the recording |

Over the whole run:

- **CPU:** 1.20-1.26% of one core, averaged over each hour. The two higher readings are the
  host's own downloads. The figure is above the v1.2.1 profile (0.40%, `ui_level` 1) and below
  the lit-screen figures measured for v1.10.0 above (1.8% over 30 s), which fits a panel that is
  dark most of the time. The cause of the gap to 0.40% was not profiled.
- **RSS:** 4.0-4.1 MiB, flat, so no leak.
- **Free RAM:** 98.2-99.1 MiB.
- **`/data` free:** 153-176 MiB, moving by up to about 10 MiB from hour to hour with stock-firmware
  activity. Over the run it fell 21 MiB (175.0 to 154.1), of which 11.3 MiB is the recording
  itself; there was no steady decline beyond that.

**Storage.** The recording grew to 11.81 MB stored (22.67 MB raw; decimal MB from the API and
the downloaded file, where the table's QMDL column is MiB) over its 72.0 h span. That is
**0.164 MB/h on disk** (gzip ratio 0.52; 0.315 MB/h raw), or about 3.9 MB/day. At about 160 MB
free, recording growth alone would take `/data` down to the template's
`min_space_to_continue_recording_mb = 32` in about 32 days, or about 27 days at the weak-signal
rate below. That ignores stock-firmware use of `/data`. In practice the template's
`max_recording_store_size_mb = 128` deletes the oldest recordings first.

**The rate depends on signal strength.** Below a serving RSRP of about -107 dBm, the modem logs
neighbour measurements (0xB180), and search (0xB114), far more often:

- about 30 neighbour records per hour at -105 dBm;
- about 1,300 per hour at -110 dBm.

The raw rate rose from 0.28 to 0.36 MB/h when the cell weakened on the second night. The
threshold is internal to the modem: the cell's broadcast SIB3 search thresholds do not explain it.
Size storage budgets for the weak-signal case.

The v2.0.0 release-candidate soak (2026-12-12 08:38-12:29) ran at the weakest signal seen so far.
Its numbers, and the storage horizon they imply, are below
([ref-docs/orbic-capture-analysis-2026-12-12.md](../ref-docs/orbic-capture-analysis-2026-12-12.md)):

- **Signal:** serving RSRP -116 to -118 dBm, RSRQ -15 to -17.
- **Logging:** 2,000-3,900 neighbour records per hour.
- **Raw growth:** **0.86 MB/h**, 2.7x the 72 h average.

At that rate, and the same gzip ratio, the 32 MB floor would be reached in about 12 days rather
than 32. After the unit was repositioned (RSRP -103 dBm) the rate fell to 0.33 MB/h with no
neighbour logging.
