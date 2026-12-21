//! Long-term cell-observation database (T-OR-142) and the known-cell
//! cross-check (T-OR-143).
//!
//! `orx cells import --dir <pull archive>` runs the patched `rayhunter-check
//! --cells` over every recording in a pulled archive and appends the
//! observations it has not stored yet to `<db>/cells/observations.ndjson`: a
//! cell's SIB1 identity (PLMN, TAC, ECI, broadcast band), a fingerprint of its
//! SIB2, or a serving or neighbor measurement (PCI, EARFCN, RSRP, RSRQ), each
//! with its recording and time. With a `pull-metadata.json` in the archive it
//! also records each recording's device facts (`orx cells recordings`).
//!
//! - `orx cells list` summarises every cell seen: first and last seen, how many
//!   observations, in how many recordings.
//! - `orx cells new --recording <name>` lists the cells a recording saw that
//!   were never seen in an earlier recording -- or, once a GPS track exists
//!   (`orx gps import`), never seen within `NEAR_KM` of where they are now:
//!   "this cell is new here".
//! - `orx cells known-import --from <cell_towers.csv>` loads an OpenCelliD /
//!   beaconDB CSV export (uncompressed) for the networks in the database, and
//!   `orx cells known-check` reports each observed cell as known, unknown, or
//!   known but seen far from its registered position.
//!
//! **The database identifies cells, and with a track, places them: it locates
//! the unit.** It lives in the gitignored data directory and is never shared
//! as it is.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::geo::{self, Track};
use crate::json::{self, Json};
use crate::subcmd;

/// Every value flag any `orx cells` subcommand takes (each subcommand accepts
/// a subset; this is what `orx cells ... --help` detection needs).
pub const VALUE_FLAGS: &[&str] = &[
    "--dir",
    "--db",
    "--check-bin",
    "--recording",
    "--from",
    "--mcc",
];

/// "Here": an earlier observation of the cell within this distance.
pub const NEAR_KM: f64 = 5.0;
/// A known cell seen further than this beyond its registered range is "far".
pub const FAR_SLACK_KM: f64 = 2.0;

/// One stored observation.
#[derive(Debug, Clone, PartialEq)]
pub struct Observation {
    pub recording: String,
    pub t: i64,
    pub kind: String,
    pub plmn: Option<String>,
    pub tac: Option<u64>,
    pub eci: Option<u64>,
    pub pci: Option<u64>,
    pub earfcn: Option<u64>,
    pub rsrp_dbm: Option<f64>,
    pub rsrq_db: Option<f64>,
    /// The band the cell broadcasts in its SIB1 (`sib1` only).
    pub band: Option<u64>,
    /// The SIB2 fingerprint (`sib2` only).
    pub sib2_fp: Option<String>,
    /// The line as stored, for de-duplication.
    line: String,
}

/// Observation kinds `rayhunter-check --cells` emits.
const KINDS: &[&str] = &["sib1", "sib2", "serving", "neighbor"];

impl Observation {
    /// Parse one line of `rayhunter-check --cells` output.
    pub fn parse(line: &str) -> Result<Self, String> {
        let v = json::parse(line)?;
        let s = |k: &str| v.get(k).and_then(Json::as_str).map(str::to_string);
        let n = |k: &str| v.get(k).and_then(Json::as_u64);
        let kind = s("kind").ok_or("missing kind")?;
        if !KINDS.contains(&kind.as_str()) {
            return Err(format!("unknown kind {kind}"));
        }
        let o = Self {
            recording: s("recording").ok_or("missing recording")?,
            t: s("time")
                .as_deref()
                .and_then(subcmd::parse_time)
                .ok_or("missing or bad time")?,
            kind,
            plmn: s("plmn"),
            tac: n("tac"),
            eci: n("eci"),
            pci: n("pci"),
            earfcn: n("earfcn"),
            rsrp_dbm: v.get("rsrp_dbm").and_then(Json::as_f64),
            rsrq_db: v.get("rsrq_db").and_then(Json::as_f64),
            band: n("band"),
            // Lowercase only, as rayhunter-check writes it: one fingerprint, one spelling.
            sib2_fp: s("sib2_fp").filter(|f| {
                f.len() == 16
                    && f.bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            }),
            line: line.trim().to_string(),
        };
        // A PLMN is `MCC-MNC`: 3 digits, then 2 or 3. Anything else would be
        // skipped silently by the known-cell check and MCC inference.
        if let Some(p) = &o.plmn
            && !valid_plmn(p)
        {
            return Err(format!("malformed PLMN {}", subcmd::short(p)));
        }
        let complete = match o.kind.as_str() {
            "sib1" => o.plmn.is_some() && o.tac.is_some() && o.eci.is_some(),
            "sib2" => o.plmn.is_some() && o.tac.is_some() && o.eci.is_some() && o.sib2_fp.is_some(),
            _ => o.pci.is_some() && o.earfcn.is_some(),
        };
        complete
            .then_some(o)
            .ok_or_else(|| "incomplete observation".to_string())
    }

    /// The cell this observation is of: `sib1:<plmn>:<tac>:<eci>` (also for a
    /// `sib2`, which is of that cell), or `serving:` / `neighbor:<earfcn>:<pci>`
    /// (a PCI is reused, so those are weaker keys).
    pub fn key(&self) -> String {
        match self.kind.as_str() {
            "sib1" | "sib2" => format!(
                "sib1:{}:{}:{}",
                self.plmn.as_deref().unwrap_or("?"),
                self.tac.unwrap_or(0),
                self.eci.unwrap_or(0)
            ),
            kind => format!(
                "{kind}:{}:{}",
                self.earfcn.unwrap_or(0),
                self.pci.unwrap_or(0)
            ),
        }
    }

    /// Whether this observation sights a cell (a `sib2` fingerprint does not: it
    /// describes the cell its SIB1 identified).
    pub fn is_sighting(&self) -> bool {
        self.kind != "sib2"
    }

    #[cfg(test)]
    pub fn synthetic(t: i64, kind: &str, key: &str) -> Self {
        let parts: Vec<&str> = key.split(':').collect();
        let mut o = Self {
            recording: "r".into(),
            t,
            kind: kind.into(),
            plmn: None,
            tac: None,
            eci: None,
            pci: None,
            earfcn: None,
            rsrp_dbm: None,
            rsrq_db: None,
            band: None,
            sib2_fp: None,
            line: format!("{t}{key}"),
        };
        if kind == "sib1" {
            o.plmn = Some(parts[1].into());
            o.tac = parts[2].parse().ok();
            o.eci = parts[3].parse().ok();
        } else {
            o.earfcn = parts[1].parse().ok();
            o.pci = parts[2].parse().ok();
        }
        o
    }
}

/// Whether `plmn` is `MCC-MNC` with a 3-digit MCC and a 2- or 3-digit MNC.
fn valid_plmn(plmn: &str) -> bool {
    let digits = |s: &str, n: std::ops::RangeInclusive<usize>| {
        n.contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
    };
    plmn.split_once('-')
        .is_some_and(|(mcc, mnc)| digits(mcc, 3..=3) && digits(mnc, 2..=3))
}

fn observations_path(db: &Path) -> PathBuf {
    db.join("cells").join("observations.ndjson")
}

fn recordings_path(db: &Path) -> PathBuf {
    db.join("cells").join("recordings.ndjson")
}

/// The recordings already described in `<db>/cells/recordings.ndjson`, as lines.
fn load_recordings(db: &Path) -> Result<Vec<String>, String> {
    match std::fs::read_to_string(recordings_path(db)) {
        Ok(t) => Ok(t
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(str::to_string)
            .collect()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("read {}: {e}", recordings_path(db).display())),
    }
}

/// The largest `pull-metadata.json` read.
const MAX_PULL_METADATA: u64 = 256 * 1024;

/// The archive's `pull-metadata.json`, if any: a JSON object, at most 256 KiB.
/// Read and validated before anything is written, so a bad file fails the import
/// without changing the database.
pub fn read_pull_metadata(dir: &Path) -> Result<Option<Json>, String> {
    let meta_path = dir.join("pull-metadata.json");
    let Some(mut file) = crate::pull::open_regular_nofollow(&meta_path)? else {
        return Ok(None);
    };
    // One byte past the limit, so an oversized file is reported as such rather
    // than cut off and refused as malformed JSON (T-OR-228).
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(&mut file, MAX_PULL_METADATA + 1),
        &mut bytes,
    )
    .map_err(|e| format!("read {}: {e}", meta_path.display()))?;
    if bytes.len() as u64 > MAX_PULL_METADATA {
        return Err(format!(
            "{} is larger than {MAX_PULL_METADATA} bytes",
            meta_path.display()
        ));
    }
    let text =
        String::from_utf8(bytes).map_err(|_| format!("{} is not UTF-8", meta_path.display()))?;
    let meta = json::parse(&text).map_err(|e| format!("{}: {e}", meta_path.display()))?;
    if !matches!(meta, Json::Obj(_)) {
        return Err(format!("{}: not a JSON object", meta_path.display()));
    }
    Ok(Some(meta))
}

/// Describe each recording of a pull archive (one per `.qmdl`) with the archive's
/// `pull-metadata.json`, once: a recording already described keeps its first
/// description. Returns how many were added; none without a metadata file.
pub fn record_recordings(db: &Path, dir: &Path, meta: Option<&Json>) -> Result<usize, String> {
    let Some(meta) = meta else {
        return Ok(0);
    };
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map_err(|e| format!("read {}: {e}", dir.display()))?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            e.file_name()
                .to_str()?
                .strip_suffix(".qmdl")
                .map(str::to_string)
        })
        .filter(|n| crate::pull::safe_name(n))
        .collect();
    names.sort();
    let mut lines = load_recordings(db)?;
    // A line that does not parse is refused, as `cells recordings` refuses it,
    // rather than skipped: skipping it would describe its recording a second
    // time and write the bad line back (T-OR-228). A line that parses but is not
    // an object with a string `recording` is corrupt in the same way and is
    // refused too, not silently retained (T-OR-234).
    let mut known: BTreeSet<String> = BTreeSet::new();
    for (i, l) in lines.iter().enumerate() {
        let v = json::parse(l)
            .map_err(|e| format!("{} entry {}: {e}", recordings_path(db).display(), i + 1))?;
        let name = v.get("recording").and_then(Json::as_str).ok_or_else(|| {
            format!(
                "{} entry {}: not an object with a string `recording`",
                recordings_path(db).display(),
                i + 1
            )
        })?;
        known.insert(name.to_string());
    }
    let mut added = 0;
    for name in names.into_iter().filter(|n| !known.contains(n)) {
        let mut entry = meta.clone();
        entry.set("recording", Json::Str(name))?;
        lines.push(entry.to_json());
        added += 1;
    }
    if added > 0 {
        let p = recordings_path(db);
        subcmd::private_dir(p.parent().expect("has a parent"))?;
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        subcmd::write_private(&p, text.as_bytes())?;
    }
    Ok(added)
}

fn known_path(db: &Path) -> PathBuf {
    db.join("cells").join("known.tsv")
}

/// Every stored observation, in time order.
pub fn load_observations(db: &Path) -> Result<Vec<Observation>, String> {
    let p = observations_path(db);
    let text = match std::fs::read_to_string(&p) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("read {}: {e}", p.display())),
    };
    let mut out = Vec::new();
    for (i, line) in text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
    {
        out.push(
            Observation::parse(line).map_err(|e| format!("{} line {}: {e}", p.display(), i + 1))?,
        );
    }
    out.sort_by(|a, b| a.t.cmp(&b.t).then_with(|| a.line.cmp(&b.line)));
    Ok(out)
}

/// Merge `new` lines into the stored observations. Returns (added, total).
pub fn merge(db: &Path, new_text: &str) -> Result<(usize, usize), String> {
    let mut stored = load_observations(db)?;
    let mut seen: HashSet<String> = stored.iter().map(|o| o.line.clone()).collect();
    let mut added = 0;
    for (i, line) in new_text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
    {
        let o = Observation::parse(line)
            .map_err(|e| format!("rayhunter-check output line {}: {e}", i + 1))?;
        if seen.insert(o.line.clone()) {
            stored.push(o);
            added += 1;
        }
    }
    stored.sort_by(|a, b| a.t.cmp(&b.t).then_with(|| a.line.cmp(&b.line)));
    let p = observations_path(db);
    subcmd::private_dir(p.parent().expect("has a parent"))?;
    let text: String = stored.iter().map(|o| format!("{}\n", o.line)).collect();
    subcmd::write_private(&p, text.as_bytes())?;
    Ok((added, stored.len()))
}

/// Per cell (`sib1:` key): the band it last broadcast, and how many distinct SIB2
/// fingerprints it has sent (more than one means its radio parameters changed).
pub fn cell_extras(obs: &[Observation]) -> BTreeMap<String, (Option<u64>, usize)> {
    // The band of the latest SIB1 by time (obs need not be in time order).
    type Extras<'a> = (Option<(i64, u64)>, BTreeSet<&'a str>);
    let mut out: BTreeMap<String, Extras> = BTreeMap::new();
    for o in obs {
        match o.kind.as_str() {
            "sib1" => {
                if let Some(band) = o.band {
                    let e = &mut out.entry(o.key()).or_default().0;
                    if e.is_none_or(|(t, _)| o.t >= t) {
                        *e = Some((o.t, band));
                    }
                }
            }
            "sib2" => {
                if let Some(fp) = &o.sib2_fp {
                    out.entry(o.key()).or_default().1.insert(fp);
                }
            }
            _ => {}
        }
    }
    out.into_iter()
        .map(|(k, (b, fps))| (k, (b.map(|(_, band)| band), fps.len())))
        .collect()
}

/// Per-cell summary: (key, first, last, observations, recordings).
pub fn summarize(obs: &[Observation]) -> Vec<(String, i64, i64, usize, usize)> {
    let mut by: BTreeMap<String, (i64, i64, usize, BTreeSet<&str>)> = BTreeMap::new();
    for o in obs.iter().filter(|o| o.is_sighting()) {
        let e = by.entry(o.key()).or_insert((o.t, o.t, 0, BTreeSet::new()));
        e.0 = e.0.min(o.t);
        e.1 = e.1.max(o.t);
        e.2 += 1;
        e.3.insert(&o.recording);
    }
    by.into_iter()
        .map(|(k, (a, b, n, r))| (k, a, b, n, r.len()))
        .collect()
}

/// Cells the recording saw that are new: never seen in an earlier recording,
/// or (with a track) never seen within `NEAR_KM` of where they are now.
/// Returns (key, reason).
/// Whether `o` comes from a recording earlier than `recording`. Recording
/// names are the start time in Unix seconds, which survives a stale boot clock
/// (T-OR-207) better than message times do; other names fall back to `start`.
fn before_recording(o: &Observation, recording: &str, start: i64) -> bool {
    match (o.recording.parse::<u64>(), recording.parse::<u64>()) {
        (Ok(a), Ok(b)) => a < b,
        _ => o.t < start,
    }
}

pub fn new_cells(
    obs: &[Observation],
    track: &Track,
    recording: &str,
) -> Result<Vec<(String, String)>, String> {
    // SIB1 identities and serving cells: neighbors change all the time and would
    // drown the list, and a SIB2 fingerprint is not a sighting.
    let counted = |o: &&Observation| o.kind == "sib1" || o.kind == "serving";
    let mine: Vec<&Observation> = obs
        .iter()
        .filter(|o| o.recording == recording)
        .filter(counted)
        .collect();
    let start = mine.iter().map(|o| o.t).min().ok_or_else(|| {
        format!(
            "no observations from recording {}",
            if recording.bytes().all(|c| c.is_ascii_digit()) && recording.len() <= 12 {
                recording.to_string()
            } else {
                subcmd::short(recording)
            }
        )
    })?;
    let mut keys: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    for o in &mine {
        keys.entry(o.key()).or_default().push(o.t);
    }
    let mut out = Vec::new();
    for (key, times) in keys {
        let earlier: Vec<i64> = obs
            .iter()
            .filter(counted)
            .filter(|o| {
                o.recording != recording && before_recording(o, recording, start) && o.key() == key
            })
            .map(|o| o.t)
            .collect();
        if earlier.is_empty() {
            out.push((key, "never seen before".to_string()));
            continue;
        }
        // With a track, compare each sighting now with each earlier one (an
        // average could sit where the cell was never seen).
        let before: Vec<(f64, f64)> = earlier.iter().filter_map(|t| track.at(*t)).collect();
        let now: Vec<(f64, f64)> = times.iter().filter_map(|t| track.at(*t)).collect();
        if before.is_empty() || now.is_empty() {
            continue;
        }
        let away = now
            .iter()
            .filter(|p| !before.iter().any(|q| geo::near(**p, *q, NEAR_KM)))
            .count();
        if away > 0 {
            out.push((
                key,
                format!(
                    "seen before, but {away} of {} sighting(s) here are more than {NEAR_KM} km from any earlier one",
                    now.len()
                ),
            ));
        }
    }
    Ok(out)
}

/// A known cell from an OpenCelliD / beaconDB export.
#[derive(Debug, Clone, PartialEq)]
pub struct Known {
    pub lat: f64,
    pub lon: f64,
    pub range_m: f64,
    pub samples: u64,
}

/// (MCC, MNC, TAC, ECI) -> known cell.
pub type KnownIndex = BTreeMap<(u32, u32, u64, u64), Known>;

/// Parse an OpenCelliD-format CSV (`radio,mcc,net,area,cell,unit,lon,lat,range,
/// samples,...`), keeping LTE rows of the given MCCs. Returns the index and the
/// number of rows skipped as malformed.
pub fn parse_known_csv(text: &str, mccs: &BTreeSet<u32>) -> (KnownIndex, usize) {
    let mut index = KnownIndex::new();
    let mut bad = 0;
    for line in text.lines() {
        parse_known_row(line, mccs, &mut index, &mut bad);
    }
    (index, bad)
}

/// Stream an export (the full OpenCelliD file is several GB uncompressed) into
/// `index`. Returns the cells added (new keys), the rows matched (valid LTE
/// rows of the wanted networks, new or replacing a stored cell) and the
/// malformed rows skipped.
pub fn parse_known_reader(
    reader: impl std::io::BufRead,
    mccs: &BTreeSet<u32>,
    index: &mut KnownIndex,
) -> Result<(usize, usize, usize), String> {
    let before = index.len();
    let (mut matched, mut bad) = (0, 0);
    for line in reader.lines() {
        let line = line.map_err(|e| format!("read the export: {e}"))?;
        if parse_known_row(&line, mccs, index, &mut bad) {
            matched += 1;
        }
    }
    Ok((index.len().saturating_sub(before), matched, bad))
}

/// Validated known-cell values (finite, in range).
fn known_ok(lat: f64, lon: f64, range_m: f64) -> bool {
    lat.is_finite()
        && lon.is_finite()
        && range_m.is_finite()
        && range_m >= 0.0
        && (-90.0..=90.0).contains(&lat)
        && (-180.0..=180.0).contains(&lon)
}

/// Parse one export row into `index`. Returns whether it matched (a valid LTE
/// row of the wanted networks).
fn parse_known_row(
    line: &str,
    mccs: &BTreeSet<u32>,
    index: &mut KnownIndex,
    bad: &mut usize,
) -> bool {
    {
        let f: Vec<&str> = line.split(',').map(str::trim).collect();
        if f.first().is_some_and(|r| r.eq_ignore_ascii_case("radio")) {
            return false; // header
        }
        if f.first() != Some(&"LTE") {
            return false;
        }
        let parsed = (|| {
            let mcc: u32 = f.get(1)?.parse().ok()?;
            let mnc: u32 = f.get(2)?.parse().ok()?;
            let tac: u64 = f.get(3)?.parse().ok()?;
            let eci: u64 = f.get(4)?.parse().ok()?;
            let lon: f64 = f.get(6)?.parse().ok()?;
            let lat: f64 = f.get(7)?.parse().ok()?;
            let range_m: f64 = f.get(8)?.parse().ok()?;
            let samples: u64 = f.get(9)?.parse().ok()?;
            // f64 parsing accepts NaN and inf: a non-finite or out-of-range
            // value would make every distance check pass.
            known_ok(lat, lon, range_m).then_some(())?;
            // A 0,0 position is a placeholder, not a registration (T-OR-215).
            (lat != 0.0 || lon != 0.0).then_some(())?;
            Some((
                (mcc, mnc, tac, eci),
                Known {
                    lat,
                    lon,
                    range_m,
                    samples,
                },
            ))
        })();
        match parsed {
            Some((k, v)) if mccs.is_empty() || mccs.contains(&k.0) => {
                index.insert(k, v);
                true
            }
            Some(_) => false,
            None => {
                *bad += 1;
                false
            }
        }
    }
}

fn save_known(db: &Path, index: &KnownIndex) -> Result<(), String> {
    let p = known_path(db);
    subcmd::private_dir(p.parent().expect("has a parent"))?;
    let text: String = index
        .iter()
        .map(|((mcc, mnc, tac, eci), k)| {
            format!(
                "{mcc}\t{mnc}\t{tac}\t{eci}\t{:.6}\t{:.6}\t{}\t{}\n",
                k.lat, k.lon, k.range_m, k.samples
            )
        })
        .collect();
    subcmd::write_private(&p, text.as_bytes())
}

pub fn load_known(db: &Path) -> Result<KnownIndex, String> {
    let p = known_path(db);
    let text = std::fs::read_to_string(&p)
        .map_err(|e| format!("read {} (run `orx cells known-import`): {e}", p.display()))?;
    let mut index = KnownIndex::new();
    let mut placeholders = 0;
    for (i, line) in text.lines().enumerate() {
        let f: Vec<&str> = line.split('\t').collect();
        let parsed = (|| {
            Some((
                (
                    f.first()?.parse().ok()?,
                    f.get(1)?.parse().ok()?,
                    f.get(2)?.parse().ok()?,
                    f.get(3)?.parse().ok()?,
                ),
                Known {
                    lat: f.get(4)?.parse().ok()?,
                    lon: f.get(5)?.parse().ok()?,
                    range_m: f.get(6)?.parse().ok()?,
                    samples: f.get(7)?.parse().ok()?,
                },
            ))
        })();
        let (k, v) = parsed
            .filter(|(_, v)| known_ok(v.lat, v.lon, v.range_m))
            .ok_or_else(|| format!("{} line {}: malformed", p.display(), i + 1))?;
        // A 0,0 row stored before imports refused them (T-OR-215): left out
        // of the check, and reported.
        if v.lat == 0.0 && v.lon == 0.0 {
            placeholders += 1;
            continue;
        }
        index.insert(k, v);
    }
    if placeholders > 0 {
        eprintln!(
            "warning: {}: {placeholders} stored row(s) at 0,0 ignored (dropped at the next known-import)",
            p.display()
        );
    }
    Ok(index)
}

/// The (MCC, MNC) of a `310-260` PLMN string.
fn plmn_numbers(plmn: &str) -> Option<(u32, u32)> {
    let (mcc, mnc) = plmn.split_once('-')?;
    Some((mcc.parse().ok()?, mnc.parse().ok()?))
}

/// Cross-check every observed SIB1 cell. Returns (key, status) with status
/// `known`, `unknown` or `far (<km> km from its registered position)`.
pub fn known_check(
    obs: &[Observation],
    track: &Track,
    index: &KnownIndex,
) -> Vec<(String, String)> {
    let mut cells: BTreeMap<String, (&Observation, Vec<i64>)> = BTreeMap::new();
    for o in obs.iter().filter(|o| o.kind == "sib1") {
        cells.entry(o.key()).or_insert((o, Vec::new())).1.push(o.t);
    }
    let mut out = Vec::new();
    for (key, (o, times)) in cells {
        let Some((mcc, mnc)) = o.plmn.as_deref().and_then(plmn_numbers) else {
            continue;
        };
        let lookup = (mcc, mnc, o.tac.unwrap_or(0), o.eci.unwrap_or(0));
        let status = match index.get(&lookup) {
            None => "unknown".to_string(),
            Some(k) => {
                // Each geotagged sighting on its own: an average would hide an
                // outlier and could land where the cell was never seen.
                let limit = k.range_m / 1000.0 + FAR_SLACK_KM;
                let dists: Vec<f64> = times
                    .iter()
                    .filter_map(|t| track.at(*t))
                    .map(|p| subcmd::distance_km(p.0, p.1, k.lat, k.lon))
                    .collect();
                let far: Vec<f64> = dists.iter().copied().filter(|d| *d > limit).collect();
                if dists.is_empty() && !track.is_empty() {
                    "known (position not checked: no GPS fix near its sightings)".to_string()
                } else if far.is_empty() {
                    "known".to_string()
                } else {
                    format!(
                        "far ({} of {} sighting(s) beyond {limit:.1} km, up to {:.1} km from its registered position)",
                        far.len(),
                        dists.len(),
                        far.iter().copied().fold(0.0, f64::max)
                    )
                }
            }
        };
        out.push((key, status));
    }
    out
}

/// `orx cells <import|list|new|known-import|known-check> ...`.
pub fn cmd_cells(args: &[String]) -> ExitCode {
    let Some((sub, rest)) = args.split_first() else {
        return crate::subcmd_usage(
            "cells needs a subcommand: import, list, new, recordings, known-import, known-check",
        );
    };
    let result = match sub.as_str() {
        "import" => cells_import(rest),
        "list" => cells_list(rest),
        "new" => cells_new(rest),
        "recordings" => cells_recordings(rest),
        "known-import" => cells_known_import(rest),
        "known-check" => cells_known_check(rest),
        other => {
            return crate::subcmd_usage(&format!(
                "unknown cells subcommand {}",
                subcmd::short(other)
            ));
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(CmdError::Usage(e)) => crate::subcmd_usage(&e),
        Err(CmdError::Fail(e)) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

enum CmdError {
    Usage(String),
    Fail(String),
}

impl From<String> for CmdError {
    fn from(e: String) -> Self {
        CmdError::Fail(e)
    }
}

fn flags(rest: &[String], values: &[&str], switches: &[&str]) -> Result<subcmd::Flags, CmdError> {
    subcmd::parse(rest, values, switches).map_err(CmdError::Usage)
}

fn db_of(f: &subcmd::Flags) -> PathBuf {
    PathBuf::from(f.value("--db").unwrap_or("data"))
}

fn cells_import(rest: &[String]) -> Result<(), CmdError> {
    let f = flags(rest, &["--dir", "--db", "--check-bin"], &[])?;
    let dir = f
        .value("--dir")
        .ok_or_else(|| CmdError::Usage("cells import needs --dir <pull archive>".into()))?;
    let db = db_of(&f);
    let bin = crate::reanalyze::resolve_check_bin(f.value("--check-bin").map(Path::new))?;
    subcmd::private_dir(&db.join("cells"))?;
    // rayhunter-check writes into a new private directory, so its output path
    // cannot be a planted symlink.
    let staging_dir = subcmd::private_temp_dir("cells")?;
    let staging = staging_dir.join("import.ndjson");
    let status = std::process::Command::new(&bin)
        .arg("-q")
        .arg("--path")
        .arg(dir)
        .arg("--cells")
        .arg(&staging)
        .stdout(std::process::Stdio::null())
        .status();
    let text = std::fs::read_to_string(&staging);
    let _ = std::fs::remove_dir_all(&staging_dir);
    let status = status.map_err(|e| format!("spawn {}: {e}", bin.display()))?;
    if !status.success() {
        return Err(CmdError::Fail(format!("rayhunter-check failed on {dir}")));
    }
    // rayhunter-check creates the file for every QMDL it reads, even with no
    // observations; no file at all means there was no recording to read.
    let text = match text {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(CmdError::Fail(format!(
                "no recordings (.qmdl) found in {dir}"
            )));
        }
        Err(e) => return Err(CmdError::Fail(format!("read the checker output: {e}"))),
    };
    // Validated before the database is touched, so a bad file changes nothing.
    let meta = read_pull_metadata(Path::new(dir))?;
    // Held from merge's read to its write (T-OR-215).
    let lock = crate::dblock::lock(&db)?;
    let (added, total) = merge(&db, &text)?;
    let described = record_recordings(&db, Path::new(dir), meta.as_ref())?;
    drop(lock);
    println!(
        "cells import: {added} new observation(s), {total} stored ({})",
        observations_path(&db).display()
    );
    if described > 0 {
        println!("cells import: {described} recording(s) described from pull-metadata.json");
    }
    Ok(())
}

fn cells_recordings(rest: &[String]) -> Result<(), CmdError> {
    let f = flags(rest, &["--db"], &[])?;
    let lines = load_recordings(&db_of(&f))?;
    println!("{} recording(s) described", lines.len());
    for line in lines {
        let v = json::parse(&line).map_err(|e| format!("recordings.ndjson: {e}"))?;
        // Device-supplied text: strip control and invisible characters before printing.
        let s = |k: &str| crate::check::san(v.get(k).and_then(Json::as_str).unwrap_or("?"));
        let detectors = v
            .get("detectors")
            .and_then(Json::as_array)
            .map_or(0, <[Json]>::len);
        println!(
            "{}\trelease {}\trayhunter {}\t{}\tcapture {}\t{detectors} detector(s) on",
            s("recording"),
            s("release_version"),
            s("rayhunter_version"),
            s("device"),
            s("capture_profile"),
        );
    }
    Ok(())
}

fn cells_list(rest: &[String]) -> Result<(), CmdError> {
    let f = flags(rest, &["--db"], &[])?;
    let obs = load_observations(&db_of(&f))?;
    let rows = summarize(&obs);
    let extras = cell_extras(&obs);
    let sightings = obs.iter().filter(|o| o.is_sighting()).count();
    println!(
        "{} cell(s) from {sightings} sighting(s) ({} SIB2 fingerprint row(s) besides)",
        rows.len(),
        obs.len() - sightings
    );
    for (key, first, last, n, recs) in rows {
        let mut line = format!(
            "{key}\tfirst {}\tlast {}\t{n} observation(s)\t{recs} recording(s)",
            subcmd::format_time(first),
            subcmd::format_time(last)
        );
        if let Some((band, versions)) = extras.get(&key) {
            if let Some(band) = band {
                line.push_str(&format!("\tband {band}"));
            }
            if *versions > 0 {
                line.push_str(&format!("\t{versions} SIB2 version(s)"));
            }
        }
        println!("{line}");
    }
    Ok(())
}

fn cells_new(rest: &[String]) -> Result<(), CmdError> {
    let f = flags(rest, &["--db", "--recording"], &[])?;
    let rec = f
        .value("--recording")
        .ok_or_else(|| CmdError::Usage("cells new needs --recording <name>".into()))?;
    let db = db_of(&f);
    let obs = load_observations(&db)?;
    let track = Track::load(&db)?;
    let rows = new_cells(&obs, &track, rec)?;
    println!(
        "{} new cell(s) in recording {rec}{}",
        rows.len(),
        if track.is_empty() {
            " (no GPS track: \"new\" means never seen before)"
        } else {
            ""
        }
    );
    for (key, why) in rows {
        println!("{key}\t{why}");
    }
    Ok(())
}

fn cells_known_import(rest: &[String]) -> Result<(), CmdError> {
    let f = flags(rest, &["--db", "--from", "--mcc"], &["--all-mccs"])?;
    let from = f.value("--from").ok_or_else(|| {
        CmdError::Usage("cells known-import needs --from <cell_towers.csv>".into())
    })?;
    let db = db_of(&f);
    if f.has("--all-mccs") && f.value("--mcc").is_some() {
        return Err(CmdError::Usage(
            "give --mcc <list> or --all-mccs, not both".into(),
        ));
    }
    let mccs: BTreeSet<u32> = if f.has("--all-mccs") {
        BTreeSet::new()
    } else if let Some(list) = f.value("--mcc") {
        list.split(',')
            .map(|m| {
                m.trim().parse().map_err(|_| {
                    CmdError::Usage(format!("--mcc: not a number: {}", subcmd::short(m)))
                })
            })
            .collect::<Result<_, _>>()?
    } else {
        let obs = load_observations(&db)?;
        let set: BTreeSet<u32> = obs
            .iter()
            .filter_map(|o| o.plmn.as_deref().and_then(plmn_numbers))
            .map(|p| p.0)
            .collect();
        if set.is_empty() {
            return Err(CmdError::Usage(
                "no networks in the database yet: import cells first, or give --mcc / --all-mccs"
                    .into(),
            ));
        }
        set
    };
    if from.ends_with(".gz") {
        return Err(CmdError::Usage(
            "decompress the export first (gzip -dk <file>)".into(),
        ));
    }
    // Parse the (possibly multi-GB) export first, without the database lock, so a
    // concurrent import is not kept waiting for the whole read.
    let file = std::fs::File::open(from).map_err(|e| format!("read {from}: {e}"))?;
    let mut new = KnownIndex::new();
    let (_, matched, bad) = parse_known_reader(std::io::BufReader::new(file), &mccs, &mut new)?;
    // Fail on a file with no usable row even when known.tsv already holds
    // cells from an earlier import (T-OR-215).
    if matched == 0 {
        return Err(CmdError::Fail(format!(
            "{from}: no LTE rows for the selected networks ({bad} malformed); wrong file or --mcc?"
        )));
    }
    // Merge into what earlier imports stored (OpenCelliD, then beaconDB, or
    // one country file after another); a cell seen again takes the new row.
    // The database lock is held from this read to the write (T-OR-215).
    let _lock = crate::dblock::lock(&db)?;
    let mut index = if known_path(&db).is_file() {
        load_known(&db)?
    } else {
        KnownIndex::new()
    };
    let added = new.keys().filter(|k| !index.contains_key(*k)).count();
    index.extend(new);
    save_known(&db, &index)?;
    println!(
        "cells known-import: {matched} LTE row(s) matched, {added} new cell(s), {} stored, for MCC {} ({bad} malformed row(s) skipped) -> {}",
        index.len(),
        if mccs.is_empty() {
            "all".to_string()
        } else {
            mccs.iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(",")
        },
        known_path(&db).display()
    );
    Ok(())
}

fn cells_known_check(rest: &[String]) -> Result<(), CmdError> {
    let f = flags(rest, &["--db"], &[])?;
    let db = db_of(&f);
    let obs = load_observations(&db)?;
    let index = load_known(&db)?;
    let track = Track::load(&db)?;
    let rows = known_check(&obs, &track, &index);
    let count = |s: &str| rows.iter().filter(|(_, st)| st.starts_with(s)).count();
    println!(
        "{} cell(s): {} known, {} unknown, {} far from their registered position{}",
        rows.len(),
        count("known"),
        count("unknown"),
        count("far"),
        if track.is_empty() {
            " (no GPS track: distances not checked)"
        } else {
            ""
        }
    );
    println!(
        "An unknown cell is common (crowd-sourced coverage has gaps); it is a lead, not a finding."
    );
    for (key, status) in rows.iter().filter(|(_, s)| s != "known") {
        println!("{key}\t{status}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Synthetic cells and positions only.
    fn line(rec: &str, time: &str, rest: &str) -> String {
        format!(r#"{{"recording":"{rec}","time":"{time}",{rest}}}"#)
    }

    fn db() -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "orx-cells-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn observations_parse_and_reject_incomplete_lines() {
        let o = Observation::parse(&line(
            "r1",
            "2025-01-01T00:00:00+00:00",
            r#""kind":"sib1","plmn":"001-01","tac":7,"eci":4097"#,
        ))
        .unwrap();
        assert_eq!(o.key(), "sib1:001-01:7:4097");
        let s = Observation::parse(&line(
            "r1",
            "2025-01-01T00:00:00Z",
            r#""kind":"serving","pci":101,"earfcn":1001,"rsrp_dbm":-90.5"#,
        ))
        .unwrap();
        assert_eq!(s.key(), "serving:1001:101");
        assert!(
            Observation::parse(&line(
                "r1",
                "2025-01-01T00:00:00Z",
                r#""kind":"sib1","plmn":"001-01""#
            ))
            .is_err()
        );
        assert!(
            Observation::parse(&line(
                "r1",
                "nope",
                r#""kind":"serving","pci":1,"earfcn":2"#
            ))
            .is_err()
        );
    }

    #[test]
    fn imports_merge_without_duplicates_and_persist_privately() {
        let d = db();
        let a = line(
            "r1",
            "2025-01-01T00:00:00Z",
            r#""kind":"serving","pci":101,"earfcn":1001"#,
        );
        let b = line(
            "r2",
            "2025-01-02T00:00:00Z",
            r#""kind":"serving","pci":102,"earfcn":1001"#,
        );
        assert_eq!(merge(&d, &format!("{a}\n{b}\n")).unwrap(), (2, 2));
        assert_eq!(
            merge(&d, &format!("{b}\n{a}\n")).unwrap(),
            (0, 2),
            "a re-import adds nothing"
        );
        assert_eq!(load_observations(&d).unwrap().len(), 2);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(observations_path(&d))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_cell_is_new_when_never_seen_or_never_seen_near_here() {
        let t0 = 1_735_689_600;
        let obs = vec![
            Observation::synthetic(t0, "sib1", "sib1:001-01:7:1"),
            Observation::synthetic(t0, "sib1", "sib1:001-01:7:2"),
        ];
        let mut later: Vec<Observation> = ["sib1:001-01:7:1", "sib1:001-01:7:2", "sib1:001-01:7:3"]
            .iter()
            .map(|k| {
                let mut o = Observation::synthetic(t0 + 86_400, "sib1", k);
                o.recording = "r2".into();
                o
            })
            .collect();
        let mut all = obs.clone();
        all.append(&mut later);
        // Without a track: only cell 3 is new.
        let rows = new_cells(&all, &Track::default(), "r2").unwrap();
        assert_eq!(
            rows,
            vec![(
                "sib1:001-01:7:3".to_string(),
                "never seen before".to_string()
            )]
        );
        // With a track that puts day 1 and day 2 50 km apart, cells 1 and 2 are
        // "new here" too.
        let track = Track::from_fixes(vec![
            geo::Fix {
                t: t0,
                lat: 10.0,
                lon: -30.0,
            },
            geo::Fix {
                t: t0 + 86_400,
                lat: 10.45,
                lon: -30.0,
            },
        ]);
        let rows = new_cells(&all, &track, "r2").unwrap();
        assert_eq!(rows.len(), 3);
        assert!(rows[0].1.contains("more than"));
    }

    const CSV: &str = "radio,mcc,net,area,cell,unit,lon,lat,range,samples,changeable,created,updated,averageSignal
LTE,1,1,7,1,0,-30.0,10.0,1000,12,1,0,0,0
LTE,1,1,7,2,0,-30.0,10.9,1000,3,1,0,0,0
GSM,1,1,7,9,0,-30.0,10.0,1000,1,1,0,0,0
LTE,999,1,7,5,0,-30.0,10.0,1000,1,1,0,0,0
LTE,1,1,x,5,0,-30.0,10.0,1000,1,1,0,0,0";

    #[test]
    fn non_finite_or_out_of_range_known_rows_are_malformed() {
        let csv = "LTE,1,1,7,1,0,NaN,10.0,1000,1,1,0,0,0\nLTE,1,1,7,2,0,-30.0,inf,1000,1,1,0,0,0\nLTE,1,1,7,3,0,-30.0,95.0,1000,1,1,0,0,0\nLTE,1,1,7,4,0,-30.0,10.0,-5,1,1,0,0,0";
        let (index, bad) = parse_known_csv(csv, &BTreeSet::new());
        assert!(index.is_empty());
        assert_eq!(bad, 4);
    }

    #[test]
    fn a_zero_zero_known_row_is_malformed() {
        // OpenCelliD placeholder rows at 0,0 would put a cell in the ocean
        // and make every sighting "far" (T-OR-215).
        let csv = "LTE,1,1,7,1,0,0,0,1000,1,1,0,0,0\nLTE,1,1,7,2,0,0.0,0.0,1000,1,1,0,0,0";
        let (index, bad) = parse_known_csv(csv, &BTreeSet::new());
        assert!(index.is_empty());
        assert_eq!(bad, 2);
    }

    #[test]
    fn a_known_import_that_matches_no_row_counts_zero_matches() {
        // Re-importing rows already stored adds none but still matches them;
        // a file with no wanted rows matches none, even into a full index.
        let mut index = KnownIndex::new();
        parse_known_reader(CSV.as_bytes(), &BTreeSet::new(), &mut index).unwrap();
        let (added, matched, _) =
            parse_known_reader(CSV.as_bytes(), &BTreeSet::new(), &mut index).unwrap();
        assert_eq!((added, matched), (0, 3));
        let mccs: BTreeSet<u32> = [7].into();
        let (added, matched, _) = parse_known_reader(CSV.as_bytes(), &mccs, &mut index).unwrap();
        assert_eq!((added, matched), (0, 0));
        assert!(!index.is_empty());
    }

    #[test]
    fn a_known_import_matching_nothing_fails_even_with_a_stored_index() {
        let d = db();
        let csv = d.join("in.csv");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(&csv, CSV).unwrap();
        let args = |mcc: &str| -> Vec<String> {
            [
                "--db",
                d.to_str().unwrap(),
                "--from",
                csv.to_str().unwrap(),
                "--mcc",
                mcc,
            ]
            .iter()
            .map(|s| s.to_string())
            .collect()
        };
        assert!(cells_known_import(&args("1")).is_ok());
        assert!(known_path(&d).is_file());
        assert!(
            cells_known_import(&args("7")).is_err(),
            "no row of MCC 7: fail although known.tsv exists"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn observations_with_a_malformed_plmn_are_refused() {
        for plmn in ["001-01", "001-001"] {
            let l = line(
                "r1",
                "2025-01-01T00:00:00Z",
                &format!(r#""kind":"sib1","plmn":"{plmn}","tac":7,"eci":4097"#),
            );
            assert!(Observation::parse(&l).is_ok(), "{plmn}");
        }
        for plmn in [
            "", "1-01", "0001-01", "001-1", "001-0001", "001_01", "00a-01", "001-01-",
        ] {
            let l = line(
                "r1",
                "2025-01-01T00:00:00Z",
                &format!(r#""kind":"sib1","plmn":"{plmn}","tac":7,"eci":4097"#),
            );
            assert!(Observation::parse(&l).is_err(), "{plmn:?}");
        }
    }

    #[test]
    fn earlier_means_an_earlier_recording_even_with_a_stale_clock() {
        // The later recording starts on a stale boot clock (1980) and still
        // sees cell 1 from the earlier recording as known.
        let mut a = Observation::synthetic(1_735_689_600, "sib1", "sib1:001-01:7:1");
        a.recording = "1735689000".into();
        let mut b = Observation::synthetic(315_532_800, "sib1", "sib1:001-01:7:1");
        b.recording = "1735700000".into();
        let rows = new_cells(&[a, b], &Track::default(), "1735700000").unwrap();
        assert!(rows.is_empty(), "{rows:?}");
    }

    #[test]
    fn known_imports_stream_and_merge() {
        let mut index = KnownIndex::new();
        let (added, matched, _) =
            parse_known_reader(CSV.as_bytes(), &BTreeSet::new(), &mut index).unwrap();
        assert_eq!((added, matched), (3, 3));
        let more =
            "LTE,1,1,7,9,0,-30.0,10.0,1000,1,1,0,0,0\nLTE,1,1,7,1,0,-30.0,10.0,1000,1,1,0,0,0";
        let (added, matched, _) =
            parse_known_reader(more.as_bytes(), &BTreeSet::new(), &mut index).unwrap();
        assert_eq!(
            (added, matched, index.len()),
            (1, 2, 4),
            "one new, one replaced"
        );
    }

    #[test]
    fn one_far_sighting_is_not_averaged_away() {
        let t0 = 1_735_689_600;
        let (index, _) = parse_known_csv(CSV, &BTreeSet::new());
        // 100 sightings at the registered position, one 11 km away.
        let mut obs: Vec<Observation> = (0..100)
            .map(|i| Observation::synthetic(t0 + i, "sib1", "sib1:001-01:7:1"))
            .collect();
        obs.push(Observation::synthetic(t0 + 5000, "sib1", "sib1:001-01:7:1"));
        let track = Track::from_fixes(vec![
            geo::Fix {
                t: t0,
                lat: 10.0,
                lon: -30.0,
            },
            geo::Fix {
                t: t0 + 5000,
                lat: 10.1,
                lon: -30.0,
            },
        ]);
        let rows: BTreeMap<String, String> =
            known_check(&obs, &track, &index).into_iter().collect();
        assert!(
            rows["sib1:001-01:7:1"].starts_with("far (1 of 101"),
            "{}",
            rows["sib1:001-01:7:1"]
        );
    }

    #[test]
    fn the_known_cell_csv_keeps_lte_rows_of_the_wanted_networks() {
        let mccs: BTreeSet<u32> = [1].into();
        let (index, bad) = parse_known_csv(CSV, &mccs);
        assert_eq!(index.len(), 2);
        assert_eq!(bad, 1);
        assert!(index.contains_key(&(1, 1, 7, 1)));
    }

    #[test]
    fn observed_cells_are_known_unknown_or_far() {
        let t0 = 1_735_689_600;
        let (index, _) = parse_known_csv(CSV, &BTreeSet::new());
        let obs = vec![
            Observation::synthetic(t0, "sib1", "sib1:001-01:7:1"),
            Observation::synthetic(t0, "sib1", "sib1:001-01:7:2"),
            Observation::synthetic(t0, "sib1", "sib1:001-01:7:3"),
        ];
        let track = Track::from_fixes(vec![geo::Fix {
            t: t0,
            lat: 10.0,
            lon: -30.0,
        }]);
        let rows: BTreeMap<String, String> =
            known_check(&obs, &track, &index).into_iter().collect();
        assert_eq!(rows["sib1:001-01:7:1"], "known");
        assert!(
            rows["sib1:001-01:7:2"].starts_with("far"),
            "registered 100 km away"
        );
        assert_eq!(rows["sib1:001-01:7:3"], "unknown");
        // Without a track, a registered cell is simply known.
        let rows: BTreeMap<String, String> = known_check(&obs, &Track::default(), &index)
            .into_iter()
            .collect();
        assert_eq!(rows["sib1:001-01:7:2"], "known");
    }

    // --- T-OR-215: neighbors, RSRQ, band, SIB2 fingerprints, recordings ---

    fn obs_line(kind_fields: &str, t: &str) -> String {
        format!(r#"{{"recording":"1797000000","time":"{t}",{kind_fields}}}"#)
    }

    #[test]
    fn the_new_kinds_parse_and_need_their_fields() {
        let t = "2025-01-01T00:00:00+00:00";
        let n = Observation::parse(&obs_line(
            r#""kind":"neighbor","pci":7,"earfcn":1001,"rsrp_dbm":-100.5,"rsrq_db":-12.0"#,
            t,
        ))
        .unwrap();
        assert_eq!(
            (n.key().as_str(), n.rsrq_db),
            ("neighbor:1001:7", Some(-12.0))
        );
        let s2 = Observation::parse(&obs_line(
            r#""kind":"sib2","plmn":"001-01","tac":7,"eci":4097,"sib2_fp":"0123456789abcdef""#,
            t,
        ))
        .unwrap();
        assert_eq!(
            s2.key(),
            "sib1:001-01:7:4097",
            "a SIB2 is of its SIB1's cell"
        );
        assert!(!s2.is_sighting());
        let s1 = Observation::parse(&obs_line(
            r#""kind":"sib1","plmn":"001-01","tac":7,"eci":4097,"band":66"#,
            t,
        ))
        .unwrap();
        assert_eq!(s1.band, Some(66));
        // A SIB2 without a well-formed fingerprint is incomplete.
        assert!(
            Observation::parse(&obs_line(
                r#""kind":"sib2","plmn":"001-01","tac":7,"eci":4097,"sib2_fp":"xyz""#,
                t
            ))
            .is_err()
        );
        assert!(Observation::parse(&obs_line(r#""kind":"neighbor","pci":7"#, t)).is_err());
        // A SIB2 row needs its TAC (it is keyed by its SIB1 cell), and a fingerprint is
        // lowercase hex, as rayhunter-check writes it.
        assert!(
            Observation::parse(&obs_line(
                r#""kind":"sib2","plmn":"001-01","eci":4097,"sib2_fp":"0123456789abcdef""#,
                t
            ))
            .is_err()
        );
        assert!(
            Observation::parse(&obs_line(
                r#""kind":"sib2","plmn":"001-01","tac":7,"eci":4097,"sib2_fp":"0123456789ABCDEF""#,
                t
            ))
            .is_err()
        );
    }

    #[test]
    fn cells_carry_their_band_and_count_sib2_versions() {
        let t = |s: u32| format!("2025-01-01T00:00:{s:02}+00:00");
        let obs: Vec<Observation> = [
            obs_line(
                r#""kind":"sib1","plmn":"001-01","tac":7,"eci":4097,"band":4"#,
                &t(0),
            ),
            obs_line(
                r#""kind":"sib2","plmn":"001-01","tac":7,"eci":4097,"sib2_fp":"0000000000000001""#,
                &t(1),
            ),
            obs_line(
                r#""kind":"sib2","plmn":"001-01","tac":7,"eci":4097,"sib2_fp":"0000000000000002""#,
                &t(2),
            ),
            obs_line(
                r#""kind":"sib2","plmn":"001-01","tac":7,"eci":4097,"sib2_fp":"0000000000000001""#,
                &t(3),
            ),
        ]
        .iter()
        .map(|l| Observation::parse(l).unwrap())
        .collect();
        let extras = cell_extras(&obs);
        assert_eq!(extras.get("sib1:001-01:7:4097"), Some(&(Some(4), 2)));
        // The band of the latest SIB1, whatever the order the rows come in.
        let later = Observation::parse(&obs_line(
            r#""kind":"sib1","plmn":"001-01","tac":7,"eci":4097,"band":66"#,
            &t(9),
        ))
        .unwrap();
        let mut reordered = vec![later];
        reordered.extend(obs.iter().cloned());
        assert_eq!(cell_extras(&reordered)["sib1:001-01:7:4097"].0, Some(66));
        let rows = summarize(&obs);
        assert_eq!(rows.len(), 1, "SIB2 fingerprints are not cells");
        assert_eq!(rows[0].3, 1, "one sighting (the SIB1)");
    }

    #[test]
    fn new_cells_ignore_neighbors_and_sib2() {
        let t = "2025-01-01T00:00:00+00:00";
        let obs: Vec<Observation> = [
            obs_line(
                r#""kind":"neighbor","pci":7,"earfcn":1001,"rsrp_dbm":-100.0"#,
                t,
            ),
            obs_line(
                r#""kind":"sib2","plmn":"001-01","tac":7,"eci":4097,"sib2_fp":"0000000000000001""#,
                t,
            ),
        ]
        .iter()
        .map(|l| Observation::parse(l).unwrap())
        .collect();
        assert!(
            new_cells(&obs, &Track::default(), "1797000000").is_err(),
            "nothing counted"
        );
    }

    #[test]
    fn pull_metadata_must_be_a_json_object() {
        let dir = crate::testutil::TestDir::new("cellsmeta");
        assert!(
            read_pull_metadata(&dir).unwrap().is_none(),
            "none: nothing to describe"
        );
        std::fs::write(dir.join("pull-metadata.json"), "[1, 2]").unwrap();
        assert!(read_pull_metadata(&dir).is_err(), "not an object");
        std::fs::write(dir.join("pull-metadata.json"), "{bad").unwrap();
        assert!(read_pull_metadata(&dir).is_err(), "not JSON");
        std::fs::write(
            dir.join("pull-metadata.json"),
            r#"{"release_version":"2.4.3"}"#,
        )
        .unwrap();
        assert!(read_pull_metadata(&dir).unwrap().is_some());
    }

    #[test]
    fn recordings_are_described_once_from_the_pull_metadata() {
        let db = crate::testutil::TestDir::new("cells");
        let dir = crate::testutil::TestDir::new("cells");
        for n in ["1795.qmdl", "1796.qmdl", "1795.ndjson"] {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        // No metadata: nothing described.
        assert_eq!(
            record_recordings(&db, &dir, read_pull_metadata(&dir).unwrap().as_ref()).unwrap(),
            0
        );
        std::fs::write(
            dir.join("pull-metadata.json"),
            r#"{"release_version":"2.4.3","capture_profile":"full","detectors":["null_cipher"]}"#,
        )
        .unwrap();
        assert_eq!(
            record_recordings(&db, &dir, read_pull_metadata(&dir).unwrap().as_ref()).unwrap(),
            2
        );
        assert_eq!(
            record_recordings(&db, &dir, read_pull_metadata(&dir).unwrap().as_ref()).unwrap(),
            0,
            "once each"
        );
        let lines = load_recordings(&db).unwrap();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("\"recording\":\"1795\"") && lines[0].contains("2.4.3"));
    }

    // --- T-OR-228 ---

    #[test]
    fn an_oversized_pull_metadata_file_is_reported_as_too_large() {
        let dir = crate::testutil::TestDir::new("cellsbig");
        let pad = " ".repeat(MAX_PULL_METADATA as usize);
        std::fs::write(
            dir.join("pull-metadata.json"),
            format!("{{\"release_version\":\"2.4.3\"{pad}}}"),
        )
        .unwrap();
        let e = read_pull_metadata(&dir).unwrap_err();
        assert!(e.contains("larger than"), "{e}");
    }

    #[test]
    fn a_malformed_recordings_line_is_refused_not_skipped() {
        let db = crate::testutil::TestDir::new("cellsbad");
        let dir = crate::testutil::TestDir::new("cellsbad");
        std::fs::write(dir.join("1795.qmdl"), b"x").unwrap();
        std::fs::create_dir_all(db.join("cells")).unwrap();
        let bad = "{\"recording\":\"1795\"\n";
        std::fs::write(recordings_path(&db), bad).unwrap();
        let meta = crate::json::parse(r#"{"release_version":"2.4.3"}"#).unwrap();
        let e = record_recordings(&db, &dir, Some(&meta)).unwrap_err();
        assert!(e.contains("recordings.ndjson"), "{e}");
        assert_eq!(
            std::fs::read_to_string(recordings_path(&db)).unwrap(),
            bad,
            "left untouched"
        );
    }

    #[test]
    fn a_valid_json_non_recording_line_is_refused_not_skipped() {
        // A line that parses as JSON but is not an object with a string
        // `recording` (here a JSON array) is corrupt; refusing it stops the
        // describe pass from re-adding the recording and rewriting the bad line.
        let db = crate::testutil::TestDir::new("cellsbad2");
        let dir = crate::testutil::TestDir::new("cellsbad2");
        std::fs::write(dir.join("1795.qmdl"), b"x").unwrap();
        std::fs::create_dir_all(db.join("cells")).unwrap();
        let bad = "[1,2,3]\n";
        std::fs::write(recordings_path(&db), bad).unwrap();
        let meta = crate::json::parse(r#"{"release_version":"2.4.3"}"#).unwrap();
        let e = record_recordings(&db, &dir, Some(&meta)).unwrap_err();
        assert!(e.contains("not an object with a string `recording`"), "{e}");
        assert_eq!(
            std::fs::read_to_string(recordings_path(&db)).unwrap(),
            bad,
            "left untouched"
        );
    }
}
