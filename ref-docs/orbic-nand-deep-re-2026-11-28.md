# Orbic RC400L NAND image — deep-dive RE supplement (2026-11-28)

Supplements `ref-docs/orbic-nand-image-re-2026-11-28.md` with three deeper targets: the QCMAP
`/action` web-API architecture, the modem partition's MBN component breakdown, and the EFS2
NV-item layout. Structure, versions, component names and interface shapes only — **no identifier
or key values**; `efs2`/`dynamic_nv`/`sec` item *values* (IMEI/IMSI/ICCID/RF-calibration) are
never read or recorded. Derived from the gitignored dump; the extracted trees live under the
gitignored `re/`.

## 1. QCMAP `/action` web API — full dispatch architecture

End-to-end request path (confirmed by shared-library linkage + symbols, not guessed):

```text
browser -> GoAhead (/usr/bin/goahead)        auth + routing + param marshalling
        -> libipcs_msg.so.0                  local IPC message bus (36 KB, shared by both ends)
        -> QCMAP_ConnectionManager           backend daemon: QMI client + DIAG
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
- **Handlers are thin IPC shims.** GoAhead imports `system` + `execve` (used for a few
  side-effect endpoints like telnetd control — see the primary doc's `SetRemoteAccessCfg`
  finding), but the data endpoints marshal parameters and hand off over `libipcs_msg` to
  `QCMAP_ConnectionManager`; they do **not** make QMI calls themselves.
- **The backend is the QMI/DIAG actor.** `QCMAP_ConnectionManager` links `libqcmap_cm.so.1`,
  `libqcmapipc.so.1`, `libqcmaputils.so.1`, `libqmi_csi.so.1`, `libqmi_cci.so.1`,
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
- **Directory:** **~1250 distinct NV-item / file paths** in the standard modem NV tree. Top-level
  families observed (paths, not values): data profiles (`/Data_Profiles/Profile1..5`,
  `/3gpp_profile`, `/3gpp2_profile`), access-network selection (`/ANDSF`, `/ISRP`, `/MAPCON_*`,
  `/AccessTechnology`, `/AccessNetworkPriority`), radio availability + thresholds
  (`/LTEAvailable`, `/LTERSRPHigh|Low`, `/CDMA1xAvailable`, `/CDMA1xECIOHigh|Low`), and call
  policy (`/CallConditions`, `/CallType`, `/ConditionEvaluationPolicy`).
- **Deliberately excluded:** the sensitive NV items (IMEI, IMSI/subscriber, ICCID, RF
  calibration) exist in this image but their **values are not read, printed, or recorded** —
  only the fact that the standard NV tree is present. A full NV-item extraction would need a QPST
  EFS explorer and is out of scope for a secrets-free RE map.

## Not covered

- Per-endpoint decompilation of all 100 `/action` handlers (the shim pattern is uniform;
  individual handlers add no new architecture).
- Hexagon disassembly of the MPSS image (separate toolchain; not needed for the component map).
- EFS2 item *values* — excluded by policy.
