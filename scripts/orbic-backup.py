#!/usr/bin/env python3
"""Back up and verify the RC400L writable filesystems (Sprint 1.3, T-OR-015..017).

This is the pre-write safety backup. It archives each mounted `ubifs` volume with
`tar` on the device, streamed over the port-24 root shell to the host, and never
writes the device.

Why tar and not a raw NAND image: `nanddump` of `/dev/mtd*` DEADLOCKS this device
after the first partition -- raw MTD access contends with the live UBI that backs
the mounted filesystems, wedging the NAND into unkillable D-state reads that need
a power-cycle. `tar` reads through the kernel VFS (the path the device itself uses
constantly), so it cannot wedge, and it is byte-deterministic on a quiescent
filesystem, so two passes can be compared. It is also the RIGHT backup for
install rollback: a Rayhunter install changes the writable `ubifs` volumes (the
daemon under `/data`, an init script on `/`), which is exactly what tar captures.
A raw partition image of the static bootloader/modem regions is a separate,
aggressive-tier concern and is not attempted here.

For each filesystem the archive is streamed to a temporary file while a rolling
SHA-256 is computed (no whole-image buffering), two independent passes must
produce the same SHA-256, and the host must be able to read the resulting tar.
Only then is it promoted atomically to its final name with mode 0600 (the
archives contain IMEI, Wi-Fi keys and other identifiers). A transfer that ends
without the end marker ABORTS the run rather than starting the next one.

The one exception is a read-write mount named in --allow-live (a live fs such as
/data, which legitimately changes between passes): there the passes may differ,
but both must be readable tars, and the member-level SHA-256 of every file is
compared so the members that changed are reported (and counted in the manifest
as `changed=N`) instead of the difference passing silently. A read-only mount
can never be allowed to differ.

Prerequisite: the root shell must already be open on TCP 24 (see
BACKUP-AND-RECOVERY.md step 1).

Usage:
    scripts/orbic-backup.py --selftest
    scripts/orbic-backup.py --proc-mounts backups/<d>/layout/<mounts>.txt \
        --out-dir backups/<d> [--ip 192.168.1.1] [--shell-port 24] \
        [--only /,/data] [--allow-live /data]
"""

from __future__ import annotations

import argparse
import hashlib
import os
import re
import secrets
import shlex
import socket
import stat
import sys
import tarfile
import time
from pathlib import Path
from typing import Protocol


class Dumper(Protocol):
    """What backup_all needs from a transfer session (ShellTar, or a selftest
    fake): stream one command's output into `dest`."""

    def dump(self, command: str, dest: Path) -> tuple[int, str, int] | None: ...


# A mount point / exclude component may contain only these characters, so a
# crafted name from /proc/mounts can never traverse out of out_dir or inject a
# shell token. Every path component must be non-empty and not `.`/`..`, so `//`,
# `/.` and `/a/../b` are refused rather than normalised.
# `\Z`, not `$`: in Python `$` also matches before a trailing newline, which
# would let "a\n/sbin/reboot" through to the :24 root shell.
_SAFE_CHARS = re.compile(r"\A[A-Za-z0-9._-]+\Z")
# Virtual / ephemeral filesystems never worth backing up.
_SKIP_FSTYPES = {
    "proc",
    "sysfs",
    "devtmpfs",
    "tmpfs",
    "devpts",
    "debugfs",
    "configfs",
    "functionfs",
    "cgroup",
    "cgroup2",
    "pstore",
    "selinuxfs",
    "securityfs",
    "mqueue",
    "tracefs",
    "bpf",
    "fusectl",
    "binfmt_misc",
}


def _safe_components(path: str) -> bool:
    """Every `/`-separated component is a non-empty allowlisted name other than
    `.`/`..`."""
    return all(c not in (".", "..") and _SAFE_CHARS.match(c) for c in path.split("/"))


def valid_mount_point(mount_point: str) -> bool:
    return mount_point == "/" or (
        mount_point.startswith("/") and _safe_components(mount_point[1:])
    )


def parse_mounts(text: str) -> list[tuple[str, str, str]]:
    """[(mount_point, fstype, "ro"|"rw"), ...] for EVERY mount in /proc/mounts, in
    order, one entry per mount point. Virtual filesystems are kept here because a
    parent's tar must still EXCLUDE them; `backup_targets` decides what is
    archived. The ro/rw flag gates the integrity verdict: a read-only mount's two
    passes MUST be byte-identical (it cannot legitimately change). When a mount
    point appears more than once (the kernel lists `/` twice -- rootfs then the
    real fs -- and an overmount shadows an earlier one), the LAST entry wins: that
    is the filesystem actually visible there.

    Only genuine /proc/mounts rows are read: exactly six fields with integer
    dump/pass columns. The input may be an orbic-shell.py transcript, whose
    `$ <command>` header and `# exit=N` footer are skipped explicitly (a header
    such as `$ /bin/cat /proc/mounts 2>/dev/null` would otherwise look like a
    mount of /bin/cat)."""
    by_mp: dict[str, tuple[str, str, str]] = {}
    for line in text.splitlines():
        if line.lstrip().startswith(("$", "#")):
            continue
        parts = line.split()
        if (
            len(parts) == 6
            and parts[1].startswith("/")
            and parts[4].isdigit()
            and parts[5].isdigit()
        ):
            opts = parts[3].split(",")
            by_mp[parts[1]] = (parts[1], parts[2], "ro" if "ro" in opts else "rw")
    return list(by_mp.values())


def backup_targets(mounts: list[tuple[str, str, str]]) -> list[tuple[str, str, str]]:
    """The real filesystems worth archiving (virtual/ephemeral ones skipped)."""
    return [m for m in mounts if m[1] not in _SKIP_FSTYPES]


def excludes_for(mount_point: str, all_mounts: list[str]) -> list[str]:
    """Other mount points nested under `mount_point`, as tar-relative components
    (`/data` under `/` -> `data`). tar at `mount_point` must skip these so it
    archives only this one filesystem, not the volumes mounted inside it."""
    base = "/" if mount_point == "/" else mount_point + "/"
    nested = []
    for mp in all_mounts:
        if mp != mount_point and mp.startswith(base):
            nested.append(mp[len(base) :])
    return sorted(nested)


def tar_command(mount_point: str, excludes: list[str]) -> str:
    """The one command sent per filesystem. The mount point and every exclude are
    validated against a strict allowlist, so there is no shell-injection or
    path-traversal path."""
    if not valid_mount_point(mount_point):
        raise ValueError(f"unsafe mount point: {mount_point!r}")
    for e in excludes:
        if not _safe_components(e):
            raise ValueError(f"unsafe exclude: {e!r}")
    # Quoted as well as validated: defence in depth for a root-shell command line.
    ex = " ".join(shlex.quote(f"--exclude=./{e}") for e in excludes)
    mp = shlex.quote(mount_point)
    return f"tar -C {mp} {ex} -cf - . 2>/dev/null".replace("  ", " ")


def open_private_new(path: Path) -> int:
    """Create `path` for writing, owner-only, refusing an existing entry.

    O_EXCL never truncates or reuses a file that is already there, and O_NOFOLLOW
    refuses a planted symlink, so a predictable name in the output directory
    cannot redirect a write. Callers pick unique names; the archive and manifest
    hold IMEI, Wi-Fi keys and hashes, so the file is 0600 from creation.
    """
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
    try:
        os.fchmod(fd, 0o600)
    except BaseException:  # an interrupt too: never leak the descriptor
        os.close(fd)
        raise
    return fd


def _label(mount_point: str) -> str:
    """A safe filename stem for a mount point (`/` -> `root`, `/data` -> `data`)."""
    if not valid_mount_point(mount_point):
        raise ValueError(f"unsafe mount point: {mount_point!r}")
    return "root" if mount_point == "/" else mount_point.strip("/").replace("/", "-")


def label_collisions(mount_points: list[str]) -> list[str]:
    """Mount points whose archive name would collide with another's (`/` and
    `/root` are both `root.tar`; `/a/b` and `/a-b` are both `a-b.tar`). The label
    is kept readable rather than made injective, so a collision is refused up
    front: one archive would otherwise silently overwrite the other."""
    seen: dict[str, str] = {}
    clashes = []
    for mp in mount_points:
        label = _label(mp)
        if label in seen:
            clashes.append(f"{seen[label]} and {mp} -> {label}.tar")
        else:
            seen[label] = mp
    return clashes


def recorded_mount_points(manifest_text: str) -> list[str]:
    """Mount points an existing MANIFEST.txt already holds archives for.

    A `--only` run adds to an output directory, so its archive names must not
    collide with the ones ALREADY there either: `--only /a-b` into a directory
    holding `/a/b`'s `a-b.tar` would overwrite that archive while the manifest
    kept describing it as `/a/b`."""
    mps = []
    for ln in manifest_text.splitlines():
        s = ln.strip()
        if s and not s.startswith("#"):
            mps.append(s.split()[0])
    # One entry per mount point (a manifest may list one twice, e.g. an ABORT
    # then an ok), so a repeat is never mistaken for a label collision.
    return list(dict.fromkeys(mps))


MANIFEST_MAX = 1 << 20


def read_existing_manifest(path: Path) -> str:
    """The output directory's MANIFEST.txt, or "" when there is none.

    Read without following a symlink (O_NOFOLLOW), like every write here; a
    non-regular file, an unreadable one or one that is not UTF-8 is an error the
    caller reports, not a crash."""
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    except FileNotFoundError:
        return ""
    with os.fdopen(fd, "rb") as fh:
        if not stat.S_ISREG(os.fstat(fh.fileno()).st_mode):
            raise ValueError(f"{path} is not a regular file")
        # Bounded: a manifest is a few lines; a huge file is corrupt, not read.
        data = fh.read(MANIFEST_MAX + 1)
        if len(data) > MANIFEST_MAX:
            raise ValueError(f"{path} is larger than {MANIFEST_MAX} bytes")
        return data.decode("utf-8")


class ShellTar:
    """Streams one `tar` archive over a FRESH port-24 connection to a file while
    hashing it. Fresh connection per archive: busybox `nc -ll -e /bin/sh` forks a
    new shell per connection and the device streams reliably as the first command
    on a shell. Sequential (one tar at a time), so nothing contends."""

    def __init__(
        self,
        ip: str,
        port: int,
        idle_timeout: float,
        deadline: float,
        connect=socket.create_connection,
    ):
        self.ip = ip
        self.port = port
        self.idle_timeout = idle_timeout
        self.deadline = deadline
        self.connect = connect  # injectable for the offline selftest

    def dump(self, command: str, dest: Path) -> tuple[int, str, int] | None:
        """Stream `command`'s output into `dest`, hashing as it goes. The command
        is framed as `<cmd>; printf '<marker> %s.' "$?"`, so the bytes before the
        marker are the archive and the digits between the marker and the `.` are
        the command's exit status. Returns (bytes, sha256, exit_status), or None if
        the marker never arrived (a truncated transfer -> the caller ABORTS rather
        than launching another tar while this one may still run on the device)."""
        marker = secrets.token_hex(16).encode()
        keep = (
            len(marker) - 1
        )  # held back so a marker spanning recv() boundaries is caught
        sock = self.connect((self.ip, self.port), timeout=10)
        sock.settimeout(self.idle_timeout)
        h = hashlib.sha256()
        total = 0
        pending = b""
        found = False
        tail = b""  # bytes after the marker: ` <status>.`
        end = time.monotonic() + self.deadline
        try:
            # `exit` ends the device shell cleanly once the status is printed,
            # rather than leaving it to notice the socket teardown.
            sock.sendall(
                command.encode() + b"; printf '" + marker + b' %s.\' "$?"\nexit\n'
            )
            # Owner-only from creation: the archive holds IMEI, Wi-Fi keys and other
            # identifiers, so the temp file must never exist world-readable.
            fd = open_private_new(dest)
            with os.fdopen(fd, "wb") as fh:
                while time.monotonic() < end:
                    try:
                        chunk = sock.recv(1 << 16)
                    except TimeoutError:
                        break
                    if not chunk:
                        break
                    if found:
                        tail += chunk
                        if b"." in tail:
                            break
                        continue
                    data = pending + chunk
                    idx = data.find(marker)
                    if idx >= 0:
                        fh.write(data[:idx])
                        h.update(data[:idx])
                        total += idx
                        found = True
                        tail = data[idx + len(marker) :]
                        if b"." in tail:
                            break
                    elif len(data) > keep:
                        emit, pending = data[:-keep], data[-keep:]
                        fh.write(emit)
                        h.update(emit)
                        total += len(emit)
                    else:
                        pending = data
        finally:
            sock.close()
        if not found:
            return None
        m = re.match(rb"\s*(\d+)\.", tail)
        status = int(m.group(1)) if m else -1  # no clean status -> treat as failure
        return (total, h.hexdigest(), status)


def validate_tar(path: Path) -> int:
    """Number of entries if `path` is a readable tar, else -1 (unreadable/corrupt)."""
    try:
        with tarfile.open(path, "r:") as tf:
            return sum(1 for _ in tf)
    except (tarfile.TarError, OSError):
        return -1


def member_digests(path: Path) -> dict[str, str] | None:
    """{member name: digest} for a tar, or None if it cannot be read. A regular
    file's digest is the SHA-256 of its payload (tar headers checksum only the
    header, never the data); any other member is described by its type and link
    target. Used to say WHICH members differ between two passes of a live fs."""
    out: dict[str, str] = {}
    try:
        with tarfile.open(path, "r:") as tf:
            for m in tf:
                if m.isreg():
                    h = hashlib.sha256()
                    fh = tf.extractfile(m)
                    if fh is None:
                        return None
                    for chunk in iter(lambda f=fh: f.read(1 << 16), b""):
                        h.update(chunk)
                    out[m.name] = h.hexdigest()
                else:
                    out[m.name] = f"type={m.type!r} link={m.linkname}"
    except (tarfile.TarError, OSError):
        return None
    return out


def changed_members(a: dict[str, str], b: dict[str, str]) -> list[str]:
    """Members added, removed or with different content between two passes."""
    return sorted(k for k in a.keys() | b.keys() if a.get(k) != b.get(k))


def backup_all(
    session: Dumper,
    mounts: list[tuple[str, str, str]],
    targets: list[tuple[str, str, str]],
    out_dir: Path,
    allow_live: set[str],
) -> list[dict]:
    # Excludes are computed against EVERY mount (including virtual /proc, /sys,
    # /dev), not just the archived ones, or tar at `/` would descend into them.
    all_mps = [mp for mp, _, _ in mounts]
    results = []
    for mount_point, fstype, mode in targets:
        label = _label(mount_point)
        print(
            f"backing up {mount_point} ({fstype},{mode}) -> {label}.tar ...", flush=True
        )
        cmd = tar_command(mount_point, excludes_for(mount_point, all_mps))
        out_dir.mkdir(parents=True, exist_ok=True)
        # Unique per run, created exclusively (see open_private_new).
        nonce = secrets.token_hex(6)
        tmp1 = out_dir / f".{label}.pass1.{nonce}.tmp"
        tmp2 = out_dir / f".{label}.pass2.{nonce}.tmp"
        final = out_dir / f"{label}.tar"

        # A missing end marker (or a dropped connection) means the transfer was cut
        # off while tar may still be running on the device: abort the whole run
        # rather than launch the next tar.
        reason = ""
        p1 = p2 = None
        size = status1 = entries1 = 0
        digest = ""
        pass1_ok = False
        try:
            p1 = session.dump(cmd, tmp1)
            if p1 is None:
                reason = "transfer truncated (no end marker)"
            else:
                size, digest, status1 = p1
                entries1 = validate_tar(tmp1)
                pass1_ok = status1 == 0 and entries1 > 0
                # A failed pass 1 is already a FAIL: do not spend another full
                # transfer (and device I/O) on a pass 2 that cannot rescue it.
                if pass1_ok:
                    p2 = session.dump(cmd, tmp2)
                    if p2 is None:
                        reason = "pass-2 transfer truncated"
        except OSError as e:
            reason = f"connection error ({e})"
        if reason:
            tmp1.unlink(missing_ok=True)
            tmp2.unlink(missing_ok=True)
            print(f"  ABORT  {mount_point}: {reason}; device may be unhealthy")
            results.append({"mount": mount_point, "fstype": fstype, "verdict": "ABORT"})
            break
        assert p1 is not None  # guaranteed: `reason` was empty
        status2, entries2 = (p2[2], validate_tar(tmp2)) if p2 is not None else (-1, -1)

        # Both passes must be readable tars with a zero `tar` exit...
        readable = pass1_ok and p2 is not None and entries2 > 0 and status2 == 0
        deterministic = p2 is not None and (p1[0], p1[1]) == (p2[0], p2[1])
        # ...and the two passes must be byte-identical, UNLESS this is a read-write
        # mount the operator explicitly allowed to differ between passes (a live fs
        # such as /data). A read-only mount can never legitimately differ, so a
        # mismatch there is corruption and always FAILs. tar headers carry no
        # payload checksum, so the pass comparison is the only guard against a torn
        # read -- hence it must be able to fail. For an allowed live mount the
        # member payload hashes are compared, so the members that changed are
        # reported rather than the difference passing unexamined.
        live_ok = mount_point in allow_live and mode == "rw"
        changed: list[str] | None = None
        if readable and not deterministic and live_ok:
            d1, d2 = member_digests(tmp1), member_digests(tmp2)
            if d1 is None or d2 is None:
                live_ok = False  # cannot say what differs -> fail closed
            else:
                changed = changed_members(d1, d2)
        tmp2.unlink(missing_ok=True)
        ok = readable and (deterministic or live_ok)
        if ok:
            tmp1.replace(final)
            final.chmod(0o600)
        else:
            tmp1.unlink(missing_ok=True)
        verdict = "ok" if ok and deterministic else "ok-live" if ok else "FAIL"
        result = {
            "mount": mount_point,
            "fstype": fstype,
            "size": size,
            "sha256": digest,
            "entries": entries1,
            "verdict": verdict,
        }
        if changed is not None:
            result["changed"] = len(changed)
        results.append(result)
        mark = {"ok": "ok   ", "ok-live": "ok*  ", "FAIL": "FAIL "}[verdict]
        if verdict == "ok-live":
            # Member names come from the device: print them escaped.
            shown = ", ".join(ascii(n)[1:-1] for n in (changed or [])[:10])
            more = (
                f" (+{len(changed) - 10} more)" if changed and len(changed) > 10 else ""
            )
            # The passes can differ only in tar metadata (mtimes) with identical
            # member contents: then say so instead of an empty list after a colon.
            what = (
                f"{len(changed)} member(s) changed: {shown}{more}"
                if changed
                else "member contents identical; only tar metadata differs"
            )
            note = f"  (live fs, passes differ, both readable -- allowed; {what})"
        elif ok:
            note = ""
        elif not pass1_ok:
            note = f"  (pass 1: tar exit {status1}, entries {entries1}; pass 2 skipped)"
        else:
            why = (
                "hash mismatch"
                if readable
                else f"tar exit {status1}/{status2}, entries {entries1}/{entries2}"
            )
            note = f"  ({why})"
        print(
            f"  {mark} {mount_point}: {size} bytes, {entries1} entries, sha256={digest[:16]}{note}"
        )
    return results


def _tar_bytes(files: dict[str, bytes]) -> bytes:
    import io

    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w") as tf:
        for name, data in files.items():
            info = tarfile.TarInfo(name)
            info.size = len(data)
            tf.addfile(info, io.BytesIO(data))
    return buf.getvalue()


def _selftest_transfer() -> int:
    """ShellTar.dump over a scripted socket, validate_tar, and backup_all verdicts,
    all offline (no device, no network)."""
    import contextlib
    import io
    import tempfile

    bad = 0

    def check(cond: bool, msg: str) -> None:
        nonlocal bad
        if not cond:
            print(f"  FAIL  {msg}")
            bad += 1

    class ScriptedSock:
        """Replies with `payload`, the marker the command carried and `status`,
        delivered in `step`-byte reads (so the marker straddles reads)."""

        def __init__(self, payload: bytes, status: int | None, step: int) -> None:
            self.payload, self.status, self.step = payload, status, step
            self.reply = b""

        def settimeout(self, _t: float) -> None:
            pass

        def sendall(self, data: bytes) -> None:
            m = re.search(rb"printf '([0-9a-f]{32}) ", data)
            assert m is not None
            tail = (
                b"" if self.status is None else m.group(1) + f" {self.status}.".encode()
            )
            self.reply = self.payload + tail

        def recv(self, _n: int) -> bytes:
            out, self.reply = self.reply[: self.step], self.reply[self.step :]
            return out

        def close(self) -> None:
            pass

    archive = _tar_bytes({"./etc/version": b"ORB400L\n", "./bin/x": b"\x7fELF"})
    with tempfile.TemporaryDirectory() as td:
        d = Path(td)
        for step in (1, 7, 1 << 16):
            st = ShellTar(
                "192.0.2.1",
                24,
                5,
                60,
                connect=lambda *_a, s=step, **_k: ScriptedSock(archive, 0, s),
            )
            # dump creates its destination exclusively, as the real caller's
            # unique temp names guarantee, so each step starts from no file.
            (d / "a.tar").unlink(missing_ok=True)
            got = st.dump("tar -cf - .", d / "a.tar")
            check(
                got == (len(archive), hashlib.sha256(archive).hexdigest(), 0),
                f"dump framing with {step}-byte reads: {got}",
            )
            check((d / "a.tar").read_bytes() == archive, f"dump bytes ({step})")
        check(validate_tar(d / "a.tar") == 2, "validate_tar counts entries")
        (d / "junk.tar").write_bytes(b"not a tar" * 100)
        check(validate_tar(d / "junk.tar") == -1, "validate_tar rejects junk")
        st = ShellTar(
            "192.0.2.1",
            24,
            5,
            60,
            connect=lambda *_a, **_k: ScriptedSock(archive, None, 7),
        )
        check(st.dump("tar", d / "t.tar") is None, "missing end marker -> None (ABORT)")
        st = ShellTar(
            "192.0.2.1",
            24,
            5,
            60,
            connect=lambda *_a, **_k: ScriptedSock(archive, 2, 7),
        )
        got = st.dump("tar", d / "s.tar")
        check(got is not None and got[2] == 2, "non-zero tar exit status reported")

        class FakeSession:
            """Serves scripted (bytes, status) per pass, or None (truncated)."""

            def __init__(self, passes: list[tuple[bytes, int] | None]) -> None:
                self.passes = list(passes)
                self.calls = 0

            def dump(self, command: str, dest: Path) -> tuple[int, str, int] | None:
                del command  # the scripted reply does not depend on it
                self.calls += 1
                item = self.passes.pop(0)
                if item is None:
                    return None
                data, status = item
                dest.write_bytes(data)
                return (len(data), hashlib.sha256(data).hexdigest(), status)

        changed = _tar_bytes({"./etc/version": b"ORB400L\n", "./bin/x": b"\x7fELG"})
        mounts = [
            ("/", "ubifs", "rw"),
            ("/data", "ubifs", "rw"),
            ("/fw", "ubifs", "ro"),
        ]

        def run(
            target: tuple[str, str, str],
            passes: list[tuple[bytes, int] | None],
            allow_live: frozenset[str] = frozenset(),
        ) -> tuple[list[dict], int, Path]:
            out = d / f"run{len(list(d.iterdir()))}"
            fs = FakeSession(passes)
            with contextlib.redirect_stdout(io.StringIO()):  # keep selftest quiet
                res = backup_all(fs, mounts, [target], out, set(allow_live))
            return res, fs.calls, out

        res, calls, out = run(mounts[0], [(archive, 0), (archive, 0)])
        check(res[0]["verdict"] == "ok" and (out / "root.tar").exists(), "ok verdict")
        res, calls, out = run(
            mounts[1], [(archive, 0), (changed, 0)], frozenset({"/data"})
        )
        check(
            res[0]["verdict"] == "ok-live" and res[0].get("changed") == 1,
            f"ok-live reports the changed member: {res}",
        )
        res, calls, out = run(mounts[1], [(archive, 0), (changed, 0)])
        check(res[0]["verdict"] == "FAIL", "rw mount not in --allow-live: FAIL")
        res, calls, out = run(
            mounts[2], [(archive, 0), (changed, 0)], frozenset({"/fw"})
        )
        check(res[0]["verdict"] == "FAIL", "ro mount always FAILs on mismatch")
        res, calls, out = run(mounts[0], [(archive, 2), (archive, 0)])
        check(
            res[0]["verdict"] == "FAIL" and calls == 1 and not any(out.iterdir()),
            "failed pass 1 -> FAIL without a pass 2, no files left",
        )
        res, calls, out = run(mounts[0], [(b"junk" * 10, 0), (archive, 0)])
        check(res[0]["verdict"] == "FAIL" and calls == 1, "unreadable pass 1 -> FAIL")
        res, calls, out = run(mounts[0], [(archive, 0), None])
        check(
            res[0]["verdict"] == "ABORT" and not any(out.iterdir()),
            "truncated pass 2 -> ABORT, temp files removed",
        )
    return bad


def selftest() -> int:
    bad = 0

    def check(cond: bool, msg: str) -> None:
        nonlocal bad
        if not cond:
            print(f"  FAIL  {msg}")
            bad += 1

    # open_private_new: creates 0600, refuses an existing file and a planted
    # symlink (neither is followed nor truncated).
    import tempfile

    with tempfile.TemporaryDirectory() as td:
        d = Path(td)
        fd = open_private_new(d / "new.tmp")
        os.close(fd)
        check((d / "new.tmp").stat().st_mode & 0o777 == 0o600, "private file is 0600")
        (d / "victim").write_text("keep")
        (d / "link.tmp").symlink_to(d / "victim")
        for name in ("new.tmp", "link.tmp"):
            try:
                os.close(open_private_new(d / name))
                check(False, f"open_private_new refuses existing {name}")
            except OSError:
                pass
        check((d / "victim").read_text() == "keep", "symlink target untouched")

    sample = (
        "rootfs / rootfs rw 0 0\nubi0:rootfs / ubifs rw 0 0\n"  # kernel lists `/` twice
        "proc /proc proc rw 0 0\ntmpfs /dev tmpfs rw 0 0\n"
        "ubi0:usrfs /data ubifs rw 0 0\n/dev/ubi1_0 /firmware ubifs ro 0 0\n"
    )
    mounts = parse_mounts(sample)
    check(
        mounts
        == [
            ("/", "ubifs", "rw"),  # last entry wins: active ubifs, not rootfs
            ("/proc", "proc", "rw"),
            ("/dev", "tmpfs", "rw"),
            ("/data", "ubifs", "rw"),
            ("/firmware", "ubifs", "ro"),
        ],
        f"parse_mounts keeps all with ro/rw, last-wins on dup /: {mounts}",
    )
    check(
        backup_targets(mounts)
        == [
            ("/", "ubifs", "rw"),
            ("/data", "ubifs", "rw"),
            ("/firmware", "ubifs", "ro"),
        ],
        "backup_targets skips virtual fs",
    )
    check(
        excludes_for("/", [mp for mp, _, _ in mounts])
        == ["data", "dev", "firmware", "proc"],
        "excludes_for includes virtual mounts",
    )
    check(excludes_for("/data", ["/", "/data"]) == [], "excludes_for leaf")
    check(_label("/") == "root" and _label("/data") == "data", "_label")
    cmd = tar_command("/", ["data", "proc"])
    check(
        cmd == "tar -C / --exclude=./data --exclude=./proc -cf - . 2>/dev/null",
        f"tar_command: {cmd}",
    )
    check(
        tar_command("/data", []) == "tar -C /data -cf - . 2>/dev/null",
        "tar_command no excludes",
    )
    for bad_mp in ["/etc; rm -rf /", "/..", "relative", "/a b"]:
        try:
            tar_command(bad_mp, [])
            check(False, f"unsafe mount accepted: {bad_mp!r}")
        except ValueError:
            pass
    # A trailing newline must not pass (Python `$` matches before one).
    for bad_mp in ["/a\n/sbin/reboot", "/a\n", "/data\n"]:
        check(not valid_mount_point(bad_mp), f"newline mount accepted: {bad_mp!r}")
    for bad_ex in [
        "../etc",
        "a;b",
        "a b",
        "a//b",
        "./a",
        "a/.",
        "",
        "a\n/sbin/reboot",
        "a\n",
    ]:
        try:
            tar_command("/", [bad_ex])
            check(False, f"unsafe exclude accepted: {bad_ex!r}")
        except ValueError:
            pass
    check(tar_command("/", ["foo..bar"]).count("foo..bar") == 1, "`..` inside a name")
    # `//` and `/.` would label as "" / "." -> `.tar`; refused everywhere.
    for bad_mp in ["//", "/.", "/a/./b", "/a/", "/a//b"]:
        check(not valid_mount_point(bad_mp), f"mount point accepted: {bad_mp!r}")
        try:
            _label(bad_mp)
            check(False, f"_label accepted {bad_mp!r}")
        except ValueError:
            pass
    check(
        label_collisions(["/", "/root", "/a/b", "/a-b", "/data"])
        == ["/ and /root -> root.tar", "/a/b and /a-b -> a-b.tar"],
        "archive-name collisions detected",
    )
    check(label_collisions(["/", "/data", "/firmware"]) == [], "no false collision")
    recorded = recorded_mount_points(
        "# header\n/a/b ubifs size=1 entries=1 sha256=x ok\n\n/data ubifs ABORT\n"
    )
    check(recorded == ["/a/b", "/data"], "recorded_mount_points")
    # `--only /a-b` into a directory that already holds /a/b's a-b.tar collides.
    check(
        label_collisions(["/a-b"] + [m for m in recorded if m != "/a-b"]) != [],
        "a collision with an archive already in the output directory",
    )
    # A mount point listed twice (an ABORT, then an ok) counts once.
    check(
        recorded_mount_points("/x ubifs ABORT\n/x ubifs size=1 ok\n") == ["/x"],
        "recorded_mount_points dedupes",
    )
    import tempfile

    with tempfile.TemporaryDirectory() as td:
        m = Path(td) / "MANIFEST.txt"
        check(read_existing_manifest(m) == "", "a missing manifest reads empty")
        real = Path(td) / "real.txt"
        real.write_text("/ ubifs ok\n", encoding="utf-8")
        m.symlink_to(real)
        try:
            read_existing_manifest(m)
            check(False, "a symlinked manifest was followed")
        except OSError:
            pass  # ELOOP: refused, never followed

    # An orbic-shell.py transcript fed as --proc-mounts: the `$ cmd` header and
    # `# exit=0` footer are not mounts, and only 6-column rows are read.
    transcript = (
        "$ /bin/cat /proc/mounts 2>/dev/null\n"
        "ubi0:rootfs / ubifs rw,relatime 0 0\n"
        "a b c d\n"  # too few columns
        "x /odd ubifs rw x y\n"  # non-integer dump/pass
        "# exit=0\n"
    )
    check(
        parse_mounts(transcript) == [("/", "ubifs", "rw")], "transcript lines skipped"
    )

    # Manifest merge: whitespace-only lines and comments skipped, other mounts kept.
    merged = merge_manifest(
        "# hdr\n   \n\n/firmware ubifs size=1 entries=1 sha256=" + "0" * 64 + " ok\n",
        [{"mount": "/", "fstype": "ubifs", "verdict": "ABORT"}],
    )
    check(
        merged
        == [
            "/ ubifs ABORT",
            "/firmware ubifs size=1 entries=1 sha256=" + "0" * 64 + " ok",
        ],
        f"manifest merge: {merged}",
    )
    check(
        manifest_line(
            {
                "mount": "/data",
                "fstype": "ubifs",
                "size": 9,
                "entries": 2,
                "sha256": "a" * 64,
                "verdict": "ok-live",
                "changed": 1,
            }
        )
        == f"/data ubifs size=9 entries=2 sha256={'a' * 64} changed=1 ok-live",
        "manifest line records changed= for a live fs",
    )

    bad += _selftest_transfer()
    print("backup logic ok" if not bad else f"{bad} failures")
    return 1 if bad else 0


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser(
        description="Back up and verify the RC400L writable filesystems (read-only on the device)."
    )
    ap.add_argument("--selftest", action="store_true")
    ap.add_argument("--proc-mounts", type=Path, help="a capture of /proc/mounts")
    ap.add_argument("--out-dir", type=Path)
    ap.add_argument("--ip", default="192.168.1.1")
    ap.add_argument("--shell-port", type=int, default=24)
    ap.add_argument("--timeout", type=int, default=1200, help="max seconds per archive")
    ap.add_argument(
        "--idle-timeout",
        type=int,
        default=45,
        help="abort if the stream stalls this long",
    )
    ap.add_argument(
        "--only", help="comma-separated mount points to back up (e.g. /,/data)"
    )
    ap.add_argument(
        "--allow-live",
        help="comma-separated rw mount points whose two passes MAY differ "
        "(a live fs such as /data); any other mount must be byte-identical",
    )
    args = ap.parse_args(argv)

    if args.selftest:
        return selftest()
    if not args.proc_mounts or not args.out_dir:
        ap.error("--proc-mounts and --out-dir are required")

    mounts = parse_mounts(args.proc_mounts.read_text(encoding="utf-8"))
    targets = backup_targets(mounts)
    known = {mp for mp, _, _ in targets}
    if args.only:
        want = {m.strip() for m in args.only.split(",")}
        unknown = want - known
        if unknown:  # a typo must fail loudly, not silently back up nothing
            ap.error(
                f"--only names mount(s) that are not backup targets: "
                f"{', '.join(sorted(unknown))} (known: {', '.join(sorted(known))})"
            )
        targets = [m for m in targets if m[0] in want]
    if not targets:
        ap.error("no filesystems selected")
    allow_live = (
        {m.strip() for m in args.allow_live.split(",")} if args.allow_live else set()
    )
    unknown_live = allow_live - known
    if unknown_live:
        ap.error(
            f"--allow-live names unknown mount(s): {', '.join(sorted(unknown_live))}"
        )
    # Preflight every command and archive name BEFORE the first transfer, so an
    # unsafe name or an archive-name collision fails the run up front instead of
    # crashing (or overwriting an archive) half-way through.
    all_mps = [mp for mp, _, _ in mounts]
    try:
        for mp, _, _ in targets:
            tar_command(mp, excludes_for(mp, all_mps))
        selected = [mp for mp, _, _ in targets]
        manifest = Path(args.out_dir) / "MANIFEST.txt"
        try:
            existing = read_existing_manifest(manifest)
        except (OSError, UnicodeDecodeError) as e:
            raise ValueError(f"cannot read the existing {manifest}: {e}") from e
        # The same mount point re-backed-up replaces its own archive: only a
        # DIFFERENT mount point with the same label is a collision.
        prior = [mp for mp in recorded_mount_points(existing) if mp not in selected]
        clashes = label_collisions(selected + prior)
    except ValueError as e:
        ap.error(str(e))
    if clashes:
        ap.error(f"archive names collide: {'; '.join(clashes)}")

    session = ShellTar(args.ip, args.shell_port, args.idle_timeout, args.timeout)
    results = backup_all(session, mounts, targets, Path(args.out_dir), allow_live)
    print_summary_and_write_manifest(Path(args.out_dir), targets, results)
    failed = [r for r in results if r["verdict"] not in ("ok", "ok-live")]
    # An ABORT stops the run early: the unreached targets are failures too.
    return 1 if failed or len(results) < len(targets) else 0


def manifest_line(r: dict) -> str:
    if r["verdict"] == "ABORT":
        return f"{r['mount']} {r['fstype']} ABORT"
    changed = f" changed={r['changed']}" if "changed" in r else ""
    return (
        f"{r['mount']} {r['fstype']} size={r['size']} entries={r['entries']} "
        f"sha256={r['sha256']}{changed} {r['verdict']}"
    )


def merge_manifest(existing: str, results: list[dict]) -> list[str]:
    """Records keyed by mount point: a `--only` run updates its filesystems'
    records and PRESERVES the records of filesystems it did not touch. Blank and
    whitespace-only lines and comments are skipped."""
    records: dict[str, str] = {}
    for ln in existing.splitlines():
        s = ln.strip()
        if s and not s.startswith("#"):
            records[s.split()[0]] = s
    for r in results:
        records[r["mount"]] = manifest_line(r)
    return [records[mp] for mp in sorted(records)]


def print_summary_and_write_manifest(
    out_dir: Path, targets: list[tuple[str, str, str]], results: list[dict]
) -> None:
    manifest = out_dir / "MANIFEST.txt"
    header = "# Orbic RC400L filesystem backup manifest (tar over the root shell)"
    existing = manifest.read_text(encoding="utf-8") if manifest.exists() else ""
    lines = merge_manifest(existing, results)
    # Write atomically via a temp file + os.replace so an interrupted write cannot
    # truncate an existing manifest; owner-only from creation (it lists each hash).
    out_dir.mkdir(parents=True, exist_ok=True)
    tmp = out_dir / f".MANIFEST.{secrets.token_hex(6)}.tmp"
    mfd = open_private_new(tmp)
    try:
        with os.fdopen(mfd, "w", encoding="utf-8") as fh:
            fh.write(header + "\n")
            for ln in lines:
                fh.write(ln + "\n")
            fh.flush()
            os.fsync(fh.fileno())
        os.replace(tmp, manifest)
    except BaseException:
        tmp.unlink(missing_ok=True)
        raise
    ok = sum(1 for r in results if r["verdict"] in ("ok", "ok-live"))
    # Denominator is every SELECTED filesystem: after an ABORT the unreached ones
    # are not backed up either (1/5, not 1/2).
    print(f"\n{ok}/{len(targets)} filesystems backed up; manifest: {manifest}")


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
