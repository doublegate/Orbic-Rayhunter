#!/usr/bin/env python3
"""Drive the RC400L root shell opened by upstream's network exploit (Sprint 1.2).

Upstream `installer util orbic-start-telnet` injects
`busybox nc -ll -p 24 -e /bin/sh` through `/action/SetRemoteAccessCfg`, leaving a
persistent raw root shell on TCP 24 (no login, no prompt). This tool connects to
that port and runs commands one at a time, each terminated by a unique marker so
the exact output and exit status are captured deterministically.

It is READ-ONLY by policy: every command is checked against a fail-closed
ALLOWLIST of pure readers (no output redirection, no writer, setter or
arbitrary-execution program, no raw /dev/mtd* read) before it is sent, so a
recon run cannot modify or wedge the device. Opening
the shell itself is the one pre-backup action the backup plan allows
(docs/BACKUP-AND-RECOVERY.md step 1); this tool does not open it -- run
`scripts/orbic-open-shell.py` first, which reads the admin password from a
private file and never puts it on a command line.

Usage:
    scripts/orbic-shell.py --selftest
    scripts/orbic-shell.py --check                       # one probe command
    scripts/orbic-shell.py --script FILE [--out-dir DIR] [--ip IP] [--port 24]
    scripts/orbic-shell.py --command 'cat /proc/mtd' [--out-dir DIR]

With --out-dir, each command's stdout+stderr is written as NNN-<slug>.txt (mode
600) and only the status line is printed: the output can hold
androidboot.serialno and /etc/passwd, so it never goes to the terminal. The
transcript is for recon only; scrub identifiers before committing anything out of
the gitignored backups/ tree.
"""

from __future__ import annotations

import argparse
import os
import posixpath
import re
import shlex
import socket
import sys
import uuid
from pathlib import Path

# A command is refused if it matches any of these: this shell is for reading the
# device, never writing it. The backup (Sprint 1.3) must precede any write.
#
# The model is an ALLOWLIST that FAILS CLOSED: every simple command's program
# must be a known pure reader, or the whole command is refused. A denylist of
# writers would fail open -- an unlisted writer (`ubidetach`, `fw_setenv`,
# `insmod`, a device-specific tool) would slip through. Classification is by the
# FIRST word of each simple command (tokenised with shlex, so quoting cannot
# disguise a program name), so a reader name that appears only as an argument
# (`grep nandwrite`, `cat /etc/passwd`) is judged on the real program.
#
# Deliberately EXCLUDED, though they can read: `awk`/`nawk`/`gawk` (`system()`,
# `"cmd" | getline`), `command`/`env` (run any program), `find` (`-exec`/`-delete`),
# `sed` (`-i`, `w` writes), `dd`/`nanddump` (write with `of=`/`-f`), `mount`, `xxd`
# (`xxd a b` writes `b`), `uniq` (`uniq in out` writes `out`), `file` (`file -C`
# compiles a magic cache), and the setters `sort` (`-o`), `date` (`-s`/operand),
# `hostname <name>`. Every remaining reader writes only to stdout and takes input
# operands only. The recon inventory needs none of the removed ones; arbitrary-
# execution, output-operand or setter tools have no place
# in a read-only gate guarding an unauthenticated root shell before a backup.
READ_COMMANDS = {
    "cat",
    "ls",
    "ps",
    "df",
    "free",
    "mountpoint",
    "uname",
    "head",
    "tail",
    "grep",
    "egrep",
    "fgrep",
    "wc",
    "md5sum",
    "sha1sum",
    "sha256sum",
    "cksum",
    "cmp",
    "diff",
    "ubinfo",
    "dmesg",
    "netstat",
    # `ss` is deliberately absent: `ss -K`/`--kill` closes sockets as root.
    "lsof",
    "lsmod",
    "id",
    "whoami",
    "groups",
    "which",
    "type",
    "stat",
    "readlink",
    "realpath",
    "od",
    "hexdump",
    "strings",
    "printenv",
    "getprop",
    "echo",
    "printf",
    "test",
    "true",
    "false",
    "basename",
    "dirname",
    "cut",
    "tr",
    "du",
    "pwd",
    "tty",
    "pgrep",
    "busybox",
    "expr",
    "seq",
}
# Command substitution and escapes: `$(...)`, backticks, and a backslash. Even
# with an allowlisted program, a substituted argument -- `cat $(reboot)`,
# `ls \`nandwrite ...\`` -- runs arbitrary code; a backslash can also confuse the
# lexer. A bare `$` is also refused: parameter expansion like `${x:=-c}` / `$x`
# would let an expanded value (`dmesg $x` -> `dmesg -c`) slip past the per-command
# flag checks. Recon uses no shell variables, command substitution or escapes.
_INJECTION = re.compile(r"[$`\\]")
# A program token must be a bare name or live under a trusted system bin dir --
# never a `VAR=val` prefix, an `env`/`exec`/`nice`/`time` wrapper (which would run
# the next word, defeating the allowlist and, for `LD_PRELOAD=...`/`exec`, injecting
# code or replacing the shell), nor a path like `./cat` or `/tmp/cat` that runs a
# planted binary with an allowed basename.
_TRUSTED_PROG = re.compile(
    r"[A-Za-z0-9._][A-Za-z0-9._-]*|/(bin|sbin|usr/bin|usr/sbin)/[A-Za-z0-9._-]+"
)

# Operator tokens shlex (punctuation_chars=True) emits. With that mode a RUN of the
# chars `();<>|&` is returned as one token, so a combined operator like `;>` or a
# grouping token like `;(` is a token made ENTIRELY of these chars -- distinct from
# a quoted argument such as `fota|update`, which also has letters. The rule below
# rejects any all-operator token that is not an exact recognized operator.
_OP_CHARS = frozenset("();<>|&{}")
# `&` (background), `;;` and `|&` are intentionally NOT recognized operators: they
# are all-operator-char tokens, so the top-level check rejects them. `&` would
# background a process past run_one's `exit`, and `;;`/`|&` alter how run_one
# chains the trailing marker/status.
_CMD_SEP = {"|", "||", "&&", ";"}
_OUT_FILE = {">", ">>", ">|", "&>", "&>>"}  # target must be /dev/null
_DUP = {">&", "<&"}  # target: a bare fd (2>&1) or /dev/null
_IN = {"<", "<<", "<<<"}  # input redirect (only plain `<` to a filename is allowed)
_KNOWN_OPS = _CMD_SEP | _OUT_FILE | _DUP | _IN | {"<>"}
_FD = re.compile(r"\d+")
# A QUOTED run of operator chars (`'<'`, `"|"`, `''`). The posix lexer strips the
# quotes, so `dmesg '<' -c` would tokenize exactly like the redirect `dmesg < -c`
# and the gate would skip `-c` as a redirect target -- while /bin/sh passes `<`
# and `-c` to dmesg as plain arguments and clears the kernel log. A quoted token
# can never be an operator to sh, so any quoted all-operator (or empty) string is
# refused rather than guessed at.
_QUOTED_OPS = re.compile(r"(['\"])[();<>|&{}]*\1")

# Programs that READ the contents of their file operands. Raw MTD reads deadlock
# this unit's NAND into unkillable D-state (docs/DEVICE-PROFILE.md), so these may
# not be pointed at a device node. Metadata readers (`ls`, `stat`, `readlink`, ...)
# do not open the node for reading and stay unrestricted.
_CONTENT_READERS = {
    "cat",
    "head",
    "tail",
    "grep",
    "egrep",
    "fgrep",
    "wc",
    "md5sum",
    "sha1sum",
    "sha256sum",
    "cksum",
    "cmp",
    "diff",
    "od",
    "hexdump",
    "strings",
    "cut",
}
_GLOB = re.compile(r"[*?\[]")


def _raw_flash_path(tok: str) -> bool:
    """True when `tok` may resolve to a raw flash/device node, judged lexically
    and failing closed: any `dev` path component (covers /dev/mtd*, /dev/block/...
    by-name links, /proc/<pid>/root/dev/...), an `mtd*` component (except the
    /proc/mtd table itself), a /proc/<pid>/{root,cwd,fd,map_files} indirection, or
    a glob outside /sys/ (a glob such as `/d*/m*` expands on the device, where
    this check cannot see it; sysfs never resolves into a device node). A path
    without `/` names an entry of the shell's cwd (`/`), which holds no device
    node, so a bare word (or a grep pattern such as `nand|mtd`) is not a path.
    Residual: an arbitrary symlink elsewhere pointing at /dev/mtdN is not
    detected; the recon lists never read such paths."""
    if "/" not in tok:
        return False
    # Every path the token could denote: itself, the value of a glued long
    # option (`--file=dev/ubi0`) and of a glued short one (`-fdev/ubi0`). Each is
    # also read relative to the shell's cwd `/`, so `proc/1/fd/3` is judged as
    # `/proc/1/fd/3` rather than slipping past as an unknown relative path.
    candidates = [tok]
    if tok.startswith("-"):
        if "=" in tok:
            candidates.append(tok.split("=", 1)[1])
        if not tok.startswith("--") and len(tok) > 2:
            # A cluster (`-ifdev/ubi0`) may carry any number of flags before the
            # one that takes the value: try every split point before the first `/`.
            candidates.extend(tok[i:] for i in range(2, tok.index("/") + 1))
    for cand in candidates:
        if not cand:
            continue
        norm = posixpath.normpath(cand if cand.startswith("/") else "/" + cand)
        if norm in ("/dev/null", "/proc/mtd"):
            continue
        comps = [c for c in norm.split("/") if c]
        if any(c == "dev" or c.startswith("mtd") for c in comps):
            return True
        for i, c in enumerate(comps):
            if c == "proc" and any(
                d in ("root", "cwd", "fd", "map_files") for d in comps[i + 1 :]
            ):
                return True
            # /proc/kmsg drains the kernel log (and blocks); /proc/kcore and
            # /proc/mem-style nodes expose raw memory.
            if c == "proc" and any(
                d in ("kmsg", "kcore", "mem") for d in comps[i + 1 :]
            ):
                return True
    if not _GLOB.search(tok):
        return False
    # A glob is allowed only under /sys/, and only without `..`: lexical
    # normalisation would turn `/sys/x/*/../../../d*/m*` into `/sys/d*/m*` while
    # the device shell climbs out of /sys/ before expanding it.
    # A dot-leading component in a glob (`.?`, `.*`, `.[.]`) also expands to `..`
    # under BusyBox ash, which has no globskipdots, so refuse any of them.
    if any(c.startswith(".") for c in tok.split("/")):
        return True
    return not posixpath.normpath(tok).startswith("/sys/")


def _split_simple(tokens: list[str]) -> list[list[str]] | None:
    """Split the token stream into simple commands at operator tokens, validating
    redirects: an output redirect to anything but /dev/null (or an fd dup like
    2>&1) makes the command a writer. Returns None (fail closed) on any such write
    or a malformed redirect."""
    simples: list[list[str]] = []
    cur: list[str] = []
    i, n = 0, len(tokens)
    ended_on_sep = False
    while i < n:
        t = tokens[i]
        if t in _CMD_SEP:
            # An empty segment -- a leading separator (`; cat`), a doubled one
            # (`a ;; b` once `;;` is split) or a trailing one (`cat |`) -- would
            # desync run_one's marker chaining, so fail closed.
            if not cur:
                return None
            simples.append(cur)
            cur = []
            ended_on_sep = True
            i += 1
        elif t in _OUT_FILE:
            if (tokens[i + 1] if i + 1 < n else "") != "/dev/null":
                return None
            i += 2
        elif t in _DUP:
            tgt = tokens[i + 1] if i + 1 < n else ""
            if not _FD.fullmatch(tgt) and tgt != "/dev/null":
                return None  # `>&/dev/mtd0` redirects to a file, not an fd dup
            i += 2
        elif t == "<>":
            return None  # read-write
        elif t in _IN:
            # Only plain `<` to a real filename is a safe read. Reject heredocs
            # (`<<`/`<<<`, which can swallow run_one's marker), and reject a `<`
            # whose next token is missing or is an operator rather than a filename.
            # A target that looks like a flag is refused too (defense in depth for
            # a `<` that sh would actually pass as an argument), as is a raw flash
            # node, which any program would read through the redirect.
            nxt = tokens[i + 1] if i + 1 < n else ""
            if (
                t != "<"
                or not nxt
                or nxt in _KNOWN_OPS
                or nxt.startswith("-")
                or _raw_flash_path(nxt)
            ):
                return None
            i += 2
        else:
            cur.append(t)
            ended_on_sep = False
            i += 1
    if cur:
        simples.append(cur)
    elif ended_on_sep:
        return None  # a trailing separator (`cat /proc/mtd |`) leaves no command
    return simples


def _simple_ok(tokens: list[str], depth: int = 0) -> bool:
    """One simple command is read-only: its program is an allowed reader and it is
    not in a setter/writer form. `busybox <applet> ...` is validated by recursing
    on the applet, so `busybox sort -o f` or `busybox busybox rm` cannot smuggle a
    writer past the `busybox`-level checks."""
    if depth > 4 or not tokens:
        return False  # busybox busybox busybox ... / empty -> fail closed
    raw = tokens[0]
    # No VAR=val prefix or env/exec/nice/time wrapper is skipped: such a token is
    # simply the program, and since it is not an allowed reader it is refused. The
    # program must also be a bare name or a trusted system path, never `/tmp/cat`.
    if not _TRUSTED_PROG.fullmatch(raw):
        return False
    prog = raw.rsplit("/", 1)[-1]
    args = tokens[1:]
    if prog not in READ_COMMANDS:
        return False
    if prog == "busybox":
        applet_at = next((j for j, a in enumerate(args) if not a.startswith("-")), None)
        if applet_at is None:
            # no applet: only the read-only informational flags are allowed
            # (`--install`/`--mkdir`/... write, so a bare flag is not assumed safe)
            return all(a in ("--list", "--help") for a in args)
        if any(a not in ("--list", "--help") for a in args[:applet_at]):
            return False
        return _simple_ok(args[applet_at:], depth + 1)  # validate the applet itself
    # Any dmesg flag can clear or mutate console state (`-c`, `-n`, `-D`, `-E`);
    # the inventory pipes bare `dmesg`, so refuse dmesg with any option.
    if prog == "dmesg" and any(a.startswith("-") for a in args):
        return False
    if prog in _CONTENT_READERS:
        if any(_raw_flash_path(a) for a in args):
            return False  # a raw MTD read wedges the NAND

        # Recursion (`grep -r x /`, `diff -r`) would walk into /dev and read
        # device nodes that no operand names.
        # getopt_long accepts any unambiguous prefix (`--rec`, `--der`, `--dir`), so
        # a long option is refused when its name is a prefix of a recursing one.
        def long_recurses(a: str) -> bool:
            name = a[2:].split("=", 1)[0]
            return bool(name) and any(
                full.startswith(name)
                for full in ("recursive", "dereference-recursive", "directories")
            )

        if prog in ("grep", "egrep", "fgrep", "diff") and any(
            (a.startswith("--") and long_recurses(a))
            or (a.startswith("-") and not a.startswith("--") and ("r" in a or "R" in a))
            for a in args
        ):
            return False
        # diff compares DIRECTORY operands even without -r (common file names in
        # both), so `diff -N /proc /etc` opens /proc/kmsg and `diff dev x` (cwd /)
        # opens device nodes. Refuse the system directories as operands, and the
        # options that create or redirect operands.
        if prog == "diff":
            # `--` ends the options only when getopt reaches it as an option: an
            # option that takes an argument (`-L --`, `-U --`) swallows it and
            # parsing goes on. So no split is trusted. Every dash-led word, even
            # after a `--`, is checked as an option; every word after the first
            # `--`, and every non-dash word, is also checked as a path.
            cut = args.index("--") if "--" in args else len(args)
            options = [a for a in args if a.startswith("-") and a != "--"]
            operands = [a for a in args[:cut] if not a.startswith("-")]
            operands += [a for a in args[cut + 1 :] if a != "--"]
            for a in operands:
                # A glob operand (`diff d* x`) expands on the device -- to `dev`,
                # `proc` or `sys` -- after this lexical check, so refuse any.
                if _GLOB.search(a):
                    return False
                # A leading `~` expands on the device (`~` and `~root` are `/`,
                # root's home), also after this lexical check: refuse it.
                if a.startswith("~"):
                    return False
                # Canonical absolute form. POSIX normpath keeps exactly two leading
                # slashes (`//proc`), which Linux resolves as `/proc`, so strip
                # every leading slash first; a relative operand is cwd-relative
                # (cwd is `/`).
                p = posixpath.normpath("/" + a.lstrip("/"))
                top = p.split("/")[1:2]
                if p == "/" or top in (
                    ["dev"],
                    ["proc"],
                    ["sys"],
                ):
                    return False
            for a in options:
                if a.startswith("--") and any(
                    full.startswith(a[2:].split("=", 1)[0])
                    for full in (
                        "new-file",
                        "unidirectional-new-file",
                        "from-file",
                        "to-file",
                    )
                ):
                    return False
                if a.startswith("-") and not a.startswith("--") and "N" in a:
                    return False
        # grep also recurses with `-d recurse` (any abbreviation of the value is
        # accepted): refuse `-d` in any form, and any argument naming "recurse"
        # (a pattern containing the word is refused too, which a read-only
        # inventory never needs).
        if prog in ("grep", "egrep", "fgrep") and any(
            "recurse" in a
            or (a.startswith("-") and not a.startswith("--") and "d" in a[1:])
            for a in args
        ):
            return False
    return True


def is_read_only(command: str) -> bool:
    """True only when every simple command is a known reader in a read form.
    Fails closed: a control char (newline injection), command substitution, a
    combined/grouping operator token, an unknown or arbitrary-execution program, a
    writer flag, or an output redirection to a file all return False."""
    if any(c in command for c in ("\n", "\r", "\x00")) or _INJECTION.search(command):
        return False
    if _QUOTED_OPS.search(command):
        return False  # a quoted `'<'` would be misread as a redirect (see above)
    lexer = shlex.shlex(command, posix=True, punctuation_chars=True)
    lexer.whitespace_split = True
    # shlex treats `#` as a comment and drops the rest of the line, but /bin/sh
    # only does so when `#` starts a word -- `cat /etc/x#; nandwrite ...` is NOT a
    # comment to sh, so the device would run the writer while the gate saw only the
    # `cat`. Disable comment handling so the tokens match what the device executes.
    lexer.commenters = ""
    try:
        tokens = list(lexer)
    except ValueError:
        return False  # unbalanced quotes / exotic syntax -> fail closed
    # Reject any token made entirely of operator/grouping chars that is not an exact
    # recognized operator: this catches combined operators (`;>`, `&&>`), subshells
    # and process substitution (`;(`, `<(`), brace groups (`{`, `}`) and function
    # definitions (`()`), each of which would otherwise ride as an argument. A
    # quoted arg like `fota|update` is NOT all-operator-chars, so it is unaffected.
    if any(t and set(t) <= _OP_CHARS and t not in _KNOWN_OPS for t in tokens):
        return False
    simples = _split_simple(tokens)
    if not simples:
        return False
    return all(_simple_ok(toks) for toks in simples)


def run_one(
    sock_factory, ip: str, port: int, command: str, timeout: float = 20.0
) -> tuple[str, int]:
    """Send one command, return (output, exit_status). A fresh connection each
    time: busybox `nc -ll` re-listens after every client disconnect."""
    # Defense in depth: main() already refuses non-read-only commands, but no
    # caller of run_one may bypass the gate.
    if not is_read_only(command):
        raise ValueError(f"refusing (not read-only): {command}")
    marker = f"__ORX_{uuid.uuid4().hex}__"
    # `exec 2>&1` folds stderr into the stream; the marker line carries the status.
    payload = f"exec 2>&1; {command}\nprintf '\\n{marker} %s\\n' \"$?\"\nexit\n"
    conn = sock_factory(ip, port, timeout)
    try:
        conn.sendall(payload.encode("utf-8", "surrogateescape"))
        chunks: list[bytes] = []
        # The status arrives AFTER the marker (`printf '\n<marker> %s\n' "$?"`), so
        # stop only once the COMPLETE `<marker> <status>\n` line is present -- not on
        # the bare marker, which may split from its status across TCP reads -- or on
        # EOF (the trailing `exit` closes the shell).
        done = re.compile(re.escape(marker).encode() + rb" -?\d+\n")
        # A rolling tail of the last bytes, not the last N chunks: the marker line
        # may arrive split across any number of small reads.
        keep = len(marker) + 32
        tail = b""
        while True:
            data = conn.recv(4096)
            if not data:
                break
            chunks.append(data)
            tail = (tail + data)[-keep:]
            if done.search(tail):
                break
    finally:
        conn.close()
    raw = b"".join(chunks).decode("utf-8", "replace")
    m = re.search(re.escape(marker) + r" (-?\d+)", raw)
    status = int(m.group(1)) if m else -1
    # Everything before the marker is the command's own output. The device shell
    # (`nc -e /bin/sh`, no PTY) does not echo its input, so there is no command line
    # to strip -- an earlier heuristic that tried to could drop a real first line.
    output = raw[: m.start()].rstrip("\n") if m else raw
    return output, status


def tcp_connect(ip: str, port: int, timeout: float) -> socket.socket:
    s = socket.create_connection((ip, port), timeout=timeout)
    s.settimeout(timeout)
    return s


def slug(command: str) -> str:
    base = re.sub(r"[^a-z0-9]+", "-", command.lower()).strip("-")
    return (base[:48] or "cmd").rstrip("-")


def selftest() -> int:
    bad = 0
    reads = [
        "cat /proc/mtd",
        "ps w",
        "ls -l /dev/mtd*",
        "df -h",
        "uname -a",
        "ubinfo -a",
        "cat /proc/mtd 2>/dev/null",  # stderr to the bit bucket is fine
        "ps w 2>&1 | grep x",  # fd dup is fine
        "ls -l /dev/mtd* /dev/mtdblock* /dev/ubi*",  # metadata only, no read
        "stat /dev/mtd0",
        "cat /sys/class/power_supply/*/uevent 2>/dev/null",  # sysfs glob
        'dmesg | grep -i -E "nand|ubi|mtd"',  # `mtd` as a pattern, not a path
        "cat < /proc/mtd",
        "grep -i -c x /proc/mtd",
        "busybox --list",
        "busybox | head -1",
        "busybox cat /proc/mtd",  # applet is itself an allowed reader
        "dmesg | grep -i -E 'nand|ubi|mtd'",
        "ps w | grep -iE 'fota|update|ota'",
        "sha256sum /etc/init.d/misc-daemon",
        "netstat -tlnp",
        "ls -la /dev/*diag* 2>/dev/null",
        "grep -c '2>/etc/passwd' /proc/mtd",  # a quoted `>` is a search arg, not a redirect
        "echo a#b",  # a mid-word `#` is a literal char to /bin/sh, not a comment
    ]
    writes = [
        "cat x > y",
        "rm -rf /data",
        "flash_erase /dev/mtd0 0 0",
        "reboot",
        "busybox nc -ll -p 23 -e /bin/sh",
        "mount -o remount,rw /",
        "echo hi >> /etc/passwd",
        # writers an older denylist would have missed (fail-closed allowlist catches them):
        "ubidetach -p /dev/mtd16",
        "fw_setenv bootcmd x",
        "insmod /lib/x.ko",
        "ubiupdatevol /dev/ubi0_0 img",
        "install -m0755 x /bin/y",
        "cat /proc/mtd; nandwrite /dev/mtd0 x",  # a writer hiding after a reader
        "&& rm -rf /",  # operator-only / unparseable fragment
        # fd-prefixed and bash redirects
        "echo foo 1>/etc/passwd",
        "cat /etc/version 2>/etc/init.d/misc-daemon",
        "cat /proc/mtd &>/dev/mtd0",
        "ls / >>/data/x",
        "cat /proc/mtd >&/dev/mtd0",  # >&file redirects to a file, not an fd dup
        "cat >",  # dangling redirect, no target
        # command substitution / escapes: an allowed reader runs arbitrary code
        "cat $(reboot)",
        "ls `nandwrite /dev/mtd0 x`",
        "cat /etc/\\passwd",
        # newline injection: shlex folds \n to whitespace, so reject control chars
        "cat /proc/mtd\nflash_erase /dev/mtd0 0 0",
        # arbitrary-execution programs removed from the allowlist
        "awk 'BEGIN{system(\"reboot\")}'",
        "command rm -rf /",
        "busybox 'rm' -rf /",  # quoting cannot hide the busybox applet
        'dd if=/dev/zero "of"=/dev/mtd0',
        "sed '-i' s/a/b/ /etc/passwd",
        "sed 'w /etc/passwd' /proc/mtd",
        "nanddump -f /etc/passwd /dev/mtd0",
        "mount /dev/ubi0_0 /mnt",
        "find / -name x -delete",
        # setter FORMS of dual-use readers, caught on tokens despite quoting
        "dmesg '-c'",
        "dmesg -rc",  # bundled clear flag
        # setters/writers now removed from the allowlist entirely
        "sort -o /etc/passwd /proc/mtd",
        "sort -o/etc/passwd x",
        "date -s '2020-01-01'",
        "date 010100002020",  # busybox date sets the clock from a bare operand
        "hostname newname",
        "xxd /proc/mtd /etc/passwd",  # xxd writes its second operand
        "uniq /proc/mtd /etc/passwd",  # uniq writes its second (output) operand
        "busybox uniq a b",
        "file -C -m /proc/mtd",  # file -C compiles a writable magic cache
        "env rm -rf /",
        "/usr/bin/env rm -rf /",
        # shell grouping/definition/substitution syntax riding on an allowed program
        "cat() (reboot); cat",
        "cat <(reboot)",
        "{ reboot; }",
        "cat >(nandwrite /dev/mtd0 x)",
        "true ;(rm -rf /)",
        # combined-operator tokens that must not fall through as arguments
        "cat /proc/mtd;>/etc/passwd",
        "echo x&&>/etc/passwd",
        # a mid-word `#` is not a comment to /bin/sh, so the writer after it runs
        "cat /etc/foo#; nandwrite /dev/mtd0 x",
        # VAR=val / wrapper prefixes and planted-path programs
        "LD_PRELOAD=/tmp/x.so cat /proc/mtd",
        "env PATH=/tmp cat /proc/mtd",
        "exec cat /proc/mtd",
        "/tmp/cat /proc/mtd",
        "./cat /proc/mtd",
        # `<` redirect must take a filename, not an operator or heredoc
        "cat < ; rm -rf /",
        "cat < > /etc/passwd",
        "cat <<EOF",
        # dmesg console-state flags beyond clear
        "dmesg -n 1",
        "dmesg -D",
        # parameter expansion would smuggle a flag past the per-command checks
        "true ${x:=-c}; dmesg $x",
        "dmesg $x",
        # backgrounding and empty/trailing segments desync run_one framing
        "cat /proc/mtd &",
        "cat /proc/mtd |",
        "; cat /proc/mtd",
        "cat a ;; cat b",
        # busybox applet bypasses (validated by recursing on the applet)
        "busybox sort -o /etc/passwd /proc/mtd",
        "busybox busybox rm -rf /",
        "busybox env rm -rf /",
        "busybox --install",
        "busybox dmesg -c",
        "busybox date -s 2020-01-01",
        # a QUOTED operator is a plain argument to sh: `dmesg '<' -c` clears the log
        "dmesg '<' -c",
        'dmesg "<" -c',
        "dmesg '<'\"\" -c",
        "dmesg < -c",  # a flag-shaped redirect target
        "cat '>' /dev/null -n",
        "echo ''",  # empty quoted string: fail closed rather than guess
        # `ss -K` kills sockets as root
        "ss -K dst 192.168.1.2",
        # raw MTD reads wedge the NAND (docs/DEVICE-PROFILE.md)
        "cat /dev/mtd0 2>/dev/null",
        "cat /dev/mtdblock0",
        "busybox cat /dev/mtd0",
        "head -c 4096 /dev/mtd1",
        "sha256sum /dev/mtd2",
        "strings //dev//./mtd0",
        "cat dev/mtd0",
        "cat /proc/../dev/mtd0",
        "cat /proc/self/root/dev/mtd0",
        "cat /proc/1/root/d*/m*",
        "cat /dev/block/bootdevice/by-name/modem",
        "cat /d*/m*0",
        "cat < /dev/mtd0",
        "true < /dev/mtdblock3",
        "grep -r x /",  # recursion reads device nodes no operand names
        "grep -d recurse x /",
        "grep -drecurse x /",
        "grep --directories=recurse x /",
        "grep --directories recurse x /",
        # A backslash-escaped operator is a literal argument to /bin/sh, so the
        # tokenizer must not split on it (the gate rejects every backslash).
        r"cat /proc/mtd \| ls /dev/mtd0",
        r"dmesg \| grep -c x /proc/mtd",
        r"grep x / \| ls -r",
        r"cat /proc/mtd \; ls",
        r"cat /proc/mtd \< /dev/mtd0",
        # An option glued to a /proc indirection path is still an indirection.
        "grep --file=/proc/1/fd/3 /etc/hosts",
        "grep -f/proc/1/fd/3 /etc/hosts",
        "grep --file=/proc/self/root/etc/shadow x",
        # Relative paths glued to an option resolve against the shell's cwd `/`.
        "grep --file=proc/1/fd/3 x",
        "grep -fproc/self/root/etc/shadow x",
        "grep --file=dev/block/bootdevice/by-name/modem x",
        "grep -fdev/ubi0 x",
        "cat dev/mtd0",
        # Clustered short options and abbreviated long ones (agy #66).
        "grep -ifdev/ubi0 x",
        "grep -ifdev/block/bootdevice/by-name/modem x",
        "grep -ifproc/1/fd/3 x",
        "grep --rec x /",
        "grep --der x /",
        "grep --dir=rec x /",
        "diff --rec /etc /data",
        "grep -d rec x /",
        "grep -idrec x /",
        "cat /proc/kmsg",
        "head -c 64 /proc/kcore",
        "cat /sys/class/net/*/../../../d*/m*",
        "cat /sys/.?/d*/m*",
        "cat /sys/.*/d*/m*",
        "cat /sys/.[.]/d*/m*",
        # diff with directory operands or created/redirected operands.
        "diff -N /proc /etc",
        "diff /proc /tmp/kmsg",
        "diff dev /tmp/mtd0",
        "diff -N dev /etc",
        "diff /dev/ /etc",
        "diff / /etc",
        "diff --from-file=/proc /etc",
        "diff --to-file=dev x",
        "diff --new-file /a /b",
        "diff --unid /a /b",
        "grep -Ri x /etc",
        "grep --recursive x /",
        "diff -r /etc /data",
        # diff glob operands expand on the device (`d*` -> dev), after the check.
        "diff d* x",
        "diff /etc /pro?",
        "diff '/[ps]*' /etc",
        # after `--`, dash-led words are operands and are checked as such
        "diff -- /proc /etc",
        "diff -- dev x",
        # `//proc` is `/proc` on Linux (normpath keeps two leading slashes)
        "diff //proc /etc",
        "diff -- //sys /etc",
        # an argument-taking option swallows `--`, so getopt keeps parsing
        # options after it: they are checked anyway
        "diff -L -- -N /etc/hosts /etc/passwd",
        "diff -L -- --from-file=/dev/kmsg /etc/hosts",
        "diff -U -- --new-file /a /b",
        "diff -L -- -r /etc /data",
        # `~` expands to root's home (`/`) on the device
        "diff ~ /etc",
        "diff ~root/proc /etc",
        "diff -- ~/sys /etc",
        # a dash-led word after `--` is refused when it looks like a blocked
        # option, even if it would be a file name (fail closed)
        "diff -- -N /etc/passwd",
        "diff ///dev/ /etc",
        "diff // /etc",
    ]
    # `diff --` itself (end of options) with ordinary operands is a read.
    reads.append("diff -- /etc/hosts /etc/passwd")
    reads.append("diff -u -- /etc/hosts /etc/passwd")
    # The shipped recon command lists must stay runnable through the gate.
    recon = Path(__file__).resolve().parent / "recon"
    lists = sorted(recon.glob("*.cmds"))
    if not lists:
        print(f"  FAIL  no recon command lists under {recon}")
        bad += 1
    for path in lists:
        for ln in path.read_text(encoding="utf-8").splitlines():
            if ln.strip() and not ln.lstrip().startswith("#"):
                reads.append(ln.rstrip())
    for c in reads:
        if not is_read_only(c):
            print(f"  FAIL  read command refused: {c}")
            bad += 1
    for c in writes:
        if is_read_only(c):
            print(f"  FAIL  write command allowed: {c}")
            bad += 1

    # run_one stops on the complete marker line even when it arrives one byte per
    # recv() (no reliance on EOF), and refuses a non-read-only command itself.
    class _ByteSock:
        def __init__(self) -> None:
            self.reply = b""
            self.after_marker = False

        def sendall(self, data: bytes) -> None:
            m = re.search(rb"__ORX_[0-9a-f]+__", data)
            assert m is not None
            self.reply = b"line1\nline2\n\n" + m.group(0) + b" 0\n"

        def recv(self, _n: int) -> bytes:
            if not self.reply:
                self.after_marker = True  # would block on a real shell
                return b""
            b, self.reply = self.reply[:1], self.reply[1:]
            return b

        def close(self) -> None:
            pass

    sock = _ByteSock()
    out, status = run_one(lambda *_a: sock, "192.0.2.1", 24, "cat /proc/mtd")
    if (out, status) != ("line1\nline2", 0) or sock.after_marker:
        print(f"  FAIL  run_one byte-split marker: {(out, status)!r}")
        bad += 1
    try:
        run_one(lambda *_a: _ByteSock(), "192.0.2.1", 24, "dmesg '<' -c")
        print("  FAIL  run_one sent a refused command")
        bad += 1
    except ValueError:
        pass
    print(
        "all read/write classifications correct" if not bad else f"{bad} misclassified"
    )
    return 1 if bad else 0


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser(
        description="Drive the RC400L root shell on TCP 24 (read-only)."
    )
    ap.add_argument("--selftest", action="store_true")
    ap.add_argument("--ip", default="192.168.1.1")
    ap.add_argument("--port", type=int, default=24)
    ap.add_argument("--check", action="store_true", help="run one `id; uname -a` probe")
    ap.add_argument("--command", help="run a single command")
    ap.add_argument(
        "--script", type=Path, help="run each non-comment line as a command"
    )
    ap.add_argument("--out-dir", type=Path, help="write NNN-<slug>.txt per command")
    args = ap.parse_args(argv)

    if args.selftest:
        return selftest()

    commands: list[str]
    if args.check:
        commands = ["id; uname -a; cat /proc/mtd"]
    elif args.command:
        commands = [args.command]
    elif args.script:
        commands = [
            ln.rstrip()
            for ln in args.script.read_text(encoding="utf-8").splitlines()
            if ln.strip() and not ln.lstrip().startswith("#")
        ]
    else:
        ap.error("use --selftest, --check, --command or --script")

    # Hard gate: this tool only ever sends read-only commands. There is no
    # override flag -- a write path belongs in a separate, post-backup tool.
    refused = [c for c in commands if not is_read_only(c)]
    if refused:
        for c in refused:
            print(f"refusing (not read-only): {c}", file=sys.stderr)
        return 2

    if args.out_dir:
        args.out_dir.mkdir(parents=True, exist_ok=True)
    rc = 0
    for n, command in enumerate(commands, 1):
        try:
            output, status = run_one(tcp_connect, args.ip, args.port, command)
        except OSError as e:
            print(
                f"error: shell connection to {args.ip}:{args.port} failed: {e}",
                file=sys.stderr,
            )
            return 3
        header = f"$ {command}\n{output}"
        if not args.out_dir:
            print(f"== [{status}] {command}")
            print(output)
        else:
            # A transcript can capture /proc/cmdline (androidboot.serialno),
            # /etc/passwd and any cat'd secret, so create it owner-only from the
            # start rather than at the umask default, and keep it OFF the terminal
            # (scrollback and session logs are not 0600).
            target = args.out_dir / f"{n:03d}-{slug(command)}.txt"
            print(f"== [{status}] {command} -> {target}")
            # O_NOFOLLOW: a symlink planted in --out-dir is refused (ELOOP), never
            # followed to truncate and re-chmod its target. A re-run still
            # overwrites its own earlier transcript (O_TRUNC).
            fd = os.open(
                target, os.O_WRONLY | os.O_CREAT | os.O_TRUNC | os.O_NOFOLLOW, 0o600
            )
            try:
                os.fchmod(fd, 0o600)
            except BaseException:  # an interrupt too: never leak the descriptor
                os.close(fd)
                raise
            with os.fdopen(fd, "w", encoding="utf-8") as fh:
                fh.write(header + f"\n# exit={status}\n")
        if status != 0:
            rc = 1
    return rc


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
