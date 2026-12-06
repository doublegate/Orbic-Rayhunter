# Stock firmware hardening (Orbic RC400L)

Hardening the *stock* Orbic admin surface, separate from Rayhunter itself. This is the guidance
and tooling behind **T-OR-084** (stock admin) and **T-OR-083/T-OR-086** (install-left exposure and
the OTA path). The threat model is [SECURITY-MODEL.md](SECURITY-MODEL.md); reverse-engineering
evidence is in [ref-docs/orbic-nand-image-re-2026-11-28.md](../ref-docs/orbic-nand-image-re-2026-11-28.md)
and its [errata](../ref-docs/orbic-nand-deep-re-errata-2026-11-28.md).

## Why the admin password is the pivotal control

The stock GoAhead web admin exposes `/action/SetRemoteAccessCfg`, which the Rayhunter installer
(and `util orbic-shell`) use to open a root shell. Binary RE of `goahead` confirms this is a
**post-authentication command injection**: `/action` routes are gated by GoAhead's ability/role
auth (`route.txt`; MD5 password hashes in `auth.txt`), so the injection needs the admin password —
it is **not** a pre-auth bypass. The practical consequence:

- **Anyone who knows the admin password already has root** on the stock firmware, independent of
  Rayhunter.
- On Verizon RC400L units the **admin password defaults to the Wi-Fi password**. So a weak or
  shared Wi-Fi key is also a root credential.

Therefore the single most effective hardening step is a **strong, unique admin password** that is
**distinct from the Wi-Fi key** (if the firmware allows separating them), plus a strong WPA2 key.

## Checklist

Do the steps in this order — opening the stock web UI triggers an OTA check, so block OTA first.

1. **Block the carrier OTA path FIRST** (T-OR-018, see the OTA section). Until it is blocked, **do
   not open the stock web UI in a browser** — the UI header calls `/action/FotaGetVersionInfo` on
   page load, which asks the device to check for an update. For stock reads before the block, use
   `curl`/`orx` (no JavaScript), never a browser.
2. **Change the admin password** from the default, in the stock web UI (safe to open once step 1 is
   done). Make it long, random, and different from the Wi-Fi key where the firmware permits. This
   is the control that most reduces blast radius, because of the post-auth root injection above.
3. **Set a strong WPA2 key** (long, random). The Wi-Fi key gates every service on the LAN,
   including the Rayhunter API on `:8080`, which is unauthenticated unless you set `[api_auth]`
   (v1.7.0, T-OR-081). Even with `[api_auth]` the Wi-Fi key is the primary boundary, because the
   API is plaintext HTTP on the LAN.
4. **Disable stock remote-access / management features** you do not use in the web UI.
5. **After installing Rayhunter, verify no install-left exposure** (next section).
6. **Keep a verified backup** before any device write (see
   [BACKUP-AND-RECOVERY.md](BACKUP-AND-RECOVERY.md)); every `orx` write command gates on it.

## Install-left exposure, and clearing it (T-OR-083)

Installing Rayhunter can leave four surfaces behind. Check them with **`orx harden`** (read-only,
over the `:24` root shell) and **`orx check`** (port posture over TCP, no shell):

```sh
orx check               # TCP posture: daemon :8080 open, root shell :24 and installer :8081 CLOSED
orx harden              # shell-side: setuid /bin/rootshell, :8081 listener, OTA updater state
```

`orx check` and `orx harden` split the port posture deliberately: `orx check` probes `:24` (and
`:8081`) over TCP from the host, when no orx shell is open. `orx harden` runs *over* the `:24` root
shell, so it cannot meaningfully assess `:24` (it is listening for this very session) — it assesses
`:8081` plus the filesystem/OTA state that only a shell can see.

| Surface | State to want | How it is checked / handled |
|---|---|---|
| `nc` root shell on TCP 24 | closed (when idle) | `orx check` over TCP; transient, closes on shell close / reboot |
| installer transfer on TCP 8081 | closed | `orx check` (TCP) and `orx harden` (shell); transient |
| setuid `/bin/rootshell` | not setuid (or absent) | `orx harden`; `--apply --backup-dir <verified-backup>` clears it |
| carrier OTA updater | blocked | T-OR-018 (below); `orx harden` verifies |

`orx harden` **fails closed**: a probe that cannot confirm an item (shell unreachable, `netstat`
absent, unexpected `ls` output) is reported `[warn]` and the command exits non-zero — it never
reports a reassuring `[ok]` it could not verify.

### Clearing a setuid rootshell

```sh
orx backup 192.168.1.1 backups/pre-harden         # a verified, checksummed backup first
orx harden --apply --backup-dir backups/pre-harden # gates on that backup, then clears setuid
```

`--apply` writes to the device, so it gates on a **verified backup** exactly like `orx install`:
`--backup-dir` must point at a directory holding a checksummed backup whose rootfs archive verifies
(`verify::gate`) — any writable directory is **not** sufficient. Before touching the device it also
captures the pre-change `ls -ld /bin/rootshell` into that directory as an undo record, and **fails
closed** (aborts before any write) if the backup does not verify or the pre-state cannot be read.
It then clears only the setuid bit (the one persistent exposure) and **does not** kill the `:24`
listener — `orx` runs over that shell, and the listener is transient anyway. Rollback (rarely
wanted), over the `:24` shell: `chmod u+s /bin/rootshell`.

## OTA / update path (T-OR-086)

Two update paths, both documented so neither surprises you:

- **Rayhunter's own update checker** polls GitHub `releases/latest` (display only, no install) when
  `auto_check_updates` is enabled. Keep `auto_check_updates = false`; `orx` never installs an
  update unattended.
- **Carrier OTA.** There is **no persistent FOTA/OTA daemon**; an update check is driven by the
  stock UI's `FotaGetVersionInfo` call, and auto-FOTA is off in `/etc/xml/fota/fota_cfg.xml`
  (`autocheck`/`autodown`/`autoinstall = 0`, server URLs empty). The on-demand updater is
  `oma_dm` + `dmclient` + `mdm-daemon`. The **T-OR-018 block renames those three binaries to
  `.orx-disabled`** — the v1.5.0 NAND image confirms the renamed state ships on the hardened unit.

Reporting:

```sh
orx doctor    # prints the OTA posture (web-UI-driven, no daemon; don't open the stock UI)
orx harden    # verifies the live block: oma_dm/dmclient/mdm-daemon are .orx-disabled
```
