// =============================================================================
// EH3D-PHOENIX-CNC - src/cutcomp.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The cutter compensation of a G-code program (`G41` to the left of the path, `G42` to the right, `G40` off), worked out in simulation:
//! where the centre of the tool goes when the program is written for the edge of the part, and what a controller would refuse or cut
//! wrong. The cutting moves (straight ones and arcs) of every stretch with the compensation on are shifted by the radius of the tool (the
//! diameter of the tool in the table of tools, for the tool in force or the one named by a `D` word; with `G41.1` and `G42.1` the `D` word
//! is the diameter itself). Corners between straight moves are joined where the shifted lines meet (a very sharp outside corner is cut
//! off); at a corner with an arc the two shifted moves meet where they cross on the inside, and the tool rolls round the corner on the
//! outside. A move that comes out turned round, because the corner is tighter than the tool, is said.
//!
//! The planes and the meaning of `G41.1`/`G42.1` follow the public G-code documentation of LinuxCNC: the compensation works in `G17`
//! (XY) and `G18` (ZX) and is refused in `G19`. A stretch needs a diameter to be worked out. Nothing here moves a machine.

use crate::gcode::{arc_shapes, toolpath, words, ArcShape, Point, Segment};
use crate::progcheck::{Finding, Level};
use crate::stats::tool_by_line;
use crate::tools::ToolTable;
use crate::words::{say, Msg};
use std::collections::HashMap;

/// An outside corner whose joint would lie farther than this many radii from the corner is cut off instead of mitred.
pub const MITRE_LIMIT: f64 = 4.0;

/// A point of the plane XY, in mm.
pub type P2 = (f64, f64);

/// Which side of the path the tool goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// `G41`.
    Left,
    /// `G42`.
    Right,
}

impl Side {
    pub fn code(self) -> &'static str {
        match self {
            Side::Left => "G41",
            Side::Right => "G42",
        }
    }
}

/// One stretch of the program with the compensation on.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub side: Side,
    /// The line (from 0) with the `G41` or `G42`.
    pub on_line: usize,
    /// The line with the `G40` that ends it, the line of a tool change or the end of the program that ended it, or nothing when the
    /// program runs out with the compensation still on.
    pub off_line: Option<usize>,
    /// The tool whose diameter is used: the `D` word of the line, or the tool in force there. Nothing with `G41.1` and `G42.1`.
    pub tool: Option<u32>,
    /// Switched on by `G41.1` or `G42.1`, whose `D` word is the diameter of the cutter.
    pub dynamic: bool,
    /// That diameter in mm, when the line has it.
    pub diameter_mm: Option<f64>,
    /// The plane it was switched on in (17, 18 or 19).
    pub plane: u8,
}

impl Span {
    /// The code that switched it on.
    pub fn code(&self) -> &'static str {
        match (self.side, self.dynamic) {
            (Side::Left, true) => "G41.1",
            (Side::Right, true) => "G42.1",
            (side, false) => side.code(),
        }
    }

    /// The radius of its tool in mm, when it has one (the table has the tool, or the line gives the diameter) and the plane is one the
    /// compensation works in.
    pub fn radius(&self, table: &ToolTable) -> Option<f64> {
        if self.plane == 19 {
            return None;
        }
        let d = if self.dynamic {
            self.diameter_mm?
        } else {
            table.find(self.tool?)?.diameter_mm
        };
        (d > 0.0).then_some(d / 2.0)
    }
}

/// The result of reading a program.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scan {
    pub spans: Vec<Span>,
    pub findings: Vec<Finding>,
}

/// The path of the centre of a chain of straight moves, shifted by a radius.
#[derive(Debug, Clone, PartialEq)]
pub struct Offset {
    /// The shifted move of each straight move, as (start, end).
    pub pieces: Vec<(P2, P2)>,
    /// For each move: it comes out turned round (the corner is tighter than the tool).
    pub gouged: Vec<bool>,
}

fn dist(a: P2, b: P2) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

//// The circle of an arc move in the plane of the compensation.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Circle {
    centre: P2,
    radius: f64,
    /// Signed, positive counter-clockwise.
    sweep: f64,
}

/// One cutting move of a chain, in the two axes of the plane, with the line of the program and the place along the third axis.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Piece {
    from: P2,
    to: P2,
    arc: Option<Circle>,
    line: usize,
    z: (f64, f64),
}

/// A move of the centre of the tool.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Shifted {
    from: P2,
    to: P2,
    /// The arc it follows, when it is one (`sweep` is the one after the corners were joined).
    arc: Option<Circle>,
    /// The arc rolled round the corner the move starts at, before the move itself.
    roll: Option<Circle>,
    gouged: bool,
}

fn unit(a: P2, b: P2) -> P2 {
    let l = dist(a, b);
    if l <= 0.0 {
        (0.0, 0.0)
    } else {
        ((b.0 - a.0) / l, (b.1 - a.1) / l)
    }
}

fn angle(c: P2, p: P2) -> f64 {
    (p.1 - c.1).atan2(p.0 - c.0)
}

/// The angle in (-pi, pi].
fn wrap(a: f64) -> f64 {
    let tau = std::f64::consts::TAU;
    let x = a.rem_euclid(tau);
    if x > std::f64::consts::PI {
        x - tau
    } else {
        x
    }
}

/// The direction of travel at an end of a piece (`at` is that end).
fn heading(p: &Piece, at: P2) -> P2 {
    match p.arc {
        None => unit(p.from, p.to),
        Some(c) => {
            let (ux, uy) = unit(c.centre, at);
            if c.sweep > 0.0 {
                (-uy, ux)
            } else {
                (uy, -ux)
            }
        }
    }
}

/// Where the infinite line through `q` along the unit `d` meets a circle.
fn line_circle(q: P2, d: P2, c: P2, r: f64) -> Vec<P2> {
    let m = (q.0 - c.0, q.1 - c.1);
    let b = m.0 * d.0 + m.1 * d.1;
    let disc = b * b - (m.0 * m.0 + m.1 * m.1 - r * r);
    if disc < -1e-9 {
        return Vec::new();
    }
    let h = disc.max(0.0).sqrt();
    [-b - h, -b + h]
        .iter()
        .map(|&t| (q.0 + t * d.0, q.1 + t * d.1))
        .collect()
}

/// Where two circles meet.
fn circle_circle(a: P2, ra: f64, b: P2, rb: f64) -> Vec<P2> {
    let d = dist(a, b);
    if d < 1e-9 {
        return Vec::new();
    }
    let along = (ra * ra - rb * rb + d * d) / (2.0 * d);
    let h2 = ra * ra - along * along;
    if h2 < -1e-9 {
        return Vec::new();
    }
    let h = h2.max(0.0).sqrt();
    let u = unit(a, b);
    let mid = (a.0 + along * u.0, a.1 + along * u.1);
    vec![
        (mid.0 - h * u.1, mid.1 + h * u.0),
        (mid.0 + h * u.1, mid.1 - h * u.0),
    ]
}

/// Shifts a chain of moves to the left or the right by `r` mm and joins the corners.
fn shift_chain(pieces: &[Piece], left: bool, r: f64) -> Vec<Shifted> {
    let side = if left { 1.0 } else { -1.0 };
    let shift = |p: &Piece, q: P2| -> P2 {
        let (dx, dy) = heading(p, q);
        (q.0 - side * r * dy, q.1 + side * r * dx)
    };
    let mut out: Vec<Shifted> = pieces
        .iter()
        .map(|p| Shifted {
            from: shift(p, p.from),
            to: shift(p, p.to),
            arc: p.arc.map(|c| Circle {
                centre: c.centre,
                // on the left of a counter-clockwise arc is its centre
                radius: c.radius - side * r * c.sweep.signum(),
                sweep: c.sweep,
            }),
            roll: None,
            gouged: false,
        })
        .collect();
    for k in 1..pieces.len() {
        let (before, after) = (&pieces[k - 1], &pieces[k]);
        let corner = after.from;
        let (a, b) = (heading(before, before.to), heading(after, after.from));
        let cross = a.0 * b.1 - a.1 * b.0;
        let straight = before.arc.is_none() && after.arc.is_none();
        if cross.abs() < 1e-9 && a.0 * b.0 + a.1 * b.1 > 0.0 {
            // straight on: one point
            let q = out[k].from;
            out[k - 1].to = q;
            continue;
        }
        if straight {
            // a move straight back keeps the two ends apart
            if cross.abs() < 1e-9 {
                continue;
            }
            let q0 = out[k - 1].from;
            let q1 = out[k].from;
            let t = ((q1.0 - q0.0) * b.1 - (q1.1 - q0.1) * b.0) / cross;
            let joint = (q0.0 + t * a.0, q0.1 + t * a.1);
            if dist(joint, corner) <= MITRE_LIMIT * r.abs().max(1e-9) {
                out[k - 1].to = joint;
                out[k].from = joint;
            }
            // otherwise the corner is cut off: the ends stay where the two shifted moves end and start
            continue;
        }
        if cross.abs() >= 1e-9 && cross * side > 0.0 {
            // an inside corner: the two shifted moves cross
            let met = match (out[k - 1].arc, out[k].arc) {
                (None, Some(c)) => line_circle(out[k - 1].from, a, c.centre, c.radius),
                (Some(c), None) => line_circle(out[k].from, b, c.centre, c.radius),
                (Some(c), Some(d)) => circle_circle(c.centre, c.radius, d.centre, d.radius),
                (None, None) => Vec::new(),
            };
            match met
                .into_iter()
                .min_by(|x, y| dist(*x, corner).total_cmp(&dist(*y, corner)))
            {
                Some(joint) => {
                    out[k - 1].to = joint;
                    out[k].from = joint;
                }
                None => {
                    out[k - 1].gouged = true;
                    out[k].gouged = true;
                }
            }
        } else {
            // an outside corner: the tool rolls round it, turning away from its own side
            let tau = std::f64::consts::TAU;
            let turn = (angle(corner, out[k].from) - angle(corner, out[k - 1].to)).rem_euclid(tau);
            let sweep = if left { turn - tau } else { turn };
            if dist(out[k - 1].to, out[k].from) > 1e-9 {
                out[k].roll = Some(Circle {
                    centre: corner,
                    radius: r.abs(),
                    sweep,
                });
            }
        }
    }
    for (s, p) in out.iter_mut().zip(pieces) {
        match (&mut s.arc, p.arc) {
            (Some(c), Some(was)) => {
                let now = angle(c.centre, s.to) - angle(c.centre, s.from);
                c.sweep = was.sweep + wrap(now - was.sweep);
                s.gouged |= c.sweep * was.sweep.signum() < -1e-9;
            }
            _ => {
                let d = unit(p.from, p.to);
                let along = (s.to.0 - s.from.0) * d.0 + (s.to.1 - s.from.1) * d.1;
                s.gouged |= along < -1e-9;
            }
        }
    }
    out
}

/// Shifts a chain of points (each point joined to the next by a straight move) to the left or the right by `r` mm. A repeated point is
/// taken once; fewer than two points give nothing.
pub fn offset_chain(points: &[P2], left: bool, r: f64) -> Offset {
    let mut p: Vec<P2> = Vec::with_capacity(points.len());
    for &q in points {
        if p.last().is_none_or(|&l| dist(l, q) > 1e-9) {
            p.push(q);
        }
    }
    let pieces: Vec<Piece> = p
        .windows(2)
        .map(|w| Piece {
            from: w[0],
            to: w[1],
            arc: None,
            line: 0,
            z: (0.0, 0.0),
        })
        .collect();
    let shifted = shift_chain(&pieces, left, r);
    Offset {
        pieces: shifted.iter().map(|s| (s.from, s.to)).collect(),
        gouged: shifted.iter().map(|s| s.gouged).collect(),
    }
}

/// The length of the shifted path in mm, counting the straight lines that join one piece to the next when a corner is cut off.
pub fn offset_length(o: &Offset) -> f64 {
    let mut len = 0.0;
    for (i, &(s, e)) in o.pieces.iter().enumerate() {
        len += dist(s, e);
        if let Some(&(next, _)) = o.pieces.get(i + 1) {
            len += dist(e, next);
        }
    }
    len
}

/// The length of a shifted chain: its moves, the arcs rolled round the corners and the lines that join a corner that is cut off.
fn shifted_length(chain: &[Shifted]) -> f64 {
    let mut len = 0.0;
    for (i, s) in chain.iter().enumerate() {
        len += match s.arc {
            Some(c) => c.radius * c.sweep.abs(),
            None => dist(s.from, s.to),
        };
        if let Some(c) = s.roll {
            len += c.radius * c.sweep.abs();
        } else if i > 0 {
            len += dist(chain[i - 1].to, s.from);
        }
    }
    len
}

fn piece_length(p: &Piece) -> f64 {
    match p.arc {
        Some(c) => c.radius * c.sweep.abs(),
        None => dist(p.from, p.to),
    }
}

/// The radius of an arc line as written: the `R` word, or the distance of the centre from the start (`I`, `J` in `G17`; `I`, `K` in
/// `G18`).
fn arc_radius(ws: &[(char, f64)], plane: u8) -> Option<f64> {
    let get = |l: char| ws.iter().find(|&&(c, _)| c == l).map(|&(_, v)| v);
    if let Some(r) = get('R') {
        return Some(r.abs());
    }
    let (i, j) = (get('I'), get(if plane == 18 { 'K' } else { 'J' }));
    if i.is_none() && j.is_none() {
        return None;
    }
    Some(i.unwrap_or(0.0).hypot(j.unwrap_or(0.0)))
}

fn say_for(out: &mut Scan, line: usize, level: Level, msg: Msg, args: Vec<String>) {
    out.findings.push(Finding {
        line: Some(line),
        level,
        msg,
        args,
    });
}

/// Reads the program: the stretches with the compensation on and what is wrong with the way they start, end and turn. Whatever needs the
/// diameter of a tool is said only when the table has tools.
pub fn scan(lines: &[String], table: &ToolTable) -> Scan {
    let tools = tool_by_line(lines);
    let mut out = Scan::default();
    let mut motion = 0;
    let mut open: Option<usize> = None;
    let mut waiting = false;
    let mut plane = 17u8;
    let mut scale = 1.0;
    for (n, raw) in lines.iter().enumerate() {
        let trimmed = raw.trim_start();
        if trimmed.starts_with('$') || trimmed.starts_with('%') {
            continue;
        }
        let ws = words(raw);
        let (mut on, mut off, mut ends, mut d) = (None, false, false, None);
        let (mut has_x, mut has_y, mut has_z) = (false, false, false);
        for &(c, v) in &ws {
            let t = (v * 10.0).round() as i32;
            match c {
                'G' => match t {
                    0 | 10 | 20 | 30 => motion = t / 10,
                    170 | 180 | 190 => plane = (t / 10) as u8,
                    200 => scale = 25.4,
                    210 => scale = 1.0,
                    400 => off = true,
                    410 => on = Some((Side::Left, false)),
                    420 => on = Some((Side::Right, false)),
                    411 => on = Some((Side::Left, true)),
                    421 => on = Some((Side::Right, true)),
                    _ => {}
                },
                'M' if matches!(v as i32, 2 | 6 | 30) => ends = true,
                'D' if (0.0..1e6).contains(&v) => d = Some(v),
                'X' => has_x = true,
                'Y' => has_y = true,
                'Z' => has_z = true,
                _ => {}
            }
        }
        // a move in the plane of the compensation
        let flat = has_x || if plane == 18 { has_z } else { has_y };
        // a change of plane ends the stretch: a controller refuses it, so the rest is not worked out
        if let Some(i) = open.filter(|&i| {
            on.is_none() && !off && out.spans[i].plane != 19 && out.spans[i].plane != plane
        }) {
            let code = out.spans[i].code().to_string();
            out.spans[i].off_line = Some(n);
            open = None;
            waiting = false;
            say_for(&mut out, n, Level::Warning, Msg::CompPlane, vec![code]);
        }
        if let Some((side, dynamic)) = on {
            if let Some(i) = open.take() {
                out.spans[i].off_line = Some(n);
            }
            let named = d.filter(|v: &f64| v.fract() == 0.0).map(|v| v as u32);
            out.spans.push(Span {
                side,
                on_line: n,
                off_line: None,
                tool: if dynamic { None } else { named.or(tools[n]) },
                dynamic,
                diameter_mm: d.filter(|_| dynamic).map(|v| v * scale),
                plane,
            });
            open = Some(out.spans.len() - 1);
            waiting = true;
            let span = &out.spans[out.spans.len() - 1];
            let (code, tool) = (span.code().to_string(), span.tool);
            let no_radius = span.radius(table).is_none();
            if plane == 19 {
                say_for(&mut out, n, Level::Warning, Msg::CompPlane, vec![code]);
            } else if dynamic {
                if d.is_none() {
                    say_for(&mut out, n, Level::Warning, Msg::CompNoWidth, vec![code]);
                }
            } else if !table.tools.is_empty() && no_radius {
                if let Some(t) = tool {
                    say_for(
                        &mut out,
                        n,
                        Level::Info,
                        Msg::CompNoDiameter,
                        vec![code, t.to_string()],
                    );
                }
            }
        }
        if flat && waiting {
            waiting = false;
            if motion != 1 {
                if let Some(i) = open {
                    let code = out.spans[i].code().to_string();
                    say_for(
                        &mut out,
                        n,
                        Level::Warning,
                        Msg::CompOnNotLinear,
                        vec![code],
                    );
                }
            }
        }
        if let (Some(i), true) = (open, flat && matches!(motion, 2 | 3)) {
            let side = out.spans[i].side;
            let radius = out.spans[i].radius(table);
            let inside = matches!((side, motion), (Side::Left, 3) | (Side::Right, 2));
            if let (Some(rad), Some(arc), true) = (radius, arc_radius(&ws, plane), inside) {
                let arc = arc * scale;
                if arc + 1e-9 < rad && n != out.spans[i].on_line {
                    say_for(
                        &mut out,
                        n,
                        Level::Warning,
                        Msg::CompArcSmall,
                        vec![fmt(arc), fmt(rad)],
                    );
                }
            }
        }
        if off {
            if let Some(i) = open.take() {
                out.spans[i].off_line = Some(n);
                if flat && matches!(motion, 2 | 3) {
                    say_for(&mut out, n, Level::Warning, Msg::CompOffNotLinear, vec![]);
                }
            }
            waiting = false;
        } else if ends {
            if let Some(i) = open.take() {
                out.spans[i].off_line = Some(n);
                let code = out.spans[i].code().to_string();
                let on_line = out.spans[i].on_line;
                say_for(
                    &mut out,
                    on_line,
                    Level::Warning,
                    Msg::CompStillOn,
                    vec![code],
                );
            }
            waiting = false;
        }
    }
    if let Some(i) = open {
        let code = out.spans[i].code().to_string();
        let on_line = out.spans[i].on_line;
        say_for(
            &mut out,
            on_line,
            Level::Warning,
            Msg::CompStillOn,
            vec![code],
        );
    }
    out.findings.sort_by_key(|f| f.line.unwrap_or(usize::MAX));
    out
}

/// A number of mm as short as it reads well (up to three decimals).
fn fmt(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A point in the two axes of a plane: (X, Y) in `G17`, (Z, X) in `G18`.
fn in_plane(p: Point, plane: u8) -> P2 {
    if plane == 18 {
        (p.2, p.0)
    } else {
        (p.0, p.1)
    }
}

/// The place along the axis at right angles to the plane.
fn across(p: Point, plane: u8) -> f64 {
    if plane == 18 {
        p.1
    } else {
        p.2
    }
}

/// The point of the program from its two places in the plane and the one across it.
fn from_plane(p: P2, third: f64, plane: u8) -> Point {
    if plane == 18 {
        (p.1, third, p.0)
    } else {
        (p.0, p.1, third)
    }
}

/// The path of a program with the circles of its arcs.
struct Path {
    moves: Vec<Segment>,
    arcs: HashMap<usize, ArcShape>,
}

impl Path {
    fn of(lines: &[String]) -> Path {
        Path {
            moves: toolpath(lines),
            arcs: arc_shapes(lines).into_iter().collect(),
        }
    }
}

/// The chains of cutting moves of one stretch: moves with the compensation on that are not rapid and whose line is inside the stretch; a
/// move that changes only the third axis stays in the chain, a rapid move, a jump or an arc that cannot be shifted (of another plane, with
/// no centre, or on the inside and not larger than the tool) breaks it.
fn chains(path: &Path, span: &Span, r: f64) -> Vec<Vec<Piece>> {
    let mut out: Vec<Vec<Piece>> = Vec::new();
    let mut cur: Vec<Piece> = Vec::new();
    let axes = if span.plane == 18 { (2, 0) } else { (0, 1) };
    for s in &path.moves {
        let inside = s.line >= span.on_line && span.off_line.is_none_or(|o| s.line < o);
        let mut arc = None;
        let mut usable = inside && !s.rapid;
        if usable && s.arc {
            arc = path
                .arcs
                .get(&s.line)
                .filter(|a| a.axes == axes)
                .map(|a| Circle {
                    centre: a.centre,
                    radius: a.radius,
                    sweep: a.sweep,
                });
            let toward = if span.side == Side::Left { 1.0 } else { -1.0 };
            usable = arc.is_some_and(|c| c.sweep.signum() != toward || c.radius > r + 1e-9);
        }
        let (a, b) = (in_plane(s.from, span.plane), in_plane(s.to, span.plane));
        let moves = arc.is_some() || dist(a, b) > 1e-9;
        let jumps = cur.last().is_some_and(|l| dist(l.to, a) > 1e-9);
        if (!usable || jumps) && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        if usable && moves {
            cur.push(Piece {
                from: a,
                to: b,
                arc,
                line: s.line,
                z: (across(s.from, span.plane), across(s.to, span.plane)),
            });
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The straight pieces that draw an arc of the centre of the tool, none turning more than 5 degrees.
fn arc_points(c: Circle, from: P2, to: P2) -> Vec<P2> {
    let n = ((c.sweep.abs() / (std::f64::consts::PI / 36.0)).ceil() as usize).clamp(1, 144);
    let start = angle(c.centre, from);
    let mut out = Vec::with_capacity(n + 1);
    out.push(from);
    for k in 1..n {
        let a = start + c.sweep * k as f64 / n as f64;
        out.push((
            c.centre.0 + c.radius * a.cos(),
            c.centre.1 + c.radius * a.sin(),
        ));
    }
    out.push(to);
    out
}

/// The compensated path of the program: for every stretch with a diameter, each chain of cutting moves shifted by the radius. Moves are
/// cutting moves at the place across the plane of the chain they came from (the shift is in the plane only); arcs are drawn with
/// straight pieces.
pub fn compensated(lines: &[String], table: &ToolTable) -> Vec<Segment> {
    let path = Path::of(lines);
    let mut out = Vec::new();
    for span in scan(lines, table).spans {
        let Some(r) = span.radius(table) else {
            continue;
        };
        for chain in chains(&path, &span, r) {
            let shifted = shift_chain(&chain, span.side == Side::Left, r);
            for (i, (s, p)) in shifted.iter().zip(&chain).enumerate() {
                let mut add = |points: &[P2], z: (f64, f64)| {
                    let n = points.len().saturating_sub(1).max(1) as f64;
                    for (k, w) in points.windows(2).enumerate() {
                        let at = |k: usize| z.0 + (z.1 - z.0) * k as f64 / n;
                        out.push(Segment {
                            from: from_plane(w[0], at(k), span.plane),
                            to: from_plane(w[1], at(k + 1), span.plane),
                            rapid: false,
                            line: p.line,
                            feed: 0.0,
                            arc: false,
                        });
                    }
                };
                if let Some(c) = s.roll {
                    let before = shifted.get(i.wrapping_sub(1)).map_or(s.from, |b| b.to);
                    add(&arc_points(c, before, s.from), (p.z.0, p.z.0));
                }
                match s.arc {
                    Some(c) => add(&arc_points(c, s.from, s.to), p.z),
                    None => add(&[s.from, s.to], p.z),
                }
            }
        }
    }
    out
}

/// The first move of a stretch that goes anywhere in the plane (the one the compensation is switched on with, or the first after it): its
/// line and its length. Nothing when the stretch has no such move or the first one is an arc (an arc is said by `CompOnNotLinear`).
fn lead_in(path: &[Segment], span: &Span) -> Option<(usize, f64)> {
    let len = |s: &Segment| dist(in_plane(s.from, span.plane), in_plane(s.to, span.plane));
    let s = path.iter().find(|s| {
        s.line >= span.on_line && span.off_line.is_none_or(|o| s.line < o) && len(s) > 1e-9
    })?;
    (!s.arc).then_some((s.line, len(s)))
}

/// The move on the line of the `G40` that ends a stretch (the tool leaves the part with it): its line and its length. Nothing when the stretch is
/// not ended by a `G40` or the line has no move in the plane (or an arc, which `CompOffNotLinear` says).
fn lead_out(path: &[Segment], lines: &[String], span: &Span) -> Option<(usize, f64)> {
    let o = span.off_line?;
    let off = words(lines.get(o)?)
        .iter()
        .any(|&(c, v)| c == 'G' && (v * 10.0).round() as i32 == 400);
    if !off {
        return None;
    }
    let len = |s: &Segment| dist(in_plane(s.from, span.plane), in_plane(s.to, span.plane));
    let s = path.iter().find(|s| s.line == o && len(s) > 1e-9)?;
    (!s.arc).then_some((s.line, len(s)))
}

/// What the compensation changes in the program: the stretches that are ended wrongly, the arcs that are too tight, the moves that
/// come out turned round, and the moves that switch it on and off that are shorter than the radius of the tool (a controller may refuse
/// them, or the tool cuts into the part on its way in or out).
pub fn findings(lines: &[String], table: &ToolTable) -> Vec<Finding> {
    let mut sc = scan(lines, table);
    let path = Path::of(lines);
    for span in &sc.spans {
        let Some(r) = span.radius(table) else {
            continue;
        };
        let code = span.code().to_string();
        if let Some((line, len)) = lead_in(&path.moves, span).filter(|&(_, len)| len + 1e-9 < r) {
            sc.findings.push(Finding {
                line: Some(line),
                level: Level::Warning,
                msg: Msg::CompLeadIn,
                args: vec![code.clone(), fmt(len), fmt(r)],
            });
        }
        if let Some((line, len)) =
            lead_out(&path.moves, lines, span).filter(|&(_, len)| len + 1e-9 < r)
        {
            sc.findings.push(Finding {
                line: Some(line),
                level: Level::Warning,
                msg: Msg::CompLeadOut,
                args: vec![code.clone(), fmt(len), fmt(r)],
            });
        }
        for chain in chains(&path, span, r) {
            let shifted = shift_chain(&chain, span.side == Side::Left, r);
            let mut said = Vec::new();
            for (s, p) in shifted.iter().zip(&chain) {
                if s.gouged && !said.contains(&p.line) {
                    said.push(p.line);
                    sc.findings.push(Finding {
                        line: Some(p.line),
                        level: Level::Danger,
                        msg: Msg::CompGouge,
                        args: vec![code.clone(), fmt(r)],
                    });
                }
            }
        }
    }
    sc.findings.sort_by_key(|f| f.line.unwrap_or(usize::MAX));
    sc.findings
}

/// The line of the report about the compensation: how many stretches have it on and how long the path of the centre of the tool is next
/// to the programmed path. Nothing when no stretch can be worked out.
pub fn report_lines(lines: &[String], table: &ToolTable, lang: &str) -> Vec<String> {
    let path = Path::of(lines);
    let sc = scan(lines, table);
    let (mut counted, mut shifted, mut programmed) = (0usize, 0.0f64, 0.0f64);
    for span in &sc.spans {
        let Some(r) = span.radius(table) else {
            continue;
        };
        let mut any = false;
        for chain in chains(&path, span, r) {
            shifted += shifted_length(&shift_chain(&chain, span.side == Side::Left, r));
            programmed += chain.iter().map(piece_length).sum::<f64>();
            any = true;
        }
        if any {
            counted += 1;
        }
    }
    if counted == 0 {
        return Vec::new();
    }
    vec![say(
        lang,
        Msg::CompPath,
        &[counted.to_string(), fmt(shifted), fmt(programmed)],
    )]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prog(text: &str) -> Vec<String> {
        text.lines().map(str::to_string).collect()
    }

    fn table(text: &str) -> ToolTable {
        ToolTable::parse(text)
    }

    fn msgs(f: &[Finding]) -> Vec<Msg> {
        f.iter().map(|f| f.msg).collect()
    }

    const T2: &str = "tool = 1 | diameter=2";

    #[test]
    fn a_square_cut_on_the_left_is_shifted_inside_by_the_radius() {
        let o = offset_chain(
            &[
                (0.0, 0.0),
                (10.0, 0.0),
                (10.0, 10.0),
                (0.0, 10.0),
                (0.0, 0.0),
            ],
            true,
            1.0,
        );
        assert_eq!(o.pieces.len(), 4);
        assert_eq!(o.pieces[0], ((0.0, 1.0), (9.0, 1.0)));
        assert_eq!(o.pieces[1], ((9.0, 1.0), (9.0, 9.0)));
        assert_eq!(o.pieces[3].1, (1.0, 0.0));
        assert!(o.gouged.iter().all(|&g| !g));
        assert!((offset_length(&o) - 34.0).abs() < 1e-9);
    }

    #[test]
    fn on_the_right_the_corners_are_mitred_outside() {
        let o = offset_chain(
            &[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)],
            true,
            1.0,
        );
        let r = offset_chain(
            &[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)],
            false,
            1.0,
        );
        // the right side of a path that turns left is the outside: the joints are the corners of the bigger square
        assert_eq!(r.pieces[0], ((0.0, -1.0), (11.0, -1.0)));
        assert_eq!(r.pieces[1], ((11.0, -1.0), (11.0, 11.0)));
        assert!(o.pieces[0].1 .0 < r.pieces[0].1 .0);
    }

    #[test]
    fn a_very_sharp_outside_corner_is_cut_off_and_a_straight_run_keeps_one_point() {
        // a spike: the joint on the outside would lie 20 radii from the corner
        let r = offset_chain(&[(0.0, 0.0), (10.0, 0.0), (0.0, 0.5)], false, 1.0);
        assert_eq!(r.pieces.len(), 2);
        assert_ne!(r.pieces[0].1, r.pieces[1].0);
        let s = offset_chain(&[(0.0, 0.0), (5.0, 0.0), (10.0, 0.0)], true, 2.0);
        assert_eq!(s.pieces[0].1, s.pieces[1].0);
        assert_eq!(s.pieces[0].1, (5.0, 2.0));
        // a repeated point is one point and a single point has no move
        assert_eq!(
            offset_chain(&[(1.0, 1.0), (1.0, 1.0)], true, 1.0)
                .pieces
                .len(),
            0
        );
        assert_eq!(offset_chain(&[], true, 1.0).pieces.len(), 0);
    }

    #[test]
    fn a_move_shorter_than_the_corner_needs_comes_out_turned_round() {
        let o = offset_chain(
            &[(0.0, 0.0), (10.0, 0.0), (10.0, 0.5), (0.0, 0.5)],
            true,
            1.0,
        );
        assert_eq!(o.gouged, [false, true, false]);
    }

    #[test]
    fn the_stretches_of_the_program_are_found_with_their_tool() {
        let t = table(T2);
        let p = prog("T1 M6\nG0 X0 Y0\nG41 D1\nG1 X10 F100\nG40\nG0 Z5\nG42\nG1 X0\nM30");
        let s = scan(&p, &t);
        assert_eq!(s.spans.len(), 2);
        assert_eq!(s.spans[0].side, Side::Left);
        assert_eq!((s.spans[0].on_line, s.spans[0].off_line), (2, Some(4)));
        assert_eq!(s.spans[0].tool, Some(1));
        assert_eq!(s.spans[0].radius(&t), Some(1.0));
        assert_eq!(s.spans[1].side, Side::Right);
        // the second one is ended by the end of the program and said
        assert_eq!(s.spans[1].off_line, Some(8));
        assert_eq!(msgs(&s.findings), vec![Msg::CompStillOn]);
        assert_eq!(s.findings[0].line, Some(6));
        assert_eq!(s.findings[0].args, ["G42"]);
    }

    #[test]
    fn the_compensation_must_start_and_end_with_straight_moves() {
        let t = ToolTable::default();
        let rapid = scan(&prog("G0 X0 Y0\nG41 D1\nG0 X5\nG40\nM30"), &t);
        assert_eq!(msgs(&rapid.findings), vec![Msg::CompOnNotLinear]);
        assert_eq!(rapid.findings[0].line, Some(2));
        // the move can be on the line of the G41 itself, and a Z move before it does not count
        let same = scan(&prog("G0 X0\nG1 G41 X5 Y5 F10\nG40\nM30"), &t);
        assert!(same.findings.is_empty());
        let later = scan(&prog("G1 F5\nG41\nZ-1\nX5\nG40\nM30"), &t);
        assert!(later.findings.is_empty());
        let arc = scan(
            &prog("G1 F5\nG41\nG1 X5\nG3 X10 Y5 I0 J5\nG40 G2 X15 Y0 I5 J-5\nM30"),
            &t,
        );
        assert_eq!(msgs(&arc.findings), vec![Msg::CompOffNotLinear]);
        // a G40 with a straight move or none is fine
        assert!(scan(&prog("G41\nG1 X5 F5\nG40 G0 X9\nM30"), &t)
            .findings
            .is_empty());
    }

    #[test]
    fn a_tool_change_and_the_end_of_the_program_end_a_stretch_that_is_still_on() {
        let t = ToolTable::default();
        let s = scan(&prog("G1 F5\nG41\nX5\nM6\nX9\nM30"), &t);
        assert_eq!(s.spans[0].off_line, Some(3));
        assert_eq!(msgs(&s.findings), vec![Msg::CompStillOn]);
        // running out with no end word
        let r = scan(&prog("G1 F5\nG42\nX5"), &t);
        assert_eq!(r.spans[0].off_line, None);
        assert_eq!(msgs(&r.findings), vec![Msg::CompStillOn]);
        // switching sides closes the first stretch
        let sw = scan(&prog("G1 F5\nG41\nX5\nG42\nX9\nG40\nM30"), &t);
        assert_eq!(sw.spans.len(), 2);
        assert_eq!(sw.spans[0].off_line, Some(3));
        assert!(sw.findings.is_empty());
    }

    #[test]
    fn a_tool_without_a_diameter_is_said_only_when_the_machine_has_a_table() {
        let none = scan(&prog("T1 M6\nG1 F5\nG41\nX5\nG40"), &ToolTable::default());
        assert!(none.findings.is_empty());
        let other = scan(&prog("T7 M6\nG1 F5\nG41\nX5\nG40"), &table(T2));
        assert_eq!(msgs(&other.findings), vec![Msg::CompNoDiameter]);
        assert_eq!(other.findings[0].args, ["G41", "7"]);
        // the D word names the tool when it is not the one in force
        let d = scan(&prog("T1 M6\nG1 F5\nG41 D9\nX5\nG40"), &table(T2));
        assert_eq!(d.findings[0].args, ["G41", "9"]);
    }

    #[test]
    fn an_arc_tighter_than_the_tool_on_the_inside_is_said() {
        let t = table("tool = 1 | diameter=4");
        // G41 with a counter-clockwise arc has the tool inside the arc: a radius of 1 is smaller than the radius of the tool, 2
        let tight = scan(
            &prog("T1 M6\nG1 F5\nG41\nG1 X5\nG3 X6 Y1 I0 J1\nG40\nM30"),
            &t,
        );
        assert_eq!(msgs(&tight.findings), vec![Msg::CompArcSmall]);
        assert_eq!(tight.findings[0].args, ["1", "2"]);
        // the same arc clockwise has the tool outside, and a big enough arc is fine
        let outside = scan(
            &prog("T1 M6\nG1 F5\nG41\nG1 X5\nG2 X6 Y-1 I0 J-1\nG40\nM30"),
            &t,
        );
        assert!(outside.findings.is_empty());
        let wide = scan(
            &prog("T1 M6\nG1 F5\nG41\nG1 X5\nG3 X5 Y8 I0 J4\nG40\nM30"),
            &t,
        );
        assert!(wide.findings.is_empty());
        // an arc by its radius and a G42 with a clockwise arc
        let by_r = scan(&prog("T1 M6\nG1 F5\nG42\nG1 X5\nG2 X6 Y1 R1\nG40\nM30"), &t);
        assert_eq!(msgs(&by_r.findings), vec![Msg::CompArcSmall]);
    }

    #[test]
    fn the_findings_include_the_moves_that_cut_into_the_part() {
        let t = table(T2);
        let p = prog(
            "T1 M6
G21 G90
G0 X0 Y0
G1 F100
G41
G1 X10
G1 Y0.5
G1 X0
G40
M30",
        );
        let f = findings(&p, &t);
        assert_eq!(msgs(&f), vec![Msg::CompGouge]);
        assert_eq!(f[0].line, Some(6));
        assert_eq!(f[0].level, Level::Danger);
        assert_eq!(f[0].args, ["G41", "1"]);
        // with no table there is nothing to shift by
        assert!(findings(&p, &ToolTable::default()).is_empty());
    }

    #[test]
    fn a_move_that_switches_the_compensation_on_or_off_shorter_than_the_radius_is_said() {
        let t = table("tool = 1 | diameter=4");
        let p = prog("T1 M6\nG0 X0 Y0\nG1 F100\nG41\nG1 X1\nG1 X20\nG40 G1 X20.5\nM30");
        let f = findings(&p, &t);
        let lead: Vec<&Finding> = f
            .iter()
            .filter(|f| matches!(f.msg, Msg::CompLeadIn | Msg::CompLeadOut))
            .collect();
        assert_eq!(lead.len(), 2, "{f:?}");
        assert_eq!(
            (lead[0].msg, lead[0].line, lead[0].level),
            (Msg::CompLeadIn, Some(4), Level::Warning)
        );
        assert_eq!(lead[0].args, ["G41", "1", "2"]);
        assert_eq!((lead[1].msg, lead[1].line), (Msg::CompLeadOut, Some(6)));
        assert_eq!(lead[1].args, ["G41", "0.5", "2"]);
        assert!(lead[1].text("en").contains("on its way out"));
        // moves as long as the radius, a first move that only plunges and a program with no table are quiet
        let ok = prog("T1 M6\nG0 X0 Y0\nG1 F100\nG41\nG1 Z-1\nG1 X2\nG1 X20\nG40 G1 X22\nM30");
        assert!(findings(&ok, &t).is_empty(), "{:?}", findings(&ok, &t));
        assert!(findings(&p, &ToolTable::default()).is_empty());
        // on the right it is the same, and the name of the code is the one of the side
        let right = prog("T1 M6\nG0 X0 Y0\nG1 F100\nG42\nG1 X1\nG1 X20\nM30");
        let r = findings(&right, &t);
        let first = r
            .iter()
            .find(|f| f.msg == Msg::CompLeadIn)
            .expect("lead-in");
        assert_eq!(first.args[0], "G42");
    }

    #[test]
    fn the_compensated_path_goes_round_the_part_at_the_radius() {
        let t = table(T2);
        let p = prog("T1 M6\nG0 X0 Y0 Z-1\nG1 F100\nG41\nG1 X10\nG1 Y10\nG1 X0\nG1 Y0\nG40\nM30");
        let path = compensated(&p, &t);
        assert_eq!(path.len(), 4);
        assert_eq!(
            (path[0].from, path[0].to),
            ((0.0, 1.0, -1.0), (9.0, 1.0, -1.0))
        );
        assert!(path.iter().all(|s| !s.rapid && !s.arc));
        assert_eq!(
            path.iter().map(|s| s.line).collect::<Vec<_>>(),
            [4, 5, 6, 7]
        );
        // a program with no compensation has no compensated path
        assert!(compensated(&prog("G1 X5 F1"), &t).is_empty());
    }

    #[test]
    fn the_report_line_counts_the_stretches_and_gives_both_lengths() {
        let t = table(T2);
        let p = prog("T1 M6\nG0 X0 Y0\nG1 F100\nG41\nG1 X10\nG1 Y10\nG1 X0\nG1 Y0\nG40\nM30");
        let l = report_lines(&p, &t, "en");
        assert_eq!(l.len(), 1);
        assert!(l[0].contains("1 stretches"), "{}", l[0]);
        assert!(l[0].contains("34 mm") && l[0].contains("40 mm"), "{}", l[0]);
        assert!(report_lines(&p, &ToolTable::default(), "en").is_empty());
        assert!(report_lines(&prog("G1 X5 F1"), &t, "en").is_empty());
    }

    #[test]
    fn an_arc_stays_in_its_chain_and_a_rapid_move_ends_it() {
        let t = table(T2);
        let p = prog("T1 M6\nG1 F5 X0 Y0\nG41\nG1 X5\nG3 X10 Y5 I0 J5\nG1 X20\nG40\nM30");
        let c = chains(&Path::of(&p), &scan(&p, &t).spans[0], 1.0);
        assert_eq!(c.len(), 1, "{c:?}");
        assert_eq!(c[0].len(), 3);
        assert!(c[0][1].arc.is_some());
        let q = prog("T1 M6\nG1 F5 X0 Y0\nG41\nG1 X5\nG1 Y5\nG0 X20\nG1 Y9\nG1 X30\nG40\nM30");
        let c = chains(&Path::of(&q), &scan(&q, &t).spans[0], 1.0);
        assert_eq!(c.len(), 2);
        assert_eq!((c[0].len(), c[1].len()), (2, 2));
    }

    fn near(a: (f64, f64, f64), b: (f64, f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6 && (a.2 - b.2).abs() < 1e-6
    }

    #[test]
    fn an_arc_is_shifted_round_its_own_centre_on_the_side_of_the_compensation() {
        // a quarter circle of radius 10 about (0, 10), counter-clockwise, after a move that runs into it
        let p = prog("T1 M6\nG0 X-5 Y0\nG1 F100\nG41\nG1 X0\nG3 X10 Y10 I0 J10\nG40\nM30");
        let path = compensated(&p, &table(T2));
        let last = path.last().expect("path");
        // on the left is the centre: the radius is 9
        assert!(near(last.to, (9.0, 10.0, 0.0)), "{last:?}");
        assert!(path
            .iter()
            .filter(|s| s.line == 5)
            .all(|s| ((s.to.0.hypot(s.to.1 - 10.0)) - 9.0).abs() < 1e-6));
        let right = prog("T1 M6\nG0 X-5 Y0\nG1 F100\nG42\nG1 X0\nG3 X10 Y10 I0 J10\nG40\nM30");
        let path = compensated(&right, &table(T2));
        let last = path.last().expect("path");
        assert!(near(last.to, (11.0, 10.0, 0.0)), "{last:?}");
    }

    #[test]
    fn a_line_and_an_arc_meet_on_the_inside_and_the_tool_rolls_round_the_outside() {
        // east to (10, 0), then a clockwise quarter circle that turns back up: a sharp left turn and then an arc
        let p = prog("T1 M6\nG0 X0 Y0\nG1 F100\nG41\nG1 X10\nG2 X20 Y10 I10 J0\nG40\nM30");
        let t = table(T2);
        let path = compensated(&p, &t);
        // the move turns left (north) into the arc, which is the side of the tool: the two shifted moves cross
        let corner = path.iter().find(|s| s.line == 4).expect("line");
        let join = corner.to;
        assert!((join.1 - 1.0).abs() < 1e-6, "{join:?}");
        assert!(
            ((join.0 - 20.0).hypot(join.1) - 11.0).abs() < 1e-6,
            "{join:?}"
        );
        assert!(findings(&p, &t).is_empty(), "{:?}", findings(&p, &t));
        // on the right the same corner is outside: the tool rolls round it at its radius
        let right = prog("T1 M6\nG0 X0 Y0\nG1 F100\nG42\nG1 X10\nG2 X20 Y10 I10 J0\nG40\nM30");
        let path = compensated(&right, &t);
        let rolled: Vec<&Segment> = path.iter().filter(|s| s.line == 5).collect();
        assert!(near(rolled[0].from, (10.0, -1.0, 0.0)), "{:?}", rolled[0]);
        assert!(rolled
            .iter()
            .any(|s| ((s.to.0 - 10.0).hypot(s.to.1) - 1.0).abs() < 1e-6));
        assert!(path.windows(2).all(|w| near(w[0].to, w[1].from)));
        assert!(findings(&right, &t).is_empty());
    }

    #[test]
    fn g41_1_takes_its_diameter_from_the_d_word_in_the_units_of_the_program() {
        let p = prog("G0 X0 Y0\nG1 F100\nG41.1 D2\nG1 X10\nG40\nM30");
        let none = ToolTable::default();
        let path = compensated(&p, &none);
        assert!(near(path[0].from, (0.0, 1.0, 0.0)), "{:?}", path[0]);
        assert_eq!(scan(&p, &none).spans[0].code(), "G41.1");
        let inches = prog("G20\nG1 F10\nG42.1 D0.5\nG1 X1\nG40\nM30");
        let s = scan(&inches, &none);
        assert!((s.spans[0].radius(&none).expect("radius") - 6.35).abs() < 1e-9);
        // without a D there is nothing to shift by, and it is said
        let no_d = scan(&prog("G1 F5\nG41.1\nX5\nG40\nM30"), &none);
        assert_eq!(msgs(&no_d.findings), vec![Msg::CompNoWidth]);
    }

    #[test]
    fn the_compensation_works_in_the_zx_plane_and_is_refused_in_the_yz_plane() {
        let t = table(T2);
        // along +Z in G18 the left, seen from +Y, is +X
        let p = prog("T1 M6\nG18\nG0 X0 Y3 Z0\nG1 F100\nG41\nG1 Z10\nG40\nM30");
        let path = compensated(&p, &t);
        assert_eq!(path.len(), 1);
        assert!(near(path[0].from, (1.0, 3.0, 0.0)), "{:?}", path[0]);
        assert!(near(path[0].to, (1.0, 3.0, 10.0)), "{:?}", path[0]);
        let yz = prog("T1 M6\nG19\nG1 F100\nG41\nG1 Y10\nG40\nM30");
        assert_eq!(msgs(&findings(&yz, &t)), vec![Msg::CompPlane]);
        assert!(compensated(&yz, &t).is_empty());
        // a change of plane with it on ends the stretch and is said at its line
        let change = prog("T1 M6\nG1 F100\nG41\nG1 X5\nG18\nG1 Z5\nG40\nM30");
        let s = scan(&change, &t);
        assert_eq!(msgs(&s.findings), vec![Msg::CompPlane]);
        assert_eq!(s.spans[0].off_line, Some(4));
    }
}
