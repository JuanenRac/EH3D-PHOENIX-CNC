// =============================================================================
// EH3D-PHOENIX-CNC - src/stocksim.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! A simulation of the stock: a block with a flat top at Z 0 is cut, cell by cell, by the path of the program, to tell what the program takes away and
//! where the tool meets material it should not. The block is a grid of heights (a model of a flat top, so what is under an overhang is not kept); the tool
//! is a flat end mill whose diameter is the one of the table of tools for the tool in the spindle (or `stock_tool` when the table does not know it); an arc
//! is followed along its curve (and counts as its chord only when its curve cannot be worked out). It reports a rapid move that goes through material, a tool that goes below the bottom of the block, and the volume taken away. The
//! simulation is off until the motion file says `stock_sim = on`, it only reads the path, and it moves nothing. It was never compared with a real cut.

use crate::atc::changes_of;
use crate::gcode::{Point, Segment};
use crate::motioncfg::StockCfg;
use crate::progcheck::{Finding, Level};
use crate::tools::ToolTable;
use crate::words::{say, Msg};
use std::collections::{HashMap, HashSet};

/// The most steps of the tool the simulation takes along the path (a step is half a cell long).
pub const MAX_STEPS: u64 = 600_000;

/// How much a height may differ before it counts, in mm.
const EPS: f64 = 1e-6;

/// Why nothing was simulated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fail {
    /// The simulation is switched off in the motion file.
    Off,
    /// A number is not usable (not a finite number, or not above zero).
    Numbers,
    /// The model or the path needs more cells or steps than the limit.
    TooBig { need: u64, max: u64 },
}

impl Fail {
    /// The words for the failure, in the language.
    pub fn text(&self, lang: &str) -> String {
        match *self {
            Fail::Off => say::<&str>(lang, Msg::StockOff, &[]),
            Fail::Numbers => say::<&str>(lang, Msg::StockNumbers, &[]),
            Fail::TooBig { need, max } => {
                say(lang, Msg::StockTooBig, &[need.to_string(), max.to_string()])
            }
        }
    }
}

/// What the program does to the block.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    /// The volume taken away, in mm³.
    pub removed_mm3: f64,
    /// The volume of the model (its cells, so a size that is not a whole number of cells is rounded up), in mm³.
    pub block_mm3: f64,
    /// How deep the deepest cut is below the top, in mm (0 when nothing was cut).
    pub deepest_mm: f64,
    /// What to read: the rapid moves through material and the cuts below the bottom (dangerous) and the summary, ordered by line.
    pub findings: Vec<Finding>,
}

/// Whether every number of the configuration can be used.
fn usable(c: &StockCfg) -> bool {
    [
        c.size_x_mm,
        c.size_y_mm,
        c.thickness_mm,
        c.origin_x_mm,
        c.origin_y_mm,
        c.cell_mm,
        c.tool_mm,
    ]
    .iter()
    .all(|v| v.is_finite())
        && c.size_x_mm > 0.0
        && c.size_y_mm > 0.0
        && c.thickness_mm > 0.0
        && c.cell_mm > 0.0
        && c.tool_mm > 0.0
        && c.max_cells >= 1
}

/// A number with at most `decimals` decimals and no trailing zeros.
fn fmt(v: f64, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    };
    if s.is_empty() || s == "-0" {
        "0".to_string()
    } else {
        s
    }
}

/// The diameter of the tool in the spindle at a line: the one of the table for the last tool taken before it, or the default.
fn diameter_at(changes: &[(usize, u32)], table: &ToolTable, line: usize, default: f64) -> f64 {
    changes
        .iter()
        .rev()
        .find(|&&(l, _)| l <= line)
        .and_then(|&(_, tool)| table.find(tool))
        .map(|t| t.diameter_mm)
        .filter(|d| d.is_finite() && *d > 0.0)
        .unwrap_or(default)
}

/// The path with each arc cut into straight pieces that follow its curve, none leaving it by more than `tolerance_mm`, so that the tool is carried along
/// the arc and not across its chord. An arc whose curve cannot be worked out, or whose curve does not start and end where the move does (the program
/// changed its position in a way the curve did not follow), stays as its chord. The pieces carry the line, the feed and the kind of move of the arc.
pub fn follow_arcs(path: &[Segment], lines: &[String], tolerance_mm: f64) -> Vec<Segment> {
    if !path.iter().any(|s| s.arc) {
        return path.to_vec();
    }
    let curves: HashMap<usize, Vec<Point>> = crate::gcode::arc_curves_within(lines, tolerance_mm)
        .into_iter()
        .collect();
    let near = |a: Point, b: Point| {
        (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6 && (a.2 - b.2).abs() < 1e-6
    };
    let mut out: Vec<Segment> = Vec::with_capacity(path.len());
    for s in path {
        let curve = curves.get(&s.line).filter(|pts| {
            s.arc && pts.len() >= 2 && near(pts[0], s.from) && near(pts[pts.len() - 1], s.to)
        });
        match curve {
            Some(pts) => out.extend(pts.windows(2).map(|w| Segment {
                from: w[0],
                to: w[1],
                rapid: s.rapid,
                line: s.line,
                feed: s.feed,
                arc: false,
            })),
            None => out.push(*s),
        }
    }
    out
}

/// How many steps a move is taken in; nothing for a move with a number that is not finite.
fn steps_of(s: &Segment, step_len: f64) -> Option<u64> {
    let d = [s.to.0 - s.from.0, s.to.1 - s.from.1, s.to.2 - s.from.2];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if !len.is_finite() {
        return None;
    }
    Some(((len / step_len).ceil() as u64).max(1))
}

/// Cuts the block with the path. Nothing is simulated when the simulation is off, when a number cannot be used or when it needs more than the limits.
pub fn simulate(
    path: &[Segment],
    lines: &[String],
    table: &ToolTable,
    c: &StockCfg,
) -> Result<Report, Fail> {
    if !c.enabled {
        return Err(Fail::Off);
    }
    if !usable(c) {
        return Err(Fail::Numbers);
    }
    let fx = (c.size_x_mm / c.cell_mm).ceil();
    let fy = (c.size_y_mm / c.cell_mm).ceil();
    let cells = fx * fy;
    if cells > f64::from(c.max_cells) || !cells.is_finite() {
        return Err(Fail::TooBig {
            need: if cells.is_finite() {
                cells as u64
            } else {
                u64::MAX
            },
            max: u64::from(c.max_cells),
        });
    }
    let (nx, ny) = (fx as usize, fy as usize);
    let cell = c.cell_mm;
    let step_len = cell * 0.5;
    // an arc is followed along its curve, in pieces that leave it by less than a quarter of a cell
    let followed = follow_arcs(path, lines, cell * 0.25);
    let path = followed.as_slice();
    let mut total: u64 = 0;
    for s in path {
        total = total.saturating_add(steps_of(s, step_len).unwrap_or(0));
        if total > MAX_STEPS {
            return Err(Fail::TooBig {
                need: total,
                max: MAX_STEPS,
            });
        }
    }
    let changes: Vec<(usize, u32)> = changes_of(lines)
        .into_iter()
        .map(|(line, _, tool)| (line, tool))
        .collect();
    let cell_area = cell * cell;
    let floor_z = -c.thickness_mm;
    let mut heights = vec![0.0f64; nx * ny];
    let (mut removed, mut deepest) = (0.0f64, 0.0f64);
    let mut findings: Vec<Finding> = Vec::new();
    let (mut said_rapid, mut said_below): (HashSet<usize>, HashSet<usize>) =
        (HashSet::new(), HashSet::new());
    for s in path {
        let Some(steps) = steps_of(s, step_len) else {
            continue;
        };
        let r = diameter_at(&changes, table, s.line, c.tool_mm) / 2.0;
        let (mut hit_rapid, mut below) = (false, 0.0f64);
        for k in 0..=steps {
            let t = k as f64 / steps as f64;
            let x = s.from.0 + (s.to.0 - s.from.0) * t;
            let y = s.from.1 + (s.to.1 - s.from.1) * t;
            let z = s.from.2 + (s.to.2 - s.from.2) * t;
            let lo_i = ((x - r - c.origin_x_mm) / cell).floor().max(0.0);
            let hi_i = ((x + r - c.origin_x_mm) / cell)
                .floor()
                .min(nx as f64 - 1.0);
            let lo_j = ((y - r - c.origin_y_mm) / cell).floor().max(0.0);
            let hi_j = ((y + r - c.origin_y_mm) / cell)
                .floor()
                .min(ny as f64 - 1.0);
            if lo_i > hi_i || lo_j > hi_j {
                // the tool is wholly outside the block
                continue;
            }
            let at_i = ((x - c.origin_x_mm) / cell).floor();
            let at_j = ((y - c.origin_y_mm) / cell).floor();
            for j in (lo_j as usize)..=(hi_j as usize) {
                for i in (lo_i as usize)..=(hi_i as usize) {
                    let px = c.origin_x_mm + (i as f64 + 0.5) * cell;
                    let py = c.origin_y_mm + (j as f64 + 0.5) * cell;
                    let inside = (px - x) * (px - x) + (py - y) * (py - y) <= r * r
                        || (i as f64 == at_i && j as f64 == at_j);
                    if !inside {
                        continue;
                    }
                    let idx = j * nx + i;
                    let top = heights[idx];
                    if z < floor_z - EPS {
                        below = below.max(floor_z - z);
                    }
                    if s.rapid {
                        if top > z + EPS {
                            hit_rapid = true;
                        }
                    } else if z < top - EPS {
                        let to = z.max(floor_z);
                        if to < top {
                            removed += (top - to) * cell_area;
                            heights[idx] = to;
                            deepest = deepest.min(to);
                        }
                    }
                }
            }
        }
        if hit_rapid && said_rapid.insert(s.line) {
            findings.push(Finding {
                line: Some(s.line),
                level: Level::Danger,
                msg: Msg::StockRapid,
                args: vec![fmt(s.to.2, 2)],
            });
        }
        if below > 0.0 && said_below.insert(s.line) {
            findings.push(Finding {
                line: Some(s.line),
                level: Level::Danger,
                msg: Msg::StockBelow,
                args: vec![fmt(below, 2)],
            });
        }
    }
    let block = (nx * ny) as f64 * cell_area * c.thickness_mm;
    if removed > 0.0 {
        findings.push(Finding {
            line: None,
            level: Level::Info,
            msg: Msg::StockRemoved,
            args: vec![
                fmt(removed, 0),
                fmt(100.0 * removed / block, 1),
                fmt(-deepest, 2),
            ],
        });
    } else {
        findings.push(Finding {
            line: None,
            level: Level::Warning,
            msg: Msg::StockNothing,
            args: Vec::new(),
        });
    }
    findings.sort_by_key(|f| f.line.unwrap_or(usize::MAX));
    Ok(Report {
        removed_mm3: removed,
        block_mm3: block,
        deepest_mm: -deepest,
        findings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gcode::toolpath;

    fn prog(text: &str) -> Vec<String> {
        text.lines().map(str::to_string).collect()
    }

    /// A block of 20 x 20 x 5 mm with its corner at the origin, cells of 1 mm and a tool of 2 mm.
    fn cfg() -> StockCfg {
        StockCfg {
            enabled: true,
            size_x_mm: 20.0,
            size_y_mm: 20.0,
            thickness_mm: 5.0,
            origin_x_mm: 0.0,
            origin_y_mm: 0.0,
            cell_mm: 1.0,
            tool_mm: 2.0,
            max_cells: 100_000,
        }
    }

    fn run_with(text: &str, table: &ToolTable, c: &StockCfg) -> Result<Report, Fail> {
        let lines = prog(text);
        simulate(&toolpath(&lines), &lines, table, c)
    }

    fn run(text: &str, c: &StockCfg) -> Result<Report, Fail> {
        run_with(text, &ToolTable::default(), c)
    }

    #[test]
    fn a_channel_takes_away_the_cells_under_the_tool_and_nothing_else() {
        let r = run(
            "G21 G90\nG0 Z5\nG0 X5 Y5\nG1 Z-1 F100\nG1 X15\nG0 X5\nG0 Z5",
            &cfg(),
        )
        .unwrap();
        // two rows of cells (the centres 4.5 and 5.5 are within the radius of 1) and twelve columns (4.5 to 15.5), 1 mm deep
        assert!((r.removed_mm3 - 24.0).abs() < 1e-9, "{}", r.removed_mm3);
        assert_eq!(r.deepest_mm, 1.0);
        assert_eq!(r.block_mm3, 2000.0);
        // coming back along the channel at its floor is no rapid move through material
        assert_eq!(r.findings.len(), 1, "{:?}", r.findings);
        let f = &r.findings[0];
        assert_eq!(
            (f.msg, f.line, f.level),
            (Msg::StockRemoved, None, Level::Info)
        );
        assert_eq!(f.args, ["24", "1.2", "1"]);
        assert!(f
            .text("en")
            .starts_with("Stock: the program takes away 24 mm"));
    }

    #[test]
    fn a_rapid_plunge_into_the_block_is_dangerous_and_named_with_its_line() {
        let r = run("G0 Z5\nG0 X5 Y5\nG0 Z-1\nG0 Z5", &cfg()).unwrap();
        let rapid: Vec<&Finding> = r
            .findings
            .iter()
            .filter(|f| f.msg == Msg::StockRapid)
            .collect();
        assert!(!rapid.is_empty(), "{:?}", r.findings);
        assert_eq!((rapid[0].line, rapid[0].level), (Some(2), Level::Danger));
        assert_eq!(rapid[0].args, ["-1"]);
        // a rapid move does not cut, so nothing was taken away
        assert_eq!(r.removed_mm3, 0.0);
        assert!(r.findings.iter().any(|f| f.msg == Msg::StockNothing));
        assert!(rapid[0].text("de").starts_with("Zeile 3:"));
    }

    #[test]
    fn a_tool_below_the_bottom_of_the_block_is_dangerous_and_takes_no_more_than_the_block() {
        let c = StockCfg {
            thickness_mm: 3.0,
            ..cfg()
        };
        let r = run("G0 Z5\nG0 X5 Y5\nG1 Z-4 F100", &c).unwrap();
        let below: Vec<&Finding> = r
            .findings
            .iter()
            .filter(|f| f.msg == Msg::StockBelow)
            .collect();
        assert_eq!(below.len(), 1, "{:?}", r.findings);
        assert_eq!((below[0].line, below[0].level), (Some(2), Level::Danger));
        assert_eq!(below[0].args, ["1"]);
        // four cells, 3 mm deep: what is below the bottom is not part of the block
        assert!((r.removed_mm3 - 12.0).abs() < 1e-9, "{}", r.removed_mm3);
        assert_eq!(r.deepest_mm, 3.0);
    }

    #[test]
    fn the_diameter_of_the_tool_comes_from_the_table_when_the_table_has_it() {
        let text = "T1 M6\nG0 Z5\nG0 X10 Y10\nG1 Z-1 F100";
        let none = run(text, &cfg()).unwrap();
        assert!(
            (none.removed_mm3 - 4.0).abs() < 1e-9,
            "{}",
            none.removed_mm3
        );
        let table = ToolTable::parse("tool = 1 | diameter=6");
        let six = run_with(text, &table, &cfg()).unwrap();
        // the centres within 3 mm of the point: 32 cells
        assert!((six.removed_mm3 - 32.0).abs() < 1e-9, "{}", six.removed_mm3);
        // a tool the table does not have keeps the default
        let other = ToolTable::parse("tool = 2 | diameter=6");
        let kept = run_with(text, &other, &cfg()).unwrap();
        assert!((kept.removed_mm3 - 4.0).abs() < 1e-9);
    }

    #[test]
    fn a_program_away_from_the_block_takes_nothing_and_says_so() {
        let r = run("G0 Z5\nG0 X500 Y500\nG1 Z-1 F100\nG1 X510", &cfg()).unwrap();
        assert_eq!(r.removed_mm3, 0.0);
        assert_eq!(r.findings.len(), 1);
        assert_eq!(r.findings[0].msg, Msg::StockNothing);
        assert_eq!(r.findings[0].level, Level::Warning);
        // the same block with the corner moved under the program is cut
        let moved = StockCfg {
            origin_x_mm: 495.0,
            origin_y_mm: 495.0,
            ..cfg()
        };
        let r = run("G0 Z5\nG0 X500 Y500\nG1 Z-1 F100\nG1 X510", &moved).unwrap();
        assert!(r.removed_mm3 > 0.0);
    }

    #[test]
    fn nothing_is_simulated_while_it_is_off_or_when_a_number_or_a_limit_does_not_allow_it() {
        let p = "G0 Z5\nG1 Z-1 F100";
        assert_eq!(run(p, &StockCfg::default()), Err(Fail::Off));
        for bad in [
            StockCfg {
                cell_mm: 0.0,
                ..cfg()
            },
            StockCfg {
                size_x_mm: f64::NAN,
                ..cfg()
            },
            StockCfg {
                thickness_mm: -1.0,
                ..cfg()
            },
            StockCfg {
                tool_mm: 0.0,
                ..cfg()
            },
        ] {
            assert_eq!(run(p, &bad), Err(Fail::Numbers), "{bad:?}");
        }
        let fine = StockCfg {
            cell_mm: 0.01,
            ..cfg()
        };
        assert!(matches!(run(p, &fine), Err(Fail::TooBig { .. })));
        // a path with more steps than the limit
        let long = run("G1 X1000000 F100", &cfg());
        assert!(
            matches!(long, Err(Fail::TooBig { max: MAX_STEPS, .. })),
            "{long:?}"
        );
        assert!(Fail::Off.text("es").contains("stock_sim"));
        let big = Fail::TooBig { need: 9, max: 5 };
        assert!(
            big.text("en").contains("9 cells or steps"),
            "{}",
            big.text("en")
        );
    }

    #[test]
    fn a_drilling_cycle_is_cut_through_its_expansion_and_the_text_is_in_every_language() {
        let lines = prog("G0 Z5\nG81 X10 Y10 Z-2 R1 F100\nG80");
        let path = crate::cycles::toolpath_expanded(&lines);
        let r = simulate(&path, &lines, &ToolTable::default(), &cfg()).unwrap();
        assert!(r.removed_mm3 > 0.0);
        assert!(r.findings.iter().all(|f| f.level != Level::Danger));
        for f in &r.findings {
            for lang in ["en", "es", "de", "fr", "it", "ja", "zh", "pt"] {
                assert!(!f.text(lang).contains('{'), "{lang}: {}", f.text(lang));
            }
        }
    }

    #[test]
    fn an_arc_is_followed_along_its_curve_and_not_across_its_chord() {
        // three quarters of a circle of radius 5 about (10, 10), from the bottom round the left to the right: its chord is a diagonal of 7 mm
        let text = "G0 Z5\nG0 X10 Y5\nG1 Z-1 F100\nG2 X15 Y10 I0 J5 F100\nG0 Z5";
        let r = run(text, &cfg()).unwrap();
        // the ring between the radii 4 and 6 is about 63 mm2 of cells, 1 mm deep, and three quarters of it are 47 (the chord would take about 16)
        assert!(
            r.removed_mm3 > 38.0 && r.removed_mm3 < 62.0,
            "{}",
            r.removed_mm3
        );
        let lines = prog(text);
        let path = toolpath(&lines);
        let arc = path.iter().position(|s| s.arc).expect("an arc");
        let followed = follow_arcs(&path, &lines, 0.25);
        assert!(followed.len() > path.len() + 4, "{}", followed.len());
        assert!(followed.iter().all(|s| !s.arc));
        // the pieces start and end where the arc does and join each other, with the line and the kind of move of the arc
        let ring: Vec<&Segment> = followed.iter().filter(|s| s.line == 3).collect();
        assert!(ring.iter().all(|s| !s.rapid));
        assert_eq!(ring[0].from, path[arc].from);
        assert_eq!(ring[ring.len() - 1].to, path[arc].to);
        for w in ring.windows(2) {
            assert_eq!(w[0].to, w[1].from);
        }
        // a path with no arc is left alone, and so is an arc whose curve does not start where the move does
        let straight = toolpath(&prog("G1 X5 F100\nG1 Y5"));
        assert_eq!(follow_arcs(&straight, &[], 0.25), straight);
        let mut moved = path.clone();
        moved[arc].from.0 += 1.0;
        assert_eq!(follow_arcs(&moved, &lines, 0.25), moved);
    }

    #[test]
    fn a_full_circle_cuts_the_whole_ring_and_not_nothing() {
        // the same circle as above, all the way round: the ring between the radii 4 and 6 is about 63 mm2 of cells, 1 mm deep
        for circle in [
            "G2 X10 Y5 I0 J5 F100",
            "G2 I0 J5 F100",
            "G3 X10 Y5 I0 J5 F100",
        ] {
            let text = format!(
                "G0 Z5
G0 X10 Y5
G1 Z-1 F100
{circle}
G0 Z5"
            );
            let r = run(&text, &cfg()).unwrap();
            assert!(
                r.removed_mm3 > 50.0 && r.removed_mm3 < 80.0,
                "{circle}: {}",
                r.removed_mm3
            );
        }
    }
}
