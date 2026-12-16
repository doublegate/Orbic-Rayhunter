#!/usr/bin/env python3
"""Reversibly disable the RC400L's on-demand OTA/FOTA updater (Sprint 1.4, T-OR-018).

This is the first tool that WRITES to the device, so it is deliberately narrow and
reversible. It renames a FIXED set of updater binaries to `<path>.orx-disabled`,
so a carrier-pushed OMA-DM session or a stray UI trigger cannot exec the updater.
It changes nothing else; auto-FOTA is already off in `/etc/xml/fota/fota_cfg.xml`
(see re/notes/ota-mechanism.md).

Safety model:
- The targets are a hardcoded allowlist under /usr/bin; no path comes from the
  caller, so there is no arbitrary-write surface.
- `--status` (the default) only READS. A write needs `--apply` AND
  `--backup-manifest <MANIFEST.txt>` from a verified backup whose rootfs (`/`,
  where /usr/bin lives) is `ok`/`ok-live` -- the pre-write gate.
- `--apply` records an undo manifest (each path, its `.orx-disabled` name and the
  device SHA-256 read before the rename) under the backup dir, prints an audit
  line, and verifies each rename. `--undo <undo.json>` reverses it exactly.

Recovery if anything goes wrong: `--undo`, or restore the binaries from the
Sprint 1.3 backup's `root.tar`. No bootloader/modem/partition write is involved.

Prerequisite: the root shell must be open on TCP 24 (BACKUP-AND-RECOVERY.md step 1).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import secrets
import socket
import stat
import sys
import time
import unicodedata
from datetime import UTC, datetime
from pathlib import Path

SUFFIX = ".orx-disabled"
# The on-demand OTA/FOTA updater binaries (RE: re/notes/ota-mechanism.md).
TARGETS = ("/usr/bin/oma_dm", "/usr/bin/dmclient", "/usr/bin/mdm-daemon")
_SAFE_TARGET = re.compile(r"^/usr/bin/[A-Za-z0-9_-]+$")


def _connect(ip: str, port: int, timeout: float) -> socket.socket:
    s = socket.create_connection((ip, port), timeout=10)
    s.settimeout(timeout)
    return s


def run(
    sock_factory, ip: str, port: int, command: str, timeout: float = 20.0
) -> tuple[str, int]:
    """Send one command over the root shell, return (stdout+stderr, exit_status).
    Framed by a random marker followed by the status, read until the status
    terminator; a lost status reads as -1."""
    marker = secrets.token_hex(12)
    done = re.compile(re.escape(marker).encode() + rb" (-?\d+)\.")
    conn = sock_factory(ip, port, timeout)
    buf = b""
    try:
        conn.sendall(f"{{ {command} ; }} 2>&1; printf '{marker} %s.' \"$?\"\n".encode())
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            try:
                chunk = conn.recv(4096)
            except TimeoutError:
                break
            if not chunk:
                break
            buf += chunk
            if done.search(buf):
                break
    finally:
        conn.close()
    m = done.search(buf)
    status = int(m.group(1)) if m else -1
    out = (
        buf[: m.start()].decode("utf-8", "replace").rstrip("\n")
        if m
        else buf.decode("utf-8", "replace")
    )
    return out, status


def _device_sha(sock_factory, ip, port, path: str) -> str | None:
    out, st = run(sock_factory, ip, port, f"sha256sum {path}")
    if st != 0:
        return None
    return out.split()[0] if out.split() else None


def _exists(sock_factory, ip, port, path: str) -> bool:
    _out, st = run(sock_factory, ip, port, f"test -e {path}")
    return st == 0


def status(sock_factory, ip: str, port: int) -> list[dict]:
    rows = []
    for t in TARGETS:
        present = _exists(sock_factory, ip, port, t)
        disabled = _exists(sock_factory, ip, port, t + SUFFIX)
        state = (
            "disabled"
            if (disabled and not present)
            else "active"
            if present
            else "absent"
        )
        rows.append(
            {"path": t, "present": present, "disabled": disabled, "state": state}
        )
        print(f"  {state:9} {t}{'  (' + t + SUFFIX + ' present)' if disabled else ''}")
    return rows


def _open_regular(path: Path, what: str):
    """Open `path` for reading only if it is a regular file, never following a
    symlink, and check the type on the opened descriptor so nothing can swap
    the file between the check and the read. Any failure is a clean refusal
    (the backup directory is untrusted)."""
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    except OSError as e:
        raise SystemExit(
            f"{what} not found or not a regular file: {path} ({e.strerror})"
        ) from None
    # The guard covers only what runs before `os.fdopen`: once that owns the
    # descriptor it closes it, and closing it here as well could close a
    # descriptor number something else has reused since.
    try:
        regular = stat.S_ISREG(os.fstat(fd).st_mode)
    except BaseException:
        os.close(fd)
        raise
    if not regular:
        os.close(fd)
        raise SystemExit(f"{what} not found or not a regular file: {path}")
    return os.fdopen(fd, "rb")


def _archive_name(mountpoint: str) -> str:
    """The backup's archive name for a mountpoint, as `orx` names it."""
    return "root" if mountpoint == "/" else mountpoint.strip("/").replace("/", "-")


def _entry_target(
    manifest: Path, mountpoint: str, toks: dict[str, str]
) -> tuple[Path, str, str]:
    """The entry's archive path, recorded size and SHA-256, or a refusal if
    either is missing or malformed (an entry without them cannot be verified,
    so it is not a backup) or the archive name is unsafe. Reads no archive."""
    label = _label(mountpoint)
    size_s, want = toks.get("size"), toks.get("sha256", "")
    if (
        size_s is None
        or not re.fullmatch(r"[0-9]+", size_s)
        or not re.fullmatch(r"[0-9a-fA-F]{64}", want)
    ):
        raise SystemExit(
            f"{manifest}: {label} has no size/sha256 to verify; refusing to write"
        )
    name = _archive_name(mountpoint)
    if not re.fullmatch(r"[A-Za-z0-9._-]+", name) or name in (".", ".."):
        raise SystemExit(
            f"{manifest}: unsafe archive name for {label}; refusing to write"
        )
    return manifest.parent / f"{name}.tar", size_s, want


def _verify_archive(tar: Path, size_s: str, want: str) -> None:
    """Raise unless `tar` is a regular file of at least 1 KiB that matches the
    recorded size and SHA-256."""
    with _open_regular(tar, "archive") as fh:
        size = os.fstat(fh.fileno()).st_size
        if size < 1024:
            raise SystemExit(f"{tar} is only {size} bytes; not a valid archive")
        if size_s != str(size):
            raise SystemExit(
                f"{tar} size {size} != manifest {size_s}; refusing to write"
            )
        h, read = hashlib.sha256(), 0
        try:
            for chunk in iter(lambda: fh.read(1 << 20), b""):
                h.update(chunk)
                read += len(chunk)
        except OSError as e:
            raise SystemExit(
                f"{tar}: read failed ({e.strerror}); refusing to write"
            ) from None
    if read != size:
        raise SystemExit(f"{tar} changed size while hashing; refusing to write")
    if h.hexdigest() != want.lower():
        raise SystemExit(
            f"{tar} SHA-256 does not match the manifest; refusing to write"
        )


_MAX_MANIFEST = 1 << 20  # 1 MiB, as in `verify.rs`; a real one is a few lines


def _label(mountpoint: str) -> str:
    return "rootfs '/'" if mountpoint == "/" else repr(mountpoint[:40])


def _read_manifest(manifest: Path) -> str:
    """The manifest's text, refusing a symlink, a non-regular file or one over
    `_MAX_MANIFEST` (the backup directory is untrusted), as `verify.rs` does."""
    with _open_regular(manifest, "backup manifest (run a backup first)") as fh:
        try:
            data = fh.read(_MAX_MANIFEST + 1)
        except OSError as e:
            raise SystemExit(f"{manifest}: read failed ({e.strerror})") from None
    if len(data) > _MAX_MANIFEST:
        raise SystemExit(f"{manifest} is over {_MAX_MANIFEST} bytes; refusing to write")
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError:
        raise SystemExit(f"{manifest} is not UTF-8; refusing to write") from None


def _tokens(manifest: Path, f: list[str]) -> dict[str, str]:
    """The key=value tokens between the mountpoint/fs type and the state. Like
    `verify.rs` this fails closed: a token that is not key=value, an empty key,
    or a repeated key is an error, never silently dropped or last-wins."""
    toks: dict[str, str] = {}
    for t in f[2:-1]:
        k, eq, v = t.partition("=")
        if not eq or not k:
            raise SystemExit(
                f"{manifest}: {_label(f[0])} token {t[:40]!r} is not key=value; "
                "refusing to write"
            )
        if k in toks:
            raise SystemExit(
                f"{manifest}: {_label(f[0])} repeats key {k[:40]!r}; refusing to write"
            )
        toks[k] = v
    return toks


def _is_invisible_format(c: str) -> bool:
    """Mirror of `orx`'s `check::is_invisible_format`: BiDi controls and
    isolates, zero-width and invisible operators, the soft hyphen, the BOM and
    the line/paragraph separators U+2028/U+2029."""
    o = ord(c)
    return (
        o in (0x00AD, 0x061C, 0x180E, 0x2028, 0x2029, 0xFEFF)
        or 0x200B <= o <= 0x200F
        or 0x202A <= o <= 0x202E
        or 0x2060 <= o <= 0x2069
    )


def _backup_gate(manifest: Path) -> None:
    """Refuse to write unless a VERIFIED FULL backup exists: the manifest has one
    rootfs (/) entry, every entry is `ok`/`ok-live`, and every archive beside it
    exists and matches the size and SHA-256 the manifest records (a manifest can
    be stale, hand edited, or point at a deleted/truncated archive). The same
    policy as `orx`'s `verify::gate` (PR #89 review: the rootfs alone is not a
    full backup). Tokens are parsed by key, so both the Python
    (`size= entries= sha256=`) and Rust (`size= sha256=`) layouts are accepted."""
    rows = []
    # Lines end at "\n" or "\r\n" only, as Rust's `str::lines` in `verify.rs`
    # splits them; `splitlines` would also split on form feeds, U+2028 and
    # other separators the Rust side does not. A "\r" not followed by "\n"
    # (at the end of the file, say) stays in the line. Control and
    # invisible-format characters (BiDi controls, zero-width characters,
    # U+2028/U+2029) are refused anywhere on a line, comments included, as
    # `verify.rs` refuses them: otherwise a separator could hide a row
    # behind a "#".
    lines = _read_manifest(manifest).split("\n")
    for i, ln in enumerate(lines):
        if i < len(lines) - 1:
            ln = ln.removesuffix("\r")
        if any(
            c != "\t" and (unicodedata.category(c) == "Cc" or _is_invisible_format(c))
            for c in ln
        ):
            raise SystemExit(
                f"{manifest}: line {i + 1} contains a control or invisible "
                "character; refusing to write"
            )
        t = ln.strip()
        if not t or t.startswith("#"):
            continue
        f = ln.split()
        if len(f) < 3:
            raise SystemExit(
                f"{manifest}: malformed line {ln[:80]!r}; refusing to write"
            )
        rows.append(f)
    roots = [f for f in rows if f[0] == "/"]
    if not roots:
        raise SystemExit(f"{manifest} has no rootfs '/' entry; refusing to write")
    if len(roots) > 1:
        raise SystemExit(
            f"{manifest} has several rootfs '/' entries; refusing to write"
        )
    names = [_archive_name(f[0]) for f in rows]
    if len(set(names)) != len(names):
        raise SystemExit(
            f"{manifest}: two entries share an archive name; refusing to write"
        )
    # States first: a backup recorded as failed is refused without hashing.
    for f in rows:
        if f[-1] not in ("ok", "ok-live"):
            raise SystemExit(
                f"{manifest}: {_label(f[0])} state is {f[-1][:40]!r}, not ok/ok-live; "
                "refusing to write"
            )
    # Then every entry's metadata, so a malformed later row is refused before
    # any archive is hashed; only then the archives themselves.
    targets = [_entry_target(manifest, f[0], _tokens(manifest, f)) for f in rows]
    for tar, size_s, want in targets:
        _verify_archive(tar, size_s, want)


def apply_block(sock_factory, ip: str, port: int, out_dir: Path) -> int:
    undo: list[dict] = []
    ts = datetime.now(UTC).strftime("%Y%m%dT%H%M%SZ")
    out_dir.mkdir(parents=True, exist_ok=True)
    manifest = out_dir / f"ota-block-{ts}.json"

    def _persist_undo() -> None:
        # Always record what WAS disabled -- even on a partial failure -- so the
        # device is never mutated without an undo manifest for --undo.
        if not undo:
            return
        rec = {"action": "ota-block", "ts": ts, "targets": undo}
        manifest.write_text(json.dumps(rec, indent=2) + "\n", encoding="utf-8")
        print(
            f"\nAUDIT ota-block {ts}: disabled {len(undo)} updater binary(ies); undo manifest {manifest}"
        )

    try:
        for t in TARGETS:
            assert _SAFE_TARGET.match(t)  # fixed list; defense in depth
            if not _exists(sock_factory, ip, port, t):
                print(f"  skip   {t} (already absent or disabled)")
                continue
            # Never overwrite an existing saved binary: if <t>.orx-disabled is
            # already present, a prior block's original would be clobbered.
            if _exists(sock_factory, ip, port, t + SUFFIX):
                print(
                    f"  FAIL   {t}: {t}{SUFFIX} already exists; refusing to overwrite the saved binary"
                )
                return 1
            sha = _device_sha(sock_factory, ip, port, t)
            out, st = run(sock_factory, ip, port, f"mv {t} {t}{SUFFIX}")
            if (
                st != 0
                or _exists(sock_factory, ip, port, t)
                or not _exists(sock_factory, ip, port, t + SUFFIX)
            ):
                print(f"  FAIL   {t}: rename did not take (status {st}): {out}")
                return 1
            undo.append({"path": t, "disabled": t + SUFFIX, "sha256": sha})
            print(f"  disabled  {t} -> {t}{SUFFIX}  sha256={(sha or '?')[:16]}")
        return 0
    finally:
        _persist_undo()


def undo_block(sock_factory, ip: str, port: int, manifest: Path) -> int:
    rec = json.loads(manifest.read_text(encoding="utf-8"))
    for e in rec.get("targets", []):
        path, disabled = e["path"], e["disabled"]
        if not (_SAFE_TARGET.match(path) and disabled == path + SUFFIX):
            print(f"  FAIL   refusing unexpected undo entry: {e}")
            return 1
        if not _exists(sock_factory, ip, port, disabled):
            print(f"  skip   {disabled} (not present)")
            continue
        # Refuse to clobber a binary that is unexpectedly present at the original
        # path -- restoring over it would destroy whatever is there.
        if _exists(sock_factory, ip, port, path):
            print(f"  FAIL   {path}: already present; refusing to overwrite on restore")
            return 1
        _out, st = run(sock_factory, ip, port, f"mv {disabled} {path}")
        if st != 0 or not _exists(sock_factory, ip, port, path):
            print(f"  FAIL   {path}: restore did not take (status {st})")
            return 1
        want = e.get("sha256")
        if want:
            got = _device_sha(sock_factory, ip, port, path)
            if got != want:
                print(
                    f"  WARN   {path}: restored SHA-256 {(got or '?')[:16]} != recorded {want[:16]}"
                )
        print(f"  restored  {disabled} -> {path}")
    print(f"\nAUDIT ota-unblock: restored from {manifest}")
    return 0


def selftest() -> int:
    bad = 0
    # target allowlist
    for t in TARGETS:
        if not _SAFE_TARGET.match(t):
            print(f"  FAIL target not safe: {t}")
            bad += 1
    for bad_t in [
        "/usr/bin/../../etc/x",
        "/etc/passwd",
        "/usr/bin/a b",
        "/usr/bin/a;rm",
    ]:
        if _SAFE_TARGET.match(bad_t):
            print(f"  FAIL unsafe target accepted: {bad_t}")
            bad += 1
    # backup gate: verifies every archive, not just the manifest text.
    import tempfile

    payload = b"x" * 4096  # >= the 1 KiB floor
    good_sha = hashlib.sha256(payload).hexdigest()

    def _gate_raises(m: Path) -> bool:
        try:
            _backup_gate(m)
            return False
        except SystemExit:
            return True

    def _refused_for_a_character(m: Path) -> bool:
        """Refused by the control/invisible-character check itself, not by a
        later check that a bad character happened to trip."""
        try:
            _backup_gate(m)
            return False
        except SystemExit as e:
            return "control or invisible" in str(e)

    with tempfile.TemporaryDirectory() as d:
        dp = Path(d)
        m = dp / "MANIFEST.txt"
        # (1) no rootfs line -> raise, on the missing rootfs itself: the only
        # row is otherwise well formed (its archive is never looked at); (4)
        # and (5) are the cases where rows and archives are verified.
        m.write_text(
            f"# h\n/data ubifs size=4096 sha256={good_sha} ok-live\n", encoding="utf-8"
        )
        try:
            _backup_gate(m)
            print("  FAIL gate passed without a rootfs line")
            bad += 1
        except SystemExit as e:
            if "no rootfs" not in str(e):
                print(f"  FAIL refused for another reason than the rootfs: {e}")
                bad += 1
        # (2) rootfs ok but no root.tar beside it -> raise
        m.write_text(f"# h\n/ ubifs size=4096 sha256={good_sha} ok\n", encoding="utf-8")
        if not _gate_raises(m):
            print("  FAIL gate passed with no root.tar")
            bad += 1
        # (3) root.tar present but hash mismatch -> raise
        (dp / "root.tar").write_bytes(b"y" * 4096)
        if not _gate_raises(m):
            print("  FAIL gate passed with a mismatched root.tar")
            bad += 1
        # (4) root.tar present and size+hash match -> pass (both ok and ok-live)
        (dp / "root.tar").write_bytes(payload)
        if _gate_raises(m):
            print("  FAIL gate rejected a verified rootfs backup")
            bad += 1
        # (5) every archive is required, not just the rootfs (PR #89 review)
        full = (
            f"# h\n/ ubifs size=4096 sha256={good_sha} ok\n"
            f"/data ubifs size=4096 sha256={good_sha} ok\n"
        )
        m.write_text(full, encoding="utf-8")
        if not _gate_raises(m):
            print("  FAIL gate passed with no data.tar")
            bad += 1
        (dp / "data.tar").write_bytes(b"z" * 4096)
        if not _gate_raises(m):
            print("  FAIL gate passed with a mismatched data.tar")
            bad += 1
        (dp / "data.tar").write_bytes(payload)
        if _gate_raises(m):
            print("  FAIL gate rejected a verified full backup")
            bad += 1
        m.write_text(
            f"# h\n/ ubifs size=4096 sha256={good_sha} ok\n"
            f"/data ubifs size=4096 sha256={good_sha} failed\n",
            encoding="utf-8",
        )
        if not _gate_raises(m):
            print("  FAIL gate passed with /data recorded as failed")
            bad += 1
        m.write_text(
            f"# h\n/ ubifs size=4096 sha256={good_sha} ok\n/data ubifs size=4096 ok\n",
            encoding="utf-8",
        )
        if not _gate_raises(m):
            print("  FAIL gate passed a /data entry with no sha256")
            bad += 1
        m.write_text(
            f"# h\n/ rootfs size=4096 entries=3 sha256={good_sha} ok-live\n",
            encoding="utf-8",
        )
        if _gate_raises(m):
            print("  FAIL gate rejected a verified ok-live rootfs backup")
            bad += 1
        # (6) parsed as strictly as verify.rs: repeated keys, a stray token, a
        # symlinked or oversized manifest are all refused (agy, PR #89).
        for line, why in [
            (f"/ ubifs size=1 size=4096 sha256={good_sha} ok", "a repeated size="),
            (
                f"/ ubifs size=4096 sha256={'0' * 64} sha256={good_sha} ok",
                "a repeated sha256=",
            ),
            (f"/ ubifs size=4096 stray sha256={good_sha} ok", "a token without ="),
            (f"/ ubifs size=+4096 sha256={good_sha} ok", "a signed size"),
        ]:
            m.write_text(f"# h\n{line}\n", encoding="utf-8")
            if not _gate_raises(m):
                print(f"  FAIL gate passed a manifest with {why}")
                bad += 1
        real = dp / "real.txt"
        real.write_text(f"/ ubifs size=4096 sha256={good_sha} ok\n", encoding="utf-8")
        m.unlink()
        m.symlink_to(real)
        if not _gate_raises(m):
            print("  FAIL gate followed a symlinked manifest")
            bad += 1
        m.unlink()
        m.write_text("#" * (_MAX_MANIFEST + 1), encoding="utf-8")
        if not _gate_raises(m):
            print("  FAIL gate read an oversized manifest")
            bad += 1
        # (7) the archive itself must be a regular file: a symlink to a good
        # archive and a FIFO (which must not hang the gate) are both refused.
        m.write_text(f"# h\n/ ubifs size=4096 sha256={good_sha} ok\n", encoding="utf-8")
        tar, moved = dp / "root.tar", dp / "moved.tar"
        tar.rename(moved)
        tar.symlink_to(moved)
        if not _gate_raises(m):
            print("  FAIL gate followed a symlinked archive")
            bad += 1
        tar.unlink()
        os.mkfifo(tar)
        if not _gate_raises(m):
            print("  FAIL gate passed a FIFO as the archive")
            bad += 1
        tar.unlink()
        moved.rename(tar)
        if _gate_raises(m):
            print("  FAIL gate rejected the restored good archive")
            bad += 1
        # (8) a malformed later row is refused before any archive is hashed.
        hashed: list[Path] = []
        real_verify = globals()["_verify_archive"]
        globals()["_verify_archive"] = lambda tar, *_: hashed.append(tar)
        try:
            m.write_text(
                f"# h\n/ ubifs size=4096 sha256={good_sha} ok\n/data ubifs size=1 ok\n",
                encoding="utf-8",
            )
            if not _gate_raises(m) or hashed:
                print("  FAIL gate hashed an archive before checking every row")
                bad += 1
        finally:
            globals()["_verify_archive"] = real_verify
        # (9) lines split on "\n" or "\r\n" only, as in `verify.rs`; control
        # and invisible-format characters (U+2028/U+2029 included) are
        # refused anywhere on a line, comments too. Written as bytes, so no
        # newline translation can change what is tested.
        row = f"/ ubifs size=4096 sha256={good_sha} ok"
        for text, why in [
            (
                f"# h\n/ ubifs size=4096\rsha256={good_sha} ok\n",
                "accepted a mid-line CR",
            ),
            (f"# h\r\r\n{row}\n", "accepted CR CR LF (only one CR ends a line)"),
            (f"# h\u202e\n{row}\n", "accepted U+202E in a comment"),
            (f"# h\n{row}\u200b\n", "accepted U+200B"),
            (f"# h\u0085{row}\n", "accepted U+0085 (NEL is not a line end)"),
            (f"# h\u0085\n{row}\n", "accepted U+0085 in a comment"),
            (
                f"# h\u2028/ ubifs size=4096 sha256={good_sha} ok\n",
                "read a row hidden in a comment after U+2028",
            ),
            (
                f"# h\n/ ubifs size=4096 sha256={good_sha} ok\x0b\n",
                "accepted a control character",
            ),
            (
                f"# h\n/ ubifs size=4096 sha256={good_sha} ok\r",
                "accepted a bare carriage return at the end of the file",
            ),
            # A failed row hidden behind "#" and an invisible separator, next
            # to a valid rootfs row: refused, as `orx verify` refuses it.
            (
                (
                    f"/ ubifs size=4096 sha256={good_sha} ok\n"
                    f"# h\u2028/data ubifs size=4096 sha256={good_sha} failed\n"
                ),
                "hid a failed row behind U+2028",
            ),
            (
                (
                    f"/ ubifs size=4096 sha256={good_sha} ok\n"
                    f"# h\u2029/data ubifs size=4096 sha256={good_sha} failed\n"
                ),
                "hid a failed row behind U+2029",
            ),
        ]:
            m.write_bytes(text.encode("utf-8"))
            if not _refused_for_a_character(m):
                print(f"  FAIL gate {why}")
                bad += 1
        # One character from each entry and range `_is_invisible_format`
        # lists, in a comment next to a valid row: every one refused by the
        # character check.
        probes = (
            "\u00ad\u061c\u180e\u2028\u2029\ufeff\u200b\u200f\u202a\u202e\u2060\u2069"
        )
        for c in probes:
            m.write_bytes(f"# h{c}\n{row}\n".encode())
            if not _refused_for_a_character(m):
                print(f"  FAIL gate accepted U+{ord(c):04X}")
                bad += 1
        # The refusal names the line.
        m.write_bytes(f"# h\n{row}\n# x\u200by\n".encode())
        try:
            _backup_gate(m)
            print("  FAIL gate accepted U+200B on line 3")
            bad += 1
        except SystemExit as e:
            if "line 3 " not in str(e) or "control or invisible" not in str(e):
                print(f"  FAIL refusal does not name line 3: {e}")
                bad += 1
        for text, why in [
            (f"# h\r\n{row}\r\n", "rejected CRLF line ends"),
            (f"# h\n/\tubifs\tsize=4096\tsha256={good_sha}\tok\n", "rejected tabs"),
            (f"   # indented comment\n\t#x\n{row}\n", "rejected an indented comment"),
        ]:
            m.write_bytes(text.encode("utf-8"))
            if _gate_raises(m):
                print(f"  FAIL gate {why}")
                bad += 1

    # run() must reassemble the marker + status even when TCP splits them: a fake
    # socket captures the random marker run() sends, then delivers output and the
    # `<marker> <status>.` terminator across separate reads.
    class _Fake:
        def __init__(self) -> None:
            self.parts: list[bytes] = []

        def settimeout(self, _t):
            pass

        def sendall(self, b: bytes):
            mk = re.search(rb"printf '([0-9a-f]+) %s", b)
            if mk:
                self.parts = [b"hello\n", mk.group(1) + b" 0", b"."]

        def recv(self, _n):
            return self.parts.pop(0) if self.parts else b""

        def close(self):
            pass

    fake = _Fake()
    out, st = run(lambda _ip, _port, _timeout: fake, "x", 0, "echo hello")
    if (out, st) != ("hello", 0):
        print(f"  FAIL run() framing: {out!r} {st}")
        bad += 1
    print("ota-block logic ok" if not bad else f"{bad} failures")
    return 1 if bad else 0


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser(
        description="Reversibly disable the RC400L OTA/FOTA updater (first device write)."
    )
    ap.add_argument("--selftest", action="store_true")
    ap.add_argument(
        "--apply",
        action="store_true",
        help="perform the rename (requires --backup-manifest)",
    )
    ap.add_argument(
        "--undo", type=Path, metavar="UNDO.json", help="reverse a previous --apply"
    )
    ap.add_argument(
        "--backup-manifest",
        type=Path,
        help="a verified backup MANIFEST.txt (rootfs ok/ok-live)",
    )
    ap.add_argument(
        "--out-dir",
        type=Path,
        help="where to write the undo manifest (default: alongside --backup-manifest)",
    )
    ap.add_argument("--ip", default="192.168.1.1")
    ap.add_argument("--port", type=int, default=24)
    args = ap.parse_args(argv)

    if args.selftest:
        return selftest()
    if args.undo:
        return undo_block(_connect, args.ip, args.port, args.undo)
    if not args.apply:
        print("OTA/FOTA updater status (read-only; pass --apply to disable):")
        status(_connect, args.ip, args.port)
        return 0
    if not args.backup_manifest:
        ap.error("--apply requires --backup-manifest from a verified backup")
    _backup_gate(args.backup_manifest)
    out_dir = args.out_dir or args.backup_manifest.parent
    return apply_block(_connect, args.ip, args.port, out_dir)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
