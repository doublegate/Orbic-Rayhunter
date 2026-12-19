# Configuration

Our device configuration is [device/config/config.orbic.toml](../device/config/config.orbic.toml),
installed as `/data/rayhunter/config.toml` by `orx install` ([INSTALL.md](INSTALL.md) step 4) on a
device that has no config yet; `orx install --config <path>` writes another file, and
`--reset-config` writes this template over an existing config.
Every key exists in upstream v0.13.0; this project adds no keys until a patch introduces one, and
any such key is documented here in the same change.

Sources of upstream values: `daemon/src/config.rs` (`Config::default()`, applied through
`#[serde(default)]`, so a key missing from the file takes the code default) and
`dist/config.toml.in` (the template the upstream installer writes)
([ref-docs/rayhunter-upstream-overview.md](../ref-docs/rayhunter-upstream-overview.md) section 4).
Like the upstream installer, `orx install` does not overwrite an existing `config.toml` unless
`--reset-config` is passed (T-OR-173, v2.4.7): it checks over the `:24` shell, in a dry run too,
and refuses if it cannot tell. A **re-install** therefore keeps any change made on the device since
the last install (for example a hand-added `[api_auth]` or a different `ui_level`); to move to a
newer template, pass `--reset-config` (or your merged file with `--config <path>`). A config that
upstream's installer wrote is kept the same way. A stock-firmware backup does not hold your
customized `config.toml`, and `orx uninstall` removes it, so keep your own copy.

Columns: **code default** = value when the key is absent; **upstream template** = value written by
`installer orbic`; **ours** = value in `config.orbic.toml` ("absent" means the code default
applies).

## Top-level keys

| Key | Code default | Upstream template | Ours | Why |
|---|---|---|---|---|
| `qmdl_store_path` | `/data/rayhunter/qmdl` | same | same | resolves through the `/data/rayhunter` symlink into `/data/rayhunter-data` |
| `port` | `8080` | `8080` | `8080` | unchanged; the API is unauthenticated by default (set `[api_auth]` to require a login, T-OR-081) |
| `bind_address` | `0.0.0.0` | absent | `0.0.0.0` | v1.5.0 (patch 0028, T-OR-082; landed early from the v1.6.0 plan): IP the HTTP API/UI binds to. `0.0.0.0` = all addresses (upstream). Restrict to `192.168.1.1` (AP gateway) or `127.0.0.1` (device-local) where topology allows. This selects the **destination address**, not the ingress interface: under Linux's default weak host model a packet addressed to `192.168.1.1` is accepted on any interface (for example USB RNDIS) unless a firewall rule or `SO_BINDTODEVICE` restricts it; only `127.0.0.1` keeps it off every network; complements `[api_auth]` since plaintext HTTP auth is not a confidential channel. Surrounding whitespace is ignored. An unparsable value is logged as an error and the daemon falls back to `0.0.0.0` (all interfaces) and keeps recording. A valid address that cannot be bound yet (for example an interface IP not assigned early in boot) is retried in the background, 2 s doubling to 30 s, and is never widened to `0.0.0.0`: the web UI and API are unavailable until the bind succeeds, while recording runs regardless. Because of Linux's weak host model, binding to one IP narrows exposure but is not an interface filter. Shipped `0.0.0.0` to keep USB/RNDIS access working |
| `api_auth.username` | `admin` | absent | `admin` | v1.7.0 (patch 0033, T-OR-081): HTTP Basic Auth username. Not a secret |
| `api_auth.password` | none | absent | none | v1.7.0 (patch 0033, T-OR-081): HTTP Basic Auth password. When set (non-empty), every API + web-UI request requires a login; when unset, the API is unauthenticated (upstream default) and the daemon logs a startup warning. Secret: redacted from `GET /api/config`. **Config-file-only** -- never settable via `POST /api/config` (see the `[api_auth]` section). Plaintext over LAN HTTP, so it guards against casual same-network clients, not a wire attacker |
| `debug_mode` | `false` | `false` | `false` | `true` skips DIAG, display, keys, battery and Wi-Fi workers (PC runs only) |
| `device` | `orbic` | `orbic` (installer rewrites the commented line) | `orbic` | explicit, so the file does not depend on installer rewriting |
| `ui_level` | `1` | `1` | `1` | subtle status line: visible confirmation without drawing attention. Values: 0 invisible, 1 subtle line, 2 orca GIF, 3 EFF logo, 4 full-screen status, and since v1.10.0 (patches 0035-0036): **5 glyph rain** (coloured by the recording's highest severity; 10 fps), **6 live status** (summary card: state, recording, disk, battery, alert counts), **7 technical status** (three pages: DIAG stream, per-detector hits, last event; the button turns the page and holds it 30 s, otherwise pages rotate every 5 s; without `stock_ui_takeover` the stock UI still receives those presses too, so use short presses (a Menu press opens the stock menu, see below); with it (the Orbic template default through v2.4.1, off from v2.4.2), the stock UI gets no presses and Menu opens its menu; but see the T-OR-223 known issue under `stock_ui_takeover`). Levels 6-7 redraw every 1 s and re-read battery, disk and uptime every 2 s. After a button press on a lit screen the display leaves the screen to the device's own menu for 8 s (20 s before v1.10.0) (counted from the last press), so the stock menu is usable in levels 2-6 and 128 (upstream's trans-flag line) too; level 7 uses the button for paging instead. A press on a dark screen only wakes it and shows the selected level at once, and it ends any earlier yield window (patch 0036, T-OR-184). An active detection warning is not hidden by an ordinary press: while one is showing, the display keeps repainting. The Menu button is the exception (v2.4.4, patch 0082, T-OR-223): on every level that watches the buttons, level 7 included, a Menu press steps aside for the device's own menu, even over a warning and even on a dark screen; OK presses during that window keep it open and turn none of our pages; a new warning ends it, and the warning is drawn again when the window closes. The proximity sensor is not treated as a button (v1.9.0, patch 0034, T-OR-172) |
| `colorblind_mode` | `false` | `false` | `false` | upstream default (green becomes blue when `true`) |
| `stock_ui_takeover` | `false` | absent | `false` (v2.4.2; `true` before) | v1.10.0 (patch 0039, T-OR-186), Orbic, full-screen `ui_level` only (no effect at levels 0-1). **T-OR-223, why the Orbic template turns it off from v2.4.2:** on the test unit in December 2026 the menu button stopped handing the screen back, so the stock menu (and its admin-password screen) was unreachable. Cause, found on 2026-12-18: any detection warning locked Menu out for the rest of the recording (see below); fixed in v2.4.4. **T-OR-230 (v2.4.3 and v2.4.4):** Menu after 6 h or more could freeze the stock screen with both buttons dead, because the stock programs' message pipe had filled while the stock program was paused; fixed in v2.4.5 (see below), and on those versions keep this `false`. The template keeps it off until a multi-day run with both fixes confirms them. Separately, once in v2.4.1 turning the takeover off through a config restart left the buttons dead until the unit restarted; that is not explained by this cause and is watched for in the same run. To recover, set it to `false`, then restart the unit: `reboot` in the `:24` shell (close it if you stop before rebooting) or power it off and on. Verified on hardware in v1.10.0: the stock menu opened and closed, the screen sleeps after 30 s and wakes on OK, and power-off takes two holds of OK (the first hands over). Only the stock program's own devices (`wps_reset`, `powerkey`) are grabbed; `qpnp_pon` stays shared, so the double-tap (`key_input_mode`) and the power-off monitor still see the power key. Behaviour: the daemon grabs the stock screen program's (`qt_daemon`) input devices, pauses it, and switches the backlight itself (on at a press or a new warning, off after 30 s idle), so the stock "NO SERVICE" screen never breaks in. **v2.4.3 hardening (patch 0079, T-OR-223):** while the stock program is paused the daemon checks every 5 s that it is still the same live process (a zombie counts as gone) and releases the grab if not, so a restarted stock program is never left blind; after a pause of 6 h or more, a hand-back restarts it (its vendor watchdog `start_qt_daemon` starts a fresh one) instead of resuming it, but only when that watchdog is its parent; and each hand-back and release logs how long it was paused (`menu: handed the screen to qt_daemon after ...`). **v2.4.5 (patch 0084, T-OR-230, T-OR-226):** the other stock programs send `qt_daemon` its updates through a FIFO, `/tmp/.qt_pipe`, that only `qt_daemon` reads, and hang once it is full. While `qt_daemon` is paused the daemon checks the FIFO every 5 s and empties it at half full (about 20 minutes on the test unit). Some of those updates are sent only once, so after messages were dropped a hand-back also restarts the stock program instead of resuming it. The FIFO is emptied between the kill and the fresh start; the buttons stay grabbed until the new instance has opened them all; 5 s later, once its splash screen has passed, the Menu press is re-sent, the 8 s window starts, and the takeover carries on, so one press is enough but the menu takes about 7 s to open. After an ordinary resume the stock program goes to sleep at once (its idle timer ran out during the pause) and would use the press only to wake, so the daemon waits 300 ms and, if the panel has gone dark, sends a press to wake it before the one that opens the menu. If the new instance has not opened its buttons after 10 s the FIFO is emptied once more, and after 30 s the takeover ends and the device is left to it. OK turns technical-screen pages or wakes the screen; Menu hands the stock menu back for 8 s (the press is re-sent so the menu opens); holding OK for 2 s also hands over, so a following long press for power-off reaches the stock UI. The stock program is resumed whenever the daemon stops, including by the init script after a crash (on `stop` the script waits for the daemon to release its grab first, and leaves the stock program paused, with a warning, while an orphaned daemon is still running; patch 0047). The stock program is identified by PID and start time, so a later process reusing its PID is never signalled. A button device the daemon cannot share a descriptor for is never grabbed through a second descriptor (that would blind the daemon's own button watcher), so the takeover is refused instead. Fails closed: unless every input device the stock program has open can be grabbed, it is never paused; if the stock program has not opened its inputs yet at boot, the daemon polls every 2 s for up to 20 s and starts once the stock program's input set is unchanged across two polls (retrying a failed start until the 20 s deadline), and if the takeover still cannot start, or has to end, the display uses the ordinary button handling instead. A new warning lights the screen even while an earlier one is showing. While a detection warning is showing, an ordinary press never hands the screen over: OK keeps turning pages. Menu does (v2.4.4, patch 0082): it is a deliberate request, so it opens the stock menu, and the warning is drawn again when the screen comes back; a new warning ends a menu handover at once. The same holds under the ordinary button handling (no takeover, for example when a restarted stock program did not come up): Menu steps aside over a warning, OK presses during that window keep it open, and a new warning ends it. An explicit 2 s OK hold also hands over, so the unit can always be powered off. Before v2.4.4 Menu only woke the screen over a warning, and since a warning stays until the next recording starts, the stock menu was unreachable for the rest of that recording: the cause of the dead menu button (T-OR-223). Nothing is written to flash. **Known issue (T-OR-200), full-screen levels only (the template's `ui_level = 1` is unaffected):** a daemon restart while the screen is dark (a config save, an `orx alert set --apply` that changes the value, a crash restart) can leave the panel plain white until the unit is power-cycled; wake the screen before changing the config, or set this to `false` |
| `keep_screen_on` | `false` | absent | absent | v2.4.7 (patch 0088, T-OR-075), Orbic, only while `stock_ui_takeover` is on: keep the panel lit instead of letting it sleep after the 30 s idle timeout. No effect without the takeover (the device's own UI owns the backlight then). Settable over `POST /api/config` like any key; no effect at `ui_level` 0-1 (the takeover is inactive there). |
| `key_input_mode` | `0` | `0` | **`1`** | double-tapping the power button starts a new recording; useful in the field without a browser. Off while `ui_level = 7` (v1.10.0): that screen turns a page on every press of the same button, so two quick page turns would otherwise restart the recording being inspected |
| `ntfy_url` | none | commented | commented | must be a private, unguessable topic; the URL is the only secret and the device needs internet (active SIM data or Wi-Fi client mode) |
| `ntfy_headers` | `false` | commented | absent | v1.2.0 (patch 0001): `true` adds ntfy `Title`/`Priority`/`Tags` from the notification type; `false` keeps a plain POST (for a generic webhook receiver) |
| `ntfy_auth` | none | commented | absent | v1.2.0 (patch 0002): `Authorization` header value (`Bearer ...`/`Basic ...`) for a protected ntfy endpoint. Secret: redacted from `GET /api/config`, dropped if `ntfy_url` changes (compared after normalising both values) and dropped whenever `ntfy_url` is blank or unset, so it is never kept without an endpoint |
| `webhook_url` | none | commented | absent | v1.2.0 (patch 0003): generic webhook; receives JSON `{source,type,message,timestamp}` (no identifiers) in addition to ntfy. Secret (may embed a token): redacted from `GET /api/config` |
| `gotify_url` | none | commented | absent | v1.2.0 (patch 0004): Gotify server base URL; the daemon POSTs to `<gotify_url>/message` |
| `gotify_token` | none | commented | absent | v1.2.0 (patch 0004): Gotify application token (`X-Gotify-Key`). Secret: redacted from `GET /api/config`, dropped if `gotify_url` changes |
| `enabled_notifications` | `["Warning","LowBattery"]` | same | same | `Update` omitted because update checks are off |
| `auto_check_updates` | **`true`** | `false` | `false` | set explicitly: the code default and the template disagree, so an older or partial config would silently enable GitHub polling. Updates go through our release process |
| `clock_sync_mode` | `2` | `2` | `2` | prompt on drift; offsets are in-memory only. 0 off, 1 autosync, 2 prompt |
| `min_space_to_start_recording_mb` | `1` | `1` | **`64`** | headroom so `/data` never fills completely; full `/data` wedged the daemon and the hotspot in #1192. Provisional until T-OR-068 measures growth and free space |
| `min_space_to_continue_recording_mb` | `1` | `1` | **`32`** | same reason; recording stops below this. Provisional (T-OR-068) |
| `max_recording_store_size_mb` | `0` | absent | **`128`** | v1.3.0 (patch 0025, T-OR-065): retention size cap. When the completed-recording QMDL total exceeds this, the oldest *unflagged* recordings are deleted first; a recording that flagged a warning, and the current recording, are never auto-deleted. 0 disables. `128` leaves headroom on the ~214 MB `/data`; measured idle QMDL growth ~0.17 MB/hr (T-OR-068). The total counts only each recording's QMDL size from the manifest: the `.ndjson` analysis and GPS files beside it are not counted (they are removed with their recording), and flagged recordings still count toward the total, so a store full of flagged recordings can stay over the cap. A cap too large to represent in bytes is disabled with a warning. Retention runs before the low-space check, and a failed delete does not stop pruning the remaining candidates; a recording whose files could not be deleted stays listed and is retried on the next pass |
| `max_recording_age_days` | `0` | absent | `0` | v1.3.0 (patch 0025, T-OR-065): retention age cap. Unflagged completed recordings older than this are deleted. 0 disables (size cap is the primary control). Age is measured from the recording's start time on the device clock, so a recording started before the clock was set (for example before network time sync after boot) can be pruned early or kept too long. Since v2.1.1 (T-OR-207) a clock step of 5 minutes or more while recording re-dates that recording in place (once per run, never after a warning), and the boot clock's fallback is refreshed every 30 minutes, so such recordings are rare. A value too large to represent is disabled with a warning |
| `capture_profile` | `full` | absent | `full` | v1.3.0 (patch 0024, T-OR-067): which DIAG log codes the modem is subscribed to. `full` = upstream behavior (all codes, incl. ML1/MAC physical-layer logs and user IP traffic). `signalling` (alias `signaling`) keeps only RRC + NAS + 2G/3G L3 and drops the physical-layer firehose (ML1 `0xb17f`/`0xb180`, MAC `0xb062`/`0xb063`/`0xb064`, `0xb114`) and user IP traffic (`0x11eb`) -- smaller QMDL, drops the captured user data plane. The retained RRC/NAS codes still carry subscriber identifiers (IMSI/IMEI/GUTI) and NAS SMS, so a signalling capture stays sensitive. Loses the ML1 measurement stream (so `/api/system-stats` has no `cell` block and the web panel no serving/neighbour rows, T-OR-130) and the MAC frames in pcap exports (T-OR-131). Applied at daemon start -- **restart to change**. Default `full` so behavior is unchanged `forensic` (patch 0065, T-OR-137) adds the security-protected NAS (0xB0EA/0xB0EB), RRC MIB / serving-cell info (0xB0C1/0xB0C2) and RACH (0xB061/0xB167/0xB168) codes to `full`; opt-in, stored but not analyzed yet |
| `power_profile` | `stock` | absent | absent | v2.5.0 (patch 0089, T-OR-152), Orbic: runtime power profile applied at daemon start. `stock` (default) changes nothing. `battery` reads `scaling_available_governors` and selects a power-saving CPU governor (`conservative`, else `powersave`) if the kernel offers one; **otherwise** (the RC400L offers only `interactive`/`performance`) it caps the peak frequency, writing `scaling_max_freq` to the highest bin at or below ~1 GHz (`998400` kHz here, down from `1305600`), only ever lowering it. A logged no-op only when neither lever applies. Only runtime sysfs is touched -- no partition, boot image or init script -- so it reverts on reboot. A change takes effect on the next daemon **restart**; but `stock` does **not** undo a prior `battery` change (the daemon does not restore the earlier sysfs values), so reverting `battery` -> `stock` takes a **reboot**. Like every config key it can be written over `POST /api/config`, which is unauthenticated by default -- so on a default deployment any client that can write config can set this device-wide CPU policy; gate it with `[api_auth]` and the Wi-Fi key as for the rest of the config. The measured governor/frequency facts are in [PERFORMANCE.md](PERFORMANCE.md); a quantified battery-life delta is not yet measured (deferred to a soak) |
| `gps_mode` | `0` | absent | absent | GPS fixes are precise location history ([ref-docs/legal-and-ethics.md](../ref-docs/legal-and-ethics.md) section 5.1); opt in deliberately. 0 disabled, 1 fixed, 2 API push. **2 requires `[api_auth]` (v2.4.3, patch 0080, T-OR-215):** without a password `POST /api/gps` refuses positions (`403`), a config write that switches it to 2 is refused (`400`; a unit already set to 2 in `config.toml` can still take other changes), and startup logs a warning. Mind what that password covers: it guards **every** page and API route on `:8080`, not only GPS, so the browser asks for it too; it can be set only by editing `config.toml` (root shell), never from the web UI; orx then needs it from `ORX_API_PASSWORD_FILE` (a mode-600 file) or `ORX_API_PASSWORD` (and `ORX_API_USER` if not `admin`); and over the hotspot Wi-Fi the password and every position travel as plain HTTP, protected only by the hotspot's WPA2 ([SECURITY-MODEL.md](SECURITY-MODEL.md)). Each recording's fixes are stored as `<entry>-gps.ndjson` and served at `GET /api/gps-records/{name}`, which `orx pull-logs` fetches |
| `gps_fixed_latitude` | none | absent | absent | only with `gps_mode = 1` (-90..90) |
| `gps_fixed_longitude` | none | absent | absent | only with `gps_mode = 1` (-180..180) |
| `wifi_enabled` | `false` | `false` | `false` | client mode made the AP and web UI unreachable on V1.2.0 in #1033; WPA3-SAE unsupported (#1177) |
| `wifi_ssid` | none | absent | absent | stored in `wpa_sta.conf`, managed by the web UI |
| `wifi_security` | none | absent | absent | `wpa_psk` or `sae`; stored in `wpa_sta.conf` |
| `wifi_password` | none | absent | absent | stored in `wpa_sta.conf` (mode 0600 from creation, patch 0050); never returned by the API |
| `dns_servers` | none (effective Quad9 `9.9.9.9`, `149.112.112.112`) | commented | absent | only used in Wi-Fi client mode |

## `[webdav]`

Config-file only (no web UI), and from v2.4.2 also enforced on the API: `POST /api/config` ignores
`[webdav]` and `GET /api/config` no longer returns its password (T-OR-225). Through v2.4.1 any
client that could reach the API could set `url`, and so have every capture uploaded to its own
server, and could read the password. The upload worker runs only when `url` is non-empty.

| Key | Code default | Upstream template | Ours | Why |
|---|---|---|---|---|
| `url` | `""` | commented | absent | off: uploads need backhaul and send captures (IMSI, location) to a third-party server; host-side pulls are preferred (T-OR-038, T-OR-089) |
| `username` | none | commented | absent | HTTP basic auth; a password without a username is rejected |
| `password` | none | commented | absent | stored in clear text in `config.toml` (owner-only, T-OR-087); the API could read and write it through v2.4.1, and can do neither from v2.4.2 (T-OR-225, [SECURITY-MODEL.md](SECURITY-MODEL.md)) |
| `upload_timeout_secs` | `300` | commented | absent | |
| `poll_interval_secs` | `3600` | commented | absent | |
| `min_age_secs` | `86400` | commented | absent | |
| `delete_on_upload` | `false` | commented | absent | |

## `[api_auth]`

v1.7.0 (patch 0033, T-OR-081). Optional HTTP Basic Auth on the API and web UI. **Config-file only**
(like `[webdav]`): set, change or clear it by editing `config.toml` and restarting the daemon --
it is **never** settable through the web UI or `POST /api/config`. **Off by default:** with no
`password`, the daemon behaves exactly as upstream (unauthenticated) and logs a startup warning.
Set a `password` with at least one non-whitespace character to require a login on every API and
static-UI route (a missing, empty, or whitespace-only password leaves auth off). The `username`
must **not** contain `:` (RFC 7617 forbids it in the userid); a `:` makes every login fail, and the
daemon warns loudly at startup if one is configured.

```toml
[api_auth]
username = "admin"     # optional; defaults to "admin"; must not contain ':'
password = "a-strong-unique-passphrase"
```

**Turning it on, on the Orbic.** There is no button for this in the web UI, by design. The config
file lives on the device at `/data/rayhunter/config.toml`, so enabling auth is a device write made
through the root shell:

1. Open the `:24` root shell with `scripts/orbic-open-shell.py` (it does not survive a reboot).
2. Take and verify a full backup (`orx backup` + `orx verify`;
   [BACKUP-AND-RECOVERY.md](BACKUP-AND-RECOVERY.md)) before editing anything.
3. On the device, copy the config aside
   (`cp /data/rayhunter/config.toml /data/rayhunter/config.toml.bak`), add the section above, then
   restart the daemon (`/etc/init.d/rayhunter_daemon restart`) and confirm the API asks for the
   login. If it does not come back, restore the `.bak` and restart again. Once the login works,
   delete the copy (`rm /data/rayhunter/config.toml.bak`): it keeps the 0600 mode of the original,
   but it is a second file holding your settings and secrets.
4. **Close the `:24` listener**: it is an unauthenticated root shell. Reboot, or kill its
   `nc -ll -p 24` process, then confirm with `orx check` that `:24` is closed.

`orx install` keeps the device's `config.toml`, so a hand-added `[api_auth]` survives a re-install
(T-OR-173, v2.4.7). `--reset-config` and `--config <path>` replace the file, which removes the
section and turns authentication off unless the file you write carries it.

- **Scope.** The daemon serves plaintext HTTP on the LAN, so Basic Auth guards against casual
  same-network clients reading/deleting recordings or rewriting config; it is **not** a confidential
  channel against someone who can observe the wire. Keep a strong, unique Wi-Fi key, and consider
  `bind_address = "192.168.1.1"` or `"127.0.0.1"` to narrow reachability.
- **Secret handling.** `password` is redacted from `GET /api/config`, and `[api_auth]` is ignored on
  `POST /api/config` entirely. This is a security boundary, not a convenience limit: because the
  config API is unauthenticated when auth is off, a request that could set `api_auth` would let an
  unauthenticated LAN client turn auth on with their own password and lock you out. So auth is only
  ever bootstrapped out-of-band (in `config.toml`).
- **Enabling it with `orx`.** Once a password is set, point `orx` at it via the environment (never a
  flag, so it stays out of the process argument list): `ORX_API_PASSWORD_FILE` (a 0600, regular file
  whose first line is the password; **preferred** -- an inline `ORX_API_PASSWORD=...` can enter shell
  history and an env var is readable via `/proc/<pid>/environ` by the same user) or
  `ORX_API_PASSWORD`, plus `ORX_API_USER` to override the `admin` default. The file read fails closed
  (unreadable/empty/oversized/non-regular -> error, never silent unauthenticated), and so does a set
  but unusable `ORX_API_PASSWORD` (not valid UTF-8, or whitespace-only) or `ORX_API_USER` (not valid
  UTF-8, or containing `:`): an error,
  not a silent fall back to no authentication. `pull-logs`,
  `doctor`/`check`/`status`, `alert` and `purge` then authenticate; the credential is read only for
  those commands, so `--help` and the offline commands never touch it.
- **Recovery (no reflash).** If you are ever locked out, clear the password on the device by
  editing `config.toml`'s `[api_auth]` and restarting the daemon. Editing `config.toml` is a device
  write, so follow the order below (you cannot run the device-side steps until the shell is open):
  1. **Ensure a verified, checksummed full backup exists first** (editing `config.toml` on the
     `/data` user filesystem is a device write; see [BACKUP-AND-RECOVERY.md](BACKUP-AND-RECOVERY.md) / `orx backup` + `orx verify`).
  2. Open the `:24` root shell -- it is normally closed after install/hardening -- with
     `scripts/orbic-open-shell.py` (it authenticates to the stock web UI, independent of the
     Rayhunter API), or use the stock firmware's own recovery.
  3. On the device, copy the config aside (`cp /data/rayhunter/config.toml
     /data/rayhunter/config.toml.bak`), edit `[api_auth]`, restart the daemon, and confirm the API
     responds (restore the `.bak` if the edit was wrong; delete it once the API works).
  4. **Close the `:24` listener again** -- it is an unauthenticated root shell, so leaving it open
     undoes the hardening. `pkill` it or reboot, then verify with `orx check` that `:24` is closed.

  Enabling auth never requires a firmware reinstall to undo.
- **No rate limiting.** The daemon does not throttle failed logins (a LAN attacker who already has
  Wi-Fi access could brute-force a weak password), so choose a strong one. Adding lockout/backoff
  is a possible future hardening; see [SECURITY-MODEL.md](SECURITY-MODEL.md).

A Bearer-token alternative (keeping Basic as the fallback) is the Phase 2 follow-up, T-OR-125.

## `[diag_tap]`

Raw DIAG tap (T-OR-141, patch 0076, v2.4.1): `port` (default none = off) starts a loopback-only,
authenticated stream of the modem's unredacted DIAG messages for SCAT/QCSuper. It needs an
`[api_auth]` password, is config-file-only, binds `127.0.0.1` whatever `bind_address` is, and
serves at most two clients. Usage, risks and the USB-mode procedure: [DIAG-TAP.md](DIAG-TAP.md).

## `[analyzers]`

Identical to upstream in v1.0.0. Descriptions and planned additions:
[ANALYZERS.md](ANALYZERS.md).

**v2.4.6:** `identity_disclosure` is on in our template too (T-OR-232, its row below); the paragraph
below describes the v1.10.0 choice.

**v1.10.0 defaults.** Seven of the project's detectors are now on in our template (column "Ours").
All 25 recordings on this unit, re-analyzed with every detector on, produced **0 warnings** from
those seven, and 0 warnings in total with the new template. Two stay off because on this
unactivated SIM they fire on every attach cycle: `identity_disclosure` (24 Low "Attach Request
used the IMSI" hits; an always-rejected SIM never receives a GUTI) and `no_nas_messages` (3 Low).
The evidence is false-positive-side only; true-positive calibration and final severities remain
T-OR-061. The daemon's code defaults (column "Code default") are unchanged, so the `[UPSTREAM]`
patches stay off by default for EFF. `orx install` writes this template only to a device without a
`config.toml` (or with `--reset-config`); a device that already has one keeps it, so to adopt this
template's detector settings on such a device pass `--reset-config`, or enable the detectors in the
web UI's Config page.

| Key | Code default | Upstream template | Ours | Why |
|---|---|---|---|---|
| `imsi_requested` | `true` | `true` | `true` | causal identity-exposure heuristic |
| `connection_redirect_2g_downgrade` | `true` | `true` | `true` | |
| `lte_sib6_and_7_downgrade` | `true` | `true` | `true` | |
| `null_cipher` | `true` | `true` | `true` | |
| `nas_null_cipher` | `true` | `true` | `true` | |
| `incomplete_sib` | `true` | `true` | `true` | informational only |
| `test_analyzer` | `false` | `false` | `false` | alerts on every SIB1; enable only for the smoke test in [TESTING.md](TESTING.md) |
| `diagnostic_analyzer` | `true` | `true` | `true` | informational only |
| `no_nas_messages` | `false` | `false` | `false` | upstream default; candidate to enable once our SIM state is stable, since it detects a missing or inactive SIM |
| `nas_reject_identity` | `false` | `false` | `true` (v1.10.0) | v1.2.0 (patch 0007, T-OR-052): flags an Attach/TAU/Service Reject with EMM cause #9 Medium identity-forcing / #10 Low implicit detach (not identity-forcing) -- the Devilray NAS-Reject IMSI-catching blind spot. Keys on the cause alone (does not confirm the reject was unprotected or that an IMSI re-attach followed). On in our template since v1.10.0 (T-OR-180): 0 warnings across all 25 recordings with every detector on, a false-positive-side result only (final severities await T-OR-061). #9/#10 also occur benignly (MME restart, GUTI/MME-pool mismatch, idle-timer implicit detach), hence #10 Low. **Since patch 0053 (T-OR-128, analyzer version 1)** it classifies every LTE reject cause: the downgrade/denial causes #3, #6, #7, #12, #14 and #35 also warn (Low, cause-based, uncalibrated: none occurred in the 52 recordings of 2026-12-08), and every other cause -- including #8, #11, #13 and #15, which this unit's inactive SIM draws from the real network -- is recorded as Informational without a warning (0 new warnings over those 52 recordings). The daemon writes a report row only when it holds a warning or a skip, so an Informational reject record shows in `rayhunter-check` output and the live status, not in the device's own report. Per-cause overrides go in `nas_reject_cause_severity` (below) |
| `nas_reject_cause_severity` | `{}` | (absent) | (absent) | patch 0053 (T-OR-128): per-cause severity overrides for `nas_reject_identity`, as a table of EMM cause number to `"info"`, `"low"`, `"medium"` or `"high"`, e.g. `nas_reject_cause_severity = { "8" = "low", "10" = "info" }` under `[analyzers]`. Unlisted causes keep the catalog default ([ANALYZERS.md](ANALYZERS.md)). An entry whose key is not a cause number 0-255, whose value is not one of the four words (or not a string at all, such as `"8" = 1`), or whose cause the decoder cannot name (pycrate-rs reports such a value as `#?` without its number, T-OR-204) is logged and ignored; it never stops the daemon or recording |
| `auth_failure` | `false` | `false` | `true` (v1.10.0) | v1.2.0 (patch 0008, T-OR-053): flags a NAS Authentication Failure (#20 MAC failure High / #21 synch failure Low / #26 non-EPS authentication unacceptable Medium) or an Authentication Reject (High) -- a false base station that cannot produce a valid AUTN. On in our template since v1.10.0 (T-OR-180), but with **no false-positive baseline yet**: this unit's inactive SIM is refused before authentication, so no Authentication message appears in its 25 recordings. #21 fires on a genuine SQN resync or SIM swap, and a SIM that reaches authentication but is unprovisioned can draw a legitimate Authentication Reject on every retry (stateful suppression/dedup is T-OR-109); turn it off if that applies to you |
| `null_integrity` | `false` | `false` | `true` (v1.10.0) | v1.2.0 (patch 0009, T-OR-055): flags a NAS Security Mode Command selecting null integrity (EIA0 -> High) -- NAS signalling left unauthenticated, a stronger signal than null ciphering (EEA0). On in our template since v1.10.0 (T-OR-180), with **no observed baseline**: no NAS Security Mode Command appears in this unit's recordings (inactive SIM). Enabled because EIA0 outside an emergency call is itself the anomaly; an emergency call is a known false positive until T-OR-111 adds emergency-attach suppression |
| `rrc_null_integrity` | `false` | `false` | `true` (v1.10.0) | v1.2.0 (patch 0016, T-OR-111 part a): flags an RRC configuration selecting null integrity (EIA0 -> High) in a Security Mode Command or a handover reconfiguration (`securityConfigHO`) -- access-stratum signalling left unauthenticated, the AS-layer counterpart to `null_integrity`. On in our template since v1.10.0 (T-OR-180), with **no observed baseline**: no RRC Security Mode Command appears in this unit's recordings (inactive SIM). EIA0 is legitimate for an unauthenticated emergency call (stateful suppression and the DRB-before-SMC half remain T-OR-111) |
| `cell_consistency` | `false` | `false` | `true` (v1.10.0) | v1.2.0 (patch 0019, T-OR-059): flags an E-UTRAN cell that advertises the same identity (ECGI = PLMN + cellIdentity, from SIB1) with two different tracking area codes in one recording -- possible identity cloning or tracking-area rotation. Corroborative -> Low, fires once per cell. On in our template since v1.10.0 (T-OR-180): 0 warnings across all 25 recordings, which do contain SIB1 traffic from live cells; keys on full ECGI and never logs the identifiers. The ECGI<->PCI correlation + GPS-stationary TAC + MCC-mismatch + short-lived-cell checks are T-OR-118. Tracks at most 4096 cells per recording: past that it stops tracking new cells for the rest of the recording and emits one Informational "saturated" event (bounded eviction is T-OR-118); only the first PLMN of a RAN-shared (MOCN) cell is keyed v1 (patch 0063, T-OR-132): the first 5 min after the first SIB1 are the initial search; after that each new cell is recorded once as Informational (max 32) v2 (patch 0067, T-OR-134): a SIB2 that changes under an unchanged SIB1 `systemInfoValueTag` warns Low, once per cell |
| `pre_security_ue_info` | `false` | absent | absent | patch 0064 (T-OR-136): Medium on an RRC UEInformationRequest received before the RRC Security Mode Command, on a connection set up within the recording |
| `propagation_fingerprint` | `false` | absent | absent | patch 0066 (T-OR-133): Informational record of a serving-cell change to a cell at least 20 dB stronger than the previous one (first 5 samples vs its smoothed level); needs ML1 logs (`capture_profile` `full` or `forensic`) |
| `rach_timing_advance` | `false` | absent | absent | patch 0069 (T-OR-135): Informational record of a successful random access answered at close range (timing advance at most 1, about 160 m) by a serving cell measured at -70 dBm or stronger; once per cell, at most 16 per recording; needs the RACH and ML1 logs (`capture_profile` `full` or `forensic`) |
| `identity_exposure_ratio` | `false` | absent | absent | patch 0070 (T-OR-138): Low, once per recording, when at least half of the last 10 to 20 RRC connections carried an identity-exposing message; untested on a live network, and fires on a unit whose SIM is not activated |
| `catcher_score` | `false` | absent | absent | patch 0071 (T-OR-139): Medium when other detectors' events within 10 minutes add up to 4 (Low 1, Medium 3, High 9) from at least two detectors; at most 8 per recording; untested on a live network |
| `legacy_rat_l3` | `false` | absent | absent | patch 0073 (T-OR-140): 2G/3G ciphering, identity-request, reject-cause and Type-0 SMS checks; synthetic vectors only, never triggered on an LTE-only modem |
| `identity_disclosure` | `false` | `false` | `true` (v2.4.6; `false` before) | v1.2.0 (patch 0013, T-OR-054): flags the UE disclosing a permanent identity over NAS -- an Identity Response carrying the IMSI (Medium) or IMEI/IMEISV, or an Attach Request using an IMSI as its EPS mobile identity instead of a GUTI (Low). **v2.4.6 (patch 0085, T-OR-232):** an IMEI/IMEISV response is rated by the NAS security header of its uplink copy, the octets that went over the air: High in the clear, or if no copy is seen within 1 s or 50 packets; Medium if integrity-protected but not encrypted, or if it was sent with the null cipher (read from the copy, v2.4.7, patch 0086); Informational (no alert) if encrypted, as in a network's routine equipment check. Before, every one was High; on the recordings with an active SIM all 119 were encrypted. The response-side complement to upstream `imsi_requested`; keys on the message, the identity type and its protection, never the digits. The IMSI rules still fire on a genuine first attach and when roaming (on the same recordings 65 Low and 9 Medium, nearly all while roaming), and on every attach with an unactivated SIM: set it to `false` there |
| `rat_downgrade` | `false` | `false` | `true` (v1.10.0) | v1.2.0 (patch 0014, T-OR-057): flags a network-directed move off LTE -- a `MobilityFromEUTRACommand` CellChangeOrder or Handover to 2G/GERAN (High), a Handover to 3G/UTRA (Informational), a Handover or e-CSFB to CDMA2000 (Low), or an LTE cell broadcasting CDMA2000 interworking via SIB8 (Informational -- diagnostic only since patch 0023/T-OR-122, after 1096 real-capture SIB8 FPs on Verizon); NR/E-UTRA ignored. Complements `priority_2g_downgrade` (SIB6/7) and `connection_redirect_downgrade`. On in our template since v1.10.0 (T-OR-180): 0 warnings across all 25 recordings once SIB8 CDMA2000 neighbour info became Informational (T-OR-122, after 1096 false positives on Verizon). A genuine inter-RAT handover is a Handover command, and SIB8 is legitimate where CDMA2000 still runs |
| `imsi_paging` | `false` | `false` | `true` (v1.10.0) | v1.2.0 (patch 0015, T-OR-056): flags a PCCH paging record addressing a UE by its permanent IMSI instead of a temporary S-TMSI (Medium). A false base station pages a known IMSI to confirm a target's presence; MME failure/restoration is a benign cause, and the detector cannot yet tell whether the paged IMSI is this device's. Reads only the identity type, never the digits. Comparing a paged IMSI to the device's own is T-OR-116. On in our template since v1.10.0 (T-OR-180): 0 warnings across all 25 recordings, which contain the cell's paging channel; final severity awaits T-OR-061 |

## Changing configuration

- Edit `device/config/config.orbic.toml` and this file in the same change; mark any deviation from
  upstream with an `ORX:` comment in the TOML.
- On the device, the web UI's config form writes `config.toml` through `POST /api/config` and
  restarts the daemon logic in-process. Anyone on the hotspot LAN can write `config.toml` this way unless `[api_auth]`
  is set, because the API is unauthenticated by default ([SECURITY-MODEL.md](SECURITY-MODEL.md)).
- `POST /api/config` merges its body onto the running config from v2.4.2: a setting the body leaves
  out keeps its value, objects such as `analyzers` merge key by key, and `null` clears an optional
  setting. The secrets `GET` redacts are the exception: for `ntfy_auth`, `gotify_token` and
  `webhook_url`, `null` or leaving one out keeps the stored value (for the first two only while
  their URL is unchanged, so repointing the URL never carries the stored credential to it), and an
  empty string clears it. `wifi_password` is never stored in `config.toml`: a write without one
  leaves the Wi-Fi client configuration (`wpa_sta.conf`) as it was. `[api_auth]`, `[diag_tap]` and `[webdav]` are
  ignored. A body that is not a JSON object, or a value of the wrong type, gets `422` and nothing is
  written; a write that arrives after another has triggered the restart gets `503`. **Through v2.4.1, send the complete config** (the object `GET /api/config` returns, with
  your changes): a body that leaves settings out resets each API-writable one to its default, so a
  one-key body turns off the detectors that default to off and removes storage caps (T-OR-222). The
  file-only `[api_auth]` and `[diag_tap]` are kept either way.
- New keys introduced by `[UPSTREAM]` patches (for example notification sinks in v1.2, T-OR-045..
  T-OR-050, or retention in v1.3, T-OR-065) must default to the current behavior when absent.

## Alerting (ntfy)

The daemon has built-in alerting: when `ntfy_url` is set it POSTs a notification on analyzer
detections (`Warning`) and low battery (`LowBattery`), with per-type debounce and
exponential-backoff retry. To enable it, uncomment `ntfy_url` in `config.orbic.toml` before install,
or set it in the Rayhunter web UI on a running device.

From the host:

```sh
orx alert status [--ip <addr>]                      # show the configured ntfy_url + enabled types (v1.1.0)
orx alert test   [--ip <addr>]                      # ask the daemon to send a test notification (v1.1.0)
orx alert set --ntfy-url <url> [--apply] [--backup-dir <dir>] [--ip <addr>]  # write the ntfy_url (v1.1.1, T-OR-107)
orx alert set --clear [--apply] [--backup-dir <dir>] [--ip <addr>]          # remove the ntfy_url (disable delivery)
```

`orx alert test` is outward-facing (the device POSTs to your `ntfy_url`); it reports clearly when no
URL is set.

`orx alert set` (v1.1.1, T-OR-107) writes `ntfy_url` without the web UI. It is a dry-run preview
unless `--apply`, because the write restarts the daemon (briefly interrupting the active recording).
It does not reconstruct the config: `POST /api/config` takes the full config and `GET /api/config`
redacts `wifi_password` to `null`, so `set` round-trips the exact object the GET returned and
replaces only the `ntfy_url` key -- byte-for-byte what the web UI's config form POSTs when you change
the notification URL. The daemon strips the Wi-Fi fields before writing `config.toml` (they live in
`wpa_sta.conf`), so the write cannot clobber the Wi-Fi password; `set` still warns when Wi-Fi client
mode is active, since the restart re-applies `wpa_sta.conf`. The URL is validated as an http(s) URL
with a host before anything is sent.

Backup gate: like `orx purge` (whose verified local pull copy is the undo), `set --apply` is gated
on an operation-appropriate restore path rather than the firmware-grade full-device backup that
`install`/`uninstall` require -- a config write cannot brick the device and is reversible. Before it
POSTs, `set` writes the exact prior `/api/config` body to `--backup-dir` (default the current
directory, written `0600`; snapshots are gitignored) as `orx-config-before-<addr>-<epoch>.json`,
verifies it reads back byte-identical and reports its SHA-256; if that fails it aborts without
touching the device. To restore a snapshot, POST it back unchanged (this restarts the daemon too):

```sh
curl -sS -X POST -H 'Content-Type: application/json' \
  --data-binary @orx-config-before-<addr>-<epoch>.json http://192.168.1.1:8080/api/config
# (use your device address in place of 192.168.1.1 if --ip was used)
# with [api_auth] set, add  -u <username>  (curl then prompts for the password; keep it out of argv)
```

Restore limitation: the snapshot is the body `GET /api/config` returns, which **redacts the secret
keys** (`ntfy_auth`, `gotify_token`, `webhook_url`; see below). Re-POSTing it restores everything
except those secrets, and changing `ntfy_url`/`gotify_url` additionally drops the matching stored
credential. So if you have notification secrets configured, re-supply them after a restore, or keep a
copy of the device's `config.toml` as the full backup.

### Notification sinks (v1.2.0, daemon patches)

v1.2.0 extends the daemon's single-ntfy notifier into several independent sinks (`[UPSTREAM]`
`patches/0001-0004`). Each is opt-in via the config keys above and off by default, so an absent key
keeps the historical behavior:

- **ntfy header enrichment** (`ntfy_headers`): titled/prioritized/tagged ntfy notifications.
- **ntfy endpoint auth** (`ntfy_auth`): Bearer/Basic `Authorization` header for a protected topic.
- **Generic webhook** (`webhook_url`): a JSON `{source, type, message, timestamp}` POST, no identifiers.
- **Gotify** (`gotify_url` + `gotify_token`): Gotify `{title, message, priority}` to `<url>/message`.

Only `ntfy_url` and `ntfy_headers` have fields in the web UI's config form. `ntfy_auth`,
`webhook_url`, `gotify_url` and `gotify_token` are **config-file-only**: set them by editing
`config.toml` on the device (or by a `POST /api/config` that carries them); the form neither shows
nor edits them, and saving the form keeps the stored values.

Secret keys (`ntfy_auth`, `gotify_token`, `webhook_url`) are redacted from `GET /api/config` and
preserved across a config round-trip that omits them; a credential is dropped if its endpoint URL
changes, so the config API (unauthenticated by default) cannot repoint a URL and harvest the
stored secret. The daemon's own logs never show a secret either: a debug print of the config
reduces `ntfy_url`, `gotify_url` and `webdav.url` to their origin, and a malformed `config.toml`
is reported only as a category (wrong type, missing key, syntax error, ...) with line and column,
never with the offending text.
An **empty or whitespace-only** value for any of these secret keys **clears** the stored secret
(it is treated as "unset", never persisted as inert whitespace).

A sink is **disabled** (skipped by both the daemon's notification worker and
`POST /api/test-notification`) when its URL is absent, empty, or whitespace-only. For `gotify_url`
this also covers a value that normalizes to empty after stripping the query/fragment and trailing
slash (for example `"/"` or `"?token=x"`), so such a value does not produce a POST to a bare
`/message`.

Hardening (patch 0005) changes delivery behavior, so note:

- **No HTTP redirects.** The notification client does not follow 3xx redirects (so a custom
  credential header such as `X-Gotify-Key` cannot be forwarded to a redirect target). A sink URL
  that relies on an `http:` -> `https:` upgrade or a proxy 30x will fail rather than be followed --
  configure the final `https` URL directly.
- **`gotify_url` is a base URL.** Any query/fragment is dropped before `/message` is appended, and
  `GET /api/config` returns it without a query, so a token must go in `gotify_token` (redacted), not
  the URL.
- **`POST /api/test-notification`** sends a test to every configured sink and reports per-sink
  results (it no longer tests only ntfy). The test uses the `Warning` notification type (webhook
  `type: "Warning"`, Gotify priority 8, ntfy high priority), so a receiver whose rules key on the
  `Warning` type/priority will treat a connectivity test like a live alert -- distinguish it by the
  message body (`"Test notification from Rayhunter"`).

MQTT (T-OR-048) and a persistent retry queue (T-OR-050) are deferred past v1.2.0.
