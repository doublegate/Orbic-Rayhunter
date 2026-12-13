# Release Process

## Versioning

SemVer. Until v1.0.0, minor versions mark phase completions (see [ROADMAP.md](../ROADMAP.md)).
The project version is `workspace.package.version` in `Cargo.toml`; the upstream pin is part of
every release note.

## Checklist (fail closed)

1. Clean tree on `main`, CI green on the release commit (all jobs ran their real gate).
2. `cargo fmt --all --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.
3. `scripts/apply-patches.sh` and `scripts/build.sh firmware` succeed locally, then
   `scripts/daemon-audit.sh list && scripts/daemon-audit.sh guard && scripts/daemon-audit.sh audit`
   passes against the staged workspace on the release commit, and so does `cargo audit
   --deny warnings` at the repository root (the host crates), both run the same day. A PR that
   does not touch the dependencies skips `daemon-audit` and `cargo-audit`, so an advisory
   published since the last weekly run would otherwise reach the release. Any finding stops the
   release until it is fixed (or, for the daemon, added with a reason to
   `.github/daemon-audit-ignore.txt`). The host crates have no exception list: a host finding
   with no upstream fix is either resolved by replacing the crate or waived for this release
   only, in writing, in the release notes with the advisory ID and the reason. Also check that no
   `security`-labelled issue from a failed scheduled run is still open.
4. **Bump the version before building the release candidate.** Set `workspace.package.version`
   in `Cargo.toml` (and the `orx-cli` entry in `Cargo.lock`) to `X.Y.Z` in the release PR, then
   build the RC from that commit. Step 10 ships the tested RC, so anything the build takes from
   the version must already be right in it: from v2.2.0, `scripts/build.sh` bakes the version into
   the daemon (`ORX_RELEASE_VERSION`, shown beside the web UI logo and reported as
   `runtime_metadata.release_version` in `/api/system-stats`), and an RC built before the bump
   would ship showing the previous version.
5. On-device verification on `ORB400L_V1.2.0_BVZRT` per [TESTING.md](TESTING.md) smoke list,
   including a reboot and an uninstall/restore rehearsal for releases that change the install.
   From v2.2.0 the smoke list includes the version check: the RC must report the version about to
   be tagged.
6. `CHANGELOG.md`: rename `[Unreleased]` to `[X.Y.Z] - YYYY-MM-DD`; README support matrix and
   `PROJECT-STATUS.md` updated.
7. Tag does not already exist (`git tag -l vX.Y.Z`, `gh release view vX.Y.Z`).
8. Annotated tag with summary, key changes, upstream pin, test evidence:
   `git tag -a vX.Y.Z -F notes.txt`, then push the tag; `release.yml` builds a draft release and attaches
   `orx`, `rayhunter-daemon`, `rootshell` and `SHA256SUMS`.
9. Verify the draft release's assets and checksums.
10. **The released daemon is the tested daemon.** `release.yml` rebuilds `rayhunter-daemon` from
   the tag (it reproduces a build only to within a few hundred bytes, see
   `re/notes/reproducible-build.md`) and creates the release as a **draft**. While it is a
   draft, compare the asset's SHA-256 with the daemon that passed on-device verification (and
   the soak, when the release has one; for v1.10.0 that is `23708040...`, the re-soaked build,
   recorded in `PROJECT-STATUS.md`). If they differ, replace the draft's asset with the tested
   build: copy it to a file named exactly `rayhunter-daemon` (`gh` names an asset after the
   file's basename, so any other name adds a second asset instead of replacing it), run
   `gh release upload vX.Y.Z rayhunter-daemon --clobber`, then regenerate and re-upload `SHA256SUMS`,
   and say in the notes which build shipped and why; never ship an untested daemon under a
   tested version. Then publish: `gh release edit vX.Y.Z --draft=false`.

A published version is immutable: fix forward with a new patch version.

## Release notes (robust, comprehensive, technically detailed)

Every release's notes have two parts, assembled by `release.yml`:

1. **The CHANGELOG section for the version** (human-written). This must be comprehensive, not a
   one-liner: a short overview paragraph (what the release is, the upstream pin, whether it
   touches the device) followed by the full `Added` / `Changed` / `Fixed` / `Security` /
   `Removed` breakdown with enough technical detail that a reader understands each change and its
   rationale. Write it as you land the work (the `[Unreleased]` discipline), so the release is
   just a rename.
2. **An auto-generated technical appendix** (by `release.yml`): a release-asset table with each
   file's target/role, size and SHA-256; build provenance (tagged commit, upstream pin, Rust
   toolchain); and pointers to install/scope/backup/security docs and the full changelog. This
   guarantees the asset, checksum and provenance detail is present on every release without
   hand-assembly.

The annotated tag (step 8) carries its own standalone summary + key changes + upstream pin +
test evidence. Keep all three consistent. For a release that changes the install, also document
install steps, the platform/support matrix, known issues and upgrade/rollback notes in the
notes body.
