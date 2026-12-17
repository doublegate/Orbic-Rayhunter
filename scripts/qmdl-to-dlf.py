#!/usr/bin/env python3
"""Convert a Rayhunter QMDL recording to a DLF file for QCSuper (T-OR-146).

A QMDL is a sequence of HDLC-framed DIAG responses. QCSuper's offline input
(`qcsuper --dlf-read`) takes DLF: each DIAG_LOG_F record's inner log (its own
length, log code, timestamp and payload) without the HDLC framing and without
the response's command byte, pending count and outer length. This keeps every
log record whose CRC checks and drops everything else (non-log responses,
damaged frames), and reports the counts.

Usage: python3 -I scripts/qmdl-to-dlf.py <in.qmdl> <out.dlf>
       python3 -I scripts/qmdl-to-dlf.py --selftest

The output holds what the recording holds (identifiers included): keep it in
gitignored storage, owner-only.

Standard library only; run with -I so nothing is imported from the working
directory.
"""

import os
import struct
import sys

LOG_F = 0x10
LOG_HEADER = 12  # length u16, log code u16, timestamp u64


def crc16_x25(data: bytes) -> int:
    crc = 0xFFFF
    for b in data:
        crc ^= b
        for _ in range(8):
            crc = (crc >> 1) ^ 0x8408 if crc & 1 else crc >> 1
    return crc ^ 0xFFFF


def frames(raw: bytes):
    """Yield (body, damaged) per HDLC frame: the unescaped body (CRC still
    attached), and whether it ended inside an escape (0x7D right before the
    flag), which no valid frame does."""
    body = bytearray()
    escape = False
    for b in raw:
        if b == 0x7E:
            if body or escape:
                yield bytes(body), escape
            body.clear()
            escape = False
        elif escape:
            body.append(b ^ 0x20)
            escape = False
        elif b == 0x7D:
            escape = True
        else:
            body.append(b)
    # A trailing frame without its 0x7E terminator was cut off: reported as
    # damaged, so it is counted as skipped.
    if body or escape:
        yield bytes(body), True


def convert(raw: bytes):
    """Return (dlf bytes, logs kept, frames skipped)."""
    out = bytearray()
    kept = skipped = 0
    for frame, damaged in frames(raw):
        if damaged or len(frame) < 3:
            skipped += 1
            continue
        data, crc = frame[:-2], struct.unpack("<H", frame[-2:])[0]
        if crc16_x25(data) != crc or len(data) < 4 + LOG_HEADER or data[0] != LOG_F:
            skipped += 1
            continue
        outer = struct.unpack("<H", data[2:4])[0]
        log = data[4:]
        inner = struct.unpack("<H", log[:2])[0]
        if inner < LOG_HEADER or inner > len(log) or outer != inner:
            skipped += 1
            continue
        out += log[:inner]
        kept += 1
    return bytes(out), kept, skipped


def frame(data: bytes) -> bytes:
    """HDLC-frame `data` (for the self-test)."""
    body = data + struct.pack("<H", crc16_x25(data))
    escaped = bytearray()
    for b in body:
        if b in (0x7E, 0x7D):
            escaped += bytes((0x7D, b ^ 0x20))
        else:
            escaped.append(b)
    return bytes(escaped) + b"\x7e"


def selftest() -> None:
    # CRC-16/X-25 check value.
    assert crc16_x25(b"123456789") == 0x906E
    payload = bytes((0x7E, 0x7D, 0x01))  # bytes that need escaping
    log = struct.pack("<HHQ", LOG_HEADER + len(payload), 0xB0C0, 1) + payload
    good = frame(bytes((LOG_F, 0)) + struct.pack("<H", len(log)) + log)
    not_a_log = frame(bytes((0x7B, 0, 0, 0)) + bytes(LOG_HEADER))
    damaged = bytearray(good)
    damaged[6] ^= 0xFF
    cut = good[:-1]
    # A valid frame with a dangling escape before its flag is still damaged.
    dangling = good[:-1] + b"\x7d\x7e"
    dlf, kept, skipped = convert(
        good + not_a_log + bytes(damaged) + dangling + good + cut
    )
    assert (kept, skipped) == (2, 4), (kept, skipped)
    assert dlf == log + log
    print("selftest: ok")


def main(argv) -> int:
    if argv == ["--selftest"]:
        selftest()
        return 0
    if len(argv) != 2:
        print("usage: qmdl-to-dlf.py <in.qmdl> <out.dlf> | --selftest", file=sys.stderr)
        return 2
    src, dst = argv
    with open(src, "rb") as f:
        raw = f.read()
    dlf, kept, skipped = convert(raw)
    if not kept:
        # Nothing to write: no empty output for the caller to remove first.
        print(
            f"{src}: no log records ({skipped} frame(s) skipped); nothing written",
            file=sys.stderr,
        )
        return 1
    # New file only, owner-only: never overwrite an existing path. A failed write
    # (disk full, file-size limit) leaves no partial file behind.
    fd = os.open(dst, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    try:
        with os.fdopen(fd, "wb") as f:
            f.write(dlf)
    except BaseException:
        os.unlink(dst)
        raise
    print(
        f"{src}: {kept} log record(s) written, {skipped} other or damaged frame(s) skipped"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
