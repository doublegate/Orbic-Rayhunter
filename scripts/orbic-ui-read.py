#!/usr/bin/env python3
"""Read-only client for the RC400L stock web UI (GoAhead, ORB400L_V1.2.0_BVZRT).

Logs in exactly as upstream's installer does (`installer/src/orbic_auth.rs`,
`orbic_network.rs`: GetLoginInfo -> login with the encoded password), calls only
the allowlisted read endpoints below, then logs out. It never runs the UI's
JavaScript, and it refuses `/action/FotaGetVersionInfo`: the stock UI calls that
on every page load, which asks the device to check for an OTA update
(docs/DEVICE-PROFILE.md).

Usage:
    scripts/orbic-ui-read.py --selftest
    scripts/orbic-ui-read.py [--ip 192.168.1.1] [--password-file PATH] \
        [--out-dir DIR] ENDPOINT [ENDPOINT ...]

The admin password is read from --password-file (default: $ORBIC_PASSWORD_FILE,
else ~/.claude-secrets/orbic-admin.txt; a regular file owned by you with
mode 600), never from argv, and is never printed. Raw JSON responses are written
only with --out-dir, as <endpoint>.json with mode 600; keep that under the
gitignored backups/. Standard output shows every field name, but the value of any
identifier, secret or location field (IMEI, ICCID, MDN, MEID, IMSI, MAC, serial,
password, key, token, MCC/MNC/PLMN, cell IDs, latitude/longitude/GPS) is replaced
by its length, so it can be pasted into a document.

Exit status: 0 when every endpoint answered HTTP 200 with retcode 0 (or no
retcode); 1 otherwise -- a failed endpoint is reported and its body is NOT
written to --out-dir, so an error cannot overwrite an earlier good capture.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import http.client
import json
import os
import re
import stat
import sys
import time
from pathlib import Path

# Read endpoints this tool may call. Each is a query the stock UI itself issues;
# none of them changes device state. Nothing outside this set is ever requested.
READ_ENDPOINTS = {
    "GetDeviceInfo": "/action/GetDeviceInfo",
    "GetRemoteAccessCfg": "/action/GetRemoteAccessCfg",
    "GetSimInfo": "/action/GetSimInfo",
    "GetLanCfgInfo": "/action/GetLanCfgInfo",
    "GetWanStatusInfo": "/action/GetWanStatusInfo",
    "GetBatteryInfo": "/action/GetBatteryInfo",
    "GetSimlockStatus": "/action/GetSimlockStatus",
}
# Named explicitly so that a future edit cannot add it by accident.
# Endpoints that look like reads (Get*) but drive the OTA/FOTA flow on this unit
# (served by goahead's /goform/Fota* handlers, per RE in re/notes/). Refused with a
# clear reason so they are never mistaken for a safe read; the write-shaped ones
# (FotaDownload, FotaUpgrade, FotaCheckNewVersion) are already refused by the
# allowlist. See docs/DEVICE-PROFILE.md "OTA/FOTA mechanism".
_OTA = "drives the device's OTA/FOTA update flow"
REFUSED = {
    "FotaGetVersionInfo": "asks the device to check for an OTA update",
    "FotaGetCheckVersionInfo": _OTA,
    "FotaGetDownloadStatus": _OTA,
    "FotaGetUpgradeStatus": _OTA,
}

# Credential-class tokens matched as a SUBSTRING anywhere in the key -- a key with
# no camelCase/underscore boundary (`wifikey`, `WPAKEY`, `wlanssid`, `simpin`) must
# still be caught, and over-redaction (e.g. "monkey") beats leaking a secret.
SENSITIVE = re.compile(
    r"imei|iccid|mdn|meid|imsi|msisdn|bssid|serial|esn|passw|pwd|secret|token|"
    r"apn|gateway|key|ssid|psk|phone|mac|addr|pin|puk|dns|ipv4|ipv6|"
    r"plmn|mccmnc|gps|latitude|longitude",
    re.IGNORECASE,
)
# Short tokens use whole-WORD matching after splitting the key on snake_case,
# camelCase, an uppercase-ACRONYM boundary (`DNSServer` -> DNS/Server) and digit
# boundaries -- so `wanIp`/`servingLac`/`cellPci` match but `description`,
# `capacity` and `stack` do not. Includes the genuinely ambiguous ones (`ip`,
# `sn`) and the location-bearing cellular IDs, which must match on camelCase keys
# (`\blac\b` as a substring would miss `cellLac`). `ipv4`/`ipv6` stay substring
# above because the digit split would break them.
# `mcc`/`mnc` (with the cell IDs they locate a subscriber's network and area) and
# the short location words `lat`/`lon`/`lng` are whole words for the same reason.
_SENSITIVE_WORDS = {
    "ip",
    "sn",
    "cell",
    "cellid",
    "lac",
    "tac",
    "pci",
    "enb",
    "earfcn",
    "mcc",
    "mnc",
    "lat",
    "lon",
    "lng",
}
_KEY_SPLIT = re.compile(
    r"[_\-\s]+|(?<=[a-z])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z])"
    r"|(?<=[A-Za-z])(?=\d)|(?<=\d)(?=[A-Za-z])"
)


def _key_is_sensitive(key: str) -> bool:
    if SENSITIVE.search(key):
        return True
    return any(p.lower() in _SENSITIVE_WORDS for p in _KEY_SPLIT.split(key) if p)


PASSWORD_FILE_ENV = "ORBIC_PASSWORD_FILE"
# A password file larger than this is refused rather than silently truncated.
PASSWORD_FILE_MAX = 4096
# The project's established operator location (docs/INSTALL.md,
# docs/BACKUP-AND-RECOVERY.md), overridable per user with $ORBIC_PASSWORD_FILE or
# per run with --password-file.
DEFAULT_PASSWORD_FILE = Path(
    os.environ.get(PASSWORD_FILE_ENV)
    or Path.home() / ".claude-secrets" / "orbic-admin.txt"
)
# A device response is a few KiB of JSON; anything far larger is refused rather
# than buffered.
MAX_RESPONSE_BYTES = 1 << 20


def swap_chars(text: str, pos1: int, pos2: int) -> str:
    chars = list(text)
    if pos1 < len(chars) and pos2 < len(chars):
        chars[pos1], chars[pos2] = chars[pos2], chars[pos1]
    return "".join(chars)


def apply_secret_swapping(text: str, secret_num: int) -> str:
    for i in range(4):
        byte = (secret_num >> (i * 8)) & 0xFF
        text = swap_chars(text, byte % len(text), i % len(text))
    return text


def encode_password(
    password: str, secret: str, timestamp: str, timestamp_start: int, now: int
) -> str:
    """Port of upstream `encode_password` (installer/src/orbic_auth.rs, v0.13.0).

    `now - timestamp_start` is the time elapsed since GetLoginInfo; upstream reads
    the clock for `now`, and the u32 addition wraps as it does in a release build.
    """
    spliced = "a7" + hashlib.md5(password.encode("utf-8")).hexdigest()
    secret_num = int(secret, 16)
    spliced = apply_secret_swapping(spliced, secret_num)
    time_delta = (int(timestamp, 16) + (now - timestamp_start)) & 0xFFFFFFFF
    message = f"6137x{time_delta:x}:{spliced}"
    result = base64.b64encode(message.encode("utf-8")).decode("ascii")
    return apply_secret_swapping(result, secret_num)


# Reference vectors produced by upstream's own `encode_password` (built from
# orbic_auth.rs with md5 0.7.0 and base64_light 0.1.5, current time = start).
SELFTEST_VECTORS = [
    (
        "hunter22",
        "1a2b3c4d",
        "00ff00ff",
        "mMzEN3hmZjAwZNY6YTVhNzk1MDz1YzQzNmZlOTc2ZWIEOGU0NTRiNTM3MjAzjg==",
    ),
    (
        "correct-horse",
        "0",
        "5f5e1000",
        "zNjEN3g1ZjVlMTAwMDplYTcyYjYyZDE3MWJhODQ5MWRiNDk2MDgxYThiMjQ3Mzhh",
    ),
    (
        "x",
        "9f8e7d6c",
        "deadbeef",
        "N2VxN3hkZWFkYmElZjplNmE3ZDQ5NDYzMjY4YzgwMzRmNWM4NWQ0ZTE1NWM2NjE2",
    ),
    (
        "pässwörd",
        "ffffffff",
        "1",
        "yNjEN3gxOmZhNzE4NDFlNGJhNWUzN2QzMmJmYzc4NDU4YzY3MTRhZGU=",
    ),
]


def _selftest_boundaries() -> int:
    """Password-file checks, bounded reads and the endpoint failure rule."""
    import io
    import tempfile

    bad = 0

    def check(cond: bool, label: str) -> None:
        nonlocal bad
        print(f"  {'ok  ' if cond else 'FAIL'}  {label}")
        bad += not cond

    def refused(path: Path) -> bool:
        try:
            read_password(path)
        except SystemExit:
            return True
        return False

    with tempfile.TemporaryDirectory() as td:
        good = Path(td) / "pw"
        good.write_text("fixture-pw\nignored\n", encoding="utf-8")
        good.chmod(0o600)
        check(read_password(good) == "fixture-pw", "password file: first line read")
        good.chmod(0o644)
        check(refused(good), "password file: group/world-readable refused")
        check(refused(Path(td) / "missing"), "password file: missing -> clean error")
        check(refused(Path(td)), "password file: a directory is refused")
        fifo = Path(td) / "fifo"
        os.mkfifo(fifo, 0o600)
        check(refused(fifo), "password file: a FIFO is refused without blocking")
        big = Path(td) / "big"
        big.write_bytes(b"x" * (PASSWORD_FILE_MAX + 1))
        big.chmod(0o600)
        check(refused(big), "password file: oversized is refused, not truncated")
        latin = Path(td) / "latin"
        latin.write_bytes(b"caf\xe9\n")
        latin.chmod(0o600)
        check(refused(latin), "password file: invalid UTF-8 is refused")
        empty = Path(td) / "empty"
        empty.write_bytes(b"")
        empty.chmod(0o600)
        check(refused(empty), "password file: empty refused")

    check(
        read_bounded(io.BytesIO(b"x" * 10), 10) == b"x" * 10, "bounded read: at limit"
    )
    try:
        read_bounded(io.BytesIO(b"x" * 11), 10)
        check(False, "bounded read: over limit refused")
    except http.client.HTTPException:
        check(True, "bounded read: over limit refused")

    check(response_failed(200, {"retcode": 0}) == "", "HTTP 200 retcode 0 is good")
    check(response_failed(200, {"a": 1}) == "", "HTTP 200 without retcode is good")
    check(response_failed(500, {}) != "", "non-200 fails")
    check(response_failed(200, {"retcode": 3}) != "", "non-zero retcode fails")
    check(response_failed(200, {"_non_json_bytes": 9}) != "", "non-JSON body fails")
    # `False == 0` and `0.0 == 0` in Python: neither is a success retcode.
    check(response_failed(200, {"retcode": False}) != "", "retcode false fails")
    check(response_failed(200, {"retcode": 0.0}) != "", "retcode 0.0 fails")
    check(response_failed(200, {"retcode": "0"}) != "", "retcode '0' fails")
    check(response_failed(200, {"retcode": None}) != "", "retcode null fails")
    check(retcode_ok(0) and not retcode_ok(True), "retcode_ok needs a real int 0")

    # Short reads: a reader that returns one byte at a time is still read to
    # EOF (or the cap), never truncated after the first chunk.
    src = io.BytesIO(b"secret\n")

    def one_byte(_fd: int, _n: int) -> bytes:
        return src.read(1)

    check(_read_capped(0, 100, one_byte) == b"secret\n", "short reads loop to EOF")

    def endless(_fd: int, n: int) -> bytes:
        return b"y" * min(n, 3)

    check(len(_read_capped(0, 10, endless)) == 10, "capped read stops at the cap")
    return bad


def selftest() -> int:
    bad = 0
    for n, (password, secret, ts, want) in enumerate(SELFTEST_VECTORS, 1):
        got = encode_password(password, secret, ts, 1_700_000_000, 1_700_000_000)
        ok = got == want
        bad += not ok
        # Only the vector number is printed: the inputs are fixtures, but nothing here
        # should print anything shaped like a credential.
        print(
            f"  {'ok  ' if ok else 'FAIL'}  encode_password matches upstream (vector {n})"
        )
    for name in REFUSED:
        if name in READ_ENDPOINTS:
            print(f"  FAIL  refused endpoint is allowlisted: {name}")
            bad += 1
    # Redaction: known-sensitive keys, and identifier-shaped values in ANY field,
    # are masked; ordinary status/version fields stay visible.
    red = safe_view(
        {
            "imei": "490154203237518",
            "softwareVersion": "ORB400L_V1.2.0_BVZRT",
            "retcode": 0,
            "note": "357812340123456",  # identifier shape, innocuous key
            "lanMac": "02:00:00:00:00:01",
            "deviceName": "RC400L",
            "meid": 490154203237518,  # integer identifier under a sensitive key
            "ports": 8080,  # short integer, kept
            "clients": ["02:00:00:00:00:01", "ok"],  # MAC inside a list, innocuous key
            "wanIp": "100.72.14.9",  # IPv4 value, camelCase key
            "apn": "vzwinternet",  # sensitive key
            "phone": "+1-555-123-4567",  # formatted phone
            "simPin": "1234",  # short value, camelCase sensitive key
            "lanIpv6": "2001:db8::1",  # compressed IPv6
            "wifikey": "hunter2",  # no boundary -> substring match
            "WPAKEY": "hunter2",
            "wlanssid": "MyNet",
            "simpin": "4321",
            "hwVer": "V1.1",  # kept
            "upTime": "12:34:56",  # kept (not an identifier)
            "description": "a script to zip",  # kept (no sensitive word boundary)
            "mcc": "311",  # location-bearing network IDs and coordinates
            "servingMnc": "480",
            "plmnId": "311480",
            "lat": "39.1",
            "gpsLon": "-77.2",
            "longitude": "-77.2",
        }
    )
    if not isinstance(red, dict):
        print("  FAIL  safe_view did not return an object")
        return 1
    checks = [
        red["mcc"].startswith("<redacted"),
        red["servingMnc"].startswith("<redacted"),
        red["plmnId"].startswith("<redacted"),
        red["lat"].startswith("<redacted"),
        red["gpsLon"].startswith("<redacted"),
        red["longitude"].startswith("<redacted"),
        red["imei"].startswith("<redacted"),
        red["note"].startswith("<redacted"),
        red["lanMac"].startswith("<redacted"),
        red["softwareVersion"] == "ORB400L_V1.2.0_BVZRT",
        red["retcode"] == 0,
        red["deviceName"] == "RC400L",
        red["meid"].startswith("<redacted"),
        red["ports"] == 8080,
        red["clients"][0].startswith("<redacted") and red["clients"][1] == "ok",
        red["wanIp"].startswith("<redacted"),
        red["apn"].startswith("<redacted"),
        red["phone"].startswith("<redacted"),
        red["simPin"].startswith("<redacted"),
        red["lanIpv6"].startswith("<redacted"),
        red["wifikey"].startswith("<redacted"),
        red["WPAKEY"].startswith("<redacted"),
        red["wlanssid"].startswith("<redacted"),
        red["simpin"].startswith("<redacted"),
        red["hwVer"] == "V1.1",
        red["upTime"] == "12:34:56",
        red["description"] == "a script to zip",
    ]
    if not all(checks):
        print(f"  FAIL  safe_view redaction: {red}")
        bad += 1
    else:
        print("  ok    redaction masks identifiers (key denylist + value shape)")
    bad += _selftest_boundaries()
    print(
        "all vectors match upstream"
        if not bad
        else f"{bad} vector(s) differ from upstream"
    )
    return 1 if bad else 0


def _read_capped(fd: int, cap: int, read=os.read) -> bytes:
    """Read from `fd` until EOF or `cap` bytes, whichever comes first.

    A single `os.read` may legally return fewer bytes than asked (a short read)
    without being at EOF, which would silently truncate the file; loop instead.
    An interrupted read is retried by Python itself (PEP 475). `read` is a seam
    for the selftest."""
    chunks: list[bytes] = []
    got = 0
    while got < cap:
        chunk = read(fd, cap - got)
        if not chunk:
            break
        chunks.append(chunk)
        got += len(chunk)
    return b"".join(chunks)


def read_password(path: Path) -> str:
    """The first line of a mode-600 regular file owned by this user.

    One descriptor is opened and every check runs on it (fstat), so the file that
    is checked is the file that is read -- no stat-then-open race in which the
    path could be swapped. A missing or unreadable file is a clean error, not a
    traceback."""
    try:
        # A symlink is followed on purpose (pointing the default path at an
        # existing secrets file is a supported setup); the checks below apply to
        # the file actually opened.
        # O_NONBLOCK: a FIFO at this path must not hang the open before fstat
        # can refuse it (a regular file's reads are unaffected by the flag).
        fd = os.open(path, os.O_RDONLY | os.O_NONBLOCK)
    except OSError as e:
        raise SystemExit(
            f"cannot open password file {path}: {e.strerror} "
            f"(pass --password-file PATH or set ${PASSWORD_FILE_ENV})"
        ) from None
    try:
        st = os.fstat(fd)
        if not stat.S_ISREG(st.st_mode):
            raise SystemExit(f"refusing {path}: not a regular file")
        if hasattr(os, "geteuid") and st.st_uid != os.geteuid():
            raise SystemExit(f"refusing {path}: not owned by the current user")
        mode = stat.S_IMODE(st.st_mode)
        if mode & 0o077:
            raise SystemExit(
                f"refusing {path}: mode {mode:o} lets others read it (chmod 600)"
            )
        # One byte over the limit tells an oversized file from an exact fit.
        raw = _read_capped(fd, PASSWORD_FILE_MAX + 1)
    finally:
        os.close(fd)
    if len(raw) > PASSWORD_FILE_MAX:
        raise SystemExit(f"refusing {path}: larger than {PASSWORD_FILE_MAX} bytes")
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError:
        raise SystemExit(f"refusing {path}: not valid UTF-8") from None
    password = text.splitlines()[0] if text else ""
    if not password:
        raise SystemExit(f"{path} is empty")
    return password


def read_bounded(resp, limit: int = MAX_RESPONSE_BYTES) -> bytes:
    """Read a response body, refusing one larger than `limit` bytes."""
    raw = resp.read(limit + 1)
    if len(raw) > limit:
        raise http.client.HTTPException(f"response body over {limit} bytes")
    return raw


class Session:
    """One HTTP connection per request: the GoAhead server mishandles keep-alive."""

    def __init__(self, ip: str, timeout: float = 15.0) -> None:
        self.ip = ip
        self.timeout = timeout
        self.cookie = ""

    def request(
        self, method: str, path: str, body: bytes | None = None
    ) -> tuple[int, dict]:
        conn = http.client.HTTPConnection(self.ip, 80, timeout=self.timeout)
        headers = {"Content-Type": "application/json", "Connection": "close"}
        if self.cookie:
            headers["Cookie"] = self.cookie
        try:
            conn.request(method, path, body=body, headers=headers)
            resp = conn.getresponse()
            set_cookie = resp.getheader("Set-Cookie")
            if set_cookie:
                self.cookie = set_cookie.split(";", 1)[0]
            raw = read_bounded(resp)
        finally:
            conn.close()
        try:
            return resp.status, json.loads(raw.decode("utf-8", "replace") or "{}")
        except json.JSONDecodeError:
            return resp.status, {"_non_json_bytes": len(raw)}

    def login(self, username: str, password: str) -> None:
        status, info = self.request("GET", "/goform/GetLoginInfo")
        if not isinstance(info, dict):
            raise SystemExit("GetLoginInfo did not return a JSON object")
        if status != 200 or not retcode_ok(info.get("retcode")):
            raise SystemExit(
                f"GetLoginInfo failed (HTTP {status}, retcode {info.get('retcode')})"
            )
        parts = str(info.get("priKey", "")).split("x")
        if len(parts) != 2 or not all(re.fullmatch(r"[0-9A-Fa-f]+", p) for p in parts):
            raise SystemExit("GetLoginInfo returned an unexpected priKey format")
        secret, timestamp = parts
        start = int(time.time())
        body = json.dumps(
            {
                "username": hashlib.md5(username.encode("utf-8")).hexdigest(),
                "password": encode_password(
                    password, secret, timestamp, start, int(time.time())
                ),
            }
        ).encode("utf-8")
        status, result = self.request("POST", "/goform/login", body)
        # Both the HTTP status and the device retcode must say success (as for
        # GetLoginInfo above): a non-200 with a 0 retcode is not a login.
        if (
            status != 200
            or not isinstance(result, dict)
            or not retcode_ok(result.get("retcode"))
        ):
            code = result.get("retcode") if isinstance(result, dict) else None
            raise SystemExit(
                "login failed: incorrect password"
                if code == 201
                else f"login failed (HTTP {status}, retcode {code})"
            )

    def logout(self) -> None:
        self.request("POST", "/action/logout", b"{}")


# A value that LOOKS like a device identifier, redacted even when its key name is
# not on the denylist (so an identifier in an unexpected field cannot leak): a
# long digit run (IMEI/ICCID/MDN/MEID), a MAC, or a long hex/token string.
# Searched (not anchored) so an identifier EMBEDDED in a longer string is caught.
IDENTIFIER_VALUE = re.compile(
    r"\d{10,}"  # IMEI/ICCID/MDN/MEID and other long digit runs
    r"|([0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}"  # MAC/BSSID
    r"|\b\d{1,3}(\.\d{1,3}){3}\b"  # IPv4
    r"|[0-9A-Fa-f]{0,4}::[0-9A-Fa-f:]*"  # compressed IPv6 (fe80::1, 2001:db8::1)
    r"|([0-9A-Fa-f]{1,4}:){3,}[0-9A-Fa-f]{1,4}"  # full IPv6 (>= 4 colon groups)
    r"|\+\d[\d -]{6,}\d"  # international phone (+1-555-123-4567)
    r"|\b\d{3}[-.\s]\d{3}[-.\s]\d{4}\b"  # NANP phone (555-123-4567)
    r"|\b[0-9A-Fa-f]{8,}\b"  # 8+ hex: serial/ESN/hash
    r"|[0-9A-Za-z+/_-]{20,}"  # long opaque token
)


def _looks_like_identifier(value: object) -> bool:
    """A leaf value shaped like a device identifier (IMEI, MAC, IP, phone, hex
    serial, long token -- matched anywhere in the string), or an integer with 10+
    digits. Redacting too eagerly is acceptable here: stdout is meant to be
    pasteable into docs, so privacy fails closed."""
    if isinstance(value, bool):
        return False
    if isinstance(value, int):
        return len(str(abs(value))) >= 10
    return isinstance(value, str) and IDENTIFIER_VALUE.search(value) is not None


def _redacted(value: object) -> str:
    return f"<redacted, {len(str(value))} chars>"


def safe_view(obj: object, key_sensitive: bool = False) -> object:
    """Field names kept; a value is replaced by its length when its KEY is
    sensitive (denylist of key names) or its VALUE looks like an identifier
    (value-shape backstop). Key-sensitivity propagates into nested lists/dicts,
    and the value-shape check runs on every leaf -- including numbers and strings
    inside lists under an innocuous key -- so an identifier cannot hide in a
    container."""
    if isinstance(obj, dict):
        return {
            k: safe_view(v, key_sensitive or _key_is_sensitive(k))
            for k, v in obj.items()
        }
    if isinstance(obj, list):
        return [safe_view(v, key_sensitive) for v in obj]
    if (key_sensitive and obj not in ("", None)) or _looks_like_identifier(obj):
        return _redacted(obj)
    return obj


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser(
        description="Read-only client for the RC400L stock web UI."
    )
    ap.add_argument(
        "--selftest",
        action="store_true",
        help="check the password encoding against upstream vectors",
    )
    ap.add_argument("--ip", default="192.168.1.1")
    ap.add_argument("--username", default="admin")
    ap.add_argument("--password-file", type=Path, default=DEFAULT_PASSWORD_FILE)
    ap.add_argument(
        "--out-dir",
        type=Path,
        help="write raw JSON here (mode 600); keep it under backups/",
    )
    ap.add_argument(
        "endpoints",
        nargs="*",
        metavar="ENDPOINT",
        help=", ".join(sorted(READ_ENDPOINTS)),
    )
    args = ap.parse_args(argv)

    if args.selftest:
        return selftest()
    if not args.endpoints:
        ap.error("name at least one ENDPOINT, or use --selftest")
    for name in args.endpoints:
        if name in REFUSED:
            ap.error(f"{name} is refused: it {REFUSED[name]}")
        if name not in READ_ENDPOINTS:
            ap.error(
                f"{name} is not an allowlisted read endpoint ({', '.join(sorted(READ_ENDPOINTS))})"
            )

    password = read_password(args.password_file)
    session = Session(args.ip)
    session.login(args.username, password)
    del password
    rc = 0
    try:
        for name in args.endpoints:
            status, data = session.request("POST", READ_ENDPOINTS[name], b"{}")
            failed = response_failed(status, data)
            if failed:
                # Fail closed: report it, exit non-zero, and do not overwrite a
                # previous good <name>.json with an error body.
                print(f"== {name} FAILED ({failed})", file=sys.stderr)
                rc = 1
                continue
            if args.out_dir:
                args.out_dir.mkdir(parents=True, exist_ok=True)
                target = args.out_dir / f"{name}.json"
                fd = os.open(target, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
                os.fchmod(fd, 0o600)  # tighten a pre-existing file with a looser mode
                with os.fdopen(fd, "w", encoding="utf-8") as fh:
                    json.dump(data, fh, indent=2, sort_keys=True)
            print(f"== {name} (HTTP {status})")
            print(json.dumps(safe_view(data), indent=2, sort_keys=True))
    finally:
        try:
            session.logout()
        # HTTPException (BadStatusLine, IncompleteRead, ...) is not an OSError.
        except (OSError, http.client.HTTPException):
            pass  # a logout failure must not mask an earlier error
    return rc


def response_failed(status: int, data: object) -> str:
    """Why an endpoint response is a failure, or "" when it is a good read: HTTP
    must be 200, the body a JSON object, and any `retcode` must be 0."""
    if status != 200:
        return f"HTTP {status}"
    if not isinstance(data, dict):
        return "body is not a JSON object"
    if "_non_json_bytes" in data:
        return f"non-JSON body ({data['_non_json_bytes']} bytes)"
    if "retcode" in data and not retcode_ok(data["retcode"]):
        return f"retcode {data['retcode']!r}"
    return ""


def retcode_ok(code: object) -> bool:
    """True only for a real integer 0. `bool` is an `int` subclass and
    `False == 0`, so a `"retcode": false` (or `0.0`) must not read as success."""
    return type(code) is int and code == 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
