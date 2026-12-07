# Errata — orbic-soc-identity-2026-12-06 (2026-12-07)

Dated corrections to [`orbic-soc-identity-2026-12-06.md`](orbic-soc-identity-2026-12-06.md), raised
in the PR #62 review and not fixed before that file merged. Per the `ref-docs/` immutability rule the
original is left intact; this supplement supersedes the parts named below. The conclusion stands: the
SoC is **MDM9207** (socinfo `machine` and the USB descriptor), and the project uses that name.

## Erratum 1 — the "reverted rename" history (supersedes original lines 4-7 and 44)

The original says a same-day rename to MDM9607 "was reverted" and that the note "supersedes the
withdrawn `orbic-soc-mdm9607-errata` note". That history never reached this repository's commit
history: no commit on any branch contains `ref-docs/orbic-soc-mdm9607-errata-2026-12-06.md`, and
neither `docs/DEVICE-PROFILE.md` nor `README.md` ever said MDM9607 in a commit (checked with
`git log --all` and `git log -S MDM9607` on 2026-12-07). The MDM9607 wording existed only in
unmerged work on the PR #62 branch, which was squash-merged without it. Read the original as: the
project considered relabelling the SoC MDM9607 and decided against it; there is no withdrawn note to
look for.

## Erratum 2 — what `mdm9607` in `uname` is (supersedes original line 29)

The original calls `mdm9607` in `uname -a` (`Linux mdm9607 3.18.48 ... armv7l`) "the kernel's
machine/CONFIG label". It is the **nodename / hostname** (`uname -n`, from `/etc/hostname` or the
kernel's default hostname), not the machine field: `uname -m` is `armv7l`.
[`docs/DEVICE-PROFILE.md`](../docs/DEVICE-PROFILE.md) already records it as `hostname mdm9607`. This
strengthens the original's argument (a hostname is an even weaker identity source than a kernel
machine string); the decision is unchanged.

## Erratum 3 — the `:24` shell used for the read (clarifies original line 9)

The socinfo values were read over the `:24` root shell on 2026-12-06, while the same day's status
records `:24` closed (the post-install `orx check`; see the v1.7.0 entry in
[`PROJECT-STATUS.md`](../PROJECT-STATUS.md) Status history). That listener is not reboot-persistent:
it is opened for a maintenance session and gone after the next reboot. The two records therefore
describe different moments of the day, not a contradiction; the original does not record the order,
so treat `:24` as closed only where an `orx check` after the session says so.
