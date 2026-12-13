#!/usr/bin/env bash
# Build the patched Rayhunter daemon (and rootshell) for the Orbic (armv7 musl).
#
# Usage: scripts/build.sh [devel|firmware]
#   devel    (default) "firmware-devel" profile, rustcrypto TLS backend. Pure Rust,
#            needs only rustup + npm. Fast to iterate; larger, unstripped binary.
#   firmware production "firmware" profile with post-quantum TLS, matching the
#            upstream release build. Built inside the messense/rust-musl-cross
#            container (the same one upstream uses) for a reproducible result;
#            needs docker (or podman) + npm. See docs/BUILD.md.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
profile="${1:-devel}"
tree="$root/build/rayhunter"
target=armv7-unknown-linux-musleabihf

"$root/scripts/apply-patches.sh" "$tree"

# The overlay's release version (workspace.package.version in Cargo.toml) is
# baked into the daemon and shown beside the web UI logo (T-OR-209). It is read
# from the `version` key of [workspace.package] only; the release process bumps
# it before the release candidate is built. An invalid version fails the build
# here rather than silently leaving the web UI without a version.
ORX_RELEASE_VERSION="$(awk '
    /^\[/ { in_pkg = ($0 == "[workspace.package]"); next }
    in_pkg && /^version[[:space:]]*=/ {
        sub(/^version[[:space:]]*=[[:space:]]*"/, ""); sub(/".*$/, ""); print; exit
    }' "$root/Cargo.toml")"
# The same rule the daemon applies (release_version_from): digits and dots,
# optionally a -suffix of letters, digits, dots or hyphens, at most 32
# characters. The daemon would silently drop anything else.
valid=1
core=${ORX_RELEASE_VERSION%%-*}
suffix=
case $ORX_RELEASE_VERSION in *-*) suffix=${ORX_RELEASE_VERSION#*-} ;; esac
case $core in '' | *[!0-9.]* | .* | *. | *..*) valid=0 ;; esac
case $ORX_RELEASE_VERSION in *-*) case $suffix in '' | *[!0-9A-Za-z.-]*) valid=0 ;; esac ;; esac
[ "${#ORX_RELEASE_VERSION}" -le 32 ] || valid=0
if [ "$valid" -ne 1 ]; then
    echo "error: no valid [workspace.package] version in $root/Cargo.toml: '$ORX_RELEASE_VERSION'" >&2
    exit 4
fi
export ORX_RELEASE_VERSION
echo "release version: $ORX_RELEASE_VERSION"

cd "$tree"
rustup toolchain install   # honours the upstream rust-toolchain.toml
rustup target add "$target"

npm install
npm run build -w daemon/web

mkdir -p "$root/dist"

case "$profile" in
    devel)
        cargo build-daemon-firmware-devel
        cargo build-rootshell-firmware-devel
        out="target/$target/firmware-devel"
        cp "$out/rayhunter-daemon" "$out/rootshell" "$root/dist/"
        ;;
    firmware)
        # Reproducible production build in the same cross container upstream uses
        # (post-quantum TLS needs an arm-linux-musleabihf C toolchain). The web UI
        # is already built on the host above; the container only runs cargo. The
        # target dir is a scratch path OUTSIDE the tree so the container's
        # root-owned artifacts never land in build/rayhunter.
        engine="$(command -v docker || command -v podman || true)"
        if [ -z "$engine" ]; then
            echo "error: firmware profile needs docker or podman (see docs/BUILD.md)" >&2
            exit 3
        fi
        # Pin the build image by digest so the production build is reproducible and
        # not silently re-tagged upstream (override with ORX_MUSL_CROSS_IMAGE). Update
        # the digest deliberately and record it; see re/notes/reproducible-build.md.
        image="${ORX_MUSL_CROSS_IMAGE:-messense/rust-musl-cross:armv7-musleabihf@sha256:dd494898259cf6981f9832bfd4437ddfc8393605164b3c242e4efe8a6bc30dfb}"
        tgt="$(mktemp -d "${TMPDIR:-/tmp}/orx-firmware.XXXXXX")"
        # The target dir holds a multi-GB cross-compile tree; always remove it on
        # exit. The container runs as root, so it chowns /target back to the host
        # user as its last step, otherwise this rm could not delete it.
        trap 'rm -rf "$tgt" 2>/dev/null || true' EXIT
        # HOST_UID/HOST_GID are passed into the container with -e and expand in
        # the container's shell (the final chown returns /target to the host user
        # so the trap can delete it), not in this single-quoted host string.
        # shellcheck disable=SC2016
        "$engine" run --rm \
            -v "$tree":/work -v "$tgt":/target -e CARGO_TARGET_DIR=/target \
            -e HOST_UID="$(id -u)" -e HOST_GID="$(id -g)" -e ORX_RELEASE_VERSION -w /work \
            "$image" \
            bash -lc 'rustup target add armv7-unknown-linux-musleabihf >/dev/null 2>&1; cargo build-daemon-firmware && cargo build-rootshell-firmware && chown -R "$HOST_UID:$HOST_GID" /target'
        out="$tgt/$target/firmware"
        cp "$out/rayhunter-daemon" "$out/rootshell" "$root/dist/"
        ;;
    *)
        echo "error: unknown profile '$profile' (expected devel|firmware)" >&2
        exit 2
        ;;
esac

(cd "$root/dist" && sha256sum rayhunter-daemon rootshell > SHA256SUMS)
echo "artifacts in $root/dist:"
cat "$root/dist/SHA256SUMS"
