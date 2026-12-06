# Orbic RC400L — T-OR-170 recovery drill assessment: no stock offline restore path (2026-12-06)

Outcome of the **T-OR-170 prerequisite** ("prove a restore mechanism EXISTS before breaking
anything"). Read-only analysis of the T-OR-098 NAND dump plus read-only probes of the live unit
over the `:24` root shell. **No partition was written and no reboot was
issued.** A fresh verified backup was taken first (`backups/2026-12-06-pre-v1.9.0-drill`, gate
passed).

Dated research corpus, immutable. This file is the conclusion; the evidence trail is in
`orbic-recovery-restore-path-2026-12-06.md`, `orbic-aboot-secure-boot-enforcement-2026-12-06.md`
and `orbic-firmware-re-addendum-2026-12-06.md`.

## Conclusion

**On this unit there is no stock, offline rootfs/init recovery path.** Per T-OR-170's own
prerequisite clause, the destructive induced-failure drill was **not performed**: it would leave the
unit unable to boot userspace with no reachable software means of repair. The only repair route
established so far is an EDL write (T-OR-147), which is unproven; whether locked fastboot permits
`flash`/`erase` is still open (Open item 2), and fastboot is reachable only when the boot image
fails to load, not when init fails.

## Why

### 1. With init broken, recovery cannot be entered

aboot (`0x8291b7cc`, decompiled) chooses the boot mode from, in order:

| Trigger | Effect | Needs |
|---|---|---|
| dload key sequence | EDL / download mode | physical keys |
| fastboot key GPIO (`0x82900b88`) | fastboot | physical key |
| restart reason `0x77665502` | recovery | a running kernel to set it (`reboot recovery`) |
| restart reason `0x77665500` | fastboot | a running kernel |
| BCB `boot-recovery` in `misc` (`0x8291d628`) | recovery | a write to the raw `misc` partition |
| failure to load the boot image | fastboot fallback | — |

There is **no recovery key combination**, and the fastboot fallback fires only when the boot image
cannot be loaded, not when userspace init fails. A broken `/etc/init.d` still boots a valid,
signed kernel, so aboot boots normally into broken userspace. From there, reaching recovery requires
either a running OS (gone, by construction of the drill) or a raw write to `misc` (by EDL, which is
unproven; locked-fastboot writes are untraced, and fastboot is not entered when only init fails).

Live state, read-only: `misc` (`mtd11`) is fully erased (`0xFF`), both now and in the November EDL
dump; no BCB is set. The live kernel confirms the stage-2 check passed
(`androidboot.authorized_kernel=true`, `fuse_flag=0`).

### 2. Even if entered, recovery cannot repair rootfs

The recovery controller (`/usr/bin/recovery`, a Gosuncn build of AOSP recovery) runs from
`rc5.d/S27recovery`. Its control flow, read from its own trace strings in order, is:

1. `come into get_args` — read/set the BCB, including custom `modem_update_flag` fields;
2. `cat /res/updating > /dev/fb0` — show "updating" on the display;
3. `/usr/bin/recovery_gs --update_package=/cache/update.zip -p /etc/policy_file` — the carrier OTA
   installer (`recovery_gs` is a thin CLI over a Gosuncn `OTA_installPackage` library);
4. `rm -f /cache/update.zip*`;
5. `come into finish_recovery` — save logs, write the `OTA_DONE` cookie, clear the BCB;
6. `come into start rebooting system` — `android_reboot`.

It is a FOTA-only, non-interactive, self-rebooting environment. The AOSP menu strings in the binary
(`Reboot system now`, `Wipe data/factory reset`) belong to linked library code that this flow does
not reach. The only thing it can write to rootfs is an OTA package, and that package should have to
be **carrier-signed**: `recovery_gs` hands it to Adups' FOTA engine `libapplypatch.so`, which
carries its own copy of AOSP's whole-file RSA/EC verifier (`verifier.c`), and the policy file passed
with `-p` (copied from `/usr/bin/policy_file`) holds only paths and logging options, with no switch
to disable verification. That the engine always calls the verifier was not traced at the
instruction level. (The restore-path note inferred signature enforcement from the verifier in
`/usr/bin/recovery` itself; on this build that controller bypasses AOSP's install path, so the
verifier that matters is the engine's.)

There is no serial login (`sulogin` only in runlevels S/6; root has a password hash). `adbd` does
start during recovery (USB compositions `9091`/`901D`), but the window lasts only until the
self-reboot, and its privilege level is unknown: recovery's `adbd` is a different binary from the
normal OS's, and the normal OS's ADB runs unprivileged (UID 2000).

The live unit has never booted recovery: `/cache/recovery/`, `/cache/fota.log` and `last_log` are
absent.

A second way to stage a package exists while the OS is running: the stock web server `goahead`
accepts a firmware upload at `/action/FirmwareUpgrade` (admin login required) and writes it to
`/cache/update.zip`. With a genuine carrier package (none is on hand) that could reflash a stock
root filesystem, but it depends on the web UI being up, so it is not a repair path for broken init
either. See `docs/STOCK-HARDENING.md` (T-OR-096).

The firmware RE addendum called an ADB root shell in recovery "the candidate restore primitive"
(revising the restore-path note's serial `sulogin` proposal). That is withdrawn: even a root shell there would be unreachable after an init break (section 1) and
gone within seconds (section 2).

## What this means for v1.9.0

| Item | Effect |
|---|---|
| T-OR-170 | **Closed as "no stock path".** Its fallback, as written in the ticket, is the EDL UBI-rootfs write behind T-OR-147 (v2.5.0). |
| rootfs/init writes (T-OR-095, T-OR-097) | **No tested undo exists** beyond the `:24` shell, which itself depends on init working. A change that stops networking or the stock web UI from coming up is unrecoverable without EDL. Such writes must therefore be byte-identical to a known-booting state, or provably unable to affect the path that brings up networking, USB and the web UI. |
| Recovery visit (`reboot recovery`, non-destructive) | Not performed. It would not change this conclusion, and it carries a small risk of a recovery boot loop with no shell if the controller fails after setting the BCB. |

## Open

1. Whether recovery's `adbd` runs as root (moot for this conclusion).
2. Whether fastboot `flash`/`erase` are permitted while locked (fastboot as a repair route).
3. The EDL write-restore proof itself (T-OR-147).
