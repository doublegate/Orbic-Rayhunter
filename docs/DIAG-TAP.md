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
| Bounded | At most 2 clients; a third gets `503`. A client subscribes only after authenticating. Every read and write has a timeout and ends on shutdown, so a slow client loses data and is dropped rather than stalling the capture loop, shutdown or a config reload; with no client nothing is copied |

## Enable

Edit `/data/rayhunter/config.toml` on the device (back it up first) and restart the daemon:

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
Take a verified backup before changing the USB mode ([BACKUP-AND-RECOVERY.md](BACKUP-AND-RECOVERY.md)).

| Composition | PID | Interfaces | Tethering | Entered by |
|---|---|---|---|---|
| Normal | `f626` | RNDIS + CDC | yes | normal boot |
| Mode 9 (planned for the tap) | `f622` | RNDIS + ADB + DIAG + AT | yes | `AT+SER=9,0` (temporary) or `,1` (persistent), via `atfwd_daemon` |
| Debug | `f601` | ADB + DIAG + AT, **no RNDIS** | **no** | USB vendor request `0xA0` (what `installer orbic-usb` sends; it reboots the device) |

Mode 9 is the intended route because it keeps RNDIS (tethering) while adding ADB, and its
temporary form is written to `/usrdata/mode_tmp.cfg` rather than the persistent `/usrdata/mode.cfg`
([ref-docs/orbic-rc400l-hardware.md](../ref-docs/orbic-rc400l-hardware.md) section 3). Whether
the temporary setting survives a reboot, and the exact command sequence on this firmware, are what
the device test establishes. **Exposure while switched:** ADB gives a root shell, and the AT
interface accepts `AT+SYSCMD` (root commands without authentication), to anyone with the USB
cable ([SECURITY-MODEL.md](SECURITY-MODEL.md)). Switch back when you are done.

With ADB available (always name the device: other ADB devices may be attached):

```sh
adb -s <serial> forward tcp:43555 tcp:43555
mkdir -p -m 700 data/diag
curl -sS -u admin --output data/diag/live.qmdl http://127.0.0.1:43555/diag   # prompts for the password
```

## Use the stream

`GET /diag` answers `200` and then streams the raw DIAG messages exactly as a QMDL file stores them,
for as long as the client stays connected. The captured file is an ordinary QMDL:

```sh
scat -t qc -d data/diag/live.qmdl -F data/diag/live.pcap                # decode with SCAT
build/rayhunter/target/release/rayhunter-check -p data/diag/live.qmdl -P  # or with our parser (+ pcap)
```

The stream begins wherever the modem is when you connect, so the first message may be cut;
decoders skip it. Live viewing (a named pipe into a decoder feeding Wireshark) is part of the device
test.

## Disable and restore

1. Remove the `[diag_tap]` section (or its `port`) and restart the daemon; check that nothing
   listens on the port.
2. Remove the forward: `adb -s <serial> forward --remove tcp:43555`.
3. Return USB to the normal composition (restore `/usrdata/mode.cfg` from the backup if the
   persistent form was used) and confirm `lsusb` shows `05c6:f626` again.
