# Orbic RC400L — aboot boot-image signature enforcement (2026-12-06)

Function-level reverse engineering of `aboot` (Little Kernel) from the T-OR-098 NAND dump, answering
the question left open in `orbic-boot-chain-diagchar-re-2026-12-06.md`: **is aboot's boot-image
signature check enforced, or gated by the (unblown) secure-boot fuse?** This completes the read-only
part of **T-OR-094**.

**This file supersedes the hypothesis in the earlier document** ("fuse unblown suggests
verify-but-not-enforce"). That hypothesis is **wrong** for the aboot -> kernel stage; see below.

Dated research corpus, immutable. Read-only static analysis of the owner's own device image; no
device was touched and no firmware is committed.

## Answer

**Enforced, fail-closed, and independent of the secure-boot fuse.** On this unit a boot or recovery
image that does not carry a valid signature is rejected and aboot halts.

## Evidence

Tooling: Ghidra 12.2 headless (ARM v7 LE, 809 functions recovered), `arm-none-eabi-objdump`,
`openssl`. Addresses are aboot virtual addresses (load base `0x82900000`).

| Function | Identity (from its own strings and structure) | Finding |
|---|---|---|
| `0x8290dda8` | `image_verify()` | Parses an embedded 0x2d4-byte X.509 certificate at `0x82943ad8`, extracts its RSA public key, recovers the signature, and compares the result with the SHA-256 of the image. Returns 1 only on an exact match. |
| `0x8291671c` | `verify_signed_bootimg()` | Calls `image_verify()`; on failure prints `Device is tampered. Asserting..` and calls the halt routine. Success sets the "authenticated kernel" flag. |
| `0x82913974` | `target_use_signed_kernel()` | Body is `mov r0, #1`: returns true unconditionally. **No fuse or TrustZone query.** |
| `0x82917714` | `boot_linux_from_flash()` (the NAND path this device uses) | Calls the verifier inside `if (target_use_signed_kernel() && !device.is_unlocked)`. |
| `0x82918110`, `0x82916808`, `0x82919620` | ODM `boot_bak_linux_from_flash()`, `boot_linux_from_mmc()`, fastboot `cmd_boot` | Same gate at every call site. |

All four call sites of the verifier are behind the same two-term gate, and the first term is a
compile-time constant true. Enforcement therefore depends only on `device.is_unlocked`.

### The lock state cannot be changed persistently on this unit

- The built-in default device record (magic `ANDROID-BOOT!` at `0x8295fa74`) has
  `is_unlocked = 0` and `is_tampered = 0`.
- The device record lives in a partition named `devinfo`, referenced by two routines
  (`0x82917490` and `0x829175d4`; the latter was decompiled and is the writer). **The unit's
  partition table has no `devinfo` partition** (MIBIB names, unordered: `SBL, MIBIB, EFS2,
  efs2_bak, sec, dynamic_nv, TZ, RPM, aboot, boot, SCRUB, modem, misc, recovery, recoveryfs, system,
  usrdata`), so the routine logs `ERROR: No devinfo partition found` and returns: the locked
  defaults stay in force and a changed lock state cannot be saved.
- Fastboot does register `oem unlock`, `oem unlock-go`, `oem lock` and `oem device-info`
  (`0x82918f7c`), but unlock is refused with `oem unlock is not allowed` unless a permission flag at
  `0x829711c0` is set. That flag is in zero-initialised BSS. Where (or whether) it is ever set was
  **not traced**; with no `devinfo`/`frp`/`config` partition present there is no obvious source.

aboot prints the live values at boot on the serial console
(`use_signed_kernel=%d, is_unlocked=%d, is_tampered=%d.`), which is the cheap way to confirm this on
hardware.

### The verification key, and a positive control

The embedded certificate is self-signed `C=US, ST=CA, O=Android LK`, valid 2011-08-01 to
2032-02-12, RSA-2048 with public exponent 3, SHA-256 fingerprint
`9F:27:06:58:73:D0:9A:09:9C:A5:2F:FA:34:BB:85:6E:E4:F5:FA:4E:1F:F8:FE:0A:6E:41:58:30:7D:66:9F:46`.
This is the default certificate carried in the public CodeAurora LK tree, not an Orbic or carrier
key.

Signature format, confirmed against the stock images: a 256-byte RSA block appended at the
page-aligned end of the boot image (header page + kernel + ramdisk + second + device tree, each
rounded to the 4096-byte page), holding a bare 32-byte SHA-256 of everything before it.

| Check | Result |
|---|---|
| Stock `boot` (image size 4,706,304): digest recovered with the embedded public key equals SHA-256 of the image | match |
| Stock `recovery` (image size 5,058,560): same | match |
| Control: one byte of `boot` altered, same signature | no match |

So both stock images are signed with the private half of the "Android LK" certificate.

**Not established:** whether that private key is publicly available. Nothing in this analysis
shows it is, and it must not be assumed. Without it, a modified boot or recovery image cannot be
made to verify.

## Two different stages, two different answers

Earlier project notes record that `aboot` itself is signed with Qualcomm's "General Use Test Key"
and that the secure-boot fuse is unblown. That describes the **SBL -> aboot** stage (who may replace
the bootloader). It says nothing about the **aboot -> kernel** stage analysed here, which uses its
own embedded certificate and no fuse. Whether SBL would accept a modified aboot on this unit is a
separate question, **not analysed here**.

## Consequences for the roadmap

- **Never write a modified `boot` or `recovery` partition on the primary unit.** It will not boot;
  aboot asserts. Recovery from that state is EDL-only, and the EDL write path is still unproven
  (T-OR-147).
- **T-OR-153 (custom kernel module / boot-image tweak)** cannot be done by re-flashing a rebuilt
  boot image. A loadable kernel module from the (unsigned, writable) root filesystem is a different
  matter and is not blocked by this finding; module-loading policy was not examined.
- **T-OR-170 is unaffected by this signature check.** The stock recovery image is validly signed
  and boots. (The serial-console restore primitive this note originally cited was later withdrawn;
  T-OR-170 closed with no stock restore path for other reasons. See
  `orbic-t-or-170-recovery-drill-assessment-2026-12-06.md`.)
- **The root filesystem is outside this check.** Only the boot image is signed, which is consistent
  with the project's existing file-level changes under `/etc/init.d` and `/data` booting normally.

## Open items

1. Is the "Android LK" private key obtainable? (literature question, not a decompile)
2. Does SBL enforce aboot's signature with the fuse unblown? (SBL analysis)
3. Is the `oem unlock` permission flag ever set, and is fastboot reachable on this unit?
4. Confirm the boot-time `use_signed_kernel / is_unlocked / is_tampered` line on a serial console
   (spare unit).
