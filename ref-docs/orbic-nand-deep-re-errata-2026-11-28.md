# Errata — orbic-nand-deep-re-2026-11-28 (2026-11-28)

Dated corrections to [`orbic-nand-deep-re-2026-11-28.md`](orbic-nand-deep-re-2026-11-28.md). That
file merged prematurely (a faulty auto-merge gate) carrying two factual errors caught in review.
Per the `ref-docs/` immutability rule the original is left intact; this supplement supersedes the
two parts below. Everything else in the original (the modem MBN breakdown, the GoAhead auth model,
the 100-endpoint count) stands. Verified against the extracted binaries and partition image.

## Erratum 1 — EFS2 NV-item layout (supersedes the original Section 3 "Directory" + "Excluded" bullets)

The original listed `/ANDSF`, `/ISRP`, `/LTEAvailable`, `/CallConditions`, ... as "~1250 NV-item
paths." **That was wrong** — it was a `/…`-shaped regex over raw `strings` output, which matched
**XML closing tags** (`</ANDSF>`, `</LTEAvailable>`, ...) inside PolicyMan/ANDSF **XML documents
stored as EFS files**, not NV paths. Drop the `~1250` count entirely.

Correct picture:

- The dominant namespace is the standard Qualcomm modem NV tree **`/nv/item_files/<subsystem>/...`**
  (`/nv/item_files` referenced ~7495× across ~20 subsystem roots; e.g.
  `/nv/item_files/cdma/1xcp/1xadvanced_capability`, `.../1xcp/deregister_timer_val`).
- Alongside it: a `/data/` tree (~323 refs), `/sd/` (~13), and a small `/policyman/` tree (3)
  holding the ANDSF/ISRP/MAPCON PolicyMan XML documents whose element names the original regex
  mis-read as paths.
- **NV-item locations (corrects a second over-statement):** sensitive device/subscriber values are
  present in the image, but they do **not** all live under `/nv/item_files/`. IMEI and other
  *numbered* NV items live under `/nvm/num/` (e.g. `NV_UE_IMEI_I`, NV 550); IMSI/ICCID are
  primarily UICC/SIM-resident. Their **values were not read, printed, or recorded** — only the
  presence of the standard NV structure. A full NV extraction would need a QPST EFS explorer and is
  out of scope for a secrets-free RE map.

## Erratum 2 — IPC dispatch chain (supersedes the original Section 1 diagram + the "thin IPC shims" bullet)

The original drew `GoAhead -> libipcs_msg.so.0 -> QCMAP_ConnectionManager` as a single chain
"confirmed by shared-library linkage ... shared by both ends." **The linkage does not support
that.** Correct picture:

- `libipcs_msg.so.0` is a **shared OEM IPC bus** linked by a family of OEM daemons —
  `cpe_daemon`, `cpe_route`, `dbm`, `devices_control`, `dialup`, `goahead`, and others — not only
  the web server. GoAhead is one client of it.
- `QCMAP_ConnectionManager` does **not** link `libipcs_msg`; it links **`libqcmapipc.so.1`** (its
  own IPC path) plus the QMI/DIAG stack (`libqmi_cci/csi`, `libqcmap_cm`, `libqmiservices`,
  `libdiag`) and imports the `qcmap_cm_*` API.
- Therefore the hop from the web layer to `QCMAP_ConnectionManager` is **not established by linkage
  alone** — it may route through the `qcmap_web_cgi`/`qcmap_auth` CGI or through one of the OEM
  daemons on the `libipcs_msg` bus. What IS confirmed: GoAhead handles auth + routing over the OEM
  bus, and `QCMAP_ConnectionManager` is the QMI/DIAG actor. The intermediate bridge is unconfirmed.

Corrected request path:

```text
browser -> GoAhead (/usr/bin/goahead)        auth + routing + param marshalling
        -> libipcs_msg.so.0                  shared OEM IPC bus (cpe_daemon, dbm, devices_control, dialup, ...)
        ~~> (bridge not established by linkage: via the qcmap CGI or an OEM daemon) ~~>
           QCMAP_ConnectionManager           links libqcmapipc.so.1 (NOT libipcs_msg) + QMI/DIAG stack
        -> libqmi_cci/csi + libqcmap_cm + libdiag
        -> modem (MPSS, Hexagon)
```
