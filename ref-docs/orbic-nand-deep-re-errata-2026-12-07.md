# Errata (second) — orbic-nand-deep-re-2026-11-28 and its 2026-11-28 errata (2026-12-07)

Further dated corrections to [`orbic-nand-deep-re-2026-11-28.md`](orbic-nand-deep-re-2026-11-28.md)
(PR #50 review) and to the first supplement
[`orbic-nand-deep-re-errata-2026-11-28.md`](orbic-nand-deep-re-errata-2026-11-28.md) (PR #53
review), not fixed before those files merged. Both stay intact under the `ref-docs/` immutability
rule; this file narrows the claims named below. Where a claim is narrowed rather than corrected,
nothing new was measured: the point is to state what the original evidence does and does not show.
The target firmware throughout is `ORB400L_V1.2.0_BVZRT` (the original's header does not say so).

## On `orbic-nand-deep-re-2026-11-28.md`

### 1. Unauthenticated endpoints (narrows original lines 28-29)

"Only `/action/login` + `/action/logout` (and `/goform/login`, `/goform/GetLoginInfo`) are
unauthenticated" is what the GoAhead `route.txt` rules read for **GoAhead's** routes. It is not an
audit of the whole HTTP surface: the second stack, the QCMAP CGI
(`WEBSERVER/www/cgi-bin/{qcmap_web_cgi,qcmap_auth}`), was not checked for whether it is routable or
how it gates requests, and the rule order in `route.txt` was read, not exercised against the live
server. Treat the list as "the unauthenticated GoAhead routes found", not "the only unauthenticated
endpoints on the device".

### 2. "Thin IPC shims" and the `system`/`execve` handlers (narrows original lines 30-33 and 91-92)

The evidence is GoAhead's dynamic linkage (no direct `libqmi_*`), its imports of `system`/`execve`,
and a sample of handlers. The `system`/`execve`/`popen` call sites were not enumerated, and not all
100 handlers were decompiled, so "a few side-effect endpoints" and "the shim pattern is uniform" are
an inference from that sample, not a measured count.

### 3. Two separate root-equivalence paths (supersedes the conflation in original lines 40-42)

The original ties enabling telnetd / the port-24 shell to reaching `qcmap_cm` over IPC. The
`SetRemoteAccessCfg` telnetd control is the **GoAhead `system`/`execve`** path (original lines
30-31), not the IPC path. They are two distinct reasons an authenticated web session is
root-equivalent: (a) handlers that run commands directly, which is how the port-24 shell is
started; (b) the IPC boundary to the QCMAP backend, which exposes the connection-manager control
surface.

### 4. PIL split images and the MBA (clarifies original lines 49-54)

`modem.b00..b22` is 23 files for an ELF with 24 program headers: in the Qualcomm PIL split format a
`.bNN` file exists per segment that has file content, and a segment with `p_filesz == 0` gets no
file, so the counts need not match one-to-one; the exact mapping was not checked. On the MBA:
Linux's peripheral loader places the MBA image in memory, TrustZone authenticates it and releases
the Hexagon core, and the MBA then runs on Hexagon to authenticate the modem (MPSS) image. "The
image TrustZone loads first" in the original compresses that sequence.

### 5. EFS2 marker, population figure and partition roles (narrows original lines 75-77)

- "The `efs` marker appears 632x" counts occurrences of the ASCII string `efs` in the partition
  image; it was not matched against an EFS2 superblock or node magic, so it shows that the
  partition holds EFS-related data, not that a parsed EFS2 structure was found.
- "~58% populated (7.3 MB non-`0xFF`)" mixes units: 7.3 of 12 is about 61% if both are MiB; 58%
  results only from 7.3 decimal MB against 12 MiB (12.58 MB). The original does not record which.
- The roles of `efs2_bak` (backup) and `dynamic_nv` (dynamic NV overflow) are inferred from the
  partition names and the usual Qualcomm layout, not from parsing their contents.

## On `orbic-nand-deep-re-errata-2026-11-28.md`

### 6. Reference counts (narrows its lines 18-23)

The counts (`/nv/item_files` ~7495x, `/data/` ~323, `/sd/` ~13, `/policyman/` 3) are raw
occurrences in `strings` output over the dumped image (the same method the first supplement
describes), not deduplicated; the supplement does not state which partition files were scanned. A log-structured
filesystem keeps several copies of a path as it is rewritten, so these are occurrence counts, not
counts of distinct files or NV items.

### 7. `/nvm/num/` (narrows its lines 24-28)

`/nvm/num/` (for numbered NV items such as the IMEI, NV 550) is the standard Qualcomm location and
is cited from that general knowledge; it was **not** observed in this image's strings, and no EFS
parser was run. Read that bullet as "where these items normally live", not as an observation.

### 8. Diagram and wording (its lines 3-7, 37-55)

- Its diagram places "via the qcmap CGI" downstream of `libipcs_msg.so.0`, which suggests the CGI is
  reached over the OEM IPC bus. The CGI is a separate HTTP stack reached directly by the browser
  (item 1 above); how it reaches `QCMAP_ConnectionManager` was not traced.
- `libipcs_msg` and `libipcs_msg.so.0` name the same library; `libqmiservices`, listed in its prose
  (line 41), was left out of its diagram (line 55) by omission, not because it is absent.
- Its opening "merged prematurely (a faulty auto-merge gate)" is process history, not RE content,
  and its "everything else in the original stands" was not a re-verification: items 1-5 above are
  parts of the original that it did not re-check.
