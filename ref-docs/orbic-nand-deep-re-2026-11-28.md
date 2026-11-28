# Orbic RC400L NAND image — deep-dive RE supplement (2026-11-28)

Supplements `ref-docs/orbic-nand-image-re-2026-11-28.md` with three deeper targets: the QCMAP
`/action` web-API architecture, the modem partition's MBN component breakdown, and the EFS2
NV-item layout. Structure, versions, component names and interface shapes only — **no identifier
or key values**; `efs2`/`dynamic_nv`/`sec` item *values* (IMEI/IMSI/ICCID/RF-calibration) are
never read or recorded. Derived from the gitignored dump; the extracted trees live under the
gitignored `re/`.

## 1. QCMAP `/action` web API — full dispatch architecture

Request path. The web layer and the QMI backend are each confirmed by shared-library linkage +
symbols; the **bridge between them is NOT pinned by linkage** (they link different IPC libraries
— see below), so that hop is drawn dashed:

```text
browser -> GoAhead (/usr/bin/goahead)        auth + routing + param marshalling
        -> libipcs_msg.so.0                  shared OEM IPC bus (36 KB), many OEM daemons link it
                                             (cpe_daemon, cpe_route, dbm, devices_control, dialup, ...)
        ~~> (bridge not established by linkage; via the qcmap CGI or an OEM daemon) ~~>
           QCMAP_ConnectionManager           backend daemon: links libqcmapipc.so.1 (NOT libipcs_msg)
        -> libqmi_cci/csi + libqcmap_cm      QMI into the modem; libdiag for DIAG
        -> modem (MPSS, Hexagon)
```

- **Two HTTP surfaces.** GoAhead serves `/action` + `/goform` (docroot `/var/www`); a QCMAP CGI
  (`WEBSERVER/www/cgi-bin/{qcmap_web_cgi,qcmap_auth}`) is the second stack. **100 distinct
  `/action`+`/goform` endpoints** are referenced in the web assets.
- **Auth is ability/role-based (GoAhead native).** `route.txt` gates `/action` with `auth=`;
  `auth.txt` holds users + **MD5 password hashes** and roles→abilities. GoAhead strings confirm
  the ability engine ("Recursive ability definition for %s", "alloc usr ability hash table",
  "Password for user %s failed to authenticate"). Only `/action/login` + `/action/logout`
  (and the `/goform/login`, `/goform/GetLoginInfo` legacy pair) are unauthenticated.
- **GoAhead is one client of a shared OEM IPC bus.** `libipcs_msg.so.0` is linked by a whole
  family of OEM daemons — `cpe_daemon`, `cpe_route`, `dbm`, `devices_control`, `dialup`, `goahead`
  and more — not only the web server. So GoAhead's data endpoints marshal parameters and hand off
  over this bus; they do **not** make QMI calls themselves. What they reach *directly* over
  `libipcs_msg` is those OEM daemons, not `QCMAP_ConnectionManager` (which links a different IPC
  library, below). The exact web→QCMAP bridge (via the `qcmap_web_cgi`/`qcmap_auth` CGI, or one of
  the OEM daemons) is not established by linkage alone.
- **The backend is the QMI/DIAG actor.** `QCMAP_ConnectionManager` links `libqcmapipc.so.1`
  (its own IPC path, distinct from `libipcs_msg`), `libqcmap_cm.so.1`,
  `libqcmaputils.so.1`, `libqmi_csi.so.1`, `libqmi_cci.so.1`,
  `libdiag.so.1`, `libqmiservices.so.1`, and imports the `qcmap_cm_*` API
  (`qcmap_cm_enable`, `qcmap_cm_get_ipv4_net_conf`, `qcmap_cm_get_dev_name`, ...). This is where
  LAN/WAN/firewall/NAT/DMZ/profile state actually lives; the web layer is a view over it.
- **Security consequence:** the attack surface that matters is (a) GoAhead auth + the few
  `system()`/`execve` endpoints, and (b) the IPC boundary to the backend. A compromised web
  session reaches the full `qcmap_cm` control surface via IPC, which is why the project treats an
  authenticated web session as root-equivalent (it can enable telnetd / the port-24 shell).

## 2. Modem partition — MBN component breakdown

The `modem` partition is a single-volume UBI (`modem`, ~36 MB used). Its `image/` holds the
signed firmware component set:

- **`modem.mdt` + `modem.b00..b22`** — the MPSS (Modem Protocol SubSystem) image: a **Qualcomm
  Hexagon** ELF (`Machine: Qualcomm Hexagon`, `Type: EXEC`, entry `0x82a00000`, 24 program
  headers). `.mdt` is the ELF header + hash-table/metadata (the signed segment); `.bNN` are the
  individual loadable segments, split for hash-per-segment secure loading.
- **`mba.mdt` + `mba.mbn` + `mba.b00..b05`** — the **MBA** (Modem Boot Authenticator): the small
  image TrustZone loads first to authenticate and bring up the Hexagon MPSS.
- **`Ver_Info.txt`** — the build manifest (authoritative image set versions):

  | Component | Build ID |
  |---|---|
  | apps | `LE.UM.1.1-89500-9x07-1` |
  | boot (SBL) | `BOOT.BF.3.1.2-00096-M9x07LAAAANAZB-2` |
  | common | `MDM9607.LE.2.0-00193-STD.PROD-1` |
  | glue | `GLUE.MDM9607_LE.2.0-00030-NOOP_TEST-1` |
  | modem (MPSS) | `MPSS.JO.2.0.2.c1.7-00044-9607_GENNS_PACK-1` |
  | rpm | `RPM.BF.2.1.1-00071-M9607AAAAANAZR-2` |

- **Version-skew note:** `Ver_Info.txt` lists rpm `-00071`, but the shipped `rpm` partition ELF
  reports `RPM.BF.2.1.1-00066` (primary doc). The manifest records the build's intended RPM; the
  flashed RPM is an earlier point build. Minor, but it means the manifest is not a byte-for-byte
  description of every shipped partition.
- `9607_GENNS_PACK` = generic / no-single-carrier MPSS pack; no `mcfg_sw`/`mcfg_hw` carrier
  config files are present in the modem image here.

## 3. EFS2 — NV-item layout (structure only)

- **Format:** Qualcomm **EFS2**, a log-structured flash filesystem; the `efs` marker appears 632×.
  The `efs2` partition image is 12 MB, **~58% populated** (7.3 MB non-`0xFF`), the rest erased.
  `efs2_bak` is the backup superblock/log, `dynamic_nv` the dynamic NV overflow.
- **Directory (real EFS2 namespaces).** The dominant tree is the standard Qualcomm modem NV
  namespace **`/nv/item_files/<subsystem>/...`** — `/nv/item_files` is referenced ~7495× across
  ~20 subsystem roots (e.g. `/nv/item_files/cdma/1xcp/1xadvanced_capability`,
  `.../1xcp/deregister_timer_val`). Alongside it: a `/data/` tree (~323 refs), `/sd/` (~13), and a
  small `/policyman/` tree (3) holding the ANDSF/ISRP/MAPCON **PolicyMan XML documents** (their
  element names appear as `<ANDSF>`/`<ISRP>`/`<LTEAvailable>` *tags inside those files*, not as NV
  paths — see Corrections). These are structure markers; no item values were read.
- **Deliberately excluded:** the sensitive NV items (IMEI, IMSI/subscriber, ICCID, RF
  calibration) exist under `/nv/item_files/` but their **values are not read, printed, or
  recorded** — only the fact that the standard NV tree is present. A full NV-item extraction would
  need a QPST EFS explorer and is out of scope for a secrets-free RE map.

## Not covered

- Per-endpoint decompilation of all 100 `/action` handlers (the shim pattern is uniform;
  individual handlers add no new architecture).
- Hexagon disassembly of the MPSS image (separate toolchain; not needed for the component map).
- EFS2 item *values* — excluded by policy.

## Corrections (2026-11-28, same day)

Two factual errors in the first version of this file were caught in review and corrected here
(this file merged prematurely through a faulty auto-merge gate; the corrections are recorded
rather than silently rewritten):

1. **EFS2 "paths" were string-scraping artifacts.** The original "~1250 NV-item paths" and the
   `/ANDSF` `/ISRP` `/LTEAvailable` `/CallConditions` ... family list came from a `/...`-shaped
   regex over raw `strings`, which matched **XML closing tags** (`</ANDSF>` etc.) inside stored
   PolicyMan XML documents — not NV paths. The real namespace is `/nv/item_files/<subsystem>/...`
   (~7495 refs), plus `/data/`, `/sd/`, `/policyman/`. Section 3 now reflects the real tree.
2. **The IPC chain was overstated.** The original claimed `libipcs_msg.so.0` was "shared by both
   ends" and the `GoAhead -> libipcs_msg -> QCMAP_ConnectionManager` chain was "confirmed."
   Linkage shows otherwise: `libipcs_msg` is a shared OEM bus (many daemons link it) that GoAhead
   uses, while `QCMAP_ConnectionManager` links `libqcmapipc.so.1` instead. The web→QCMAP bridge is
   not established by linkage; Section 1 now marks that hop as unconfirmed.
