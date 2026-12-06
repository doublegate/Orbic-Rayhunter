# Orbic RC400L — firmware RE addendum: unlock source, recovery shell, kernel modules (2026-12-06)

Three follow-up checks to the same-day firmware RE notes. Read-only static analysis of the T-OR-098
NAND dump; no device touched, no firmware committed. Dated research corpus, immutable.

**This file corrects `orbic-recovery-restore-path-2026-12-06.md`** on one point (the recovery
shell; section 2) and closes one open item of `orbic-aboot-secure-boot-enforcement-2026-12-06.md`
(section 1).

> **Correction (2026-12-06, same day):** the "ADB root shell in recovery" restore primitive in
> section 2 is **withdrawn**. Recovery cannot be entered once init is broken, and when entered it
> reboots within seconds, so even a root `adb shell id` would not establish a restore path. See
> [orbic-t-or-170-recovery-drill-assessment-2026-12-06.md](orbic-t-or-170-recovery-drill-assessment-2026-12-06.md).

## 1. Where aboot's `oem unlock` permission comes from

The permission flag at `0x829711c0` has exactly one writer: aboot's init routine (`0x8291b7cc`),
which looks up a partition named **`config`**, falling back to **`frp`**, and reads the flag from it.
When neither exists it logs `Neither '%s' nor '%s' partition found` and leaves the flag at zero.

All four references to the flag were examined: that one write, a read in the `oem unlock` handler
(`0x82918f7c`), a read in the `oem unlock-go` handler (`0x82919188`, code the decompiler did not
carve into a function; read from disassembly), and a `getvar` print (`get_unlock_ability`).

This unit's partition table has neither partition. So on this hardware both unlock commands answer
`oem unlock is not allowed`, and combined with the missing `devinfo` partition the bootloader is
**locked with no software unlock path**. `device.is_unlocked` has two writers (`0x82918ec0`, called
from the `oem unlock` handler, and the `oem unlock-go` handler itself); both sit behind that flag.

## 2. Correction: the recovery shell is not the serial console

The restore-path note called a serial-console `sulogin` shell "the realistic restore primitive".
That is not supported by the recovery root filesystem:

- `sulogin` appears in `inittab` only for runlevel `S` and runlevel `6`; the default runlevel is 5
  and no `getty` is configured on `ttyHSL0`. A normal recovery boot does not present a login on the
  serial port.
- `root` has a password hash in `/etc/passwd` (no `/etc/shadow`), so `sulogin` would ask for a
  password we do not have.

What recovery does ship is **`/sbin/adbd`**, started from the USB bring-up (`/etc/rcS.d/S30usb`,
`/etc/launch_adbd`, `/etc/init.d/adbd`), with ADB-carrying USB compositions (`901D`, `9091`)
selectable in the same script. The `adbd` binary honours `ro.adb.secure` and `ro.debuggable`; the
values recovery boots with were **not found** in the extracted image, so whether ADB in recovery is
unauthenticated and root is **unconfirmed**.

Revised statement of the T-OR-170 restore primitive: **an ADB root shell in recovery over USB**,
from which `ubiattach` + `ubiupdatevol` can rewrite the `rootfs` volume directly. It is a candidate
until a spare unit is booted into recovery and `adb shell id` is observed. A serial cable is no
longer a prerequisite for the drill; it remains useful for reading aboot's boot log.

The rest of the restore-path note stands: the package route (including `adb sideload`) is gated by
a whole-file signature we cannot produce.

## 3. Kernel module policy (bears on T-OR-153)

From the kernel's embedded configuration (`IKCFG`, Linux 3.18.48):

| Option | Value |
|---|---|
| `CONFIG_MODULES` | `y` |
| `CONFIG_MODULE_SIG` | not set |
| `CONFIG_MODULE_FORCE_LOAD` | not set |
| `CONFIG_MODULE_UNLOAD`, `CONFIG_MODULE_FORCE_UNLOAD` | `y` |
| `CONFIG_DEVMEM`, `CONFIG_DEVKMEM` | `y` |
| `CONFIG_STRICT_DEVMEM` | not set |
| `CONFIG_KEXEC` | not set |

The kernel loads **unsigned** modules. So the kernel-module half of T-OR-153 does not require
touching the signed boot image: a module built against 3.18.48 with this exact configuration (the
embedded config makes that reproducible) can be loaded from the root filesystem by root. The
boot-image half of T-OR-153 stays blocked by the signature finding. No module was built or loaded.

The same table is a hardening observation in its own right: on this firmware, root can modify the
running kernel (unsigned modules, unrestricted `/dev/mem` and `/dev/kmem`). That is already inside
the project's threat model (root on the device is total), and is recorded here for
`docs/SECURITY-MODEL.md`.

## Still open

1. Whether the "Android LK" private key is obtainable.
2. Whether SBL enforces aboot's own signature with the fuse unblown.
3. Whether fastboot is reachable on this unit at all (moot for unlocking, per section 1).
4. On a spare: ADB identity in recovery, and aboot's `use_signed_kernel / is_unlocked /
   is_tampered` boot line.
