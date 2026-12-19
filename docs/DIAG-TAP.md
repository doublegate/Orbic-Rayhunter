# Raw DIAG tap

The raw DIAG tap (T-OR-141, patch 0076) lets a second tool read the modem's live diagnostic stream
while Rayhunter keeps recording. The Rayhunter daemon is the only reader of `/dev/diag`, so without
the tap a tool such as [SCAT](https://github.com/fgsect/scat) or QCSuper cannot run on the device
alongside it (upstream issue #984).

> **The stream is unredacted.** It carries the SIM's IMSI, the device's IMEI and ICCID, SMS and all
> signalling. Anything you record from it is raw, identifier-bearing capture: keep it in gitignored
> storage, never share it, and use an evidence bundle (`orx bundle`) to share what it showed.

Status: shipped in v2.4.1 and device-tested on `ORB400L_V1.2.0_BVZRT` on 2026-12-16: the tap
listened on `127.0.0.1` only, refused requests without credentials (`401`), streamed to two clients
at once (byte-identical) and refused a third (`503`), kept the daemon at about 3.6 MB resident with
two clients, and its capture decoded cleanly with our parser and with SCAT 2.1.2 (every LTE RRC and
NAS kind matched). The USB procedure below is the one that test used.

## How it is protected

| Control | Behaviour |
|---|---|
| Off by default | Nothing listens unless `[diag_tap] port` is set |
| Config-file-only | The config API keeps the stored `[diag_tap]`: no API client, authenticated or not, can open, move or close the tap. It also refuses to move the web UI onto the tap's port, which would stop the tap at the next restart |
| Fails closed | The daemon refuses to start the tap unless `[api_auth]` has a password (blank or whitespace counts as none) and logs why |
| Authenticated | Every request must send HTTP Basic credentials matching `[api_auth]` (the web UI's constant-time check) |
| Loopback only | Its own listener on `127.0.0.1`, whatever `bind_address` says. The device serves one address on USB and Wi-Fi, so any other bind would reach Wi-Fi clients |
| Bounded | At most 4 connections may be sending their request (or be getting a refusal) at once, and only an authenticated `GET /diag` takes one of the 2 streaming slots, so connections that never finish a request never hold a streaming slot; 4 of them can still turn further connections away with `503` until they finish or time out (10 s). An authenticated `GET /diag` with both slots in use gets `503`; a connection arriving while all 4 request places are taken also gets `503`, and while 4 of those are already in flight further connections are closed without one, so a client retrying in a loop cannot pile up work on the device. A client subscribes only after authenticating. Every read and write has a timeout and ends on shutdown. Two different things happen to a slow client: one that falls more than 256 containers behind silently loses the oldest and stays connected (the loss is logged on the device only when it disconnects, so its capture has gaps and nothing tells it so), while one that stops reading altogether is dropped once a write has waited 10 s. Neither stalls the capture loop, shutdown or a config reload; with no client nothing is copied. If the daemon's DIAG reader stops while the daemon keeps running, every client, including one still sending its request, is disconnected and the tap stops listening at once, until the daemon restarts |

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

`orx install` keeps the device's `config.toml` (T-OR-173), but `--reset-config` or `--config` replaces
it, so pass your edited copy with `--config` if you reset. Keep that copy, which now holds the
password, in an untracked owner-only file (for example under the
gitignored `data/`, mode `0600`), never in the tracked `device/config/config.orbic.toml`. The port
must not be the web UI's port; the daemon refuses it.

## Reach it over USB

The tap listens on the device's loopback interface, which only `adb forward` reaches from the host.
The Orbic's normal USB mode (`05c6:f626`, RNDIS + CDC) has no ADB, so you switch composition first.

**Before switching:** have a verified backup that includes `/usrdata/mode.cfg` and
`/usrdata/mode_tmp.cfg` (record both values, and whether `mode_tmp.cfg` exists at all), and know how you will reach the device if USB
networking does not come back (the hotspot's Wi-Fi at `192.168.1.1`, and the `:24` root shell
opened with `scripts/orbic-open-shell.py`).

| Composition | PID | Interfaces | Tethering | Entered by | Use for the tap? |
|---|---|---|---|---|---|
| Normal | `f626` | RNDIS + CDC | yes | normal boot | (no ADB) |
| Mode 9, temporary | `f622` | RNDIS + ADB + DIAG + AT | yes | writing `/usrdata/mode_tmp.cfg` in the `:24` shell, then `reboot` (what `AT+SER=9,0` writes; steps below) | **yes** (tested route) |
| Mode 9, persistent | `f622` | as above | yes | `AT+SER=9,1` (writes `/usrdata/mode.cfg`) | **no**: it survives reboots, so ADB stays exposed until you undo it |
| Debug | `f601` | ADB + DIAG + AT, **no RNDIS** | **no** | USB vendor request `0xA0` (what `installer orbic-usb` sends; it reboots the device) | **no**: it drops tethering, and this path has bricked units (especially from Windows with replaced drivers) |

The research behind the table is
[ref-docs/orbic-rc400l-hardware.md](../ref-docs/orbic-rc400l-hardware.md) section 3. The temporary
form reverts on its own: at boot `/data/usb/boot_hsusb_composition` applies `mode_tmp.cfg` and then
deletes it, so the next boot uses `mode.cfg` again. When the unit powered on because USB was
plugged in, or from off-charging, the script disables USB instead and leaves the file for a later
boot. Writing the file and rebooting needs no AT command; it was the route tested on 2026-12-16,
where the unit came back as `05c6:f622` with RNDIS (and the web UI) still up and ADB added, and
returned to `05c6:f626` at the following reboot.

### Switch to mode 9

Before you start, take and verify a full backup ([BACKUP-AND-RECOVERY.md](BACKUP-AND-RECOVERY.md));
it records `mode.cfg` and whether `mode_tmp.cfg` exists, which is what you restore. Also make sure
you can reach the unit without USB networking: the hotspot's Wi-Fi and the admin password for
`scripts/orbic-open-shell.py`.

1. Open the `:24` root shell with `scripts/orbic-open-shell.py`. It listens on every interface,
   Wi-Fi included, and needs no password, so keep it open only for the commands below. That shell
   shows no prompt or exit status, so each command prints its own verdict. Run them one at a time
   (the second command spans two lines) and stop at the first that does not print `OK` or the expected
   bytes:

   ```sh
   { [ -e /usrdata/mode_tmp.cfg ] || [ -L /usrdata/mode_tmp.cfg ]; } && echo STOP || echo OK
   { printf '9\n' > /usrdata/mode_tmp.cfg.tmp && mv /usrdata/mode_tmp.cfg.tmp /usrdata/mode_tmp.cfg &&
     sync && echo OK; } || { rm -f /usrdata/mode_tmp.cfg.tmp; echo FAILED; }
   od -c /usrdata/mode_tmp.cfg      # must show: 0000000   9  \n, then 0000002
   reboot
   ```

   The temporary file and rename mean a failed write (a full `/usrdata`, say) leaves no empty or
   partial `mode_tmp.cfg`. If the write prints `FAILED`, run the removal below before you stop:
   a failure in its final `sync` comes after the rename, so the file may exist. If the first command
   prints `STOP`, a switch is already pending and the backup's copy of `mode_tmp.cfg` is what you
   restore. To call the switch off before rebooting, run
   `rm -f /usrdata/mode_tmp.cfg && sync && echo OK || echo FAILED` instead of `reboot`, and do not
   go on until it prints `OK`. **Whenever you stop before `reboot`,
   close the `:24` shell** as [INSTALL.md](INSTALL.md) describes (kill its `nc -ll -p 24` listener)
   and confirm with `orx check` that port 24 is closed; the reboot closes it otherwise.
2. After the reboot, `lsusb` should show `05c6:f622`. Check that the file was consumed: open the
   `:24` shell again and run
   `{ [ -e /usrdata/mode_tmp.cfg ] || [ -L /usrdata/mode_tmp.cfg ]; } && echo PRESENT || echo ABSENT`,
   which must print `ABSENT` (if it prints `PRESENT`, run
   `rm -f /usrdata/mode_tmp.cfg && sync && echo OK || echo FAILED` until it prints `OK`). Then close
   the shell at once and confirm with `orx check`, as above. Use the `:24` shell, not ADB: ADB's
   `shell` user may not be allowed to look in `/usrdata`, and cannot remove a root-owned file.
3. If `lsusb` shows no Orbic at all, the boot script disabled USB (the unit powered on from USB or
   off-charging, see above) and kept the file. Either power the unit off, unplug USB, power it on
   with its power button (a boot that applies the file), plug USB back in and go back to step 2;
   or connect over Wi-Fi, open the `:24` shell, run
   `rm -f /usrdata/mode_tmp.cfg && sync && echo OK || echo FAILED`, and once it prints `OK` run
   `reboot`, so that no later boot switches to mode 9 and the shell closes.

**Exposure while switched:** ADB gives a shell (the unprivileged `shell` user, uid 2000, on this
unit as measured on 2026-12-16), and the AT interface accepts `AT+SYSCMD` (root commands without
authentication), to anyone with the USB cable ([SECURITY-MODEL.md](SECURITY-MODEL.md)). Any time
the `:24` shell is open, that root shell is also reachable over the hotspot's Wi-Fi. Switch back as
soon as you are done.

With ADB available (always name the device: other ADB devices may be attached):

```sh
adb -s <serial> forward tcp:43555 tcp:43555
umask 077 && mkdir -p data/diag && chmod 700 data/diag
curl -fsSN -u admin --output data/diag/live.qmdl http://127.0.0.1:43555/diag  # prompts for the password
```

`-f` makes curl fail on a `401` (wrong password) or `503` (both slots taken) instead of exiting 0
with an empty file; `-N` writes each chunk as it arrives, so stopping with Ctrl-C keeps everything
received (and piping into Wireshark works); `chmod 700` tightens `data/diag` even if it already
existed. An existing `live.qmdl` keeps its own mode, because curl overwrites it in place, so use a
new file name for each capture or delete the old file first. The stream has no length or end marker, so curl exits 0 however it ends: when the tap
drops a stalled client, the daemon restarts or the device reboots, the file simply stops. Check the
capture's time span rather than curl's exit status.

## Use the stream

`GET /diag` answers `200` and then streams the raw DIAG messages exactly as a QMDL file stores them,
for as long as the client stays connected. Other answers, all with no body: `401` for missing or
wrong credentials (checked first, for every path and method, once the request head parses), `404` for any other path, `405` for
any other method on `/diag`, and `400` for a malformed request: a bad request line (a method that
is not an RFC 9110 token, an empty path or one with a byte other than visible ASCII, a version other than
HTTP/1.0 or HTTP/1.1), a header line without a colon or whose name is not an RFC 9110 token (for example
empty, with whitespace before the colon, or with a delimiter such as `(`), a header value with a control byte other than tab (a bare CR or LF
included), or a `GET /diag` that announces a body or sends one with its head. Body bytes that arrive later end the stream as soon as the tap reads them, after its
`200`. The tap is one-way: it forwards the messages the daemon already reads, which are the DIAG log codes the active `capture_profile` enables, and it
sends nothing to the modem. SCAT and QCSuper therefore read it as a recorded QMDL (as below) and
cannot set their own log masks through it; to capture more log codes, change `capture_profile`.
The tap treats the end of the client's request stream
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
3. Return USB to the normal composition: restore `/usrdata/mode.cfg` and `/usrdata/mode_tmp.cfg`
   exactly as the backup holds them, which includes removing `mode_tmp.cfg` if the backup has
   none (a normal-mode backup usually has none; do not leave an empty file). After the tested
   switch above, `mode_tmp.cfg` is normally gone already (the mode-9 boot consumed it). When the
   backup holds no `mode_tmp.cfg` and you did not change `mode.cfg`, confirm the absence in the `:24`
   shell with the `PRESENT`/`ABSENT` check from step 2 above (close the shell if you stop there), and
   this step is just the reboot. Do not guess a mode
   number: this project's sources disagree on which one is "normal". Reboot, and confirm `lsusb`
   shows `05c6:f626` and USB networking works. The steps are in
   [BACKUP-AND-RECOVERY.md, Restore the USB mode files](BACKUP-AND-RECOVERY.md#restore-the-usb-mode-files).
4. If USB networking does not come back: connect over the hotspot's Wi-Fi, open the `:24` shell
   (`scripts/orbic-open-shell.py`) and follow the same steps there, then reboot.
