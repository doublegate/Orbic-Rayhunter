//! SCAT / QCSuper cross-decode interop (T-OR-146, extends T-OR-093).
//!
//! `orx interop compare --ours <capture> --theirs <capture>` reads two GSMTAP
//! captures of the same recording -- ours from `rayhunter-check --pcapify`,
//! theirs from SCAT (`scat -t qc -d <qmdl> -F <pcap>`) or QCSuper -- and
//! compares the message counts per GSMTAP type and sub-type. A divergence past
//! the tolerance (percent of the larger count, default 5) exits 1: one decoder
//! is dropping or mis-framing messages of that kind. Exit 2 is a usage error and
//! exit 3 an unreadable or malformed capture, so neither reads as a divergence.
//!
//! Both pcap (either byte order, micro- or nanosecond) and pcapng are read, and
//! GSMTAP is found inside Ethernet, raw IPv4/IPv6, Linux cooked (SLL/SLL2) or
//! BSD loopback framing as UDP port 4729. Only packet headers are read; no
//! payload is printed, so the comparison output carries no identifiers.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

use crate::subcmd;

pub const GSMTAP_PORT: u16 = 4729;

/// The value flags of `orx interop`.
pub const VALUE_FLAGS: &[&str] = &["--ours", "--theirs", "--tolerance"];

/// A GSMTAP kind: (header version, type, sub-type). GSMTAP v3 LTE RRC is mapped
/// to its v2 equivalent (see `v3_to_v2`) so the two decoders compare like for
/// like; other v3 kinds keep version 3.
pub type Kind = (u8, u16, u16);

/// Kind -> count.
pub type Counts = BTreeMap<Kind, u64>;

/// A human name for a GSMTAP kind (libosmocore gsmtap.h; SCAT's v3 table).
pub fn type_name(kind: Kind) -> &'static str {
    match kind {
        (2, 0x01, _) => "GSM Um",
        (2, 0x02, _) => "GSM Abis",
        (2, 0x03, _) => "GSM Um burst",
        (2, 0x04, _) => "SIM",
        (2, 0x0c, _) => "UMTS RRC",
        (2, 0x0d, _) => "LTE RRC",
        (2, 0x0e, _) => "LTE MAC",
        (2, 0x0f, _) => "LTE MAC framed",
        (2, 0x12, _) => "LTE NAS",
        (3, 0x0400, _) => "v3 LTE MAC",
        (3, 0x0403, _) => "v3 LTE RRC",
        (3, 0x0404, _) => "v3 NAS EPS",
        (3, 0x0503, _) => "v3 NR RRC",
        (3, 0x0504, _) => "v3 NAS 5GS",
        _ => "other",
    }
}

/// The GSMTAP v2 LTE RRC sub-type of a v3 LTE RRC sub-type, where one exists.
/// SCAT writes v3 when the EARFCN does not fit v2's 14-bit ARFCN field.
pub fn v3_to_v2(sub: u16) -> Option<u16> {
    Some(match sub {
        0x0001 => 4,  // BCCH-BCH
        0x0002 => 8,  // BCCH-BCH-MBMS
        0x0003 => 5,  // BCCH-DL-SCH
        0x0004 => 9,  // BCCH-DL-SCH-BR
        0x0005 => 10, // BCCH-DL-SCH-MBMS
        0x0006 => 7,  // MCCH
        0x0007 => 6,  // PCCH
        0x0008 => 0,  // DL-CCCH
        0x0009 => 1,  // DL-DCCH
        0x000a => 2,  // UL-CCCH
        0x000b => 3,  // UL-DCCH
        0x000c => 11, // SC-MCCH
        _ => return None,
    })
}

fn u16_be(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*b.get(i)?, *b.get(i + 1)?]))
}

/// The GSMTAP kind of an IP packet, if it is GSMTAP over UDP.
fn gsmtap_in_ip(ip: &[u8]) -> Option<Kind> {
    let version = ip.first()? >> 4;
    let (proto, payload) = match version {
        4 => {
            let ihl = usize::from(ip[0] & 0x0f) * 4;
            if ihl < 20 {
                return None;
            }
            (*ip.get(9)?, ip.get(ihl..)?)
        }
        6 => (*ip.get(6)?, ip.get(40..)?),
        _ => return None,
    };
    if proto != 17 {
        return None;
    }
    let (src, dst) = (u16_be(payload, 0)?, u16_be(payload, 2)?);
    if src != GSMTAP_PORT && dst != GSMTAP_PORT {
        return None;
    }
    let g = payload.get(8..)?;
    match *g.first()? {
        // v2: version, header length (32-bit words), type, ..., sub-type at 12.
        2 if usize::from(*g.get(1)?) * 4 >= 16 && g.len() >= usize::from(g[1]) * 4 => {
            Some((2, u16::from(*g.get(2)?), u16::from(*g.get(12)?)))
        }
        // v3: version, reserved, header length (u16 words), type (u16), sub-type (u16).
        3 if usize::from(u16_be(g, 2)?) * 4 >= 8 && g.len() >= usize::from(u16_be(g, 2)?) * 4 => {
            let (t, sub) = (u16_be(g, 4)?, u16_be(g, 6)?);
            match (t, v3_to_v2(sub)) {
                (0x0403, Some(v2)) => Some((2, 0x0d, v2)),
                (0x0404, _) => Some((2, 0x12, sub)),
                _ => Some((3, t, sub)),
            }
        }
        _ => None,
    }
}

/// The GSMTAP of one captured frame with the given link type.
fn gsmtap_in_frame(linktype: u32, frame: &[u8]) -> Option<Kind> {
    match linktype {
        // Ethernet, with any number of VLAN tags.
        1 => {
            let mut off = 12;
            let mut ethertype = u16_be(frame, off)?;
            while ethertype == 0x8100 || ethertype == 0x88a8 {
                off += 4;
                ethertype = u16_be(frame, off)?;
            }
            matches!(ethertype, 0x0800 | 0x86dd).then_some(())?;
            gsmtap_in_ip(frame.get(off + 2..)?)
        }
        // BSD loopback: a 4-byte address family.
        0 | 108 => gsmtap_in_ip(frame.get(4..)?),
        // Raw IP (101, 12, 14), IPv4 (228), IPv6 (229).
        12 | 14 | 101 | 228 | 229 => gsmtap_in_ip(frame),
        // Linux cooked SLL (16-byte header) and SLL2 (20-byte header).
        113 => gsmtap_in_ip(frame.get(16..)?),
        276 => gsmtap_in_ip(frame.get(20..)?),
        _ => None,
    }
}

/// Count the GSMTAP messages in a pcap or pcapng file. Returns the counts and
/// the number of frames that were not GSMTAP.
pub fn count(data: &[u8]) -> Result<(Counts, u64), String> {
    let magic = data.get(..4).ok_or("file too short to be a capture")?;
    let mut counts = Counts::new();
    let mut other = 0u64;
    let mut add = |linktype: u32, frame: &[u8]| match gsmtap_in_frame(linktype, frame) {
        Some(k) => *counts.entry(k).or_default() += 1,
        None => other += 1,
    };
    if magic == [0x0a, 0x0d, 0x0d, 0x0a] {
        // pcapng: blocks of (type, total length, body, total length).
        let mut i = 0;
        let mut le = true;
        let mut linktypes: Vec<u32> = Vec::new();
        while i + 12 <= data.len() {
            let rd = |at: usize, le: bool| -> Option<u32> {
                let b: [u8; 4] = data.get(at..at + 4)?.try_into().ok()?;
                Some(if le {
                    u32::from_le_bytes(b)
                } else {
                    u32::from_be_bytes(b)
                })
            };
            let btype_raw: [u8; 4] = data[i..i + 4].try_into().expect("4 bytes");
            if btype_raw == [0x0a, 0x0d, 0x0d, 0x0a] {
                // Section header: the byte-order magic decides the section's order.
                le = match data.get(i + 8..i + 12) {
                    Some([0x4d, 0x3c, 0x2b, 0x1a]) => true,
                    Some([0x1a, 0x2b, 0x3c, 0x4d]) => false,
                    _ => return Err("pcapng: bad byte-order magic".into()),
                };
                linktypes.clear();
            }
            let btype = rd(i, le).ok_or("pcapng: truncated block")?;
            let len = rd(i + 4, le).ok_or("pcapng: truncated block")? as usize;
            if len < 12
                || !len.is_multiple_of(4)
                || i.checked_add(len).is_none_or(|e| e > data.len())
            {
                return Err(format!("pcapng: bad block length at offset {i}"));
            }
            // A section header is at least 28 bytes (magic, length, byte-order
            // magic, version, section length, trailing length).
            if btype_raw == [0x0a, 0x0d, 0x0d, 0x0a] && len < 28 {
                return Err(format!("pcapng: short section header at offset {i}"));
            }
            let body = &data[i + 8..i + len - 4];
            match btype {
                // Interface description: link type in the low 16 bits.
                1 => {
                    let lt: [u8; 2] = body
                        .get(..2)
                        .and_then(|b| b.try_into().ok())
                        .ok_or("pcapng: truncated interface block")?;
                    linktypes.push(u32::from(if le {
                        u16::from_le_bytes(lt)
                    } else {
                        u16::from_be_bytes(lt)
                    }));
                }
                // Enhanced packet: interface id, ts hi, ts lo, captured len, orig len, data.
                6 => {
                    let iface = rd(i + 8, le).ok_or("pcapng: truncated EPB")? as usize;
                    let caplen = rd(i + 20, le).ok_or("pcapng: truncated EPB")? as usize;
                    let frame = body
                        .get(20..20usize.saturating_add(caplen))
                        .ok_or("pcapng: EPB overruns its block")?;
                    let lt = *linktypes
                        .get(iface)
                        .ok_or("pcapng: packet for an unknown interface")?;
                    add(lt, frame);
                }
                // Simple packet: original length, then data (interface 0).
                3 => {
                    let lt = *linktypes
                        .first()
                        .ok_or("pcapng: packet before any interface")?;
                    add(lt, body.get(4..).unwrap_or(&[]));
                }
                _ => {}
            }
            i += len;
        }
        if i != data.len() {
            return Err(format!(
                "pcapng: {} trailing byte(s) after the last block",
                data.len() - i
            ));
        }
        return Ok((counts, other));
    }
    let le = match magic {
        [0xd4, 0xc3, 0xb2, 0xa1] | [0x4d, 0x3c, 0xb2, 0xa1] => true,
        [0xa1, 0xb2, 0xc3, 0xd4] | [0xa1, 0xb2, 0x3c, 0x4d] => false,
        _ => return Err("not a pcap or pcapng file".into()),
    };
    let rd = |at: usize| -> Option<u32> {
        let b: [u8; 4] = data.get(at..at + 4)?.try_into().ok()?;
        Some(if le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    };
    let linktype = rd(20).ok_or("pcap: truncated header")? & 0x0fff_ffff;
    let mut i = 24;
    while i < data.len() {
        let caplen = rd(i + 8).ok_or("pcap: truncated record header")? as usize;
        let frame = data
            .get(i + 16..(i + 16).saturating_add(caplen))
            .ok_or("pcap: record overruns the file")?;
        add(linktype, frame);
        i += 16 + caplen;
    }
    Ok((counts, other))
}

/// How one kind compares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Within the tolerance.
    Match,
    /// Beyond the tolerance, or a kind only the other decoder produced: our
    /// parser may be dropping or mis-framing messages of this kind.
    Diverges,
    /// Only we produced it: the other decoder does not cover this kind (SCAT
    /// 2.1 has no LTE MAC export). Reported, not a failure.
    TheirsLacks,
}

/// One row of the comparison: (kind, ours, theirs, verdict).
pub type Row = (Kind, u64, u64, Verdict);

/// Compare two count sets. A row diverges when the difference exceeds
/// `tolerance_pct` of the larger count, or when only `theirs` has the kind.
pub fn compare(ours: &Counts, theirs: &Counts, tolerance_pct: f64) -> Vec<Row> {
    let mut keys: Vec<Kind> = ours.keys().chain(theirs.keys()).copied().collect();
    keys.sort_unstable();
    keys.dedup();
    keys.into_iter()
        .map(|k| {
            let (a, b) = (
                ours.get(&k).copied().unwrap_or(0),
                theirs.get(&k).copied().unwrap_or(0),
            );
            let verdict = if b == 0 && a > 0 {
                Verdict::TheirsLacks
            } else if (a == 0 && b > 0) // only theirs: diverges whatever the tolerance
                || a.abs_diff(b) as f64 > a.max(b) as f64 * tolerance_pct / 100.0
            {
                Verdict::Diverges
            } else {
                Verdict::Match
            };
            (k, a, b, verdict)
        })
        .collect()
}

/// `orx interop compare --ours <capture> --theirs <capture> [--tolerance <pct>]`.
pub fn cmd_interop(args: &[String]) -> ExitCode {
    let Some(("compare", rest)) = args.split_first().map(|(a, r)| (a.as_str(), r)) else {
        return crate::subcmd_usage("interop needs a subcommand: compare");
    };
    let f = match subcmd::parse(rest, VALUE_FLAGS, &[]) {
        Ok(f) => f,
        Err(e) => return crate::subcmd_usage(&e),
    };
    let (Some(ours), Some(theirs)) = (f.value("--ours"), f.value("--theirs")) else {
        return crate::subcmd_usage(
            "interop compare needs --ours <capture> and --theirs <capture>",
        );
    };
    let tolerance = match f.value("--tolerance").map(str::parse::<f64>) {
        None => 5.0,
        Some(Ok(t)) if (0.0..=100.0).contains(&t) => t,
        Some(_) => return crate::subcmd_usage("--tolerance must be a percentage from 0 to 100"),
    };
    let load = |p: &str| -> Result<(Counts, u64), String> {
        let data = std::fs::read(Path::new(p)).map_err(|e| format!("read {p}: {e}"))?;
        count(&data).map_err(|e| format!("{p}: {e}"))
    };
    let ((a, a_other), (b, b_other)) = match (load(ours), load(theirs)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("error: {e}");
            // 3: an input could not be read; distinct from 1 (divergence) and 2 (usage).
            return ExitCode::from(3);
        }
    };
    // A capture with no GSMTAP at all is a failed decode or the wrong file,
    // not a comparison; every kind would otherwise read as their gap.
    for (side, counts, p) in [("ours", &a, ours), ("theirs", &b, theirs)] {
        if counts.is_empty() {
            eprintln!("error: {side} ({p}) holds no GSMTAP messages");
            return ExitCode::from(3);
        }
    }
    let rows = compare(&a, &b, tolerance);
    println!(
        "{:<15} {:<12} {:>8} {:>8}",
        "type", "id/sub", "ours", "theirs"
    );
    for ((v, t, sub), x, y, verdict) in &rows {
        let id = if *v == 2 {
            format!("{t:#04x}/{sub}")
        } else {
            format!("v3 {t:#06x}/{sub}")
        };
        println!(
            "{:<15} {id:<12} {x:>8} {y:>8}{}",
            type_name((*v, *t, *sub)),
            match verdict {
                Verdict::Match => "",
                Verdict::Diverges => "   DIVERGES",
                Verdict::TheirsLacks => "   (not decoded by theirs)",
            }
        );
    }
    let total = |c: &Counts| c.values().sum::<u64>();
    let diverging = rows.iter().filter(|r| r.3 == Verdict::Diverges).count();
    println!(
        "total GSMTAP: ours {} theirs {} (non-GSMTAP frames: ours {a_other}, theirs {b_other}); \
         {diverging} kind(s) beyond {tolerance}%",
        total(&a),
        total(&b)
    );
    if diverging == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An IPv4/UDP/GSMTAP packet of the given type and sub-type.
    fn gsmtap_ip(t: u8, sub: u8) -> Vec<u8> {
        let mut g = vec![2, 4, t, 0, 0, 0, 0, 0, 0, 0, 0, 0, sub, 0, 0, 0, 0xaa];
        let mut udp = vec![0x30, 0x39, 0x12, 0x79, 0, 0, 0, 0];
        udp.append(&mut g);
        let mut ip = vec![
            0x45, 0, 0, 0, 0, 0, 0, 0, 64, 17, 0, 0, 127, 0, 0, 1, 127, 0, 0, 1,
        ];
        ip.append(&mut udp);
        ip
    }

    fn pcap(linktype: u32, frames: &[Vec<u8>]) -> Vec<u8> {
        let mut d = vec![0xd4, 0xc3, 0xb2, 0xa1, 2, 0, 4, 0];
        d.extend([0u8; 8]);
        d.extend(65535u32.to_le_bytes());
        d.extend(linktype.to_le_bytes());
        for f in frames {
            d.extend([0u8; 8]);
            d.extend((f.len() as u32).to_le_bytes());
            d.extend((f.len() as u32).to_le_bytes());
            d.extend(f);
        }
        d
    }

    fn pcapng(linktype: u16, frames: &[Vec<u8>]) -> Vec<u8> {
        let block = |t: u32, body: Vec<u8>| {
            let mut body = body;
            while !body.len().is_multiple_of(4) {
                body.push(0);
            }
            let len = (body.len() + 12) as u32;
            let mut b = t.to_le_bytes().to_vec();
            b.extend(len.to_le_bytes());
            b.extend(body);
            b.extend(len.to_le_bytes());
            b
        };
        let mut shb = vec![0x4d, 0x3c, 0x2b, 0x1a, 1, 0, 0, 0];
        shb.extend([0xff; 8]);
        let mut d = block(0x0a0d0d0a, shb);
        let mut idb = linktype.to_le_bytes().to_vec();
        idb.extend([0, 0, 0, 0, 0, 0]);
        d.extend(block(1, idb));
        for f in frames {
            let mut epb = vec![0u8; 12];
            epb.extend((f.len() as u32).to_le_bytes());
            epb.extend((f.len() as u32).to_le_bytes());
            epb.extend(f);
            d.extend(block(6, epb));
        }
        d
    }

    #[test]
    fn gsmtap_is_counted_in_every_framing() {
        let ip = gsmtap_ip(0x0d, 2);
        let mut eth = vec![0u8; 12];
        eth.extend([0x08, 0x00]);
        eth.extend(&ip);
        let mut sll = vec![0u8; 16];
        sll.extend(&ip);
        for (lt, frame) in [
            (228u32, ip.clone()),
            (101, ip.clone()),
            (1, eth.clone()),
            (113, sll),
        ] {
            let (c, other) = count(&pcap(lt, &[frame.clone(), frame])).unwrap();
            assert_eq!(c.get(&(2, 0x0d, 2)), Some(&2), "linktype {lt}");
            assert_eq!(other, 0);
        }
        let (c, _) = count(&pcapng(228, &[ip.clone(), gsmtap_ip(0x12, 0)])).unwrap();
        assert_eq!(c.values().sum::<u64>(), 2);
        assert_eq!(c.get(&(2, 0x12, 0)), Some(&1));
    }

    #[test]
    fn non_gsmtap_frames_are_counted_aside_and_garbage_is_rejected() {
        let mut not = gsmtap_ip(0x0d, 2);
        not[22] = 0; // UDP destination port no longer 4729
        not[23] = 53;
        let (c, other) = count(&pcap(228, &[not])).unwrap();
        assert!(c.is_empty());
        assert_eq!(other, 1);
        assert!(count(b"nope").is_err());
        let mut bad = pcap(228, &[gsmtap_ip(1, 1)]);
        bad.truncate(bad.len() - 3);
        assert!(count(&bad).is_err(), "a record past the end of the file");
        // Truncated pcapng (Codex, PR #87): magic only, or a partial block at the end.
        assert!(count(&[0x0a, 0x0d, 0x0d, 0x0a]).is_err());
        // A 24-byte "section header" is too short to be one.
        let mut short = vec![0x0a, 0x0d, 0x0d, 0x0a, 24, 0, 0, 0, 0x4d, 0x3c, 0x2b, 0x1a];
        short.extend([1, 0, 0, 0, 0, 0, 0, 0, 24, 0, 0, 0]);
        assert!(count(&short).is_err());
        let mut ng = pcapng(228, &[gsmtap_ip(0x0d, 2)]);
        ng.extend([6, 0, 0, 0, 0x20]);
        assert!(count(&ng).is_err());
    }

    #[test]
    fn comparison_flags_divergences_and_their_coverage_gaps() {
        let ours: Counts = [((2, 0x0d, 2), 100), ((2, 0x0f, 0), 10)].into();
        let theirs: Counts = [((2, 0x0d, 2), 96), ((2, 0x01, 1), 3)].into();
        let rows = compare(&ours, &theirs, 5.0);
        let by: BTreeMap<Kind, Verdict> = rows.iter().map(|r| (r.0, r.3)).collect();
        assert_eq!(by[&(2, 0x0d, 2)], Verdict::Match, "4% apart");
        assert_eq!(
            by[&(2, 0x0f, 0)],
            Verdict::TheirsLacks,
            "only ours: their gap"
        );
        assert_eq!(
            by[&(2, 0x01, 1)],
            Verdict::Diverges,
            "only theirs: we dropped it"
        );
        let rows = compare(
            &[((2, 0x0d, 5), 100)].into(),
            &[((2, 0x0d, 5), 90)].into(),
            5.0,
        );
        assert_eq!(rows[0].3, Verdict::Diverges, "10% apart");
        let rows = compare(&Counts::new(), &[((2, 0x0d, 5), 3)].into(), 100.0);
        assert_eq!(
            rows[0].3,
            Verdict::Diverges,
            "theirs-only diverges even at 100%"
        );
    }

    #[test]
    fn a_header_longer_than_the_packet_is_not_gsmtap() {
        let mut ip = gsmtap_ip(0x0d, 2);
        ip[29] = 40; // header length 160 bytes, past the end of the packet
        let (c, other) = count(&pcap(228, &[ip])).unwrap();
        assert!(c.is_empty());
        assert_eq!(other, 1);
    }

    #[test]
    fn gsmtap_v3_lte_rrc_maps_to_its_v2_kind() {
        // SCAT's v3 header: 3, 0, hdr_len (words), type 0x0403, sub 0x0003 (BCCH-DL-SCH).
        let mut ip = gsmtap_ip(0, 0);
        let g = 28;
        ip.truncate(g);
        ip.extend([3, 0, 0, 0x0e, 0x04, 0x03, 0x00, 0x03, 0xaa]);
        ip.extend([0u8; 56]); // the header length SCAT writes (14 words) and a payload
        let (c, other) = count(&pcap(228, &[ip.clone()])).unwrap();
        assert_eq!((c.get(&(2, 0x0d, 5)), other), (Some(&1), 0));
        // v3 NAS EPS is the v2 LTE NAS kind with the same sub-type.
        let mut nas = ip.clone();
        nas[g + 5] = 0x04;
        nas[g + 7] = 0x01;
        let (c, _) = count(&pcap(228, &[nas])).unwrap();
        assert_eq!(c.get(&(2, 0x12, 1)), Some(&1));
        ip[g + 7] = 0x77; // an unmapped sub-type keeps its v3 kind
        let (c, _) = count(&pcap(228, &[ip])).unwrap();
        assert_eq!(c.get(&(3, 0x0403, 0x77)), Some(&1));
    }
}
