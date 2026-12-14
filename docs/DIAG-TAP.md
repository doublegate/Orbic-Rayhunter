# Raw DIAG tap

The raw DIAG tap (T-OR-141, patch 0076) lets a second tool read the modem's live diagnostic stream
while Rayhunter keeps recording. The Rayhunter daemon is the only reader of `/dev/diag`, so without
the tap a tool such as [SCAT](https://github.com/fgsect/scat) or QCSuper cannot run on the device
alongside it (upstream issue #984).

> **The stream is unredacted.** It carries the SIM's IMSI, the device's IMEI and ICCID, SMS and all
> signalling. Anything you record from it is raw, identifier-bearing capture: keep it in gitignored
> storage, never share it, and use an evidence bundle (`orx bundle`) to share what it showed.

Status: built and unit-tested in v2.4.1. **The on-device procedure below (USB mode, `adb forward`,
restore) is pending its first device test**; until then treat the access steps as a plan, not a
verified recipe.

## How it is protected

| Control | Behaviour |
|---|---|
| Off by default | Nothing listens unless `[diag_tap] port` is set |
| Config-file-only | The config API keeps the stored `[diag_tap]`; an unauthenticated client cannot turn it on |
| Fails closed | The daemon refuses to start the tap unless `[api_auth]` has a password (blank or whitespace counts as none) and logs why |
| Authenticated | Every request must send HTTP Basic credentials matching `[api_auth]` (the web UI's constant-time check) |
| Loopback only | Its own listener on `127.0.0.1`, whatever `bind_address` says. The device serves one address on USB and Wi-Fi, so any other bind would reach Wi-Fi clients |
| Bounded | At most 2 clients; a third gets `503`, and while 4 such replies are already in flight further connections are closed without one, so a client retrying in a loop cannot pile up work on the device. A client subscribes only after authenticating. Every read and write has a timeout and ends on shutdown, so a slow client loses data and is dropped rather than stalling the capture loop, shutdown or a config reload; with no client nothing is copied |

## Enable

First take and verify a full backup ([BACKUP-AND-RECOVERY.md](BACKUP-AND-RECOVERY.md)): this edits
the device's configuration. Then edit `/data/rayhunter/config.toml` on the device and restart the
daemon:

```toml
[api_auth]
username = "admin"
password = "<a long random password>"

[diag_tap]
port = 43555
```

`orx install` replaces `config.toml` unless you pass your edited copy with `--config`. Keep that
copy, which now holds the password, in an untracked owner-only file (for example under the
gitignored `data/`, mode `0600`), never in the tracked `device/config/config.orbic.toml`. The port
must not be the web UI's port; the daemon refuses it.

## Reach it over USB (pending device test)

The tap listens on the device's loopback interface, which only `adb forward` reaches from the host.
The Orbic's normal USB mode (`05c6:f626`, RNDIS + CDC) has no ADB, so you switch composition first.

**Before switching:** have a verified backup that includes `/usrdata/mode.cfg` and
`/usrdata/mode_tmp.cfg` (record both values), and know how you will reach the device if USB
networking does not come back (the hotspot's Wi-Fi at `192.168.1.1`, and the `:24` root shell
opened with `scripts/orbic-open-shell.py`).

| Composition | PID | Interfaces | Tethering | Entered by | Use for the tap? |
|---|---|---|---|---|---|
| Normal | `f626` | RNDIS + CDC | yes | normal boot | (no ADB) |
| Mode 9, temporary | `f622` | RNDIS + ADB + DIAG + AT | yes | `AT+SER=9,0` via `atfwd_daemon` (writes `/usrdata/mode_tmp.cfg`) | **planned route** |
| Mode 9, persistent | `f622` | as above | yes | `AT+SER=9,1` (writes `/usrdata/mode.cfg`) | **no**: it survives reboots, so ADB stays exposed until you undo it |
| Debug | `f601` | ADB + DIAG + AT, **no RNDIS** | **no** | USB vendor request `0xA0` (what `installer orbic-usb` sends; it reboots the device) | **no**: it drops tethering, and this path has bricked units (especially from Windows with replaced drivers) |

The research behind the table is
[ref-docs/orbic-rc400l-hardware.md](../ref-docs/orbic-rc400l-hardware.md) section 3. Whether the
temporary form really reverts at the next reboot, and the exact AT-port command sequence on this
firmware, are what the device test establishes.

**Exposure while switched:** ADB gives a root shell, and the AT interface accepts `AT+SYSCMD` (root
commands without authentication), to anyone with the USB cable ([SECURITY-MODEL.md](SECURITY-MODEL.md)).
Switch back as soon as you are done.

With ADB available (always name the device: other ADB devices may be attached):

```sh
adb -s <serial> forward tcp:43555 tcp:43555
umask 077 && mkdir -p data/diag
curl -sS -u admin --output data/diag/live.qmdl http://127.0.0.1:43555/diag   # prompts for the password
```

## Use the stream

`GET /diag` answers `200` and then streams the raw DIAG messages exactly as a QMDL file stores them,
for as long as the client stays connected. The tap treats the end of the client's request stream
as a disconnect, so the client must keep its sending side open while it reads: curl, Wireshark and
HTTP libraries do; `nc -N` or a `socat` that shuts its write side after the request gets the headers
and then nothing. The captured file is an ordinary QMDL, created
owner-only by the `umask` above:

```sh
scat -t qc -d data/diag/live.qmdl -F data/diag/live.pcap                # decode with SCAT
build/rayhunter/target/release/rayhunter-check -p data/diag/live.qmdl -P  # or with our parser (+ pcap)
```

The stream begins wherever the modem is when you connect, so the first message may be cut;
decoders skip it. Live viewing (a named pipe into a decoder feeding Wireshark) is part of the device
test.

## Disable and restore

1. Stop any client, then remove the forward: `adb -s <serial> forward --remove tcp:43555`.
2. Remove the `[diag_tap]` section (or its `port`) from `config.toml` and restart the daemon;
   check that nothing listens on the port.
3. Return USB to the normal composition. Restore `/usrdata/mode.cfg` and `/usrdata/mode_tmp.cfg`
   to the values recorded from the backup (do not guess a mode number: this project's sources
   disagree on which one is "normal"), then reboot, and confirm `lsusb` shows `05c6:f626` and USB
   networking works.
4. If USB networking does not come back: connect over the hotspot's Wi-Fi, open the `:24` shell
   (`scripts/orbic-open-shell.py`), restore the two files from the backup and reboot. The
   file-level restore is described in [BACKUP-AND-RECOVERY.md](BACKUP-AND-RECOVERY.md).
