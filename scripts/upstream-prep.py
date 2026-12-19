#!/usr/bin/env python3
"""Stage the [UPSTREAM] patches for submission to EFF (T-OR-166).

Builds a local clone of the pinned upstream under build/upstream-prep (or
--out) and applies a CLEANED copy of every [UPSTREAM] patch in patches/series:
this project's ticket IDs (T-OR-NNN), its PR and review-round references and
the "Ref: Orbic-Rayhunter ..." trailers are removed from commit messages and
code comments, which mean nothing upstream. Nothing in patches/ changes.

`git am` drops the `[UPSTREAM]` subject tag. The cleaned series must build
(`cargo check`, unless --no-check) or the script exits 1. The series is a stack
(the shared analyzer harness builds on the first detectors), so each heuristic
group in GROUPS gets a branch at the series commit of its last patch, for
stacked PRs in series order; docs/UPSTREAM-SUBMISSION.md summarizes them.

Opening the PRs is the human's step (EFF AI policy); this only prepares.

Usage: python3 -I scripts/upstream-prep.py [--out DIR] [--no-check]
       python3 -I scripts/upstream-prep.py --selftest
"""

import os
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# The shared harness every heuristic below builds on.
HARNESS = ["0006", "0011", "0012", "0017", "0018", "0051", "0052", "0058", "0059"]

# Heuristic groups (T-OR-166): name -> patch numbers, in series order.
GROUPS = {
    "reject-cause": ["0007", "0008", "0022", "0053", "0062"],
    "null-integrity": ["0009", "0016"],
    "identity-exposure": ["0013", "0020", "0070", "0085"],
    "rat-downgrade": ["0014"],
    "imsi-paging": ["0015"],
    "cell-consistency": ["0019", "0023", "0063", "0067", "0077"],
    "measurement-anomalies": ["0066", "0069"],
    "pre-security-ueinfo": ["0064"],
    "catcher-score": ["0071"],
    "legacy-2g3g": ["0072", "0073"],
}

REF = re.compile(
    r"T-OR-\d+|(?<!tokio )PR #\d+|\bagy\b|Codex|CodeRabbit|Orbic-Rayhunter|\bpatch(?:es)? \d{4}"
)
TICKET = r"T-OR-\d+(?:\.\.\d+)?"
# A parenthetical holding only local references: "(T-OR-1)", "(T-OR-1, T-OR-2)",
# "(T-OR-171, v2.2.0)", "(Codex/agy, PR #89)", "(PR #83)".
# Removed only when it names a ticket or PR: "(review)" or "(v1.2.3)" alone stay.
LOCAL_PAREN = re.compile(
    r"\s*\((?=[^()]*(?:"
    + TICKET
    + r"|PR #\d+))(?:\s*(?:"
    + TICKET
    + r"|PR #\d+(?:/#\d+)*|v\d+\.\d+\.\d+|Codex|agy|CodeRabbit|review|from|and"
    r"|[/,;]))+\s*\)"
)
# Sentences that point at this project's tickets, reworded by hand. Applied to
# every line (message and diff alike) before the generic rules, so the same
# comment text changes the same way in every patch that quotes it.
REWRITES = [
    (
        "analyzers T-OR-056/T-OR-057 and the RRC half of T-OR-111.",
        "IMSI-paging and RAT-downgrade analyzers and the RRC null-integrity check.",
    ),
    (
        "Relies on the T-OR-110 mobile-identity decoding (patch 0012).",
        "Relies on the mobile-identity decoding added before it.",
    ),
    ("are tracked as T-OR-115", "are left for follow-up,"),
    ("T-OR-115). SIB8 repeats", "follow-up work). SIB8 repeats"),
    ("(the T-OR-112", "(the"),
    (" (T-OR-111 part a)", ""),
    ("part of T-OR-111, so", "part of this check, so"),
    ("is deferred to T-OR-118:", "is left for later:"),
    ("variant is tracked as T-OR-123.", "variant can follow."),
    ("if T-OR-117 lands.", "if MAC decoding lands."),
    (
        "Follow-up to the T-OR-087 permission tightening.",
        "Follow-up to the config.toml permission tightening.",
    ),
    ("Follow-up to T-OR-065.", "Follow-up to the recording-retention change."),
    ("Follow-up to T-OR-082.", "Follow-up to the configurable bind address."),
    ("Follow-up to T-OR-176..178/184:", "Follow-up to the status-screen changes:"),
    (
        "T-OR-197 companion, pulled forward from the v2.2.0 measurement work",
        "Companion to the RustSec dependency refresh, pulled forward from the",
    ),
    ("into v1.10.0. deku reserves", "measurement work. deku reserves"),
    ("T-OR-198 (from the T-OR-104 audit).", "From a security audit:"),
    ("T-OR-126 (cf. EFForg/rayhunter#1139).", "Cf. EFForg/rayhunter#1139."),
    ("before T-OR-126.", "before this change."),
    (
        "T-OR-127 (cf. the EFForg/rayhunter#1185 harness work).",
        "Cf. the EFForg/rayhunter#1185 harness work.",
    ),
    (
        "T-OR-144 and the Wi-Fi OUI heuristic T-OR-159.",
        "planned, as is a Wi-Fi OUI heuristic.",
    ),
    (
        "T-OR-128 (the Marlin reject-cause family, LTE EMM part).",
        "The Marlin reject-cause family, LTE EMM part.",
    ),
    (
        "need legacy decoding and are T-OR-140.",
        "need legacy decoding and are separate.",
    ),
    ("Since T-OR-128 it is", "Since the cause classification it is"),
    ("T-OR-129, fixes EFForg/rayhunter#1129.", "Fixes EFForg/rayhunter#1129."),
    ("`Ml1Measurement` (patch 0018,", "`Ml1Measurement` (added earlier in"),
    ("T-OR-058) delivered", "this series) delivered"),
    ("patch 0048 (T-OR-197),", "an earlier patch in this series,"),
    ("T-OR-171). The label", "this work). The label"),
    ("--- T-OR-171 (first step): ", "--- "),
    ("side of T-OR-136 is", "side of this check is"),
    ("calibration T-OR-157 provides.", "calibration."),
    ("T-OR-171 pairs with", "the security-phase check pairs with"),
    (", for T-OR-135)", ", for the timing-advance check)"),
    (
        "the T-OR-135/T-OR-171 detectors will consume",
        "the timing-advance and security-phase detectors consume",
    ),
    ('T-OR-133 ("post-reselection dominance").', "Post-reselection dominance."),
    ("(the other half of T-OR-133)", "(the other half of this check)"),
    ("(T-OR-135 uses it in an analyzer)", "(the timing-advance analyzer uses it)"),
    ("(calibration is T-OR-157)", "(calibration needs live-network data)"),
]
# A comment line: `//`, `///`, `//!`, a `#` comment (not a Rust attribute
# `#[...]` / `#![...]`), or a `*` / `/*` block line. A block line's `*` is
# followed by whitespace, `/` or the end of the line, so a Rust dereference
# (`*x = ...`) is code, not a comment.
COMMENT = re.compile(r"^(\s*(?://[/!]?|#(?![!\[])|\*(?=\s|/|$)|/\*)\s?)")


def clean_text(line: str) -> str:
    """Remove local references from one line of prose or a comment."""
    s = line
    for old, new in REWRITES:
        s = s.replace(old, new)
    s = LOCAL_PAREN.sub("", s)
    # A ticket inside a parenthetical that also says something: "(v1, T-OR-1)",
    # "(T-OR-1, upstream #756)", "(T-OR-1 forensic profile)", "(x; T-OR-1)".
    s = re.sub(r"\(" + TICKET + r"(?:,|;|:)? ", "(", s)
    s = re.sub(r"(?:,|;) " + TICKET + r"(?=\))", "", s)
    # A message that opens with its ticket: "T-OR-130. The parser ...".
    s = re.sub(r"^" + TICKET + r"(?:, first step)?\.\s+", "", s)
    # A test-section marker: "// --- T-OR-224: the ... ---".
    s = re.sub(r"--- " + TICKET + r": ", "--- ", s)
    # "Review round 2 (PR #82): x" / "v1 (T-OR-128): x" leave "x" / "v1: x".
    s = re.sub(r"Review round \d+:\s*", "", s)
    # "T-OR-128: a ..." at the start of a sentence or comment body.
    m = re.match(r"^(\s*(?://[/!]?|#|\*)?\s*)" + TICKET + r":\s*(\S)(.*)$", s)
    if m:
        s = m.group(1) + m.group(2).upper() + m.group(3)
    return s


def clean_patch(text: str) -> str:
    """Clean a format-patch file: its message, and comment lines of its diff."""
    head, sep, diff = text.partition("\n---\n")
    out = []
    for line in head.split("\n"):
        if re.match(r"^\s*Ref: Orbic-Rayhunter", line):
            continue  # the trailer line goes entirely
        # Every message line: a REWRITES entry may be a continuation line that
        # carries no reference itself.
        cleaned = clean_text(line)
        # A reference alone on a wrapped line leaves its period behind: put the
        # period back on the sentence it ends.
        if (
            cleaned.strip() in (".", ",")
            and line.strip() != cleaned.strip()
            and out
            and out[-1]
        ):
            out[-1] = out[-1].rstrip() + cleaned.strip()
            continue
        out.append(cleaned)
    head = "\n".join(out)
    if not sep:
        return head
    lines = []
    for line in diff.split("\n"):
        prefix, body = line[:1], line[1:]
        # Diff body lines only (context, removed, added), and only comments: the
        # same text must change identically wherever a later patch quotes it.
        if prefix in (" ", "-", "+") and not line.startswith(("---", "+++")):
            # Every comment line, for the same reason (identically in context,
            # removed and added lines, so later patches still apply).
            if COMMENT.match(body):
                body = clean_text(body)
            lines.append(prefix + body)
        else:
            lines.append(line)
    return head + sep + "\n".join(lines)


def run(args, cwd, check=True):
    r = subprocess.run(args, cwd=cwd, text=True, capture_output=True, check=False)
    if check and r.returncode != 0:
        raise SystemExit(f"{' '.join(args)} failed:\n{r.stdout}{r.stderr}")
    return r


def upstream_patches():
    series = os.path.join(ROOT, "patches", "series")
    names = []
    with open(series, encoding="utf-8") as f:
        lines = f.read().splitlines()
    for line in lines:
        line = line.strip()
        if line and not line.startswith("#") and "-UPSTREAM-" in line:
            names.append(line)
    return names


def selftest() -> None:
    cases = {
        "- RAT downgrade detector (T-OR-057)": "- RAT downgrade detector",
        "records must stay intact (T-OR-206).": "records must stay intact.",
        "        // T-OR-128: a non-string severity": "        // A non-string severity",
        "Review round 1 (PR #83): a SIB2 pairs": "a SIB2 pairs",
        "        // v1 (T-OR-128): the full LTE": "        // v1: the full LTE",
        "finish promptly (Codex/agy, PR #89).": "finish promptly.",
        "paired with it (T-OR-171, v2.2.0). Nor": "paired with it. Nor",
        "no reference here (cf. RFC 9110)": "no reference here (cf. RFC 9110)",
    }
    cases.update(
        {
            "(0xb061/0xb167/0xb168, for T-OR-135). Opt-in": "(0xb061/0xb167/0xb168, for the timing-advance check). Opt-in",
            '+//! replaced (T-OR-133, "post-reselection dominance").': '+//! replaced ("post-reselection dominance").',
            "+/// A RACH attempt log (`0xb062`, T-OR-135).": "+/// A RACH attempt log (`0xb062`).",
            "T-OR-130. The ML1 parser": "The ML1 parser",
            "+    // --- T-OR-224: the SIB2 fingerprint ---": "+    // --- the SIB2 fingerprint ---",
            "be sent (found in a device test; T-OR-222).": "be sent (found in a device test).",
            "(I/O safety, tokio PR #8587)": "(I/O safety, tokio PR #8587)",
            "kept as is (review) and (v1.2.3), here": "kept as is (review) and (v1.2.3), here",
        }
    )
    for given, want in cases.items():
        got = clean_text(given)
        assert got == want, (given, got, want)
    patch = (
        "Subject: [PATCH] [UPSTREAM] analysis: x (T-OR-1)\n\nBody (T-OR-1).\n"
        "Ref: Orbic-Rayhunter T-OR-1.\n---\n"
        " a.rs | 1 +\n"
        "@@ -1 +1,2 @@\n fn x() {}\n+// T-OR-1: why\n-// gone (T-OR-2)\n"
        '+let s = "T-OR-3";\n'
    )
    got = clean_patch(patch)
    # A REWRITES continuation line carries no reference of its own and is still
    # rewritten, so the sentence it ends stays whole.
    cont = clean_patch(
        "Subject: x\n\nT-OR-197 companion, pulled forward from the v2.2.0 measurement work\n"
        "into v1.10.0. deku reserves\n---\n"
    )
    assert "into v1.10.0" not in cont and "measurement work. deku" in cont, cont
    lone = clean_patch(
        "Subject: x\n\nblocks the identity-disclosure detector\n(T-OR-054).\n---\n"
    )
    assert "detector.\n" in lone and "\n.\n" not in lone, lone
    assert "Ref: Orbic" not in got and "(T-OR-1)" not in got, got
    assert "+// Why" in got and "-// gone\n" in got, got
    assert '+let s = "T-OR-3";' in got, "code is never rewritten"
    # A dereference is code, not a block-comment line; a real block line is.
    deref = clean_patch(
        "Subject: x\n\nBody.\n---\n"
        '+    *s = "done (T-OR-4)";\n'
        "+ * block comment (T-OR-5)\n"
        "+ *\n"
    )
    assert '+    *s = "done (T-OR-4)";' in deref, deref
    assert "+ * block comment\n" in deref, deref
    print("selftest: ok")


def main(argv) -> int:
    if argv == ["--selftest"]:
        selftest()
        return 0
    out = os.path.join(ROOT, "build", "upstream-prep")
    check = True
    args = list(argv)
    while args:
        a = args.pop(0)
        if a == "--out" and args:
            out = os.path.abspath(args.pop(0))
        elif a == "--no-check":
            check = False
        else:
            print(
                "usage: upstream-prep.py [--out DIR] [--no-check] | --selftest",
                file=sys.stderr,
            )
            return 2
    if os.path.lexists(out):
        print(f"error: {out} exists; remove it first", file=sys.stderr)
        return 2
    upstream = os.path.join(ROOT, "upstream")
    tag = run(["git", "describe", "--tags", "--exact-match"], upstream).stdout.strip()
    run(["git", "clone", "-q", "--no-hardlinks", upstream, out], ROOT)
    run(["git", "checkout", "-q", "-b", "upstream-ready/series", tag], out)
    for k, v in (("user.name", "DoubleGate"), ("user.email", "noreply@localhost")):
        run(["git", "config", k, v], out)

    names = upstream_patches()
    staging = tempfile.mkdtemp(prefix="upstream-prep-")
    try:
        residual = []
        number_to_commit = {}
        for name in names:
            with open(os.path.join(ROOT, "patches", name), encoding="utf-8") as f:
                text = f.read()
            cleaned = clean_patch(text)
            for i, line in enumerate(cleaned.split("\n")):
                if REF.search(line) and not line.startswith(("+++", "---")):
                    residual.append(f"{name[:4]}:{i + 1}: {line.strip()[:120]}")
            path = os.path.join(staging, name)
            with open(path, "w", encoding="utf-8") as f:
                f.write(cleaned)
            r = run(
                ["git", "am", "-q", "--committer-date-is-author-date", path],
                out,
                check=False,
            )
            if r.returncode != 0:
                run(["git", "am", "--abort"], out, check=False)
                raise SystemExit(
                    f"{name}: does not apply once cleaned:\n{r.stdout}{r.stderr}"
                )
            number_to_commit[name[:4]] = run(
                ["git", "rev-parse", "HEAD"], out
            ).stdout.strip()
    finally:
        shutil.rmtree(staging, ignore_errors=True)
    print(f"series: {len(names)} [UPSTREAM] patches applied cleaned on {tag}")
    print(f"residual references for a hand edit: {len(residual)}")
    for r in residual:
        print(f"  {r}")

    def cargo_check(cwd):
        if not check:
            return "not checked"
        web = os.path.join(cwd, "daemon", "web", "build")
        os.makedirs(web, exist_ok=True)
        for n in ("rayhunter_orca_only.png", "rayhunter_text.png", "favicon.png"):
            open(os.path.join(web, n), "ab").close()
        with open(os.path.join(web, "index.html.gz"), "wb") as f:
            # An empty gzip stream (20 bytes).
            f.write(bytes.fromhex("1f8b080000000000000303000000000000000000"))
        env = dict(
            os.environ,
            CARGO_TARGET_DIR=os.path.join(ROOT, "build", "upstream-prep-target"),
        )
        try:
            r = subprocess.run(
                [
                    "cargo",
                    "check",
                    "--locked",
                    "-q",
                    "-p",
                    "rayhunter",
                    "-p",
                    "rayhunter-daemon",
                    "-p",
                    "rayhunter-check",
                    "--all-targets",
                ],
                cwd=cwd,
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )
        finally:
            # The placeholder web files are not part of any branch, whatever happens.
            shutil.rmtree(web, ignore_errors=True)
        if r.returncode != 0:
            # Why it failed, not just that it did.
            print((r.stdout + r.stderr)[-4000:], file=sys.stderr)
            return "does not build"
        return "builds"

    built = cargo_check(out)
    print(f"series branch: upstream-ready/series ({built})")
    if built == "does not build":
        print("error: the cleaned series does not build", file=sys.stderr)
        return 1
    # The series is a stack: the shared harness patches build on the first
    # detectors, so no group stands alone on the tag. Each group gets a branch
    # at the series commit of its last patch, for stacked PRs in series order.
    order = list(number_to_commit)
    for group, numbers in GROUPS.items():
        missing = [n for n in HARNESS + numbers if n not in number_to_commit]
        if missing:
            print(
                f"error: group {group}: patch(es) {', '.join(missing)} not [UPSTREAM]",
                file=sys.stderr,
            )
            return 1
        last = max(numbers, key=order.index)
        run(
            ["git", "branch", "-q", f"upstream-ready/{group}", number_to_commit[last]],
            out,
        )
        below = order.index(last) + 1
        print(
            f"group {group} ({', '.join(numbers)}): upstream-ready/{group}, {below} commits on the tag"
        )
    run(["git", "checkout", "-q", "upstream-ready/series"], out)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
