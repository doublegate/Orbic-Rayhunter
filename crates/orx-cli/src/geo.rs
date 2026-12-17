//! GPS intake and maps (T-OR-144). The RC400L has no GPS, so positions come
//! from elsewhere -- a phone's location history or a GPX logger -- and are
//! joined to recordings by time on the host.
//!
//! `orx gps import --from <file>` reads GPX (`<trkpt lat lon><time>`), Google
//! Takeout `Records.json` (`locations[]` with `latitudeE7`/`longitudeE7` and
//! `timestamp` or `timestampMs`) and the on-device Timeline export
//! (`semanticSegments[].timelinePath[]` with `point` and `time`). Fixes are
//! merged into `<db>/gps/track.tsv` (Unix seconds, latitude, longitude),
//! sorted and de-duplicated.
//!
//! `orx map --out <file.geojson>` writes a GeoJSON FeatureCollection with the
//! track, the cells seen (each at the mean position of its geotagged
//! observations) and the non-Informational warnings of the given pulled
//! archive (one `--archive` directory), each placed at the fix nearest in time (within `MAX_GAP_SECONDS`).
//!
//! Positions are precise location history: the track and maps stay in the
//! gitignored data directory unless the owner chooses to share them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::json::{self, Json};
use crate::subcmd::{self, distance_km};

/// The value flags of `orx gps import` and `orx map`.
pub const GPS_FLAGS: &[&str] = &["--from", "--dir", "--db"];
pub const MAP_FLAGS: &[&str] = &["--out", "--db", "--archive"];

/// A fix further than this in time from an observation does not place it.
pub const MAX_GAP_SECONDS: i64 = 600;

/// A position fix: Unix seconds, latitude, longitude.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fix {
    pub t: i64,
    pub lat: f64,
    pub lon: f64,
}

fn valid(lat: f64, lon: f64) -> bool {
    lat.is_finite()
        && lon.is_finite()
        && (-90.0..=90.0).contains(&lat)
        && (-180.0..=180.0).contains(&lon)
        && !(lat == 0.0 && lon == 0.0)
}

/// A time-sorted track.
#[derive(Debug, Default, Clone)]
pub struct Track {
    fixes: Vec<Fix>,
}

impl Track {
    pub fn from_fixes(mut fixes: Vec<Fix>) -> Self {
        // The track stores 7 decimals (about 1 cm); normalize first, then
        // validate the stored value, so a re-import adds nothing and a point that
        // rounds to 0,0 is dropped here as it would be on load.
        for f in &mut fixes {
            f.lat = (f.lat * 1e7).round() / 1e7;
            f.lon = (f.lon * 1e7).round() / 1e7;
        }
        fixes.retain(|f| valid(f.lat, f.lon));
        fixes.sort_by(|a, b| {
            a.t.cmp(&b.t)
                .then(a.lat.total_cmp(&b.lat))
                .then(a.lon.total_cmp(&b.lon))
        });
        fixes.dedup();
        Self { fixes }
    }

    pub fn len(&self) -> usize {
        self.fixes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fixes.is_empty()
    }

    pub fn fixes(&self) -> &[Fix] {
        &self.fixes
    }

    /// The position at Unix time `t`: the nearest fix within `MAX_GAP_SECONDS`.
    pub fn at(&self, t: i64) -> Option<(f64, f64)> {
        let i = self.fixes.partition_point(|f| f.t < t);
        [i.checked_sub(1), Some(i)]
            .into_iter()
            .flatten()
            .filter_map(|j| self.fixes.get(j))
            .filter(|f| f.t.abs_diff(t) <= MAX_GAP_SECONDS.unsigned_abs())
            .min_by_key(|f| f.t.abs_diff(t))
            .map(|f| (f.lat, f.lon))
    }

    fn path(db: &Path) -> PathBuf {
        db.join("gps").join("track.tsv")
    }

    /// The stored track, or an empty one. Stored lines with an invalid
    /// position (out of range, or 0,0) are left out with a warning naming how
    /// many; a line that does not parse is an error.
    pub fn load(db: &Path) -> Result<Self, String> {
        let (track, skipped) = Self::load_counted(db)?;
        if skipped > 0 {
            eprintln!(
                "warning: {}: {skipped} stored line(s) with an invalid position (out of range or 0,0) ignored",
                Self::path(db).display()
            );
        }
        Ok(track)
    }

    /// The stored track and the number of stored lines left out for an
    /// invalid position (T-OR-215: reported, not silently dropped).
    pub fn load_counted(db: &Path) -> Result<(Self, usize), String> {
        let p = Self::path(db);
        let text = match std::fs::read_to_string(&p) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((Self::default(), 0)),
            Err(e) => return Err(format!("read {}: {e}", p.display())),
        };
        let mut fixes = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let mut parts = line.split('\t');
            let parsed = (|| {
                Some(Fix {
                    t: parts.next()?.parse().ok()?,
                    lat: parts.next()?.parse().ok()?,
                    lon: parts.next()?.parse().ok()?,
                })
            })();
            fixes.push(parsed.ok_or_else(|| format!("{} line {}: malformed", p.display(), n + 1))?);
        }
        // from_fixes drops invalid positions (after the same 7-decimal
        // rounding) and duplicates; count the invalid ones.
        let round = |x: f64| (x * 1e7).round() / 1e7;
        let invalid = fixes
            .iter()
            .filter(|f| !valid(round(f.lat), round(f.lon)))
            .count();
        Ok((Self::from_fixes(fixes), invalid))
    }

    pub fn save(&self, db: &Path) -> Result<(), String> {
        let p = Self::path(db);
        subcmd::private_dir(p.parent().expect("has a parent"))?;
        let text: String = self
            .fixes
            .iter()
            .map(|f| format!("{}\t{:.7}\t{:.7}\n", f.t, f.lat, f.lon))
            .collect();
        subcmd::write_private(&p, text.as_bytes())
    }
}

/// The value of attribute `name` in a tag's attribute text (`s` is what
/// follows the tag name, up to `>`). Attributes are read one after another,
/// so only a whole attribute name matches (`latitude=`, `flat=` or `ns:lat=`
/// is not `lat=`) and text inside another attribute's value never does.
fn attr(s: &str, name: &str) -> Option<String> {
    let b = s.as_bytes();
    let ws = |i: &mut usize| {
        while b.get(*i).is_some_and(u8::is_ascii_whitespace) {
            *i += 1;
        }
    };
    let mut i = 0;
    loop {
        ws(&mut i);
        if matches!(b.get(i), None | Some(b'/' | b'>')) {
            return None;
        }
        let start = i;
        while b
            .get(i)
            .is_some_and(|c| !c.is_ascii_whitespace() && !b"=/>".contains(c))
        {
            i += 1;
        }
        let key = &s[start..i];
        ws(&mut i);
        if b.get(i) != Some(&b'=') {
            continue; // an attribute without a value
        }
        i += 1;
        ws(&mut i);
        let quote = *b.get(i)?;
        if quote != b'"' && quote != b'\'' {
            return None;
        }
        i += 1;
        let len = s[i..].find(quote as char)?;
        if key == name {
            return Some(s[i..i + len].to_string());
        }
        i += len + 1;
    }
}

/// The index of the first `pat` (`<trkpt`, `</trkpt`) in `s` that is a whole
/// tag name: followed by whitespace, `>` or `/` (`<trkptx` does not count).
fn find_tag(s: &str, pat: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(i) = s[from..].find(pat).map(|i| i + from) {
        let next = s.as_bytes().get(i + pat.len());
        if next.is_none_or(|c| c.is_ascii_whitespace() || b">/".contains(c)) {
            return Some(i);
        }
        from = i + 1;
    }
    None
}

/// GPX track points (`<trkpt>` and `<wpt>`, each with a `<time>`).
pub fn parse_gpx(text: &str) -> Vec<Fix> {
    let mut fixes = Vec::new();
    for tag in ["<trkpt", "<wpt", "<rtept"] {
        let closing = format!("</{}", &tag[1..]);
        let mut rest = text;
        while let Some(i) = find_tag(rest, tag) {
            let after = &rest[i + tag.len()..];
            let end = after.find('>').unwrap_or(after.len());
            let head = &after[..end];
            rest = &after[end.min(after.len())..];
            // A self-closing point has no <time> of its own; never borrow the
            // next point's.
            if head.trim_end().ends_with('/') {
                continue;
            }
            let Some(close) = find_tag(after, &closing) else {
                continue;
            };
            let body = &after[end.min(close)..close];
            let time = body.find("<time>").and_then(|j| {
                body[j + 6..]
                    .find("</time>")
                    .map(|k| &body[j + 6..j + 6 + k])
            });
            if let (Some(lat), Some(lon), Some(t)) = (
                attr(head, "lat").and_then(|v| v.trim().parse().ok()),
                attr(head, "lon").and_then(|v| v.trim().parse().ok()),
                time.and_then(subcmd::parse_time),
            ) {
                fixes.push(Fix { t, lat, lon });
            }
        }
    }
    fixes
}

/// `"37.4219983°, -122.084°"` or `"geo:37.4219983,-122.084"`.
fn parse_point(s: &str) -> Option<(f64, f64)> {
    let s = s.trim().trim_start_matches("geo:");
    let mut it = s.split(',').map(|p| p.trim().trim_end_matches('°').trim());
    Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
}

/// Google location history: Takeout `Records.json` or the on-device Timeline
/// export.
pub fn parse_location_history(text: &str) -> Result<Vec<Fix>, String> {
    let v = json::parse(text)?;
    let mut fixes = Vec::new();
    if let Some(locations) = v.get("locations").and_then(Json::as_array) {
        for l in locations {
            let lat = l.get("latitudeE7").and_then(Json::as_f64).map(|x| x / 1e7);
            let lon = l.get("longitudeE7").and_then(Json::as_f64).map(|x| x / 1e7);
            let t = l
                .get("timestamp")
                .and_then(Json::as_str)
                .and_then(subcmd::parse_time)
                .or_else(|| {
                    // A string in Takeout, a JSON number in some exports.
                    let ms = l.get("timestampMs")?;
                    let ms = match ms.as_str() {
                        Some(text) => text.parse::<i64>().ok()?,
                        None => ms.as_f64().filter(|x| x.is_finite() && x.abs() < 1e15)? as i64,
                    };
                    Some(ms / 1000)
                });
            if let (Some(lat), Some(lon), Some(t)) = (lat, lon, t) {
                fixes.push(Fix { t, lat, lon });
            }
        }
    }
    if let Some(segments) = v.get("semanticSegments").and_then(Json::as_array) {
        for seg in segments {
            for p in seg
                .get("timelinePath")
                .and_then(Json::as_array)
                .unwrap_or(&[])
            {
                let pos = p.get("point").and_then(Json::as_str).and_then(parse_point);
                let t = p
                    .get("time")
                    .and_then(Json::as_str)
                    .and_then(subcmd::parse_time);
                if let (Some((lat, lon)), Some(t)) = (pos, t) {
                    fixes.push(Fix { t, lat, lon });
                }
            }
        }
    }
    Ok(fixes)
}

/// Fixes from a file, by its content.
pub fn parse_track_file(text: &str) -> Result<Vec<Fix>, String> {
    if text.contains("<gpx") {
        Ok(parse_gpx(text))
    } else if text.trim_start().starts_with('{') {
        parse_location_history(text)
    } else {
        Err("not a GPX file or a Google location-history JSON export".to_string())
    }
}

/// `orx gps import --from <file> [--db <dir>]`.
/// One line of a recording's GPS file as the daemon stores it
/// (`GET /api/gps-records/{name}`): `system_time` (Unix seconds), `lat`, `lon`.
pub fn parse_device_gps(text: &str) -> Result<Vec<Fix>, String> {
    let mut out = Vec::new();
    for (i, line) in text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
    {
        let v = crate::json::parse(line).map_err(|e| format!("line {}: {e}", i + 1))?;
        let num = |k: &str| v.get(k).and_then(crate::json::Json::as_f64);
        match (num("system_time"), num("lat"), num("lon")) {
            // Whole seconds within a sane range (never a saturating cast).
            (Some(t), Some(lat), Some(lon)) if t.fract() == 0.0 && t.abs() < 1e12 => {
                out.push(Fix {
                    t: t as i64,
                    lat,
                    lon,
                });
            }
            _ => return Err(format!("line {}: not a GPS record", i + 1)),
        }
    }
    Ok(out)
}

/// The largest `<recording>-gps.ndjson` read (as `orx pull-logs` downloads).
const MAX_DEVICE_GPS: u64 = 16 * 1024 * 1024;

/// The fixes in every `<recording>-gps.ndjson` of a pulled archive (regular files
/// only; a symlink is refused, as elsewhere in a pull archive).
fn device_gps_in(dir: &Path) -> Result<Vec<Fix>, String> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("read {}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with("-gps.ndjson"))
        })
        .collect();
    paths.sort();
    if paths.is_empty() {
        return Err(format!(
            "no GPS files (<recording>-gps.ndjson) in {} (pull with orx pull-logs first)",
            dir.display()
        ));
    }
    let mut fixes = Vec::new();
    for p in paths {
        let Some(mut file) = crate::pull::open_regular_nofollow(&p)? else {
            continue;
        };
        let mut text = String::new();
        std::io::Read::read_to_string(
            &mut std::io::Read::take(&mut file, MAX_DEVICE_GPS + 1),
            &mut text,
        )
        .map_err(|e| format!("read {}: {e}", p.display()))?;
        if text.len() as u64 > MAX_DEVICE_GPS {
            return Err(format!(
                "{}: larger than {MAX_DEVICE_GPS} bytes",
                p.display()
            ));
        }
        fixes.extend(parse_device_gps(&text).map_err(|e| format!("{}: {e}", p.display()))?);
    }
    Ok(fixes)
}

pub fn cmd_gps(args: &[String]) -> ExitCode {
    let Some(("import", rest)) = args.split_first().map(|(a, r)| (a.as_str(), r)) else {
        return crate::subcmd_usage("gps needs a subcommand: import");
    };
    let flags = match subcmd::parse(rest, GPS_FLAGS, &[]) {
        Ok(f) => f,
        Err(e) => return crate::subcmd_usage(&e),
    };
    let (from, dir) = (flags.value("--from"), flags.value("--dir"));
    if from.is_some() == dir.is_some() {
        return crate::subcmd_usage(
            "gps import needs exactly one of --from <file> or --dir <pull archive>",
        );
    }
    let db = Path::new(flags.value("--db").unwrap_or("data"));
    let run = || -> Result<(usize, usize), String> {
        let (source, fixes) = match (from, dir) {
            (Some(from), _) => {
                let text =
                    std::fs::read_to_string(from).map_err(|e| format!("read {from}: {e}"))?;
                (from.to_string(), parse_track_file(&text)?)
            }
            (_, Some(dir)) => (dir.to_string(), device_gps_in(Path::new(dir))?),
            _ => unreachable!("exactly one is set"),
        };
        // Validate (range, 0,0) before deciding the source had positions.
        let new = Track::from_fixes(fixes).fixes().to_vec();
        if new.is_empty() {
            return Err(format!("{source}: no valid timestamped positions found"));
        }
        // Held from the read to the write (T-OR-215).
        let _lock = crate::dblock::lock(db)?;
        let mut track = Track::load(db)?;
        let before = track.len();
        let mut all = track.fixes.clone();
        all.extend(new);
        track = Track::from_fixes(all);
        track.save(db)?;
        Ok((track.len().saturating_sub(before), track.len()))
    };
    match run() {
        Ok((added, total)) => {
            println!(
                "gps import: {added} new fix(es), {total} in the track ({})",
                db.join("gps/track.tsv").display()
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The non-Informational warnings of one analysis NDJSON: (Unix time,
/// severity, message).
pub fn warnings_in(ndjson: &str) -> Vec<(i64, String, String)> {
    // Both encodings the daemon has shipped (as `archive::severity_rank`):
    // a bare string ("Medium") and the legacy tagged object
    // {"type":"QualitativeWarning","severity":"Medium"}.
    let severity = |e: &Json| -> Option<String> {
        let et = e.get("event_type")?;
        if let Some(s) = et.as_str() {
            return Some(s.to_string());
        }
        match et.get("type").and_then(Json::as_str) {
            Some("QualitativeWarning") => et
                .get("severity")
                .and_then(Json::as_str)
                .map(str::to_string),
            Some(other) => Some(other.to_string()),
            None => None,
        }
    };
    let mut out = Vec::new();
    for line in ndjson.lines() {
        let Ok(v) = json::parse(line) else { continue };
        let Some(t) = v
            .get("packet_timestamp")
            .and_then(Json::as_str)
            .and_then(subcmd::parse_time)
        else {
            continue;
        };
        let mut events: Vec<&Json> = v
            .get("events")
            .and_then(Json::as_array)
            .unwrap_or(&[])
            .iter()
            .collect();
        for a in v
            .get("additional_events")
            .and_then(Json::as_array)
            .unwrap_or(&[])
        {
            if let Some(e) = a.get("event") {
                events.push(e);
            }
        }
        for e in events {
            let (Some(kind), Some(msg)) = (severity(e), e.get("message").and_then(Json::as_str))
            else {
                continue;
            };
            if kind != "Informational" {
                out.push((t, kind, msg.to_string()));
            }
        }
    }
    out
}

fn point(lat: f64, lon: f64, props: BTreeMap<String, Json>) -> Json {
    let mut f = BTreeMap::new();
    f.insert("type".into(), Json::Str("Feature".into()));
    let mut g = BTreeMap::new();
    g.insert("type".into(), Json::Str("Point".into()));
    g.insert(
        "coordinates".into(),
        Json::Arr(vec![Json::Num(lon), Json::Num(lat)]),
    );
    f.insert("geometry".into(), Json::Obj(g));
    f.insert("properties".into(), Json::Obj(props));
    Json::Obj(f)
}

/// Build the map: the track, the cells (mean position of their geotagged
/// observations) and the warnings. Returns the GeoJSON and counts.
pub fn build_map(
    track: &Track,
    cells: &[crate::cells::Observation],
    warnings: &[(String, i64, String, String)],
) -> (Json, usize, usize, usize) {
    let mut features = Vec::new();
    if !track.is_empty() {
        let mut f = BTreeMap::new();
        f.insert("type".into(), Json::Str("Feature".into()));
        let mut g = BTreeMap::new();
        let positions: Vec<Json> = track
            .fixes()
            .iter()
            .map(|x| Json::Arr(vec![Json::Num(x.lon), Json::Num(x.lat)]))
            .collect();
        // RFC 7946: a LineString needs two positions; one fix is a Point.
        if positions.len() == 1 {
            g.insert("type".into(), Json::Str("Point".into()));
            g.insert("coordinates".into(), positions[0].clone());
        } else {
            g.insert("type".into(), Json::Str("LineString".into()));
            g.insert("coordinates".into(), Json::Arr(positions));
        }
        f.insert("geometry".into(), Json::Obj(g));
        let mut p = BTreeMap::new();
        p.insert("layer".into(), Json::Str("track".into()));
        f.insert("properties".into(), Json::Obj(p));
        features.push(Json::Obj(f));
    }
    // Cells: mean of geotagged observations per cell key. SIB1 identities and
    // serving cells only: a SIB2 fingerprint is not a sighting (it would weigh its
    // cell twice), and neighbour PCIs, reused across a network, would flood the map.
    let mut sums: BTreeMap<String, (f64, f64, usize, &crate::cells::Observation)> = BTreeMap::new();
    for o in cells
        .iter()
        .filter(|o| o.kind == "sib1" || o.kind == "serving")
    {
        if let Some((lat, lon)) = track.at(o.t) {
            let e = sums.entry(o.key()).or_insert((0.0, 0.0, 0, o));
            e.0 += lat;
            e.1 += lon;
            e.2 += 1;
        }
    }
    let n_cells = sums.len();
    for (key, (slat, slon, n, o)) in &sums {
        let mut p = BTreeMap::new();
        p.insert("layer".into(), Json::Str("cell".into()));
        p.insert("cell".into(), Json::Str(key.clone()));
        p.insert("kind".into(), Json::Str(o.kind.clone()));
        p.insert("observations".into(), Json::Num(*n as f64));
        features.push(point(slat / *n as f64, slon / *n as f64, p));
    }
    let mut n_warn = 0;
    let mut unplaced = 0;
    for (recording, t, kind, msg) in warnings {
        match track.at(*t) {
            Some((lat, lon)) => {
                let mut p = BTreeMap::new();
                p.insert("layer".into(), Json::Str("warning".into()));
                p.insert("severity".into(), Json::Str(kind.clone()));
                p.insert("message".into(), Json::Str(msg.clone()));
                p.insert("recording".into(), Json::Str(recording.clone()));
                p.insert("time".into(), Json::Str(subcmd::format_time(*t)));
                features.push(point(lat, lon, p));
                n_warn += 1;
            }
            None => unplaced += 1,
        }
    }
    let mut fc = BTreeMap::new();
    fc.insert("type".into(), Json::Str("FeatureCollection".into()));
    fc.insert("features".into(), Json::Arr(features));
    (Json::Obj(fc), n_cells, n_warn, unplaced)
}

/// `orx map --out <file.geojson> [--db <dir>] [--archive <pull dir>]`.
pub fn cmd_map(args: &[String]) -> ExitCode {
    let flags = match subcmd::parse(args, MAP_FLAGS, &[]) {
        Ok(f) => f,
        Err(e) => return crate::subcmd_usage(&e),
    };
    let Some(out) = flags.value("--out") else {
        return crate::subcmd_usage("map needs --out <file.geojson>");
    };
    let db = Path::new(flags.value("--db").unwrap_or("data"));
    let run = || -> Result<(usize, usize, usize, usize), String> {
        let track = Track::load(db)?;
        if track.is_empty() {
            return Err(format!(
                "no GPS track in {} (run `orx gps import` first)",
                db.display()
            ));
        }
        let cells = crate::cells::load_observations(db)?;
        let mut warnings = Vec::new();
        if let Some(dir) = flags.value("--archive") {
            let mut names: Vec<PathBuf> = std::fs::read_dir(dir)
                .map_err(|e| format!("read {dir}: {e}"))?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| {
                    p.is_file()
                        && p.extension().is_some_and(|x| x == "ndjson")
                        && p.file_stem()
                            .and_then(|s| s.to_str())
                            .is_some_and(|s| s != "cells" && !s.ends_with("-gps"))
                })
                .collect();
            names.sort();
            for p in names {
                let text = std::fs::read_to_string(&p)
                    .map_err(|e| format!("read {}: {e}", p.display()))?;
                let rec = p
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string();
                warnings.extend(
                    warnings_in(&text)
                        .into_iter()
                        .map(|(t, k, m)| (rec.clone(), t, k, m)),
                );
            }
        }
        let (map, n_cells, n_warn, unplaced) = build_map(&track, &cells, &warnings);
        subcmd::write_private(Path::new(out), map.to_json().as_bytes())?;
        Ok((track.len(), n_cells, n_warn, unplaced))
    };
    match run() {
        Ok((fixes, cells, warns, unplaced)) => {
            println!(
                "map: {fixes} track fix(es), {cells} cell(s) and {warns} warning(s) placed \
                 ({unplaced} warning(s) had no fix within {} min) -> {out}",
                MAX_GAP_SECONDS / 60
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Whether two positions are within `km` of each other.
pub fn near(a: (f64, f64), b: (f64, f64), km: f64) -> bool {
    distance_km(a.0, a.1, b.0, b.1) <= km
}

#[cfg(test)]
mod tests {
    use super::*;

    // Synthetic positions only (an ocean grid square), never a real trip.
    const GPX: &str = r#"<?xml version="1.0"?><gpx version="1.1"><trk><trkseg>
        <trkpt lat="10.0000" lon="-30.0000"><time>2025-01-01T00:00:00Z</time></trkpt>
        <trkpt lat='10.0100' lon='-30.0100'><ele>1</ele><time>2025-01-01T00:05:00Z</time></trkpt>
        <trkpt lat="10.0200" lon="-30.0200"></trkpt>
        <trkpt lat="999" lon="0"><time>2025-01-01T00:06:00Z</time></trkpt>
        </trkseg></trk></gpx>"#;

    #[test]
    fn gpx_points_with_a_time_are_read_and_invalid_ones_dropped() {
        let t = Track::from_fixes(parse_gpx(GPX));
        assert_eq!(t.len(), 2);
        assert_eq!(
            t.fixes()[0],
            Fix {
                t: 1_735_689_600,
                lat: 10.0,
                lon: -30.0
            }
        );
    }

    #[test]
    fn google_location_history_formats_are_read() {
        let records = r#"{"locations":[
            {"latitudeE7":100000000,"longitudeE7":-300000000,"timestamp":"2025-01-01T00:00:00Z"},
            {"latitudeE7":100100000,"longitudeE7":-300100000,"timestampMs":"1735689900000"}]}"#;
        assert_eq!(parse_track_file(records).unwrap().len(), 2);
        let timeline = r#"{"semanticSegments":[{"timelinePath":[
            {"point":"10.0°, -30.0°","time":"2025-01-01T00:00:00.000+00:00"},
            {"point":"geo:10.01,-30.01","time":"2025-01-01T00:05:00Z"}]}]}"#;
        assert_eq!(parse_track_file(timeline).unwrap().len(), 2);
        assert!(parse_track_file("time,lat,lon").is_err());
    }

    #[test]
    fn a_position_is_the_nearest_fix_within_ten_minutes() {
        let t = Track::from_fixes(parse_gpx(GPX));
        assert_eq!(t.at(1_735_689_600 + 60), Some((10.0, -30.0)));
        assert_eq!(t.at(1_735_689_600 + 280), Some((10.01, -30.01)));
        assert_eq!(t.at(1_735_689_600 + 300 + MAX_GAP_SECONDS + 1), None);
        assert_eq!(t.at(1_735_689_600 - MAX_GAP_SECONDS - 1), None);
    }

    #[test]
    fn warnings_are_read_from_analysis_rows_and_informational_skipped() {
        let nd = r#"{"analyzers":[]}
{"packet_timestamp":"2025-01-01T00:01:00Z","events":[null,{"event_type":"Medium","message":"m"},{"event_type":"Informational","message":"i"}]}
{"packet_timestamp":"2025-01-01T00:02:00Z","events":[null],"additional_events":[{"analyzer":0,"event":{"event_type":"Low","message":"l"}}]}"#;
        let w = warnings_in(nd);
        assert_eq!(w.len(), 2);
        assert_eq!(w[0], (1_735_689_660, "Medium".to_string(), "m".to_string()));
        assert_eq!(w[1].1, "Low");
    }

    #[test]
    fn the_map_places_cells_and_warnings_on_the_track() {
        let track = Track::from_fixes(parse_gpx(GPX));
        let cells = vec![crate::cells::Observation::synthetic(
            1_735_689_600 + 30,
            "serving",
            "serving:1001:101",
        )];
        let warnings = vec![
            (
                "r".to_string(),
                1_735_689_600 + 290,
                "Medium".to_string(),
                "m".to_string(),
            ),
            (
                "r".to_string(),
                1_735_689_600 + 9_999,
                "Low".to_string(),
                "far in time".to_string(),
            ),
        ];
        let (map, n_cells, n_warn, unplaced) = build_map(&track, &cells, &warnings);
        assert_eq!((n_cells, n_warn, unplaced), (1, 1, 1));
        let text = map.to_json();
        assert!(text.contains("\"FeatureCollection\"") && text.contains("\"LineString\""));
        assert!(json::parse(&text).is_ok());
    }

    #[test]
    fn attributes_match_whole_names_only() {
        assert_eq!(attr(r#" flat="1" lat="2""#, "lat"), Some("2".to_string()));
        assert_eq!(attr(r#" flat="1""#, "lat"), None);
    }

    #[test]
    fn gpx_tags_and_attributes_match_whole_names_only() {
        // T-OR-215: `<trkptx>` is not `<trkpt>`, `latitude=` is not `lat=`,
        // and text inside another attribute's value is not an attribute.
        let gpx = r#"<gpx><trkptx lat="11.0" lon="-31.0"><time>2025-01-01T00:00:00Z</time></trkptx>
            <trkpt latitude="12.0" lat="10.0" lon="-30.0"><time>2025-01-01T00:01:00Z</time></trkpt>
            <trkpt desc=" lat='13.0' lon='-33.0'"><time>2025-01-01T00:02:00Z</time></trkpt>
            <wptx lat="14.0" lon="-34.0"><time>2025-01-01T00:03:00Z</time></wptx></gpx>"#;
        assert_eq!(
            parse_gpx(gpx),
            vec![Fix {
                t: 1_735_689_660,
                lat: 10.0,
                lon: -30.0
            }]
        );
        assert_eq!(
            attr(r#" desc=" lat='1'" lat="2""#, "lat"),
            Some("2".to_string())
        );
        assert_eq!(attr(r#" desc=" lat='1'""#, "lat"), None);
        assert_eq!(attr(r#" latitude="1""#, "lat"), None);
        assert_eq!(attr(r#" lat = "3""#, "lat"), Some("3".to_string()));
        // A closing tag of a longer name does not end the point.
        let gpx = r#"<gpx><trkpt lat="10.0" lon="-30.0"><x></trkptx><time>2025-01-01T00:00:00Z</time></trkpt></gpx>"#;
        assert_eq!(parse_gpx(gpx).len(), 1);
    }

    #[test]
    fn numeric_timestamp_ms_is_read() {
        let records = r#"{"locations":[
            {"latitudeE7":100000000,"longitudeE7":-300000000,"timestampMs":1735689600000}]}"#;
        assert_eq!(
            parse_location_history(records).unwrap(),
            vec![Fix {
                t: 1_735_689_600,
                lat: 10.0,
                lon: -30.0
            }]
        );
    }

    #[test]
    fn invalid_stored_track_lines_are_counted_not_silently_dropped() {
        let dir = std::env::temp_dir().join(format!("orx-geo-bad-{}", subcmd::unique_suffix()));
        std::fs::create_dir_all(dir.join("gps")).unwrap();
        std::fs::write(
            dir.join("gps/track.tsv"),
            "1735689600\t10.0000000\t-30.0000000\n1735689660\t95.0000000\t-30.0000000\n1735689720\t0.0000000\t0.0000000\n",
        )
        .unwrap();
        let (track, skipped) = Track::load_counted(&dir).unwrap();
        assert_eq!((track.len(), skipped), (1, 2));
        std::fs::write(dir.join("gps/track.tsv"), "1735689600\tx\t-30.0\n").unwrap();
        assert!(Track::load(&dir).is_err(), "unparsable lines still fail");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_self_closing_point_never_borrows_a_later_time() {
        let gpx = r#"<gpx><wpt lat="11.0" lon="-31.0"/>
            <trkpt lat="10.0" lon="-30.0"><time>2025-01-01T00:00:00Z</time></trkpt></gpx>"#;
        let fixes = parse_gpx(gpx);
        assert_eq!(
            fixes,
            vec![Fix {
                t: 1_735_689_600,
                lat: 10.0,
                lon: -30.0
            }]
        );
    }

    #[test]
    fn a_reimport_of_high_precision_points_adds_nothing() {
        let gpx = r#"<gpx><trkpt lat="10.123456789" lon="-30.987654321"><time>2025-01-01T00:00:00Z</time></trkpt></gpx>"#;
        let dir = std::env::temp_dir().join(format!("orx-geo-rt-{}", subcmd::unique_suffix()));
        Track::from_fixes(parse_gpx(gpx)).save(&dir).unwrap();
        let mut all = Track::load(&dir).unwrap().fixes().to_vec();
        all.extend(parse_gpx(gpx));
        assert_eq!(Track::from_fixes(all).len(), 1);
        let tiny = Fix {
            t: 1,
            lat: 0.00000001,
            lon: 0.00000001,
        };
        assert!(
            Track::from_fixes(vec![tiny]).is_empty(),
            "rounds to 0,0, dropped"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_tagged_warnings_are_read() {
        let nd = r#"{"packet_timestamp":"2025-01-01T00:01:00Z","events":[{"event_type":{"type":"QualitativeWarning","severity":"Medium"},"message":"m"},{"event_type":{"type":"Informational"},"message":"i"}]}"#;
        let w = warnings_in(nd);
        assert_eq!(
            w,
            vec![(1_735_689_660, "Medium".to_string(), "m".to_string())]
        );
    }

    #[test]
    fn a_one_fix_track_is_a_point() {
        let track = Track::from_fixes(vec![Fix {
            t: 1_735_689_600,
            lat: 10.0,
            lon: -30.0,
        }]);
        let (map, ..) = build_map(&track, &[], &[]);
        let text = map.to_json();
        assert!(text.contains("\"Point\"") && !text.contains("LineString"));
    }

    #[test]
    fn the_track_saves_privately_and_loads_back() {
        let dir = std::env::temp_dir().join(format!("orx-geo-{}", std::process::id()));
        let t = Track::from_fixes(parse_gpx(GPX));
        t.save(&dir).unwrap();
        let back = Track::load(&dir).unwrap();
        assert_eq!(back.fixes(), t.fixes());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("gps/track.tsv"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    // --- T-OR-215: GPS records pulled from the device ---

    #[test]
    fn device_gps_lines_parse_and_a_bad_one_is_refused() {
        let ok = "{\"latest_packet_timestamp\":null,\"system_time\":1797000000,\"lat\":10.5,\"lon\":-30.25}\n\n";
        let fixes = parse_device_gps(ok).unwrap();
        assert_eq!(fixes.len(), 1);
        assert_eq!(
            (fixes[0].t, fixes[0].lat, fixes[0].lon),
            (1797000000, 10.5, -30.25)
        );
        assert!(
            parse_device_gps("{\"system_time\":1,\"lat\":10.0}\n").is_err(),
            "no lon"
        );
        assert!(parse_device_gps("{\"system_time\":1.5,\"lat\":10.0,\"lon\":1.0}\n").is_err());
        assert!(parse_device_gps("not json\n").is_err());
        // A time far outside any real clock is refused, not saturated.
        assert!(parse_device_gps("{\"system_time\":1e300,\"lat\":10.0,\"lon\":1.0}\n").is_err());
    }

    #[test]
    fn gps_files_in_an_archive_are_read_and_nothing_else() {
        let dir = crate::testutil::TestDir::new("geo");
        let line = |t: i64| {
            format!(
                "{{\"latest_packet_timestamp\":null,\"system_time\":{t},\"lat\":10.0,\"lon\":-30.0}}\n"
            )
        };
        std::fs::write(dir.join("1795-gps.ndjson"), line(1797000000)).unwrap();
        std::fs::write(dir.join("1796-gps.ndjson"), line(1797000100)).unwrap();
        // An analysis report in the same archive is not a GPS file.
        std::fs::write(dir.join("1795.ndjson"), "{\"report_version\":2}\n").unwrap();
        let fixes = device_gps_in(&dir).unwrap();
        assert_eq!(
            fixes.iter().map(|f| f.t).collect::<Vec<_>>(),
            vec![1797000000, 1797000100]
        );
        // An oversized GPS file is refused, not read whole.
        let big = crate::testutil::TestDir::new("geobig");
        std::fs::write(
            big.join("1-gps.ndjson"),
            vec![b' '; (MAX_DEVICE_GPS + 1) as usize],
        )
        .unwrap();
        assert!(device_gps_in(&big).is_err());
        let empty = crate::testutil::TestDir::new("geo");
        assert!(device_gps_in(&empty).is_err(), "no GPS files is an error");
    }
}
