#!/usr/bin/env bash
# Exercise edl-restore.sh and edl-backup-oob.sh against stub tools. No device, loader or QFirehose is
# needed: the scripts run from a copy whose map is shrunk to one block per partition.
set -euo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/repo/scripts" "$T/bin" "$T/loaders" "$T/backup" "$T/edl/edlclient/Library"
cp "$REPO"/scripts/edl-{lib,restore,backup-oob}.sh "$T/repo/scripts/"
echo programmer > "$T/loaders/fhprg_9x07_factory.mbn"
echo streaming > "$T/loaders/enprg_peek.bin"
sha() { sha256sum "$1" | cut -d' ' -f1; }
cat >> "$T/repo/scripts/edl-lib.sh" <<EOF
i=0; for n in \$(printf '%s\n' "\${!EDL_PART[@]}" | sort); do EDL_PART[\$n]=\$i:1; i=\$((i + 1)); done
EDL_SHA_FIREHOSE=$(sha "$T/loaders/fhprg_9x07_factory.mbn")
EDL_SHA_STREAMING=$(sha "$T/loaders/enprg_peek.bin")
EOF
# shellcheck source=scripts/edl-lib.sh
. "$T/repo/scripts/edl-lib.sh"

cat > "$T/bin/lsusb" <<'EOF'
#!/bin/sh
echo "Bus 001 Device 002: ID ${STUB_USB:-05c6:9008} Qualcomm"
EOF
cat > "$T/loaders/QFirehose_nippynetworks_fbbb4fee" <<'EOF'
#!/bin/sh
cp -R "$2" "$STUB_PKG"
[ -n "${STUB_QF_SILENT:-}" ] || echo "Upgrade module successfully"
exit "${STUB_QF_RC:-0}"
EOF
echo '# ORX_RAWOOB' > "$T/edl/edlclient/Library/streaming_client.py"
cat > "$T/edl/edl.py" <<'EOF'
import os, sys
if sys.argv[1] == "printgpt":
    print(open(os.environ["STUB_MAP"]).read())
else:
    name = os.path.basename(sys.argv[3]).split(".")[0]
    short = name == os.environ.get("STUB_SHORT")
    open(sys.argv[3], "wb").write(bytes(278528 - short))
    if name != os.environ.get("STUB_NODONE"):
        print("RAWOOB done")
EOF
chmod +x "$T/bin/lsusb" "$T/loaders/QFirehose_nippynetworks_fbbb4fee"
for n in "${!EDL_PART[@]}"; do
  head -c "$EDL_BLOCK_BYTES" /dev/zero > "$T/backup/${n,,}.bin"
  printf '%s %08x %08x x 0\n' "$n" $((${EDL_PART[$n]%%:*} * EDL_BLOCK_BYTES)) "$EDL_BLOCK_BYTES"
done > "$T/map"
echo bootdata | dd of="$T/backup/boot.bin" conv=notrunc status=none
(cd "$T/backup" && sha256sum ./*.bin > SHA256SUMS)
export PATH="$T/bin:$PATH" ORX_EDL_LOADERS="$T/loaders" STUB_PKG="$T/pkg" STUB_MAP="$T/map"

fails=0
check() {   # <description> <expected rc> <expected output> <command...>
  local what="$1" want="$2" text="$3" rc=0 out
  shift 3
  rm -rf "$T/pkg"
  out="$("$@" 2>&1 </dev/null)" || rc=$?
  if [ "$rc" -eq "$want" ] && grep -qF -- "$text" <<<"$out"; then echo "ok   $what"
  else echo "FAIL $what (rc=$rc)"; echo "$out"; fails=$((fails + 1)); fi
}
not_flashed() {
  if [ -e "$T/pkg" ]; then echo "FAIL $1: QFirehose was run"; fails=$((fails + 1)); fi
}
R="$T/repo/scripts/edl-restore.sh"
refuse() { check "$@"; not_flashed "$1"; }

check "boot restores" 0 "reported success for boot" "$R" boot "$T/backup" --yes
cmp "$T/pkg/update/firehose/image.bin" "$T/backup/boot.bin" || fails=$((fails + 1))
start=$((${EDL_PART[boot]%%:*} * 64))
if [ "$(grep -c "num_partition_sectors=\"64\" .*start_sector=\"$start\"" "$T/pkg/update/firehose/rawprogram_nand_restore.xml")" -ne 2 ]; then
  echo "FAIL wrong range in the rawprogram XML"; fails=$((fails + 1))
fi
check "missing success line is a failure" 1 "did not report success" env STUB_QF_SILENT=1 "$R" boot "$T/backup" --yes
check "QFirehose exit status is kept" 1 "QFirehose failed" env STUB_QF_RC=3 "$R" boot "$T/backup" --yes
refuse "no arguments" 2 "Usage" "$R"
refuse "no confirmation" 1 "aborted" "$R" boot "$T/backup"
refuse "not in EDL" 1 "not in EDL" env STUB_USB=05c6:f626 "$R" boot "$T/backup" --yes
refuse "NV refused" 1 "out of scope" "$R" EFS2 "$T/backup" --unproven --yes
refuse "bad-block partition refused" 1 "bad blocks" "$R" modem "$T/backup" --unproven --yes
refuse "untested partition needs the flag" 1 "--unproven" "$R" aboot "$T/backup" --yes
refuse "unknown partition" 1 "unknown partition" "$R" ../x "$T/backup" --yes
cp -R "$T/backup" "$T/b2"; echo x >> "$T/b2/sbl.bin"
refuse "damaged backup of another partition" 1 "failed verification" "$R" boot "$T/b2" --yes
cp "$T/backup/sbl.bin" "$T/b2/"; grep -v misc.bin "$T/backup/SHA256SUMS" > "$T/b2/SHA256SUMS"
refuse "incomplete backup" 1 "misc.bin is not in" "$R" boot "$T/b2" --yes
echo short > "$T/b2/boot.bin"; (cd "$T/b2" && sha256sum ./*.bin > SHA256SUMS)
refuse "wrong image size" 1 "expected" "$R" boot "$T/b2" --yes
mkdir "$T/l2"; cp "$T"/loaders/* "$T/l2/"; echo x >> "$T/l2/fhprg_9x07_factory.mbn"
refuse "altered programmer" 1 "SHA256 mismatch" env ORX_EDL_LOADERS="$T/l2" "$R" boot "$T/backup" --yes

B="$T/repo/scripts/edl-backup-oob.sh"
check "backup needs ORX_EDL_CLONE" 1 "set ORX_EDL_CLONE" "$B" "$T/o0"
export ORX_EDL_CLONE="$T/edl"
check "backup completes" 0 "captured 17 partitions" "$B" "$T/o1"
[ "$(wc -l < "$T/o1/SHA256SUMS")" -eq 17 ] || { echo "FAIL manifest count"; fails=$((fails + 1)); }
check "existing output refused" 1 "already exists" "$B" "$T/o1"
check "short capture fails" 1 "failed: boot" env STUB_SHORT=boot "$B" "$T/o2"
[ ! -e "$T/o2/SHA256SUMS" ] || { echo "FAIL manifest written over a partial capture"; fails=$((fails + 1)); }
check "missing completion line fails" 1 "failed: TZ" env STUB_NODONE=TZ "$B" "$T/o3"
grep -v '^modem' "$T/map" > "$T/map2"
check "changed partition map refused" 1 "does not match" env STUB_MAP="$T/map2" "$B" "$T/o4"

[ "$fails" -eq 0 ] || { echo "$fails failure(s)"; exit 1; }
echo "all EDL script tests passed"
