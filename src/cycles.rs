// =============================================================================
// EH3D-PHOENIX-CNC - src/cycles.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The canned cycles of a G-code program (`G73`, `G81` to `G86` and `G89`) worked out into plain moves, and what is wrong with them. A
//! cycle line is replaced by the rapid moves and the cutting moves it stands for (to the hole, down to the R plane, in to the depth, in
//! pecks, a dwell, out again), so the path, the time and the keep-out boxes of a program with drilling cycles are the real ones and not
//! the straight line from hole to hole that a program without cycle codes would draw. The cycles of the retract plane `G98` (back to the
//! level the cycle started from) and `G99` (back to the R plane) are both followed.
//!
//! The cycles work in the plane in force, as the public G-code documentation of LinuxCNC says: the hole is drilled along the axis at
//! right angles to it (Z in `G17`, Y in `G18`, X in `G19`) and the other two axes say where. In what follows Z stands for the axis of the
//! hole and X, Y for the other two. In absolute mode (`G90`) the R plane and the depth are heights; in relative mode (`G91`, with `G98`)
//! R is a distance above the level the cycle started from, the depth a distance below R, X and Y are steps from the last hole, and `L`
//! repeats the hole that many times; the moves written for those holes are places, between a `G90` and a `G91`. A cycle in relative mode
//! with `G99`, one with a missing depth or R plane, one whose plane changes before it ends and a boring cycle outside `G17` is left as it
//! is and said. `G74` (left-hand tapping) is worked out as `G84` is.
//!
//! `G76`, `G87` and `G88` mean different things on different controllers. The meaning followed unless the motion file says another
//! (`cycle_dialect`, see [`CycleDialect`]) is the one of LinuxCNC, from its public G-code documentation: `G76` is the threading cycle
//! (errors for another plane, other axis words, a missing word, a negative P, J, K or H, R below 1 or E past half the drive line;
//! the taper L and E and the compound slide angle Q are not worked out), `G87` and `G88` are accepted there with an undefined
//! behaviour, so they are left as written and said. What is worked out is for the path and the time only: the oriented stop,
//! the synchronisation of the spindle and the hand retraction cannot be written as lines that are safe to send, so a program with one of
//! these codes is not sent to a machine ([`first_spindle_cycle`]). Nothing here moves a machine.

use std::sync::atomic::{AtomicU8, Ordering};

use crate::gcode::{toolpath, words, Segment};
use crate::progcheck::{Finding, Level};
use crate::words::Msg;

/// How far above the last depth of a peck the tool goes back down to by a rapid move before it cuts again (`G83`), and how far it
/// backs off to break the chip (`G73`), in mm.
pub const PECK_CLEARANCE_MM: f64 = 0.5;

/// The most holes one line of a cycle in relative mode makes with its `L` word.
pub const MAX_REPEATS: usize = 200;

/// The most lines a program may grow to while the repeats of a cycle in relative mode are worked out; past it the repeats stop and it is said.
pub const MAX_OUTPUT_LINES: usize = 300_000;

/// The most pecks one hole is cut in; a smaller step is made bigger so a mistaken step cannot write a program that never ends.
pub const MAX_PECKS: usize = 1000;

/// The controller whose meaning of `G76`, `G87` and `G88` is followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CycleDialect {
    /// LinuxCNC (the meaning the owner chose, so the one in force until the motion file says another): `G76` is the threading cycle of a
    /// lathe; `G87` and `G88` are accepted there but their behaviour is documented as undefined, so they are left as written and said.
    #[default]
    LinuxCnc,
    /// No meaning is chosen: the three cycles are left as written and said.
    None,
    /// Fanuc milling: `G76` fine boring, `G87` back boring, `G88` boring with a hand retraction.
    FanucMill,
    /// Fanuc turning: `G76` the two-line threading cycle; `G87` and `G88` use a driven tool and are not worked out.
    FanucLathe,
}

impl CycleDialect {
    pub const ALL: [CycleDialect; 4] = [
        CycleDialect::LinuxCnc,
        CycleDialect::None,
        CycleDialect::FanucMill,
        CycleDialect::FanucLathe,
    ];

    /// The word of the motion file.
    pub fn name(self) -> &'static str {
        match self {
            CycleDialect::None => "none",
            CycleDialect::LinuxCnc => "linuxcnc",
            CycleDialect::FanucMill => "fanuc-mill",
            CycleDialect::FanucLathe => "fanuc-lathe",
        }
    }

    pub fn from_setting(v: &str) -> Option<CycleDialect> {
        let v = v.trim().to_ascii_lowercase();
        CycleDialect::ALL.into_iter().find(|d| d.name() == v)
    }
}

/// The side the boring bar steps away to after its oriented stop (`G76` and `G87` of a Fanuc mill). The control takes it from one of its
/// own parameters, which a program does not say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shift {
    #[default]
    None,
    XPlus,
    XMinus,
    YPlus,
    YMinus,
}

impl Shift {
    pub const ALL: [Shift; 5] = [
        Shift::None,
        Shift::XPlus,
        Shift::XMinus,
        Shift::YPlus,
        Shift::YMinus,
    ];

    /// The word of the motion file.
    pub fn name(self) -> &'static str {
        match self {
            Shift::None => "none",
            Shift::XPlus => "+x",
            Shift::XMinus => "-x",
            Shift::YPlus => "+y",
            Shift::YMinus => "-y",
        }
    }

    pub fn from_setting(v: &str) -> Option<Shift> {
        let v = v.trim().to_ascii_lowercase();
        Shift::ALL.into_iter().find(|s| s.name() == v)
    }

    fn step(self, q: f64) -> Option<(f64, f64)> {
        match self {
            Shift::None => None,
            Shift::XPlus => Some((q, 0.0)),
            Shift::XMinus => Some((-q, 0.0)),
            Shift::YPlus => Some((0.0, q)),
            Shift::YMinus => Some((0.0, -q)),
        }
    }
}

/// What the motion file says about the cycles whose meaning depends on the controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CycleCfg {
    pub dialect: CycleDialect,
    pub shift: Shift,
}

/// The choice the program was started with (dialect in the low half, shift in the high half).
static CONFIGURED: AtomicU8 = AtomicU8::new(0);

/// Sets the choice that [`expand`] follows. The program calls it once it has read the motion file.
pub fn configure(cfg: CycleCfg) {
    let d = CycleDialect::ALL.iter().position(|d| *d == cfg.dialect);
    let s = Shift::ALL.iter().position(|s| *s == cfg.shift);
    let packed = d.unwrap_or(0) as u8 | ((s.unwrap_or(0) as u8) << 4);
    CONFIGURED.store(packed, Ordering::Relaxed);
}

/// The choice in force (LinuxCNC until [`configure`] says otherwise).
pub fn configured() -> CycleCfg {
    let v = CONFIGURED.load(Ordering::Relaxed);
    CycleCfg {
        dialect: CycleDialect::ALL
            .get(usize::from(v & 0x0f))
            .copied()
            .unwrap_or_default(),
        shift: Shift::ALL
            .get(usize::from(v >> 4))
            .copied()
            .unwrap_or_default(),
    }
}

/// The `G76`, `G87` or `G88` of a line, if it has one.
pub fn spindle_cycle(line: &str) -> Option<&'static str> {
    words(line).iter().find_map(|&(c, v)| {
        if c != 'G' {
            return None;
        }
        match (v * 10.0).round() as i32 {
            760 => Some("G76"),
            870 => Some("G87"),
            880 => Some("G88"),
            _ => None,
        }
    })
}

/// The first line (from 0) with a cycle that needs the spindle synchronised, oriented, stopped or reversed in a way this program cannot
/// command safely, so the program that has it is not sent to a machine.
pub fn first_spindle_cycle(lines: &[String]) -> Option<(usize, &'static str)> {
    lines
        .iter()
        .enumerate()
        .find_map(|(n, l)| spindle_cycle(l).map(|g| (n, g)))
}

/// A program with its cycles expanded.
#[derive(Debug, Clone, PartialEq)]
pub struct Expanded {
    /// The lines of the new program.
    pub lines: Vec<String>,
    /// The line of the original program (from 0) that each new line comes from.
    pub origin: Vec<usize>,
    /// What is wrong with the cycles, ordered by line.
    pub findings: Vec<Finding>,
    /// How many holes (executions of a cycle) were expanded.
    pub holes: usize,
}

/// The values a cycle keeps from one line to the next.
#[derive(Debug, Clone, Copy, Default)]
struct Params {
    z: Option<f64>,
    r: Option<f64>,
    q: Option<f64>,
    p: Option<f64>,
    f: Option<f64>,
}

#[derive(Debug, Clone, Copy)]
struct Active {
    code: i32,
    /// The plane it started in (17, 18 or 19).
    plane: i32,
    started: usize,
    initial_z: f64,
    /// The cycle cannot be expanded (and was said once): its lines go on as written.
    left_alone: bool,
}

/// `G81` for 810, `G73` for 730.
fn gname(tenths: i32) -> String {
    format!("G{}", tenths / 10)
}

/// A number as short as it can be written back (up to four decimals).
fn num(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".to_string()
    } else {
        s.to_string()
    }
}

fn is_cycle(tenths: i32) -> bool {
    matches!(tenths, 730 | 740 | 760) || ((810..=890).contains(&tenths) && tenths % 10 == 0)
}

/// Whether this code (in tenths) leaves a canned cycle on for the lines after it, so that a start in the middle of the program cannot be given it
/// back: `G73`, `G74`, `G81` to `G89`, and `G76` where it is the boring cycle of a Fanuc mill (elsewhere it is one block).
pub(crate) fn stays_on(tenths: i32) -> bool {
    matches!(tenths, 730 | 740)
        || (810..=890).contains(&tenths)
        || (tenths == 760 && configured().dialect == CycleDialect::FanucMill)
}

/// Whether the program has any canned cycle code.
pub fn has_cycles(lines: &[String]) -> bool {
    lines.iter().any(|l| {
        words(l)
            .iter()
            .any(|&(c, v)| c == 'G' && is_cycle((v * 10.0).round() as i32))
    })
}

/// The words of a line that the expansion keeps (the other codes, the spindle, the tool...) written as a line of their own, or nothing.
fn kept_words(ws: &[(char, f64)]) -> Option<String> {
    let parts: Vec<String> = ws
        .iter()
        .filter(|&&(c, v)| match c {
            'G' => {
                let t = (v * 10.0).round() as i32;
                !is_cycle(t) && t != 800
            }
            'X' | 'Y' | 'Z' | 'R' | 'Q' | 'P' | 'L' | 'F' | 'I' | 'J' | 'K' => false,
            _ => true,
        })
        .map(|&(c, v)| format!("{c}{}", num(v)))
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

/// The letters of the axes.
const AXIS: [char; 3] = ['X', 'Y', 'Z'];

/// The two axes of a plane and the one a cycle drills along (0 is X, 1 is Y, 2 is Z).
fn plane_axes(plane: i32) -> (usize, usize, usize) {
    match plane {
        18 => (0, 2, 1),
        19 => (1, 2, 0),
        _ => (0, 1, 2),
    }
}

/// What the first line of the two-line `G76` of a Fanuc lathe says for the second.
#[derive(Debug, Clone, Copy)]
struct ThreadSetup {
    finishing: usize,
    min_cut: f64,
    allowance: f64,
}

/// What is in force when a threading line is read.
struct ThreadState {
    pos: [f64; 3],
    absolute: bool,
    plane: i32,
    spindle: i32,
    rpm: f64,
    inches: bool,
}

/// One threading block.
enum Thread {
    /// The first line of the two-line form: it moves nothing.
    Setup(ThreadSetup),
    /// The moves of the passes and where the tool ends (X, Z).
    Passes(Vec<String>, (f64, f64)),
}

fn word(ws: &[(char, f64)], letter: char) -> Option<f64> {
    ws.iter()
        .rev()
        .find(|&&(c, v)| c == letter && v.is_finite())
        .map(|&(_, v)| v)
}

fn whole(v: f64) -> bool {
    (0.0..=1e9).contains(&v) && (v - v.round()).abs() < 1e-9
}

/// One pass: in to the depth, along the thread, out and back to the start.
fn pass(out: &mut Vec<String>, x: f64, from: (f64, f64), z_end: f64, feed: f64) {
    out.push(format!("G0 X{}", num(x)));
    out.push(format!("G1 Z{} F{}", num(z_end), num(feed)));
    out.push(format!("G0 X{}", num(from.0)));
}

/// `G76 P Z I J K R Q H E L` of LinuxCNC. The depth of pass n is J times the n-th root of degree R of n (R 1 gives equal depths and R 2
/// equal areas, as its documentation says), never past K. The compound angle Q does not move the path drawn here.
fn thread_linuxcnc(ws: &[(char, f64)], s: &ThreadState) -> Result<Thread, Msg> {
    // the documented errors: another plane than ZX, other axis words, a word that is missing
    if s.plane != 18 || !s.absolute || !matches!(s.spindle, 3 | 4) || s.rpm <= 0.0 {
        return Err(Msg::CycleWords);
    }
    if word(ws, 'X').is_some() || word(ws, 'Y').is_some() {
        return Err(Msg::CycleWords);
    }
    let (Some(pitch), Some(z_end)) = (word(ws, 'P'), word(ws, 'Z')) else {
        return Err(Msg::CycleWords);
    };
    let (Some(peak), Some(first), Some(full)) = (word(ws, 'I'), word(ws, 'J'), word(ws, 'K'))
    else {
        return Err(Msg::CycleWords);
    };
    if peak == 0.0 {
        return Err(Msg::CycleWords);
    }
    let degression = word(ws, 'R').unwrap_or(1.0);
    let springs = word(ws, 'H').unwrap_or(0.0);
    let taper = word(ws, 'L').unwrap_or(0.0);
    let (x0, z0) = (s.pos[0], s.pos[2]);
    // the documented errors of the values: P, J, K or H negative (and here a zero that cannot cut), R below 1, E past half the drive line
    if pitch <= 0.0 || first <= 0.0 || full <= 0.0 || springs < 0.0 || degression < 1.0 {
        return Err(Msg::CycleThreadValue);
    }
    if !whole(springs) || springs > 100.0 || !whole(taper) || taper > 3.0 {
        return Err(Msg::CycleThreadValue);
    }
    let half_line = (z_end - z0).abs() / 2.0;
    if word(ws, 'E').is_some_and(|e| !(0.0..=half_line).contains(&e)) {
        return Err(Msg::CycleThreadValue);
    }
    // the taper at the entry or the exit (L1, L2, L3) is not worked out
    if taper != 0.0 {
        return Err(Msg::CycleThreadTaper);
    }
    let side = peak.signum();
    let feed = pitch * s.rpm;
    let mut moves = Vec::new();
    let mut depths = Vec::new();
    for n in 1..=MAX_PECKS {
        let d = (first * (n as f64).powf(1.0 / degression)).min(full);
        depths.push(d);
        if d >= full - 1e-9 {
            break;
        }
    }
    if depths.last().is_none_or(|d| *d < full - 1e-9) {
        // the depth never reaches the full depth within the most passes allowed
        return Err(Msg::CycleThreadValue);
    }
    depths.extend(std::iter::repeat_n(full, springs as usize));
    let count = depths.len();
    for (i, d) in depths.into_iter().enumerate() {
        pass(&mut moves, x0 + peak + side * d, (x0, z0), z_end, feed);
        // the cycle ends at the far end of the drive line
        if i + 1 < count {
            moves.push(format!("G0 Z{}", num(z0)));
        }
    }
    Ok(Thread::Passes(moves, (x0, z_end)))
}

/// The two-line `G76` of a Fanuc lathe: `P(mmrraa) Q R`, then `X Z P Q F`. X is a diameter, P (thread height) and Q (cuts) of the
/// second line and Q of the first are whole thousandths of a millimetre of radius. The passes take equal areas (depth of the first cut
/// times the square root of n), none thinner than the least cut, up to the finishing allowance; then the finishing passes at full depth.
fn thread_fanuc(ws: &[(char, f64)], s: &ThreadState, setup: Option<ThreadSetup>) -> Option<Thread> {
    if s.plane != 18 || !s.absolute || s.inches || word(ws, 'U').is_some() {
        return None;
    }
    if word(ws, 'Y').is_some() || word(ws, 'W').is_some() {
        return None;
    }
    let (p, q) = (word(ws, 'P')?, word(ws, 'Q')?);
    if !whole(p) || !whole(q) {
        return None;
    }
    let (x, z) = (word(ws, 'X'), word(ws, 'Z'));
    if x.is_none() && z.is_none() {
        let code = p.round() as u64;
        let (finishing, angle) = ((code / 10_000) as usize, code % 100);
        let allowance = word(ws, 'R')?;
        if !(1..=99).contains(&finishing)
            || !matches!(angle, 80 | 60 | 55 | 30 | 29 | 0)
            || allowance < 0.0
        {
            return None;
        }
        return Some(Thread::Setup(ThreadSetup {
            finishing,
            min_cut: q / 1000.0,
            allowance,
        }));
    }
    let (x_end, z_end, lead) = (x?, z?, word(ws, 'F')?);
    let setup = setup?;
    // a tapered thread is not worked out
    if word(ws, 'R').is_some_and(|r| r != 0.0) {
        return None;
    }
    if !matches!(s.spindle, 3 | 4) || s.rpm <= 0.0 || lead <= 0.0 {
        return None;
    }
    let (height, first) = (p / 1000.0, q / 1000.0);
    let rough = height - setup.allowance;
    if height <= 0.0 || first <= 0.0 || rough <= 0.0 {
        return None;
    }
    let (x0, z0) = (s.pos[0], s.pos[2]);
    // outside when the start is clear of the crest above the end diameter, inside when it is clear below it
    let side = if x0 >= x_end + 2.0 * height {
        1.0
    } else if x0 <= x_end - 2.0 * height {
        -1.0
    } else {
        return None;
    };
    let mut depths: Vec<f64> = Vec::new();
    let mut done = 0.0f64;
    for n in 1..=MAX_PECKS {
        let d = (first * (n as f64).sqrt())
            .max(done + setup.min_cut)
            .min(rough);
        depths.push(d);
        done = d;
        if d >= rough - 1e-9 {
            break;
        }
    }
    if done < rough - 1e-9 {
        return None;
    }
    depths.extend(std::iter::repeat_n(height, setup.finishing));
    let feed = lead * s.rpm;
    let mut moves = Vec::new();
    for d in depths {
        let at = x_end + side * 2.0 * (height - d);
        pass(&mut moves, at, (x0, z0), z_end, feed);
        moves.push(format!("G0 Z{}", num(z0)));
    }
    Some(Thread::Passes(moves, (x0, z0)))
}

/// Reads the program and writes it again with every cycle that can be expanded replaced by its moves.
pub fn expand(lines: &[String]) -> Expanded {
    expand_with(lines, PECK_CLEARANCE_MM)
}

/// `expand` with the clearance of the pecks given (mm, not below 0).
pub fn expand_with(lines: &[String], clearance_mm: f64) -> Expanded {
    expand_as(lines, clearance_mm, configured())
}

/// `expand_with` with the meaning of `G76`, `G87` and `G88` given.
pub fn expand_as(lines: &[String], clearance_mm: f64, cfg: CycleCfg) -> Expanded {
    let clearance = if clearance_mm.is_finite() {
        clearance_mm.max(0.0)
    } else {
        PECK_CLEARANCE_MM
    };
    let mut out = Expanded {
        lines: Vec::with_capacity(lines.len()),
        origin: Vec::with_capacity(lines.len()),
        findings: Vec::new(),
        holes: 0,
    };
    let mut pos = [0.0f64; 3];
    // the axes whose place is not known after a `G53` with no zero of the machine
    let mut unknown = [false; 3];
    let (mut absolute, mut plane, mut back_to_initial) = (true, 17, true);
    let mut spindle = 5;
    let (mut rpm, mut inches) = (0.0f64, false);
    let mut thread_setup: Option<ThreadSetup> = None;
    let mut params = Params::default();
    let mut active: Option<Active> = None;
    for (n, raw) in lines.iter().enumerate() {
        let trimmed = raw.trim_start();
        if trimmed.starts_with('$') || trimmed.starts_with('%') {
            out.lines.push(raw.clone());
            out.origin.push(n);
            continue;
        }
        let ws = words(raw);
        let mut cycle_code = None;
        let mut motion = false;
        let mut cancel = false;
        let mut target = [None; 3];
        let mut repeat_word: Option<f64> = None;
        let (mut r_word, mut q_word, mut p_word) = (None, None, None);
        // a code that takes the axis words of its line for itself (`holds`), and whether those words still say where the tool is
        let (mut holds, mut places) = (false, false);
        let mut in_machine = false;
        for &(c, v) in &ws {
            let t = (v * 10.0).round() as i32;
            match c {
                'G' if is_cycle(t) => cycle_code = Some(t),
                'G' if t == 800 => cancel = true,
                'G' if t == 20 => motion = true,
                'G' if t == 200 => inches = true,
                'G' if t == 210 => inches = false,
                'S' if v.is_finite() => rpm = v,
                // `G0`, `G1`, `G3`, the splines, the thread of `G33` and the probes end a cycle
                'G' if matches!(t, 0 | 10 | 30 | 50 | 51 | 52 | 330) => motion = true,
                'G' if (381..=385).contains(&t) => motion = true,
                'G' if matches!(t, 280 | 300 | 530) || (920..=923).contains(&t) => {
                    (holds, places) = (true, true);
                    in_machine |= t == 530;
                }
                'G' if matches!(t, 40 | 100 | 281 | 301 | 411 | 421 | 431 | 520) => holds = true,
                'G' if t == 900 => absolute = true,
                'G' if t == 910 => absolute = false,
                'G' if t == 980 => back_to_initial = true,
                'G' if t == 990 => back_to_initial = false,
                'G' if matches!(t, 170 | 180 | 190) => plane = t / 10,
                'M' if matches!(v as i32, 3..=5) => spindle = v as i32,
                'X' => target[0] = Some(v),
                'Y' => target[1] = Some(v),
                'Z' => target[2] = Some(v),
                _ => {}
            }
            match c {
                'R' => r_word = Some(v),
                'Q' => q_word = Some(v),
                'P' => p_word = Some(v),
                'F' if v > 0.0 => params.f = Some(v),
                'L' => repeat_word = Some(v),
                _ => {}
            }
        }
        if cancel || motion {
            active = None;
            // the numbers of a cycle last as long as it does: the next one gives its own
            params = Params {
                f: params.f,
                ..Params::default()
            };
        }
        if cancel && cycle_code.is_none() && !motion && target.iter().all(Option::is_none) {
            // the end of the cycle, kept as it is written
            out.lines.push(raw.clone());
            out.origin.push(n);
            continue;
        }
        if let Some(code) = cycle_code {
            if !cancel {
                // after a `G53` with no zero of the machine the height is not known: the cycle goes back to its R plane
                let along = plane_axes(plane).2;
                let level = if unknown[along] {
                    r_word.unwrap_or(pos[along])
                } else {
                    pos[along]
                };
                // a cycle named again in another plane starts its own level
                let same = active.filter(|a| a.plane == plane);
                let initial_z = same.map_or(level, |a| a.initial_z);
                let started = same.map_or(n, |a| a.started);
                active = Some(Active {
                    code,
                    plane,
                    started,
                    initial_z,
                    left_alone: false,
                });
                if let Some(z) = target[plane_axes(plane).2] {
                    params.z = Some(z);
                }
            }
        } else if active.is_some() && !holds {
            if let Some(z) = target[plane_axes(plane).2] {
                params.z = Some(z);
            }
        }
        // `R`, `Q` and `P` are those of a cycle only on its own lines: the radius of an arc or the time of a `G4` is not one of them
        if (cycle_code.is_some() || active.is_some()) && !motion && !holds {
            params.r = r_word.or(params.r);
            params.q = q_word.or(params.q);
            params.p = p_word.or(params.p);
        }
        // the threading cycles are one block, not a cycle that stays on
        if cycle_code == Some(760) && cfg.dialect != CycleDialect::FanucMill && !cancel {
            active = None;
            let state = ThreadState {
                pos,
                absolute,
                plane,
                spindle,
                rpm,
                inches,
            };
            let (done, why) = match cfg.dialect {
                CycleDialect::LinuxCnc => match thread_linuxcnc(&ws, &state) {
                    Ok(t) => (Some(t), Msg::CycleWords),
                    Err(m) => (None, m),
                },
                CycleDialect::FanucLathe => {
                    (thread_fanuc(&ws, &state, thread_setup), Msg::CycleWords)
                }
                _ => (None, Msg::CycleUnsupported),
            };
            let other: Vec<(char, f64)> = ws
                .iter()
                .copied()
                .filter(|&(c, _)| !matches!(c, 'H' | 'E'))
                .collect();
            let kept = kept_words(&other);
            match done {
                Some(Thread::Setup(s)) => {
                    thread_setup = Some(s);
                    if let Some(line) = kept {
                        out.lines.push(line);
                        out.origin.push(n);
                    }
                }
                Some(Thread::Passes(moves, end)) => {
                    for text in kept.into_iter().chain(moves) {
                        out.lines.push(text);
                        out.origin.push(n);
                    }
                    out.holes += 1;
                    pos = [end.0, pos[1], end.1];
                }
                None => {
                    out.findings.push(Finding {
                        line: Some(n),
                        level: Level::Warning,
                        msg: why,
                        args: vec![gname(760)],
                    });
                    out.lines.push(raw.clone());
                    out.origin.push(n);
                    if let Some(next) = move_to(pos, target, absolute) {
                        pos = next;
                    }
                }
            }
            continue;
        }
        // the cycle runs on the line that names it and on each later line that has an axis word of its own
        let runs = active.is_some()
            && !motion
            && !cancel
            && !holds
            && (cycle_code.is_some() || target.iter().any(Option::is_some));
        if !runs {
            out.lines.push(raw.clone());
            out.origin.push(n);
            if !holds || places {
                let mut target = target;
                if in_machine && absolute {
                    // the line is in the coordinates of the machine: the cycles after it count from those of the program
                    let zero = crate::gcode::machine_zero();
                    let unit = if inches { 25.4 } else { 1.0 };
                    for (i, t) in target.iter_mut().enumerate() {
                        unknown[i] |= zero.is_none() && t.is_some();
                        *t = t.zip(zero).map(|(v, zero)| v + zero[i] / unit);
                    }
                }
                for (i, t) in target.iter().enumerate() {
                    if absolute && t.is_some() {
                        unknown[i] = false;
                    }
                }
                if let Some(next) = move_to(pos, target, absolute) {
                    pos = next;
                }
            }
            continue;
        }
        let Some(mut a) = active else { continue };
        let code = a.code;
        let mut say_it = |msg: Msg, level: Level| {
            out.findings.push(Finding {
                line: Some(n),
                level,
                msg,
                args: vec![gname(code)],
            });
        };
        let (u, v, w) = plane_axes(plane);
        // the R plane and the depth as heights: in relative mode R is above the level the cycle started from and the depth below R
        let levels = match (params.z, params.r) {
            (Some(zv), Some(rv)) if absolute => Some((zv, rv)),
            (Some(zv), Some(rv)) => {
                let r_abs = a.initial_z + rv;
                Some((r_abs + zv, r_abs))
            }
            _ => None,
        };
        // the boring cycles whose meaning is the one of a Fanuc mill
        let boring = matches!(code, 760 | 870 | 880);
        let refused = if a.left_alone {
            Some(None)
        } else if boring && cfg.dialect == CycleDialect::None {
            Some(Some(Msg::CycleUnsupported))
        } else if boring && cfg.dialect == CycleDialect::LinuxCnc {
            // accepted by LinuxCNC, whose documentation leaves the behaviour undefined
            Some(Some(Msg::CycleUndefined))
        } else if boring && cfg.dialect != CycleDialect::FanucMill {
            Some(Some(Msg::CycleDialect))
        } else if plane != a.plane || (boring && plane != 17) {
            Some(Some(Msg::CycleUnsupported))
        } else if (boring && !absolute) || (!absolute && !back_to_initial) {
            Some(Some(Msg::CycleRelative))
        } else if params.z.is_none() {
            Some(Some(Msg::CycleNoZ))
        } else if params.r.is_none() {
            Some(Some(Msg::CycleNoR))
        } else if (boring
            && (!matches!(spindle, 3 | 4)
                || (code != 880
                    && (cfg.shift == Shift::None || params.q.is_none_or(|q| q <= 0.0)))))
            || (code == 870
                && (!back_to_initial || levels.is_some_and(|(z, r)| r >= z || a.initial_z <= z)))
        {
            Some(Some(Msg::CycleWords))
        } else if code != 870 && levels.is_some_and(|(z, r)| r <= z) {
            Some(Some(Msg::CycleRBelowZ))
        } else {
            None
        };
        if let Some(why) = refused {
            if let Some(msg) = why {
                say_it(msg, Level::Warning);
                a.left_alone = true;
                active = Some(a);
            }
            out.lines.push(raw.clone());
            out.origin.push(n);
            if let Some(next) = move_to(pos, target, absolute) {
                pos = next;
            }
            continue;
        }
        let Some((z, r)) = levels else {
            continue;
        };
        let mut q = params.q.unwrap_or(0.0);
        if matches!(code, 730 | 830) && q <= 0.0 {
            say_it(Msg::CycleNoQ, Level::Warning);
            // with no step the hole is cut in one go
            q = r - z;
        }
        if let Some(line) = kept_words(&ws) {
            out.lines.push(line);
            out.origin.push(n);
        }
        let feed = params
            .f
            .map(|f| format!(" F{}", num(f)))
            .unwrap_or_default();
        // in relative mode X and Y are steps from the last hole and L repeats the hole; in absolute mode L means nothing here
        let repeats = if absolute {
            1
        } else {
            match repeat_word {
                Some(l) if l.is_finite() && l >= 1.0 => (l.round() as usize).min(MAX_REPEATS),
                _ => 1,
            }
        };
        let (step_x, step_y) = if absolute {
            (0.0, 0.0)
        } else {
            (target[u].unwrap_or(0.0), target[v].unwrap_or(0.0))
        };
        let (mut x, mut y) = if absolute {
            (target[u].unwrap_or(pos[u]), target[v].unwrap_or(pos[v]))
        } else {
            (pos[u], pos[v])
        };
        // the axes of the lines written below: the two of the plane and the one of the hole
        let (hx, hy, hz) = (AXIS[u], AXIS[v], AXIS[w]);
        // the step away from the wall, and the dwell (P is in milliseconds on a Fanuc)
        let (dx, dy) = cfg.shift.step(q).unwrap_or((0.0, 0.0));
        let dwell = params.p.unwrap_or(0.0) / 1000.0;
        let retract = if back_to_initial && a.initial_z > r {
            a.initial_z
        } else {
            r
        };
        // the clearance is given in mm, a program in inches counts it in inches
        let clearance = if inches { clearance / 25.4 } else { clearance };
        // the moves below are written as places, so a program in relative mode is put in absolute mode for them and back
        if !absolute {
            out.lines.push("G90".to_string());
            out.origin.push(n);
        }
        for rep in 0..repeats {
            if rep > 0 && out.lines.len() > MAX_OUTPUT_LINES {
                out.findings.push(Finding {
                    line: Some(n),
                    level: Level::Warning,
                    msg: Msg::CycleUnsupported,
                    args: vec![gname(code)],
                });
                break;
            }
            if !absolute {
                x += step_x;
                y += step_y;
            }
            let mut emit = |text: String| {
                out.lines.push(text);
                out.origin.push(n);
            };
            if code == 870 {
                // back boring: down beside the hole, up to the depth cutting, out beside the hole again
                let top = a.initial_z;
                let aside = format!("G0 X{} Y{}", num(x + dx), num(y + dy));
                let centre = format!("G0 X{} Y{}", num(x), num(y));
                if pos[2] < top {
                    emit(format!("G0 Z{}", num(top)));
                }
                emit("M5".to_string());
                emit(aside.clone());
                emit(format!("G0 Z{}", num(r)));
                emit(centre.clone());
                emit(format!("M{spindle}"));
                emit(format!("G1 Z{}{feed}", num(z)));
                emit(format!("G4 P{}", num(dwell)));
                emit("M5".to_string());
                emit(aside);
                emit(format!("G0 Z{}", num(top)));
                emit(centre);
                emit(format!("M{spindle}"));
                out.holes += 1;
                pos = [x, y, top];
                continue;
            }
            if pos[w] < r {
                emit(format!("G0 {hz}{}", num(r)));
            }
            emit(format!("G0 {hx}{} {hy}{}", num(x), num(y)));
            if pos[w] > r {
                emit(format!("G0 {hz}{}", num(r)));
            }
            match code {
                760 | 880 => {
                    emit(format!("G1 {hz}{}{feed}", num(z)));
                    emit(format!("G4 P{}", num(dwell)));
                    emit("M5".to_string());
                    if code == 760 {
                        emit(format!("G0 X{} Y{}", num(x + dx), num(y + dy)));
                    } else {
                        // the operator takes the tool out by hand
                        emit("M0".to_string());
                    }
                    emit(format!("G0 {hz}{}", num(retract)));
                    if code == 760 {
                        emit(format!("G0 X{} Y{}", num(x), num(y)));
                    }
                    emit(format!("M{spindle}"));
                }
                740 | 810 | 840 | 860 => {
                    emit(format!("G1 {hz}{}{feed}", num(z)));
                    if code == 860 && matches!(spindle, 3 | 4) {
                        emit("M5".to_string());
                        emit(format!("G0 {hz}{}", num(retract)));
                        emit(format!("M{spindle}"));
                    } else if code == 840 || code == 740 {
                        emit(format!("G1 {hz}{}{feed}", num(r)));
                        if retract > r {
                            emit(format!("G0 {hz}{}", num(retract)));
                        }
                    } else {
                        emit(format!("G0 {hz}{}", num(retract)));
                    }
                }
                820 => {
                    emit(format!("G1 {hz}{}{feed}", num(z)));
                    emit(format!("G4 P{}", num(params.p.unwrap_or(0.0))));
                    emit(format!("G0 {hz}{}", num(retract)));
                }
                850 | 890 => {
                    emit(format!("G1 {hz}{}{feed}", num(z)));
                    if code == 890 {
                        emit(format!("G4 P{}", num(params.p.unwrap_or(0.0))));
                    }
                    emit(format!("G1 {hz}{}{feed}", num(r)));
                    if retract > r {
                        emit(format!("G0 {hz}{}", num(retract)));
                    }
                }
                _ => {
                    // G73 and G83: the hole is cut in pecks of q
                    let depth = r - z;
                    let step = q.max(depth / MAX_PECKS as f64);
                    let mut at = r;
                    let mut first = true;
                    while at > z + 1e-9 {
                        let next = (at - step).max(z);
                        emit(format!(
                            "G1 {hz}{}{}",
                            num(next),
                            if first { feed.clone() } else { String::new() }
                        ));
                        first = false;
                        if next <= z + 1e-9 {
                            break;
                        }
                        if code == 830 {
                            emit(format!("G0 {hz}{}", num(r)));
                            emit(format!("G0 {hz}{}", num((next + clearance).min(r))));
                        } else {
                            emit(format!("G0 {hz}{}", num((next + clearance).min(r))));
                        }
                        at = next;
                    }
                    emit(format!("G0 {hz}{}", num(retract)));
                }
            }
            out.holes += 1;
            pos[u] = x;
            pos[v] = y;
            pos[w] = retract;
        }
        if !absolute {
            out.lines.push("G91".to_string());
            out.origin.push(n);
        }
    }
    if let Some(a) = active {
        out.findings.push(Finding {
            line: Some(a.started),
            level: Level::Warning,
            msg: Msg::CycleOpen,
            args: vec![gname(a.code)],
        });
    }
    out.findings.sort_by_key(|f| f.line.unwrap_or(usize::MAX));
    out
}

/// Where a line with these axis words leaves the tool (nothing when it has none).
fn move_to(pos: [f64; 3], target: [Option<f64>; 3], absolute: bool) -> Option<[f64; 3]> {
    if target.iter().all(Option::is_none) {
        return None;
    }
    let pick = |t: Option<f64>, now: f64| match (t, absolute) {
        (Some(v), true) => v,
        (Some(v), false) => now + v,
        (None, _) => now,
    };
    Some([
        pick(target[0], pos[0]),
        pick(target[1], pos[1]),
        pick(target[2], pos[2]),
    ])
}

/// The straight moves of the program with its cycles expanded, each one carrying the line of the original program it comes from. A
/// program with no cycle gives the same moves as `toolpath`.
pub fn toolpath_expanded(lines: &[String]) -> Vec<Segment> {
    if !has_cycles(lines) {
        return toolpath(lines);
    }
    let e = expand(lines);
    let mut path = toolpath(&e.lines);
    for s in &mut path {
        s.line = e.origin.get(s.line).copied().unwrap_or(s.line);
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prog(text: &str) -> Vec<String> {
        text.lines().map(str::to_string).collect()
    }

    fn exp(text: &str) -> Expanded {
        expand(&prog(text))
    }

    fn msgs(e: &Expanded) -> Vec<Msg> {
        e.findings.iter().map(|f| f.msg).collect()
    }

    fn run(text: &str, dialect: CycleDialect, shift: Shift) -> Expanded {
        expand_as(&prog(text), PECK_CLEARANCE_MM, CycleCfg { dialect, shift })
    }

    #[test]
    fn without_a_dialect_the_three_cycles_are_left_as_written_and_said() {
        for code in ["G76", "G87", "G88"] {
            let line = format!("{code} X1 Y1 Z-1 R2 Q1 P1 F10");
            let e = run(
                &format!("M3 S100\n{line}\nG80"),
                CycleDialect::None,
                Shift::XPlus,
            );
            assert_eq!(e.holes, 0, "{code}");
            assert_eq!(e.lines[1], line);
            assert_eq!(msgs(&e), vec![Msg::CycleUnsupported], "{code}");
        }
    }

    #[test]
    fn fine_boring_of_a_fanuc_mill_stops_the_spindle_and_steps_aside_before_it_comes_out() {
        let text = "M3 S800\nG0 Z10\nG98 G76 X5 Y5 Z-4 R2 Q0.5 P500 F60\nG80";
        let e = run(text, CycleDialect::FanucMill, Shift::XMinus);
        assert_eq!(e.findings, []);
        assert_eq!(e.holes, 1);
        assert_eq!(
            e.lines[2..e.lines.len() - 1],
            [
                "G98",
                "G0 X5 Y5",
                "G0 Z2",
                "G1 Z-4 F60",
                "G4 P0.5",
                "M5",
                "G0 X4.5 Y5",
                "G0 Z10",
                "G0 X5 Y5",
                "M3",
            ]
        );
        // with no side chosen, no Q or the spindle off it is left as written
        for (text, shift) in [
            (text.to_string(), Shift::None),
            (text.replace(" Q0.5", ""), Shift::XPlus),
            (text.replace("M3 ", ""), Shift::XPlus),
        ] {
            let e = run(&text, CycleDialect::FanucMill, shift);
            assert_eq!((e.holes, msgs(&e)), (0, vec![Msg::CycleWords]), "{text}");
        }
    }

    #[test]
    fn back_boring_of_a_fanuc_mill_cuts_upwards_and_needs_the_initial_level() {
        let text = "M3 S800\nG0 Z20\nG98 G87 X5 Y0 Z-6 R-12 Q1 F60\nG80";
        let e = run(text, CycleDialect::FanucMill, Shift::YPlus);
        assert_eq!(e.findings, []);
        let has = |a: &str, b: &str| e.lines.windows(2).any(|w| w[0] == a && w[1] == b);
        assert!(
            has("G0 X5 Y1", "G0 Z-12") && has("M3", "G1 Z-6 F60"),
            "{:?}",
            e.lines
        );
        assert!(has("G0 X5 Y1", "G0 Z20"), "{:?}", e.lines);
        let r = run(
            &text.replace("G98", "G99"),
            CycleDialect::FanucMill,
            Shift::YPlus,
        );
        assert_eq!(msgs(&r), vec![Msg::CycleWords]);
    }

    #[test]
    fn boring_with_a_hand_retraction_stops_the_program_at_the_bottom() {
        let text = "M3 S800\nG0 Z10\nG99 G88 X1 Y1 Z-3 R2 P1000 F60\nG80";
        let e = run(text, CycleDialect::FanucMill, Shift::None);
        assert_eq!(e.findings, []);
        let stop = e.lines.iter().position(|l| l == "M0").unwrap();
        assert_eq!(e.lines[stop - 3..stop], ["G1 Z-3 F60", "G4 P1", "M5"]);
        for (dialect, said) in [
            (CycleDialect::LinuxCnc, Msg::CycleUndefined),
            (CycleDialect::FanucLathe, Msg::CycleDialect),
        ] {
            let e = run(text, dialect, Shift::None);
            assert_eq!((e.holes, msgs(&e)), (0, vec![said]));
        }
    }

    #[test]
    fn linuxcnc_is_the_dialect_in_force_and_its_g87_and_g88_are_left_as_written_and_said_once() {
        assert_eq!(CycleDialect::default(), CycleDialect::LinuxCnc);
        assert_eq!(CycleCfg::default().dialect, CycleDialect::LinuxCnc);
        assert_eq!(CycleDialect::ALL[0], CycleDialect::LinuxCnc);
        for code in ["G87", "G88"] {
            let line = format!("{code} X1 Y1 Z-1 R2 F10");
            let text = format!("M3 S100\n{line}\nX2\nG80");
            let e = run(&text, CycleDialect::LinuxCnc, Shift::XPlus);
            assert_eq!(e.holes, 0, "{code}");
            assert_eq!(e.lines[1], line);
            assert_eq!(e.lines[2], "X2");
            assert_eq!(msgs(&e), vec![Msg::CycleUndefined], "{code}");
            assert_eq!(e.findings[0].args, [code]);
        }
    }

    #[test]
    fn the_linuxcnc_threading_cycle_says_each_documented_error() {
        let base = "G18\nM3 S100\nG0 X10 Z2\n";
        let ok = "G76 P1.5 Z-10 I-1 J0.5 K1 R1 H1";
        assert_eq!(
            run(&format!("{base}{ok}"), CycleDialect::LinuxCnc, Shift::None).findings,
            []
        );
        let cases = [
            // another axis word, a missing word, a value the documentation does not allow
            (ok.replace("Z-10", "X3 Z-10"), Msg::CycleWords),
            (ok.replace(" K1", ""), Msg::CycleWords),
            (ok.replace("P1.5", "P-1.5"), Msg::CycleThreadValue),
            (ok.replace("J0.5", "J-0.5"), Msg::CycleThreadValue),
            (ok.replace("K1", "K-1"), Msg::CycleThreadValue),
            (ok.replace("H1", "H-1"), Msg::CycleThreadValue),
            (ok.replace("R1", "R0.5"), Msg::CycleThreadValue),
            (ok.replace("H1", "L4"), Msg::CycleThreadValue),
            // the drive line is 12 long, so E may be 6 at the most
            (format!("{ok} L1 E6.5"), Msg::CycleThreadValue),
            // taper at the entry, the exit or both is not worked out
            (format!("{ok} L1 E2"), Msg::CycleThreadTaper),
            (format!("{ok} L3 E6"), Msg::CycleThreadTaper),
        ];
        for (line, want) in cases {
            let e = run(
                &format!("{base}{line}"),
                CycleDialect::LinuxCnc,
                Shift::None,
            );
            assert_eq!((e.holes, msgs(&e)), (0, vec![want]), "{line}");
            assert_eq!(e.lines.last().map(String::as_str), Some(line.as_str()));
        }
        // no taper asked for: E alone is within the drive line and does not change the passes
        let e = run(
            &format!("{base}{ok} E2"),
            CycleDialect::LinuxCnc,
            Shift::None,
        );
        assert_eq!(e.holes, 1);
        assert_eq!(e.findings, []);
    }

    #[test]
    fn the_depth_of_each_pass_of_the_threading_cycle_follows_its_degression() {
        // J0.4 K1 with R2 (equal area): depths 0.4 * sqrt(n) = 0.4, 0.5657, 0.6928, 0.8, 0.8944, 0.9798, then the full 1
        let text = "G18\nM3 S100\nG0 X10 Z2\nG76 P1 Z-5 I-1 J0.4 K1 R2 H0";
        let e = run(text, CycleDialect::LinuxCnc, Shift::None);
        assert_eq!(e.findings, []);
        let at: Vec<&String> = e
            .lines
            .iter()
            .filter(|l| l.starts_with("G0 X") && !l.starts_with("G0 X10"))
            .collect();
        assert_eq!(
            at,
            [
                "G0 X8.6",
                "G0 X8.4343",
                "G0 X8.3072",
                "G0 X8.2",
                "G0 X8.1056",
                "G0 X8.0202",
                "G0 X8"
            ]
        );
        // an internal thread (I above 0) cuts away from the axis, and the cycle ends at the end of the drive line
        let i = run(
            "G18\nM3 S100\nG0 X10 Z2\nG76 P1 Z-5 I1 J0.5 K1 R1 H0",
            CycleDialect::LinuxCnc,
            Shift::None,
        );
        let at: Vec<&String> = i
            .lines
            .iter()
            .filter(|l| l.starts_with("G0 X") && !l.starts_with("G0 X10"))
            .collect();
        assert_eq!(at, ["G0 X11.5", "G0 X12"]);
        assert_eq!(
            i.lines
                .iter()
                .filter(|l| l.starts_with("G1 Z-5 F100"))
                .count(),
            2
        );
    }

    #[test]
    fn the_linuxcnc_threading_cycle_cuts_pass_after_pass_to_the_full_depth() {
        let text = "G18\nM3 S100\nG0 X10 Z2\nG76 P1.5 Z-10 I-1 J0.5 K1 R1 H1";
        let e = run(text, CycleDialect::LinuxCnc, Shift::None);
        assert_eq!(e.findings, []);
        let cuts: Vec<&String> = e.lines.iter().filter(|l| l.starts_with("G0 X8")).collect();
        assert_eq!(cuts, ["G0 X8.5", "G0 X8", "G0 X8"]);
        assert!(e.lines.contains(&"G1 Z-10 F150".to_string()));
        assert_eq!(e.lines.last().map(String::as_str), Some("G0 X10"));
        for bad in [
            text.replace("G18", "G17"),
            text.replace("M3 S100", "M5"),
            text.replace(" J0.5", ""),
        ] {
            let e = run(&bad, CycleDialect::LinuxCnc, Shift::None);
            assert_eq!((e.holes, msgs(&e)), (0, vec![Msg::CycleWords]), "{bad}");
        }
    }

    #[test]
    fn the_two_line_threading_cycle_of_a_fanuc_lathe_takes_equal_areas_then_finishes() {
        let text =
            "G21 G18\nM3 S200\nG0 X14 Z5\nG76 P020060 Q100 R0.1\nG76 X8 Z-10 P1000 Q500 F1.5";
        let e = run(text, CycleDialect::FanucLathe, Shift::None);
        assert_eq!(e.findings, []);
        assert_eq!(e.holes, 1);
        let at: Vec<&String> = e
            .lines
            .iter()
            .filter(|l| l.starts_with("G0 X") && !l.starts_with("G0 X14"))
            .collect();
        // depths 0.5, 0.707, 0.866, 0.9 and then two finishing passes at 1
        assert_eq!(
            at,
            [
                "G0 X9",
                "G0 X8.5858",
                "G0 X8.2679",
                "G0 X8.2",
                "G0 X8",
                "G0 X8"
            ]
        );
        // the second line without the first one, or a taper, is left as written
        for bad in [
            text.replace("G76 P020060 Q100 R0.1\n", ""),
            text.replace("F1.5", "R0.5 F1.5"),
        ] {
            let e = run(&bad, CycleDialect::FanucLathe, Shift::None);
            assert_eq!((e.holes, msgs(&e)), (0, vec![Msg::CycleWords]), "{bad}");
        }
    }

    #[test]
    fn the_cycles_that_cannot_be_commanded_safely_are_found_in_any_dialect() {
        assert_eq!(
            first_spindle_cycle(&prog("G0 X1\n(G76)\nN5 g87 X1\nG88")),
            Some((2, "G87"))
        );
        assert_eq!(first_spindle_cycle(&prog("G81 Z-1 R1\nG76.1\n; G88")), None);
        for d in CycleDialect::ALL {
            assert_eq!(CycleDialect::from_setting(d.name()), Some(d));
        }
        for s in Shift::ALL {
            assert_eq!(Shift::from_setting(s.name()), Some(s));
        }
    }

    #[test]
    fn a_simple_drilling_cycle_goes_down_to_the_depth_and_back_to_the_r_plane() {
        let e = exp("G90 G99\nG0 Z5\nG81 X10 Y20 Z-3 R2 F100\nG80\nM30");
        assert_eq!(e.holes, 1);
        assert_eq!(
            e.lines,
            [
                "G90 G99",
                "G0 Z5",
                "G0 X10 Y20",
                "G0 Z2",
                "G1 Z-3 F100",
                "G0 Z2",
                "G80",
                "M30"
            ]
        );
        assert!(e.findings.is_empty());
    }

    #[test]
    fn g98_returns_to_the_level_the_cycle_started_from_and_g99_to_the_r_plane() {
        let a = exp("G98\nG0 Z10\nG81 X1 Y1 Z-2 R3 F50\nX2 Y2\nG80");
        assert_eq!(a.holes, 2);
        // back to 10 after each hole (the level of the start), not to 3
        let ups: Vec<&String> = a.lines.iter().filter(|l| l.as_str() == "G0 Z10").collect();
        assert_eq!(ups.len(), 3, "{:?}", a.lines);
        let b = exp("G99\nG0 Z10\nG81 X1 Y1 Z-2 R3 F50\nX2 Y2\nG80");
        assert!(
            !b.lines.iter().skip(2).any(|l| l == "G0 Z10"),
            "{:?}",
            b.lines
        );
        assert_eq!(b.lines.iter().filter(|l| l.as_str() == "G0 Z3").count(), 3);
    }

    #[test]
    fn the_second_hole_takes_the_values_of_the_first() {
        let e = exp("G0 Z5\nG81 X0 Y0 Z-4 R1 F80\nX5\nX10 Y5\nG80");
        assert_eq!(e.holes, 3);
        let at: Vec<&String> = e.lines.iter().filter(|l| l.starts_with("G0 X")).collect();
        assert_eq!(at, ["G0 X0 Y0", "G0 X5 Y0", "G0 X10 Y5"]);
        assert_eq!(
            e.lines.iter().filter(|l| l.starts_with("G1 Z-4")).count(),
            3
        );
    }

    #[test]
    fn a_dwell_goes_in_after_the_depth_of_g82_and_g89() {
        let e = exp("G0 Z5\nG82 X1 Y1 Z-1 R2 P0.5 F60\nG89 X2 Y1 Z-1 R2 P1 F60\nG80");
        assert_eq!(e.holes, 2);
        assert!(e.lines.contains(&"G4 P0.5".to_string()));
        assert!(e.lines.contains(&"G4 P1".to_string()));
        // G89 feeds out: a cutting move back to R, and no rapid retract before it
        let g89: Vec<&String> = e.lines.iter().skip_while(|l| *l != "G4 P0.5").collect();
        assert!(g89.iter().any(|l| l.starts_with("G1 Z2")), "{g89:?}");
    }

    #[test]
    fn a_peck_cycle_cuts_in_steps_and_g73_backs_off_only_a_little() {
        let e = exp("G0 Z5\nG83 X0 Y0 Z-5 R0 Q2 F90\nG80");
        let cuts: Vec<&String> = e.lines.iter().filter(|l| l.starts_with("G1")).collect();
        assert_eq!(cuts, ["G1 Z-2 F90", "G1 Z-4", "G1 Z-5"]);
        // full retract to R and back down to just above the last depth
        assert!(e.lines.contains(&"G0 Z-1.5".to_string()), "{:?}", e.lines);
        assert!(e.lines.contains(&"G0 Z-3.5".to_string()));
        let c = exp("G0 Z5\nG73 X0 Y0 Z-5 R0 Q2 F90\nG80");
        assert!(c.lines.contains(&"G0 Z-1.5".to_string()), "{:?}", c.lines);
        // the chip break goes up by the clearance only, never above R
        assert_eq!(c.lines.iter().filter(|l| l.as_str() == "G0 Z0").count(), 1);
        let tiny = expand_with(&prog("G0 Z5\nG73 X0 Y0 Z-1 R0 Q0.4 F9\nG80"), 9.0);
        assert!(
            tiny.lines.iter().all(|l| l != "G0 Z8.6"),
            "{:?}",
            tiny.lines
        );
    }

    #[test]
    fn a_step_of_zero_or_a_tiny_one_cannot_make_a_program_that_never_ends() {
        let none = exp("G0 Z5\nG83 X0 Y0 Z-5 R0 F90\nG80");
        assert_eq!(msgs(&none), vec![Msg::CycleNoQ]);
        assert_eq!(none.lines.iter().filter(|l| l.starts_with("G1")).count(), 1);
        let tiny = exp("G0 Z5\nG83 X0 Y0 Z-5000 R0 Q0.000001 F90\nG80");
        assert!(
            tiny.lines.len() < 4 * MAX_PECKS + 20,
            "{}",
            tiny.lines.len()
        );
    }

    #[test]
    fn the_cycles_of_boring_and_tapping_go_in_and_out_at_the_feed() {
        let e = exp("M3 S900\nG0 Z5\nG85 X0 Y0 Z-2 R1 F40\nG80");
        assert!(e.lines.iter().filter(|l| l.starts_with("G1")).count() == 2);
        let s = exp("M3 S900\nG0 Z5\nG86 X0 Y0 Z-2 R1 F40\nG80");
        let at = s.lines.iter().position(|l| l == "M5").unwrap();
        assert_eq!(s.lines[at + 2], "M3");
        // with the spindle off G86 has no spindle to stop
        assert!(!exp("G0 Z5\nG86 X0 Y0 Z-2 R1 F40\nG80")
            .lines
            .contains(&"M5".to_string()));
        let t = exp("G0 Z5\nG84 X0 Y0 Z-2 R1 F40\nG80");
        assert_eq!(t.lines.iter().filter(|l| l.starts_with("G1 Z")).count(), 2);
    }

    #[test]
    fn what_the_cycle_line_also_says_is_kept() {
        let e = exp("G0 Z5\nG81 X1 Y1 Z-1 R1 F10 M8 S500\nG80");
        assert!(e.lines.contains(&"M8 S500".to_string()), "{:?}", e.lines);
        assert_eq!(e.origin[0], 0);
        // every new line knows its line of the program
        assert!(e.origin.iter().all(|&o| o < 3));
        assert_eq!(e.origin.len(), e.lines.len());
    }

    #[test]
    fn a_cycle_with_a_missing_value_or_a_wrong_one_is_left_as_written_and_said() {
        let no_z = exp("G81 X1 Y1 R2 F10\nG80");
        assert_eq!(msgs(&no_z), vec![Msg::CycleNoZ]);
        assert_eq!(no_z.lines, ["G81 X1 Y1 R2 F10", "G80"]);
        assert_eq!(msgs(&exp("G81 X1 Y1 Z-1 F10\nG80")), vec![Msg::CycleNoR]);
        // R at or below the depth
        assert_eq!(
            msgs(&exp("G81 X1 Y1 Z-1 R-2 F10\nG80")),
            vec![Msg::CycleRBelowZ]
        );
        assert_eq!(
            msgs(&exp("G81 X1 Y1 Z-1 R-1 F10\nG80")),
            vec![Msg::CycleRBelowZ]
        );
        // said once for a cycle, not for every hole
        let many = exp("G81 X1 Y1 R2 F10\nX2\nX3\nG80");
        assert_eq!(many.findings.len(), 1);
        assert_eq!(many.holes, 0);
    }

    #[test]
    fn relative_mode_other_planes_and_the_cycles_that_are_not_expanded_are_said() {
        let rel = exp("G91 G99\nG81 X1 Y1 Z-1 R1 F10\nG80");
        assert_eq!(msgs(&rel), vec![Msg::CycleRelative]);
        // a plane that changes before the cycle ends leaves it as it is
        let changed = exp("G81 X1 Y1 Z-1 R2 F10\nG18\nY3\nG80");
        assert_eq!(msgs(&changed), vec![Msg::CycleUnsupported]);
        let g87 = exp("G87 X1 Y1 Z-1 R2 F10\nG80");
        assert_eq!(msgs(&g87), vec![Msg::CycleUndefined]);
        assert_eq!(g87.holes, 0);
    }

    #[test]
    fn a_cycle_drills_along_the_axis_at_right_angles_to_its_plane() {
        // G18: the plane is ZX and the hole goes along Y
        let e = exp("G18\nG0 X0 Y10 Z0\nG98 G81 X5 Z7 Y-4 R2 F50\nX9\nG80");
        assert!(e.findings.is_empty(), "{:?}", e.findings);
        assert_eq!(e.holes, 2);
        for line in ["G0 X5 Z7", "G0 Y2", "G1 Y-4 F50", "G0 Y10", "G0 X9 Z7"] {
            assert!(e.lines.contains(&line.to_string()), "{line}: {:?}", e.lines);
        }
        // G19: the plane is YZ and the hole goes along X
        let e = exp("G19\nG0 X8 Y0 Z0\nG99 G83 Y3 Z4 X-2 R1 Q2 F20\nG80");
        assert!(e.findings.is_empty(), "{:?}", e.findings);
        for line in ["G0 Y3 Z4", "G0 X1", "G1 X-1 F20", "G1 X-2"] {
            assert!(e.lines.contains(&line.to_string()), "{line}: {:?}", e.lines);
        }
        // relative: the steps are those of the two axes of the plane
        let e = exp("G18\nG0 X0 Y5 Z0\nG91 G98\nG81 X2 Z1 Y-3 R-1 L2 F10\nG80");
        assert!(e.lines.contains(&"G0 X4 Z2".to_string()), "{:?}", e.lines);
        assert!(e.lines.contains(&"G1 Y1 F10".to_string()), "{:?}", e.lines);
    }

    #[test]
    fn a_cycle_in_relative_mode_takes_r_above_the_start_and_the_depth_below_r() {
        let e = exp("G90\nG0 Z10\nG91 G98\nG81 X5 Y0 Z-4 R-5 F50\nG80");
        assert!(e.findings.is_empty(), "{:?}", e.findings);
        assert_eq!(e.holes, 1);
        // R is 5 below the level of the start (5), the depth 4 below R (1), the hole is 5 from where the tool was
        assert!(e.lines.contains(&"G0 X5 Y0".to_string()), "{:?}", e.lines);
        assert!(e.lines.contains(&"G0 Z5".to_string()));
        assert!(e.lines.contains(&"G1 Z1 F50".to_string()));
        // G98: back to the level of the start
        assert_eq!(e.lines.iter().filter(|l| l.as_str() == "G0 Z10").count(), 2);
    }

    #[test]
    fn l_repeats_a_hole_in_relative_mode_by_steps_and_means_nothing_in_absolute_mode() {
        let e = exp("G0 Z5\nG91 G98\nG81 X2 Y1 Z-1 R1 L3 F10\nG80");
        assert_eq!(e.holes, 3);
        let at: Vec<&String> = e.lines.iter().filter(|l| l.starts_with("G0 X")).collect();
        assert_eq!(at, ["G0 X2 Y1", "G0 X4 Y2", "G0 X6 Y3"]);
        // a later line takes its steps from the last hole
        let m = exp("G0 Z5\nG91 G98\nG81 X1 Z-1 R1 F10\nX1\nG80");
        let at: Vec<&String> = m.lines.iter().filter(|l| l.starts_with("G0 X")).collect();
        assert_eq!(at, ["G0 X1 Y0", "G0 X2 Y0"]);
        let abs = exp("G0 Z5\nG81 X2 Y1 Z-1 R1 L3 F10\nG80");
        assert_eq!(abs.holes, 1);
        // a count that is not a number above zero is one hole, and a huge one is cut short
        assert_eq!(exp("G0 Z5\nG91 G98\nG81 X1 Z-1 R1 L0 F10\nG80").holes, 1);
        assert_eq!(exp("G0 Z5\nG91 G98\nG81 X1 Z-1 R1 L-4 F10\nG80").holes, 1);
        let big = exp("G0 Z5\nG91 G98\nG81 X1 Z-1 R1 L99999 F10\nG80");
        assert_eq!(big.holes, MAX_REPEATS);
    }

    #[test]
    fn relative_mode_still_says_when_the_depth_is_not_below_r() {
        let e = exp("G0 Z5\nG91 G98\nG81 X1 Y1 Z1 R1 F10\nG80");
        assert_eq!(msgs(&e), vec![Msg::CycleRBelowZ]);
        assert_eq!(e.holes, 0);
    }

    #[test]
    fn g74_taps_like_g84_with_the_cut_going_in_and_out_at_the_feed() {
        let t = exp("G0 Z5\nG74 X0 Y0 Z-2 R1 F40\nG80");
        let d = exp("G0 Z5\nG84 X0 Y0 Z-2 R1 F40\nG80");
        assert_eq!(t.holes, 1);
        assert_eq!(t.lines.len(), d.lines.len());
        assert_eq!(t.lines.iter().filter(|l| l.starts_with("G1 Z")).count(), 2);
        assert!(has_cycles(&prog("G74 X1 Z-1 R1")));
        assert!(t.findings.is_empty());
    }

    #[test]
    fn a_cycle_never_cancelled_is_said_with_the_line_that_started_it() {
        let e = exp("G0 Z5\nG81 X1 Y1 Z-1 R2 F10\nX2\nM30");
        assert_eq!(msgs(&e), vec![Msg::CycleOpen]);
        assert_eq!(e.findings[0].line, Some(1));
        assert_eq!(e.findings[0].args, ["G81"]);
        assert!(exp("G0 Z5\nG81 X1 Y1 Z-1 R2 F10\nG80\nM30")
            .findings
            .is_empty());
        // a move code ends the cycle as G80 does
        assert!(exp("G0 Z5\nG81 X1 Y1 Z-1 R2 F10\nG0 X9\nM30")
            .findings
            .is_empty());
    }

    #[test]
    fn the_path_of_a_program_with_cycles_is_the_real_one() {
        let p = prog("G21 G90\nG0 Z5\nG81 X10 Y0 Z-3 R2 F100\nX20\nG80\nM30");
        assert!(has_cycles(&p));
        let path = toolpath_expanded(&p);
        // every move comes from a line of the original program
        assert!(path.iter().all(|s| s.line < p.len()));
        let deepest = path.iter().map(|s| s.to.2).fold(f64::MAX, f64::min);
        assert_eq!(deepest, -3.0);
        let cuts = path.iter().filter(|s| !s.rapid).count();
        assert_eq!(cuts, 2);
        // a program with no cycle gives the same path as before
        let plain = prog("G0 X5\nG1 Z-1 F10");
        assert!(!has_cycles(&plain));
        assert_eq!(toolpath_expanded(&plain), toolpath(&plain));
    }

    #[test]
    fn the_numbers_are_written_short_and_without_a_negative_zero() {
        assert_eq!(num(2.0), "2");
        assert_eq!(num(-1.5), "-1.5");
        assert_eq!(num(0.10001), "0.1");
        assert_eq!(num(-0.00001), "0");
        assert_eq!(num(0.0), "0");
    }

    #[test]
    fn lines_for_the_controller_and_comments_go_through_untouched() {
        let e = exp("$H\n; G81 X1 Y1 Z-1 R1\n(G81 X9)\nG0 X1");
        assert_eq!(e.lines.len(), 4);
        assert_eq!(e.holes, 0);
        assert!(!has_cycles(&prog("; G81 X1\n(G83)")));
    }

    #[test]
    fn the_holes_of_a_relative_cycle_are_written_as_places_and_the_path_follows_them() {
        let e = exp("G0 Z10\nG91 G99 G98\nG81 X5 Y0 Z-4 R-5 F50 L2\nG80\nG1 X1");
        let from = e.lines.iter().position(|l| l == "G90").unwrap();
        let to = e.lines.iter().rposition(|l| l == "G91").unwrap();
        assert!(from < to, "{:?}", e.lines);
        let path = crate::gcode::toolpath(&e.lines);
        // two holes 5 apart, both to Z1, back to Z10, and the program goes on in relative mode from the last hole
        assert_eq!(path.iter().filter(|s| !s.rapid && s.to.2 == 1.0).count(), 2);
        assert_eq!(path.last().unwrap().to, (11.0, 0.0, 10.0));
    }

    #[test]
    fn the_radius_of_an_arc_or_the_time_of_a_wait_is_not_the_r_or_p_of_a_cycle() {
        let e = exp("G0 Z5\nG2 X10 Y10 R7 F100\nG4 P9\nG81 X1 Y1 Z-1 F10\nG80");
        assert_eq!(msgs(&e), vec![Msg::CycleNoR]);
        assert_eq!(e.holes, 0);
        // and the numbers of one cycle do not pass to the next
        let two = exp("G0 Z5\nG81 X1 Y1 Z-1 R2 F10\nG80\nG81 X2 Y2 F10\nG80");
        assert_eq!(two.holes, 1);
        assert_eq!(msgs(&two), vec![Msg::CycleNoZ]);
        // a wait between two holes keeps the dwell of the cycle
        let waits = exp("G0 Z5\nG82 X1 Y1 Z-1 R2 P3 F10\nG4 P9\nX2\nG80");
        assert_eq!(
            waits.lines.iter().filter(|l| l.as_str() == "G4 P3").count(),
            2
        );
    }

    #[test]
    fn a_line_that_keeps_its_axis_words_for_itself_drills_no_hole() {
        for line in [
            "G92 X0 Y0",
            "G10 L2 P1 X3",
            "G52 X3",
            "G53 X0",
            "G28 X0",
            "G30 Y0",
            "G43.1 Z2",
        ] {
            let e = exp(&format!("G0 Z5\nG81 X1 Y1 Z-1 R2 F10\n{line}\nG80"));
            assert_eq!(e.holes, 1, "{line}");
            assert!(e.lines.contains(&line.to_string()), "{line}");
        }
    }

    #[test]
    fn a_probe_a_spline_or_a_thread_ends_a_cycle() {
        for line in ["G38.2 Z-5", "G5 X2 Y2 I1 J1 P0 Q1", "G33 Z-3 K1"] {
            let e = exp(&format!("G0 Z5\nG81 X1 Y1 Z-1 R2 F10\n{line}\nX3"));
            assert_eq!(e.holes, 1, "{line}");
            assert!(e.findings.is_empty(), "{line}: {:?}", e.findings);
        }
    }

    #[test]
    fn a_line_with_only_a_depth_drills_again_where_the_tool_is() {
        let e = exp("G0 Z5\nG81 X1 Y1 Z-1 R2 F10\nZ-3\nG80");
        assert_eq!(e.holes, 2);
        assert!(e.lines.contains(&"G1 Z-3 F10".to_string()), "{:?}", e.lines);
        assert!(!e.lines.contains(&"Z-3".to_string()));
    }

    #[test]
    fn the_clearance_of_the_pecks_is_counted_in_the_units_of_the_program() {
        let e = exp("G20\nG0 Z1\nG83 X1 Y1 Z-0.3 R0.1 Q0.2 F5\nG80");
        // 0.5 mm above the bottom of the first peck, not half an inch
        assert!(
            e.lines.contains(&"G0 Z-0.0803".to_string()),
            "{:?}",
            e.lines
        );
    }

    #[test]
    fn the_way_back_into_a_short_peck_stays_below_the_r_plane() {
        let e = exp("G0 Z5\nG83 X1 Y1 Z-1 R1 Q0.1 F10\nG80");
        let above = e
            .lines
            .iter()
            .filter_map(|l| l.strip_prefix("G0 Z"))
            .filter_map(|v| v.parse::<f64>().ok())
            .filter(|&z| z > 1.0 && z < 5.0)
            .count();
        assert_eq!(above, 0, "{:?}", e.lines);
    }
}
