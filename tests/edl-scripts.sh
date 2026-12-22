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
fails=0
bad() { echo "FAIL $*"; fails=$((fails + 1)); }

# The real map: contiguous from block 0, 2048 blocks (512 MiB), boot at sector 6080 for 1984.
(
  # shellcheck source=scripts/edl-lib.sh
  . "$REPO/scripts/edl-lib.sh"
  next=0
  while IFS=: read -r start count; do
    [ "$start" -eq "$next" ] || { echo "gap or overlap at block $start"; exit 1; }
    next=$((start + count))
  done < <(printf '%s\n' "${EDL_PART[@]}" | sort -n)
  # The unit's own table, as printed by edl.py printgpt.
  while read -r name offset length _; do
    [ "${EDL_PART[$name]}" = "$((16#$offset / EDL_BLOCK_BYTES)):$((16#$length / EDL_BLOCK_BYTES))" ] \
      || { echo "$name differs from the device's table"; exit 1; }
  done <<'EOF'
SBL 00000000 00280000 0xff/0x1/0x0 0
MIBIB 00280000 00280000 0xff/0x1/0xff 0
EFS2 00500000 00C00000 0xff/0x1/0xff 0
dynamic_nv 01100000 00140000 0xff/0x1/0xff 0
efs2_bak 01240000 00140000 0xff/0x1/0x0 0
TZ 01380000 00240000 0xff/0x1/0x0 0
RPM 015C0000 000C0000 0xff/0x1/0x0 0
aboot 01680000 00140000 0xff/0x1/0x0 0
boot 017C0000 007C0000 0xff/0x1/0x0 0
SCRUB 01F80000 000C0000 0xff/0x1/0x0 0
modem 02040000 037C0000 0xff/0x1/0x0 0
misc 05800000 000C0000 0xff/0x1/0x0 0
recovery 058C0000 007C0000 0xff/0x1/0x0 0
usrdata 06080000 018C0000 0xff/0x1/0x0 0
recoveryfs 07940000 018C0000 0xff/0x1/0x0 0
sec 09200000 00080000 0xff/0x1/0x0 0
system 09280000 16D80000 0xff/0x1/0x0 0
EOF
  [ "$next" -eq 2048 ] && [ ${#EDL_PART[@]} -eq 17 ] && [ "${EDL_PART[boot]}" = 95:31 ] \
    && [ $((95 * EDL_PAGES_PER_BLOCK)) -eq 6080 ] && [ $((31 * EDL_PAGES_PER_BLOCK)) -eq 1984 ]
) || bad "the real partition map is inconsistent"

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
[ -z "${STUB_TWO:-}" ] || echo "Bus 001 Device 003: ID 05c6:9008 Qualcomm"
EOF
cat > "$T/loaders/QFirehose_nippynetworks_fbbb4fee" <<'EOF'
#!/bin/sh
[ "$1" = -f ] && [ "$3" = -n ] && [ -d "$2/update/firehose" ] || { echo "bad arguments: $*"; exit 9; }
cp -R "$2" "$STUB_PKG"
[ -n "${STUB_QF_SILENT:-}" ] || echo "Upgrade module successfully"
exit "${STUB_QF_RC:-0}"
EOF
echo '# ORX_RAWOOB' > "$T/edl/edlclient/Library/streaming_client.py"
cat > "$T/edl/edl.py" <<'EOF'
import os, sys
assert "--memory=nand" in sys.argv and any(a.startswith("--loader=") for a in sys.argv)
if sys.argv[1] == "printgpt":
    print(open(os.environ["STUB_MAP"]).read())
    sys.exit(int(os.environ.get("STUB_GPT_RC", "0")))
else:
    name = os.path.basename(sys.argv[3]).split(".")[0]
    start = [int(l.split()[1], 16) // 262144 for l in open(os.environ["STUB_MAP"]) if l.split()[:1] == [name]]
    assert sys.argv[1] == "r" and os.environ.get("ORX_RAWOOB") == "1" and sys.argv[2] == f"{start[0]}:1"
    short = name == os.environ.get("STUB_SHORT")
    open(sys.argv[3], "wb").write(bytes(278528 - short))
    if name != os.environ.get("STUB_NODONE"):
        print("RAWOOB done: " + sys.argv[3])
EOF
chmod +x "$T/bin/lsusb" "$T/loaders/QFirehose_nippynetworks_fbbb4fee"
for n in "${!EDL_PART[@]}"; do
  head -c "$EDL_BLOCK_BYTES" /dev/zero > "$T/backup/${n,,}.bin"
  printf '%-16s\t%08X\t%08X\t0xff/0x1/0x0\t0\n' "$n" $((${EDL_PART[$n]%%:*} * EDL_BLOCK_BYTES)) "$EDL_BLOCK_BYTES"
done > "$T/map"
echo bootdata | dd of="$T/backup/boot.bin" conv=notrunc status=none
(cd "$T/backup" && sha256sum ./*.bin > SHA256SUMS)
export PATH="$T/bin:$PATH" TMPDIR="$T" ORX_EDL_LOADERS="$T/loaders" STUB_PKG="$T/pkg" STUB_MAP="$T/map"
export ORX_QFIREHOSE="$T/loaders/QFirehose_nippynetworks_fbbb4fee"
unset ORX_EDL_CLONE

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
cmp "$T/pkg/update/firehose/image.bin" "$T/backup/boot.bin" || bad "wrong image staged"
cmp "$T/pkg/update/firehose/prog_nand_firehose_9x07.mbn" "$T/loaders/fhprg_9x07_factory.mbn" || bad "programmer not staged"
start=$((${EDL_PART[boot]%%:*} * 64))
if [ "$(grep -c "num_partition_sectors=\"64\" .*start_sector=\"$start\"" "$T/pkg/update/firehose/rawprogram_nand_restore.xml")" -ne 2 ]; then
  echo "FAIL wrong range in the rawprogram XML"; fails=$((fails + 1))
fi
check "SCRUB restores from scrub.bin" 0 "reported success for SCRUB" "$R" SCRUB "$T/backup" --yes
check "missing success line is a failure" 1 "did not report success" env STUB_QF_SILENT=1 "$R" boot "$T/backup" --yes
check "QFirehose exit status is kept" 1 "QFirehose failed" env STUB_QF_RC=3 "$R" boot "$T/backup" --yes
refuse "no arguments" 2 "Usage" "$R"
refuse "no confirmation" 1 "aborted" "$R" boot "$T/backup"
refuse "not in EDL" 1 "not in EDL" env STUB_USB=05c6:f626 "$R" boot "$T/backup" --yes
for p in "${!EDL_PART[@]}"; do
  case "$p" in boot | SCRUB) ;; *) refuse "$p refused" 1 "refusing $p" "$R" "$p" "$T/backup" --yes ;; esac
done
yes_prompt() { printf 'y\n' | "$R" scrub "$T/backup"; }
check "confirmation at the prompt" 0 "reported success for SCRUB" yes_prompt
refuse "two devices in EDL" 1 "2 devices are in EDL" env STUB_TWO=1 "$R" boot "$T/backup" --yes
refuse "empty partition" 1 "unknown partition ''" "$R" "" "$T/backup" --yes
refuse "unknown partition" 1 "unknown partition" "$R" ../x "$T/backup" --yes
cp -R "$T/backup" "$T/b2"; echo x | dd of="$T/b2/sbl.bin" conv=notrunc status=none
refuse "damaged backup of another partition" 1 "failed verification" "$R" boot "$T/b2" --yes
cp "$T/backup/sbl.bin" "$T/b2/"; grep -v misc.bin "$T/backup/SHA256SUMS" > "$T/b2/SHA256SUMS"
refuse "incomplete backup" 1 "no checksum record for misc.bin" "$R" boot "$T/b2" --yes
(cat "$T/b2/SHA256SUMS"; echo '# misc.bin') > "$T/m"; cp "$T/m" "$T/b2/SHA256SUMS"
refuse "name in a comment is not a record" 1 "no checksum record for misc.bin" "$R" boot "$T/b2" --yes
sed 's/  .\/misc.bin/  misc.bin extra/' "$T/backup/SHA256SUMS" > "$T/b2/SHA256SUMS"
refuse "extended file name is not a record" 1 "no checksum record for misc.bin" "$R" boot "$T/b2" --yes
: > "$T/b2/misc.bin"; (cd "$T/b2" && sha256sum ./*.bin > SHA256SUMS)
refuse "truncated image of another partition" 1 "expected" "$R" boot "$T/b2" --yes
mkdir "$T/l2"; cp "$T"/loaders/* "$T/l2/"; echo x >> "$T/l2/fhprg_9x07_factory.mbn"
refuse "altered programmer" 1 "SHA256 mismatch" env ORX_EDL_LOADERS="$T/l2" "$R" boot "$T/backup" --yes

cp -R "$T/backup" "$T/b3"
{ echo '# old boot.bin'; sed -E 's/^[0-9a-f]{64}/\U&/' "$T/backup/SHA256SUMS"; } > "$T/b3/SHA256SUMS"
check "comments and uppercase checksums are accepted" 0 "reported success for boot" "$R" boot "$T/b3" --yes

B="$T/repo/scripts/edl-backup-oob.sh"
check "backup needs ORX_EDL_CLONE" 1 "set ORX_EDL_CLONE" "$B" "$T/o0"
export ORX_EDL_CLONE="$T/edl"
check "backup completes" 0 "captured 17 partitions" "$B" "$T/o1"
[ "$(stat -c%a "$T/o1" "$T/o1/EFS2.rawoob.bin" | tr '\n' ' ')" = "700 600 " ] || bad "capture is readable by others"
[ "$(wc -l < "$T/o1/SHA256SUMS")" -eq 17 ] || { echo "FAIL manifest count"; fails=$((fails + 1)); }
check "existing output refused" 1 "already exists" "$B" "$T/o1"
check "short capture fails" 1 "capture of boot failed" env STUB_SHORT=boot "$B" "$T/o2"
[ ! -e "$T/o2/SHA256SUMS" ] || { echo "FAIL manifest written over a partial capture"; fails=$((fails + 1)); }
check "missing completion line fails" 1 "capture of TZ failed" env STUB_NODONE=TZ "$B" "$T/o3"
check "printgpt failure" 1 "printgpt failed" env STUB_GPT_RC=1 "$B" "$T/o5"
grep -v '^modem' "$T/map" > "$T/map2"
check "changed partition map refused" 1 "does not match" env STUB_MAP="$T/map2" "$B" "$T/o4"

[ "$fails" -eq 0 ] || { echo "$fails failure(s)"; exit 1; }
echo "all EDL script tests passed"
