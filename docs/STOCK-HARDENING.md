# Stock firmware hardening (Orbic RC400L)

Hardening the *stock* Orbic admin surface, separate from Rayhunter itself. This is the guidance
and tooling behind **T-OR-084** (stock admin) and **T-OR-083/T-OR-086** (install-left exposure and
the OTA path). The threat model is [SECURITY-MODEL.md](SECURITY-MODEL.md); reverse-engineering
evidence is in [ref-docs/orbic-nand-image-re-2026-11-28.md](../ref-docs/orbic-nand-image-re-2026-11-28.md)
(with its [errata](../ref-docs/orbic-nand-image-re-errata-2026-12-07.md)) and the
[deep-dive](../ref-docs/orbic-nand-deep-re-2026-11-28.md) with its
[errata](../ref-docs/orbic-nand-deep-re-errata-2026-11-28.md) and
[second errata](../ref-docs/orbic-nand-deep-re-errata-2026-12-07.md).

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
orx backup --out backups/pre-harden [--ip <addr>]  # a verified, checksummed backup first
orx harden --apply --backup-dir backups/pre-harden # gates on that backup, then clears setuid
```

`--apply` writes to the device, so it gates on a **verified backup** exactly like `orx install`:
`--backup-dir` must point at a directory holding a checksummed backup in which every archive
verifies (`verify::gate`) — any writable directory is **not** sufficient. Before touching the device it also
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

### OTA block: persistence and reversal (T-OR-096)

The block is a rename on the root filesystem (`ubi0:rootfs`), so it is **permanent across
reboots**; verified on hardware 2026-12-06, when the block was still in place after a reboot. A
factory reset does not undo it either: that wipes `usrdata`, not the root filesystem.

**T-OR-150 (v2.5.0), active-SIM persistence re-confirmed.** On 2026-12-19, with the active SIM in
place, `orx harden` reported `carrier OTA updater blocked (binaries renamed .orx-disabled)` before
and again after the v2.5.0 install reboot, so the block survives a reboot under an active SIM as
expected (it is a rootfs rename, independent of SIM state). The active-SIM part T-OR-096 could not
exercise -- an OTA actually being offered and refused -- still needs a carrier-pushed OMA-DM session
to observe directly; this confirms the *persistence* of the suppression, not a declined push.

**What the block does not cover: local firmware upload.** Stock recovery installs whatever
carrier-signed package is at `/cache/update.zip`, then reboots (see
`ref-docs/orbic-t-or-170-recovery-drill-assessment-2026-12-06.md`). The block stops the carrier
updater from *downloading* one, but the stock web server `goahead` has a second, independent way
to put one there: `/action/FirmwareUpgrade` accepts a multipart upload, stages it in
`/cache/goahead_upload.tmp` and writes `/cache/update.zip`. Two things still constrain that path:
it requires the stock web UI's admin login, and the package engine recovery hands the file to
(Adups' `libapplypatch.so`, via `recovery_gs`) carries AOSP's whole-file RSA/EC signature
verifier, with no setting in its policy file to disable it, so only genuine carrier firmware should
install. (That the engine always calls the verifier was not traced at the instruction level.) But
a genuine *full* package rewrites the
root filesystem (`ubi0:rootfs`), restoring the stock boot scripts (Rayhunter stops starting at
boot) and the original updater binaries (undoing this block). `/data`, which holds the daemon,
config and recordings, is a separate volume (`ubi0:usrfs`) and is not part of the system image.
Incremental packages were not analysed. Protect the stock admin password accordingly; blocking the
upload path itself is not yet done (T-OR-175).

**Reversal.** `--undo` restores exactly the names that one `--apply` renamed, as recorded in its
undo manifest. `--apply` skips a name that is already absent or disabled and does not record it, so
an undo never re-enables an updater that was blocked before that `--apply` ran:

```sh
scripts/orbic-open-shell.py                         # :24 is not reboot-persistent
scripts/orbic-ota-block.py                          # read-only status, one line per updater
scripts/orbic-ota-block.py --undo backups/<date>/ota-block-<ts>.json
scripts/orbic-ota-block.py                          # compare each line with the pre-apply status
```

Check the result per name, against the status printed before that `--apply` (it is in the apply's
output and implied by its manifest), not with `orx harden`: `orx harden` reports the updater as
present when **any** of the three names exists, so it cannot tell a full restore from a partial one.

**No undo manifest** (lost, or `--apply` wrote none because every name was already disabled). A
rename deletes no data, so each binary is still on the device as `<name>.orx-disabled`, and the
root filesystem backup holds the originals. To re-enable one name by hand, after a verified backup:
run the status, and only for a line that reads `disabled` (the `.orx-disabled` file exists and the
original does not), `mv <name>.orx-disabled <name>` in the root shell. The updaters live on the
root filesystem, so if `grep ' / ' /proc/mounts` shows it `ro`, first
`mount -o remount,rw /dev/ubi0_0 /`, and after the moves run `sync` and put it back with
`mount -o remount,ro /dev/ubi0_0 /` (or reboot). Never move a name that reads
`active`: that would overwrite the live binary. Then re-run the status, and close `:24`.

**Active-SIM status (T-OR-150, v2.5.0):** the suppression's **persistence** across a reboot with the
active SIM is confirmed (see "OTA block: persistence and reversal" above). Observing an actual
carrier OMA-DM push being refused still needs a carrier-initiated session and remains open.

## Measuring and disabling stock services (T-OR-151, v2.5.0)

The "before" picture is read-only: `orx services` lists every process with its RSS and the
`/etc/init.d` scripts over an already-open `:24` shell (it opens/closes nothing). Use it to pick a
candidate and record its footprint. The measured baseline (2026-12-19) is in
[PERFORMANCE.md](PERFORMANCE.md).

```sh
scripts/orbic-open-shell.py     # :24 is not reboot-persistent
orx services                    # process footprint + /etc/init.d inventory (read-only)
```

Each `/etc/init.d` entry is tagged **`(boot)`** when a *start* link (`S<NN><name>`) for it exists on
the device's boot sequence -- sysinit (`/etc/rcS.d`) plus the default runlevel (`/etc/rc5.d`; the
RC400L boots to runlevel 5). The header also gives a boot-enabled count. A script listed **without**
`(boot)` is present but not started at boot (so stopping it at runtime, if it is even running, is the
only effect to measure; it will not come back on its own). Links that do **not** mean "starts at
boot" are excluded on purpose: `K<NN>` kill/stop links, and the `S*` links under the halt (`rc0.d`)
and reboot (`rc6.d`) runlevels, which run at shutdown. The mark reflects the link **name** per the
System-V `S<NN><name>` convention, which the RC400L's links follow; it does not resolve each link's
target. Use `(boot)` to tell a service that would return after a reboot (boot-enabled) from one that
would stay stopped until something restarts it -- the persistent-disable step that removes a `(boot)`
link is still deferred (below).

**Never stop these.** `misc-daemon` is the project's device-safety floor (it is also what the boot
hook rides on) -- do not stop or disable it. Do not stop the Wi-Fi/network/data stack either --
`hostapd`, `QCMAP_ConnectionManager`, `netmgrd`, `dnsmasq`, the `dialup`/`wland` family -- or you lose
the hotspot, the LAN and with it **both `:8080` and the `:24` shell**, with no way back until a
**hardware power-cycle**. The daemon-under-test and that network stack are the things you must keep up.

**What is in scope on the primary this release: a reversible, runtime-only measurement.** A *runtime*
stop/start does not change what runs at boot, so it reverts on reboot and is not a boot-affecting
change. One service at a time, keeping the hotspot, modem and Rayhunter up:

1. `orx services`: record the candidate's PID, name and RSS (and `/proc/loadavg`).
2. **Before killing, re-verify the PID still names that service** (`cat /proc/<pid>/cmdline` or
   re-run `orx services`): a PID from an earlier snapshot can have been reused by an unrelated
   process. Then stop it at runtime only (its init script's `stop`, or a single `kill <pid>` of a
   clearly non-essential daemon that is **not** in the never-stop list above). Do **not** rename or
   edit anything under `/etc/init.d` (that is the deferred persistent disable).
3. Re-measure with `orx services` (RSS freed, load).
4. Revert: start it again, or simply reboot (a runtime stop does not persist). Confirm `:8080`,
   the hotspot and the modem are back.
5. **Close the `:24` root shell** (see [INSTALL.md](INSTALL.md) section 9) and verify it with
   `orx check` (`root shell port 24 closed`), so the session does not leave the hardened posture
   open. Note that opening `:24` persistently flips the stock `telnetd` remote-access setting
   (documented under "OTA block" above / BACKUP-AND-RECOVERY.md); that is the one lasting side effect
   of the shell opener.

**Out of scope this release: a persistent disable.** Renaming or editing an `/etc/init.d` script so a
service stays off across boots is a boot-affecting Medium-tier change. With no proven offline
recovery path (the EDL cluster T-OR-147/T-OR-194 is deferred), a persistent disable that could break
boot stays off the primary -- it is spare-only work for a future release. See
[FIRMWARE-MODIFICATION.md](FIRMWARE-MODIFICATION.md).
