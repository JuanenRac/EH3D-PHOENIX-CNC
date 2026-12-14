// =============================================================================
// EH3D-PHOENIX-CNC - src/autolevel.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The program corrected to follow a map of the height of the stock, and a report of how much each move changes (`phoenix-cnc --autolevel MAP FILE`). The map is
//! the one of `heightmap` (a grid of heights relative to the point nearest to the zero of the work, bilinear between the four nearest points); the correction is
//! that of `HeightMap::correct`, which refuses what it cannot correct without guessing (arcs, canned cycles, inches, relative distances, a cut that leaves the
//! mapped area). With `autolevel_arcs = on` an arc is first cut into straight pieces (see [`straighten`]). This module adds the hard limits (the size of the file, a map that is not a finite grid, the most the map may move a Z, a number of the program that
//! is not finite) and says what the correction does. It is off until the motion file says `autolevel = on`; it makes text, sends nothing to a machine and was never
//! compared with a real board.

use crate::gcode::{arc_curves_within, arc_faults, toolpath, words, Point};
use crate::heightmap::{num, HeightMap, MapRefusal, MapWhy, MAX_LINES};
use crate::motioncfg::AutolevelCfg;
use crate::words::{say, Msg};

/// The biggest map file read, in bytes (a grid of the most points a map may have is far smaller).
pub const MAX_MAP_BYTES: usize = 1024 * 1024;

/// The most moves the report lists one by one (the biggest changes first).
pub const MOVES_LISTED: usize = 10;

/// A change of Z smaller than this, in mm, is not a change.
const SMALLEST_MM: f64 = 0.0005;

/// Why nothing was corrected.
#[derive(Debug, Clone, PartialEq)]
pub enum Fail {
    /// The autolevel is switched off in the motion file.
    Off,
    /// The map cannot be used: the reason (a code of a refused file, or a sentence in English).
    Map(String),
    /// The map moves a Z by more than the limit of the motion file.
    Reach { reach_mm: f64, limit_mm: f64 },
    /// The program cannot be corrected without guessing, with the line and the reason.
    Refused(MapRefusal),
}

impl Fail {
    /// The words for the failure, in the language.
    pub fn text(&self, lang: &str) -> String {
        match self {
            Fail::Off => say::<&str>(lang, Msg::AutolevelOff, &[]),
            Fail::Map(why) => say(
                lang,
                Msg::AutolevelMap,
                &[crate::logwords::reason(lang, why)],
            ),
            Fail::Reach { reach_mm, limit_mm } => {
                say(lang, Msg::AutolevelReach, &[num(*reach_mm), num(*limit_mm)])
            }
            Fail::Refused(r) => r.text(lang),
        }
    }
}

/// One move of the program and how much its Z changes at its two ends, in mm (positive is up).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoveChange {
    /// The line of the program the move comes from (from 0).
    pub line: usize,
    pub start_mm: f64,
    pub end_mm: f64,
}

impl MoveChange {
    fn size(&self) -> f64 {
        self.start_mm.abs().max(self.end_mm.abs())
    }
}

/// The corrected program and what the correction does.
#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    /// The corrected program.
    pub lines: Vec<String>,
    /// How many lines the program had.
    pub read: usize,
    /// How many moves change their Z.
    pub moves: usize,
    /// The most any Z goes up and the most it goes down, in mm.
    pub up_mm: f64,
    pub down_mm: f64,
    /// The moves that change most, the biggest first (at most [`MOVES_LISTED`]).
    pub biggest: Vec<MoveChange>,
    /// How many arcs were cut into straight pieces, and the most a piece may leave its curve, in mm.
    pub arcs: usize,
    pub arc_tolerance_mm: f64,
}

impl Done {
    /// The report in the language: a line that sums it up and one line for each of the biggest moves. `origin` turns a line of the program that was read (from
    /// 0) into the line of the program the person wrote (from 0).
    pub fn report(&self, lang: &str, origin: &dyn Fn(usize) -> usize) -> String {
        let mut out = say(
            lang,
            Msg::AutolevelDone,
            &[
                self.read.to_string(),
                self.lines.len().to_string(),
                self.moves.to_string(),
                num(self.up_mm),
                num(self.down_mm),
            ],
        );
        out.push('\n');
        if self.arcs > 0 {
            out.push_str(&say(
                lang,
                Msg::AutolevelArcs,
                &[self.arcs.to_string(), num(self.arc_tolerance_mm)],
            ));
            out.push('\n');
        }
        for m in &self.biggest {
            out.push_str(&say(
                lang,
                Msg::AutolevelMove,
                &[
                    (origin(m.line) + 1).to_string(),
                    num(m.start_mm),
                    num(m.end_mm),
                ],
            ));
            out.push('\n');
        }
        out
    }
}

/// Reads a map from the bytes of its file: at most [`MAX_MAP_BYTES`], text in UTF-8 (a file in UTF-16 or with a zero byte is refused), a finite grid.
pub fn read_map(bytes: &[u8]) -> Result<HeightMap, Fail> {
    if bytes.len() > MAX_MAP_BYTES {
        return Err(Fail::Map(format!(
            "the file has more than {MAX_MAP_BYTES} bytes"
        )));
    }
    let text = crate::gcode::config_text(bytes).map_err(|code| Fail::Map(code.to_string()))?;
    let map = HeightMap::read(&text).map_err(Fail::Map)?;
    usable(&map)?;
    Ok(map)
}

/// Whether a map is a finite grid that can be asked for a height (a map built by hand may not be).
fn usable(map: &HeightMap) -> Result<(), Fail> {
    let grid = map.nx >= 2
        && map.ny >= 2
        && map.nx.saturating_mul(map.ny) <= crate::heightmap::MAX_POINTS
        && map.z.len() == map.nx * map.ny;
    let steps = map.dx.is_finite() && map.dx > 0.0 && map.dy.is_finite() && map.dy > 0.0;
    if !grid || !steps || !map.x0.is_finite() || !map.y0.is_finite() {
        return Err(Fail::Map("the map is not a grid of points".to_string()));
    }
    if map.z.iter().any(|v| !v.is_finite()) {
        return Err(Fail::Map("a height is not a finite number".to_string()));
    }
    Ok(())
}

/// A program with its arcs cut into straight cutting moves.
#[derive(Debug, Clone, PartialEq)]
pub struct Straight {
    pub lines: Vec<String>,
    /// The line of the program that was given (from 0) that each new line comes from.
    pub origin: Vec<usize>,
    /// How many arcs were cut.
    pub arcs: usize,
}

/// The most pieces one arc is cut into by [`arc_curves_within`]; an arc that reaches it may leave its curve by more than was asked, so it is refused.
const MAX_ARC_PIECES: usize = 4096;

/// The program with each `G2` or `G3` (also the ones that rely on the way of moving that stays on, and helices) written as `G1` moves that leave the curve by no
/// more than `tolerance_mm`. Nothing is guessed: an arc is refused with its line when the program has not said where the tool is on the three axes, when it has no
/// centre and no radius, when a controller would refuse its radius, when it is a full circle given by a radius, and when its line has a word that this cannot keep
/// in its place (turns with `P`, a rotary axis, a tool change, a dwell, another G code). The other words of the line go on a line before the pieces, and a
/// program pause or end after the last one. A line that is not part of an arc is left as written.
pub fn straighten(program: &[String], tolerance_mm: f64) -> Result<Straight, MapRefusal> {
    let mut out = Straight {
        lines: Vec::with_capacity(program.len()),
        origin: Vec::with_capacity(program.len()),
        arcs: 0,
    };
    // where the program has put each axis; `None` while it has not said it
    let mut known: [Option<f64>; 3] = [None; 3];
    let mut motion: Option<u8> = Some(0);
    let (mut plane, mut centre_absolute) = (17_i32, false);
    for (n, raw) in program.iter().enumerate() {
        let refused = |why: MapWhy| MapRefusal {
            line: Some(n + 1),
            why,
        };
        let start = raw.trim_start();
        let ws = words(raw);
        let (mut forgets_all, mut forgets_z, mut no_move, mut bare_arc) =
            (false, false, false, false);
        if !(start.starts_with('/') || start.starts_with('$') || start.starts_with('%')) {
            for &(l, v) in &ws {
                let tenths = (v * 10.0).round() as i32;
                match (l, tenths) {
                    ('G', 0) => motion = Some(0),
                    ('G', 10) => motion = Some(1),
                    ('G', 20) => (motion, bare_arc) = (Some(2), true),
                    ('G', 30) => (motion, bare_arc) = (Some(3), true),
                    ('G', 800) | ('G', 730..=890) => motion = None,
                    ('G', 170 | 180 | 190) => plane = tenths / 10,
                    ('G', 901) => centre_absolute = true,
                    ('G', 911) => centre_absolute = false,
                    ('G', 100 | 280 | 300 | 530 | 920..=923) => {
                        (forgets_all, no_move) = (true, true)
                    }
                    ('G', 281 | 301 | 40) => no_move = true,
                    ('G', 430 | 431 | 490) => forgets_z = true,
                    ('M', 60) => forgets_all = true,
                    _ => {}
                }
            }
        } else if start.starts_with('$') {
            forgets_all = true;
        }
        let ends = ws
            .iter()
            .any(|&(l, _)| matches!(l, 'X' | 'Y' | 'Z' | 'I' | 'J' | 'K' | 'R'));
        let arc = matches!(motion, Some(2 | 3))
            && !no_move
            && ends
            && !(start.starts_with('/') || start.starts_with('$') || start.starts_with('%'));
        if !arc {
            if bare_arc && !ends {
                // a `G2` or `G3` with nothing to move only sets the way of moving, which the pieces replace
                let rest: Vec<String> = ws
                    .iter()
                    .filter(|&&(l, v)| !(l == 'G' && matches!((v * 10.0).round() as i32, 20 | 30)))
                    .map(|&(l, v)| format!("{l}{}", num(v)))
                    .collect();
                out.lines.push(rest.join(" "));
            } else {
                out.lines.push(raw.clone());
            }
            out.origin.push(n);
            for &(l, v) in &ws {
                let axis = match l {
                    'X' => 0,
                    'Y' => 1,
                    'Z' => 2,
                    _ => continue,
                };
                known[axis] = Some(v);
            }
            if forgets_all {
                known = [None; 3];
            } else if forgets_z {
                known[2] = None;
            }
            continue;
        }
        let mut end: [Option<f64>; 3] = [None; 3];
        let mut centre: Vec<String> = Vec::new();
        let (mut before, mut after) = (Vec::new(), Vec::new());
        let mut feed = String::new();
        for &(l, v) in &ws {
            let tenths = (v * 10.0).round() as i32;
            let word = format!("{l}{}", num(v));
            match l {
                _ if !v.is_finite() => return Err(refused(MapWhy::Unreadable)),
                'X' => end[0] = Some(v),
                'Y' => end[1] = Some(v),
                'Z' => end[2] = Some(v),
                'I' | 'J' | 'K' | 'R' => centre.push(format!("{l}{v}")),
                'F' => feed = format!(" {word}"),
                'G' if matches!(tenths, 20 | 30) => {}
                'G' if matches!(
                    tenths,
                    170 | 180
                        | 190
                        | 210
                        | 900
                        | 901
                        | 911
                        | 940
                        | 540
                        | 550
                        | 560
                        | 570
                        | 580
                        | 590
                ) =>
                {
                    before.push(word)
                }
                'M' if matches!(tenths, 30 | 40 | 50 | 70 | 80 | 90) => before.push(word),
                'M' if matches!(tenths, 0 | 10 | 20 | 300) => after.push(word),
                'N' | 'S' | 'T' => before.push(word),
                _ => return Err(refused(MapWhy::Arc)),
            }
        }
        let (Some(x), Some(y), Some(z)) = (known[0], known[1], known[2]) else {
            return Err(refused(MapWhy::Arc));
        };
        let to = (
            end[0].unwrap_or(x),
            end[1].unwrap_or(y),
            end[2].unwrap_or(z),
        );
        // the arc alone, from a place that is said, for the same arithmetic that draws it
        let alone = vec![
            format!("G{plane}"),
            if centre_absolute { "G90.1" } else { "G91.1" }.to_string(),
            format!("G0 X{x} Y{y} Z{z}"),
            format!(
                "G{} X{} Y{} Z{} {}",
                motion.unwrap_or(2),
                to.0,
                to.1,
                to.2,
                centre.join(" ")
            ),
        ];
        if !arc_faults(&alone).is_empty() {
            return Err(refused(MapWhy::Arc));
        }
        let Some(points) = arc_curves_within(&alone, tolerance_mm)
            .into_iter()
            .find(|(line, _)| *line == 3)
            .map(|(_, p): (usize, Vec<Point>)| p)
        else {
            return Err(refused(MapWhy::Arc));
        };
        if points.len() > MAX_ARC_PIECES || out.lines.len().saturating_add(points.len()) > MAX_LINES
        {
            return Err(refused(MapWhy::TooLong));
        }
        if !before.is_empty() {
            out.lines.push(before.join(" "));
            out.origin.push(n);
        }
        for (k, p) in points.iter().enumerate().skip(1) {
            let mut line = format!("G1 X{} Y{} Z{}", num(p.0), num(p.1), num(p.2));
            if k == 1 {
                line.push_str(&feed);
            }
            if k + 1 == points.len() {
                for word in &after {
                    line.push(' ');
                    line.push_str(word);
                }
            }
            out.lines.push(line);
            out.origin.push(n);
        }
        out.arcs += 1;
        known = [Some(to.0), Some(to.1), Some(to.2)];
    }
    Ok(out)
}

/// Corrects the program to follow the map, with the limits of the motion file. It changes nothing in the program it is given, and sends nothing anywhere.
pub fn level(map: &HeightMap, program: &[String], cfg: &AutolevelCfg) -> Result<Done, Fail> {
    if !cfg.enabled {
        return Err(Fail::Off);
    }
    usable(map)?;
    let (lo, hi) = map.span();
    let reach = lo.abs().max(hi.abs());
    // a limit that is not a number refuses too
    let within = cfg.max_reach_mm.is_finite() && reach <= cfg.max_reach_mm;
    if !within {
        return Err(Fail::Reach {
            reach_mm: reach,
            limit_mm: cfg.max_reach_mm,
        });
    }
    for (n, raw) in program.iter().enumerate() {
        if words(raw).iter().any(|&(_, v)| !v.is_finite()) {
            return Err(Fail::Refused(MapRefusal {
                line: Some(n + 1),
                why: MapWhy::Unreadable,
            }));
        }
    }
    let straight = if cfg.arcs {
        straighten(program, cfg.arc_tolerance_mm).map_err(Fail::Refused)?
    } else {
        Straight {
            lines: program.to_vec(),
            origin: (0..program.len()).collect(),
            arcs: 0,
        }
    };
    // the line of a refusal is the line of the program that was given
    let given = |line: usize| straight.origin.get(line).copied().unwrap_or(line);
    let lines = map
        .correct(&straight.lines, cfg.segment_mm)
        .map_err(|mut r| {
            r.line = r.line.map(|l| given(l.saturating_sub(1)) + 1);
            Fail::Refused(r)
        })?;
    if lines
        .iter()
        .any(|l| words(l).iter().any(|&(_, v)| !v.is_finite()))
    {
        return Err(Fail::Refused(MapRefusal {
            line: None,
            why: MapWhy::Unreadable,
        }));
    }
    let mut changes: Vec<MoveChange> = Vec::new();
    for s in toolpath(&straight.lines) {
        // a rapid move that keeps its Z is left as written
        if s.rapid && s.from.2 == s.to.2 {
            continue;
        }
        let change = MoveChange {
            line: given(s.line),
            start_mm: map.offset_at(s.from.0, s.from.1),
            end_mm: map.offset_at(s.to.0, s.to.1),
        };
        if change.size() >= SMALLEST_MM {
            changes.push(change);
        }
    }
    let (mut up_mm, mut down_mm) = (0.0f64, 0.0f64);
    for c in &changes {
        up_mm = up_mm.max(c.start_mm).max(c.end_mm);
        down_mm = down_mm.max(-c.start_mm).max(-c.end_mm);
    }
    let moves = changes.len();
    changes.sort_by(|a, b| b.size().total_cmp(&a.size()).then(a.line.cmp(&b.line)));
    changes.truncate(MOVES_LISTED);
    Ok(Done {
        lines,
        read: program.len(),
        moves,
        up_mm,
        down_mm,
        biggest: changes,
        arcs: straight.arcs,
        arc_tolerance_mm: cfg.arc_tolerance_mm,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::LANGS;

    fn prog(text: &str) -> Vec<String> {
        text.lines().map(str::to_string).collect()
    }

    fn on() -> AutolevelCfg {
        AutolevelCfg {
            enabled: true,
            ..AutolevelCfg::default()
        }
    }

    /// A map of 10 x 10 mm whose height grows by 0.2 mm from X 0 to X 10.
    fn slope() -> HeightMap {
        HeightMap {
            x0: 0.0,
            y0: 0.0,
            dx: 10.0,
            dy: 10.0,
            nx: 2,
            ny: 2,
            z: vec![0.0, 0.2, 0.0, 0.2],
        }
    }

    const CUT: &str = "G21 G90\nG0 Z5\nG0 X0 Y0\nG1 Z-1 F100\nG1 X10 F100\nM30";

    fn with_arcs() -> AutolevelCfg {
        AutolevelCfg { arcs: true, ..on() }
    }

    #[test]
    fn an_arc_is_cut_into_pieces_on_its_curve_that_follow_the_map_only_when_asked() {
        assert!(!AutolevelCfg::default().arcs, "arcs start off");
        let p = prog("G21 G90\nG0 Z5\nG0 X2 Y5\nG1 Z-1 F100\nG2 X8 Y5 I3 J0 F100\nM30");
        assert!(matches!(
            level(&slope(), &p, &on()),
            Err(Fail::Refused(MapRefusal {
                line: Some(5),
                why: MapWhy::Arc
            }))
        ));
        let d = level(&slope(), &p, &with_arcs()).unwrap();
        assert_eq!((d.arcs, d.read), (1, 6));
        assert!(
            d.lines.iter().all(|l| !words(l).contains(&('G', 2.0))),
            "{:?}",
            d.lines
        );
        let mut top = 0.0f64;
        let mut on_arc = 0;
        for l in d.lines.iter().filter(|l| l.starts_with("G1 X")) {
            let w = words(l);
            let at = |c: char| w.iter().find(|(k, _)| *k == c).map(|&(_, v)| v).unwrap();
            let (x, y, z) = (at('X'), at('Y'), at('Z'));
            let r = (x - 5.0).hypot(y - 5.0);
            assert!(r > 3.0 - 0.011 && r < 3.001, "{l}: {r}");
            assert!((z - (-1.0 + 0.02 * x)).abs() < 0.001, "{l}");
            top = top.max(y);
            on_arc += 1;
        }
        assert!(on_arc >= 15 && top > 7.9, "{on_arc} {top}");
        assert!(d.biggest.iter().any(|m| m.line == 4));
        assert!(d.biggest.iter().all(|m| m.line < 6));
        for lang in LANGS {
            let said = d.report(lang, &|l| l);
            assert!(!said.contains('{'), "{lang}: {said}");
            assert_eq!(said.lines().count(), 2 + d.biggest.len(), "{lang}: {said}");
        }
    }

    #[test]
    fn full_circles_that_rely_on_the_way_of_moving_and_the_other_words_of_a_line_are_kept() {
        let p = prog("G21 G90\nG0 X5 Y2 Z1\nG1 Z-1 F100\nG3 I0 J3\nI0 J3\nM5");
        let s = straighten(&p, 0.01).unwrap();
        assert_eq!(s.arcs, 2);
        assert!(s.lines.len() > 30, "{}", s.lines.len());
        assert_eq!(s.origin.len(), s.lines.len());
        assert_eq!(s.lines.last().map(String::as_str), Some("M5"));
        let q = prog("G21 G90\nG0 X2 Y5 Z-1\nG17 G2 X8 Y5 I3 J0 F80 M3 S900 M2");
        let s = straighten(&q, 0.01).unwrap();
        assert_eq!(s.lines[2], "G17 M3 S900");
        assert!(s.lines[3].starts_with("G1 X") && s.lines[3].ends_with("F80"));
        let last = s.lines.last().unwrap();
        assert!(
            last.starts_with("G1 X8 Y5 Z-1") && last.ends_with("M2"),
            "{last}"
        );
        assert!(level(&slope(), &q, &with_arcs()).is_ok());
        // a line that only sets the way of moving is not left for the correction to refuse
        let set = prog("G21 G90\nG0 X2 Y5 Z-1\nG2 F80\nX8 Y5 I3 J0");
        let s = straighten(&set, 0.01).unwrap();
        assert_eq!((s.arcs, s.lines[2].as_str()), (1, "F80"));
    }

    #[test]
    fn an_arc_that_cannot_be_worked_out_is_refused_with_the_line_of_the_program() {
        let arc_at = |text: &str, line: usize| match level(&slope(), &prog(text), &with_arcs()) {
            Err(Fail::Refused(r)) => {
                assert_eq!((r.line, r.why), (Some(line), MapWhy::Arc), "{text}")
            }
            other => panic!("{text}: {other:?}"),
        };
        arc_at("G21 G90\nG2 X5 Y5 I1 J1 F100", 2);
        arc_at("G0 X0 Y0 Z0\nG2 X8 Y0 R1 F10", 2);
        arc_at("G0 X5 Y5 Z0\nG2 R2 F10", 2);
        arc_at("G0 X5 Y2 Z0\nG3 I0 J3 P2 F10", 2);
        arc_at("G0 X5 Y2 Z0\nG3 I0 J3 M6 F10", 2);
        arc_at("G0 X5 Y2 Z0\nG28\nG3 I0 J3 F10", 3);
        // a refusal that comes after the pieces still names the line that was written
        let after = level(
            &slope(),
            &prog("G0 X5 Y2 Z0\nG3 I0 J3 F50\nG91"),
            &with_arcs(),
        );
        assert!(matches!(
            after,
            Err(Fail::Refused(MapRefusal {
                line: Some(3),
                why: MapWhy::Relative
            }))
        ));
        let out = level(&slope(), &prog("G0 X5 Y9 Z0\nG2 I0 J3 F50"), &with_arcs());
        assert!(matches!(
            out,
            Err(Fail::Refused(MapRefusal {
                line: Some(2),
                why: MapWhy::Leaves
            }))
        ));
    }

    #[test]
    fn made_up_arcs_never_panic_from_a_fixed_seed() {
        let mut seed: u64 = 0x5EED_A2C5;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let pieces = [
            "G2", "G3", "G18", "G17", "X1", "Y9", "Z-1", "I2", "J-2", "K1", "R3", "R0", "I0",
            "F50", "G90.1", "M2", "P3", "G0", "G28",
        ];
        for _ in 0..500 {
            let mut p = vec!["G0 X5 Y5 Z0".to_string()];
            for _ in 0..(next() % 5 + 1) {
                let line: Vec<&str> = (0..(next() % 5 + 1))
                    .map(|_| pieces[(next() % pieces.len() as u64) as usize])
                    .collect();
                p.push(line.join(" "));
            }
            if let Ok(s) = straighten(&p, 0.01) {
                assert_eq!(s.lines.len(), s.origin.len());
                assert!(s.origin.iter().all(|&o| o < p.len()));
            }
            let _ = level(&slope(), &p, &with_arcs());
        }
    }

    #[test]
    fn it_is_off_until_the_motion_file_switches_it_on() {
        assert!(!AutolevelCfg::default().enabled);
        assert_eq!(
            level(&slope(), &prog(CUT), &AutolevelCfg::default()),
            Err(Fail::Off)
        );
        assert!(Fail::Off.text("en").contains("autolevel = on"));
    }

    #[test]
    fn the_cut_follows_the_map_and_the_report_says_how_much_each_move_changes() {
        let p = prog(CUT);
        let d = level(&slope(), &p, &on()).unwrap();
        // the program that was given is not touched, the corrected one is longer (the cut is split) and ends 0.2 mm higher
        assert_eq!(p, prog(CUT));
        assert_eq!(d.read, 6);
        assert!(d.lines.len() > p.len(), "{:?}", d.lines);
        assert!(d.lines.iter().any(|l| l.contains("Z-0.8")), "{:?}", d.lines);
        assert!(d.lines.iter().any(|l| l.contains("Z-1")), "{:?}", d.lines);
        assert_eq!(d.moves, 1);
        assert!((d.up_mm - 0.2).abs() < 1e-9 && d.down_mm == 0.0);
        assert_eq!(d.biggest.len(), 1);
        assert_eq!(d.biggest[0].line, 4);
        let said = d.report("en", &|l| l);
        assert!(said.starts_with("Autolevel: 6 lines became"), "{said}");
        assert!(
            said.contains("Line 5: the Z changes by 0 mm at the start and 0.2 mm at the end"),
            "{said}"
        );
        // the line of the program that was written, when the one read is a flat program
        let shifted = d.report("en", &|l| l + 10);
        assert!(shifted.contains("Line 15:"), "{shifted}");
    }

    #[test]
    fn a_map_that_moves_a_z_too_far_or_is_not_a_finite_grid_makes_nothing() {
        let mut high = slope();
        high.z[1] = 3.0;
        let r = level(&high, &prog(CUT), &on());
        assert!(
            matches!(r, Err(Fail::Reach { reach_mm, limit_mm }) if reach_mm == 3.0 && limit_mm == 1.0),
            "{r:?}"
        );
        // a limit that is not a number refuses too
        let nan = AutolevelCfg {
            max_reach_mm: f64::NAN,
            ..on()
        };
        assert!(matches!(
            level(&slope(), &prog(CUT), &nan),
            Err(Fail::Reach { .. })
        ));
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut m = slope();
            m.z[2] = bad;
            assert!(matches!(level(&m, &prog(CUT), &on()), Err(Fail::Map(_))));
        }
        let mut thin = slope();
        thin.nx = 1;
        assert!(matches!(level(&thin, &prog(CUT), &on()), Err(Fail::Map(_))));
        let mut short = slope();
        short.z.pop();
        assert!(matches!(
            level(&short, &prog(CUT), &on()),
            Err(Fail::Map(_))
        ));
        let mut flat = slope();
        flat.dx = 0.0;
        assert!(matches!(level(&flat, &prog(CUT), &on()), Err(Fail::Map(_))));
    }

    #[test]
    fn what_cannot_be_corrected_without_guessing_is_refused_with_its_line() {
        let arc = level(&slope(), &prog("G0 X0 Y0\nG1 Z0 F1\nG2 X5 Y5 I1 J1"), &on());
        match arc {
            Err(Fail::Refused(r)) => assert_eq!((r.line, r.why), (Some(3), MapWhy::Arc)),
            other => panic!("{other:?}"),
        }
        let outside = level(&slope(), &prog("G21 G90\nG0 X50 Y0 Z1"), &on());
        match outside {
            Err(Fail::Refused(r)) => assert_eq!((r.line, r.why), (Some(2), MapWhy::Leaves)),
            other => panic!("{other:?}"),
        }
        // a number that is not finite
        let huge = format!("G0 X0 Y0\nG1 Z{} F1", "9".repeat(400));
        match level(&slope(), &prog(&huge), &on()) {
            Err(Fail::Refused(r)) => assert_eq!(r.line, Some(2)),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_map_file_is_read_with_its_limits() {
        let text = slope().to_text();
        assert_eq!(read_map(text.as_bytes()).unwrap(), slope());
        // the mark of UTF-8 is not part of the first line
        let mut marked = vec![0xEF, 0xBB, 0xBF];
        marked.extend_from_slice(text.as_bytes());
        assert_eq!(read_map(&marked).unwrap(), slope());
        let utf16: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(read_map(&utf16), Err(Fail::Map("utf16".to_string())));
        assert_eq!(
            read_map(b"heightmap 0 0 1 1 2 2\n0 0 0 inf\n"),
            Err(Fail::Map("a height is not a finite number".to_string()))
        );
        assert!(matches!(read_map(b""), Err(Fail::Map(_))));
        assert!(matches!(
            read_map(b"heightmap 0 0 1 1 2 2\n0 0 0\n"),
            Err(Fail::Map(_))
        ));
        assert!(matches!(
            read_map(b"heightmap 0 0 nan 1 2 2\n0 0 0 0\n"),
            Err(Fail::Map(_))
        ));
        assert!(matches!(
            read_map(&vec![b' '; MAX_MAP_BYTES + 1]),
            Err(Fail::Map(_))
        ));
        assert!(matches!(
            read_map(b"heightmap 0 0 1 1 2 2\n0 0 0 0\0"),
            Err(Fail::Map(_))
        ));
    }

    #[test]
    fn the_words_are_in_the_eight_languages_with_no_hole_left() {
        let fails = [
            Fail::Off,
            Fail::Map("utf16".to_string()),
            Fail::Reach {
                reach_mm: 3.0,
                limit_mm: 1.0,
            },
            Fail::Refused(MapRefusal {
                line: Some(2),
                why: MapWhy::Arc,
            }),
        ];
        let d = level(&slope(), &prog(CUT), &on()).unwrap();
        for lang in LANGS {
            for f in &fails {
                assert!(!f.text(lang).contains('{'), "{lang}: {}", f.text(lang));
            }
            let said = d.report(lang, &|l| l);
            assert!(!said.contains('{'), "{lang}: {said}");
            assert!(said.lines().count() == 2, "{lang}: {said}");
        }
    }

    #[test]
    fn a_made_up_program_never_panics_and_never_shrinks_the_cuts_from_a_fixed_seed() {
        let mut seed: u64 = 0x5EED_A17E;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut made = 0;
        for _ in 0..300 {
            let mut p = vec!["G21 G90".to_string(), "G0 X0 Y0".to_string()];
            for _ in 0..(next() % 8 + 1) {
                p.push(format!(
                    "G1 X{} Y{} Z{} F100",
                    next() % 11,
                    next() % 11,
                    (next() % 5) as f64 - 4.0
                ));
            }
            let Ok(d) = level(&slope(), &p, &on()) else {
                continue;
            };
            made += 1;
            assert!(d.lines.len() >= p.len());
            assert!(d.up_mm <= 0.2 + 1e-9 && d.down_mm <= 1e-9, "{d:?}");
            assert!(d.biggest.len() <= MOVES_LISTED);
        }
        assert!(made > 100, "the fixed seed makes enough programs: {made}");
    }
}
