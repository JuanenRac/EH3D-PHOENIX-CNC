// =============================================================================
// EH3D-PHOENIX-CNC - src/guard.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The guard between the program and a controller: it fails closed. A controller that falls silent while it may be moving is stopped and
//! the machine is refused until the operator resets it; an order that moves is never sent a second time (a lost answer does not say
//! the order did not run); a read (the status) may be tried again a few times; a position that is not a number, or that jumps, is not
//! believed; and the jog follows two rules: one move order at a time (a second one is a stop) and a move that is still on long after
//! the time its distance takes is stopped. Whatever is doubtful degrades towards the safer state, which is stopped.
//!
//! The guard is itself a [`Controller`], so the session uses it in place of the controller it guards. It keeps no clock of its own: the
//! caller tells it the time in milliseconds with [`Guarded::at`], so that every rule is tested without waiting. Every option is a switch of
//! [`GuardCfg`] (`phoenix-cnc-motion.txt`) and the safe way is the default.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};

use eh3d_controller::urgent::UrgentChannel;
use eh3d_controller::{Capabilities, Command, Controller, Error, Family, State, Status, AXES};

use crate::ctltext::Guard;
use crate::motioncfg::GuardCfg;
use crate::session::BoxedController;

/// Why the guard stopped the machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trip {
    /// The controller did not answer an order that may move the machine.
    Silent,
    /// The controller did not answer a read, after the tries.
    Deaf,
    /// The position was not a number or jumped too far.
    Implausible,
    /// A second move order was given while one was active.
    TwoMoves,
}

/// The text for the reason the guard stopped the machine, in the language.
pub fn trip_text(trip: Trip, lang: &str) -> &'static str {
    match trip {
        Trip::Silent | Trip::Deaf => Guard::Silent,
        Trip::Implausible => Guard::Implausible,
        Trip::TwoMoves => Guard::TwoMoves,
    }
    .text(lang)
}

/// The text for something the guard did (an event of [`Guarded::events`]), in the language; `None` for the ones that need no words.
pub fn event_text(event: &str, lang: &str) -> Option<&'static str> {
    Some(match event {
        "trip Silent" | "trip Deaf" => Guard::Silent.text(lang),
        "trip Implausible" => Guard::Implausible.text(lang),
        "trip TwoMoves" => Guard::TwoMoves.text(lang),
        "stale jog" => Guard::StaleJog.text(lang),
        "refused position_untrusted" => Guard::PositionUntrusted.text(lang),
        _ => return None,
    })
}

/// The jog that is active: its axis, its direction and when it was ordered.
type Jog = Option<(usize, i8, u64)>;

/// The guard.
pub struct Guarded<C: Controller> {
    inner: C,
    cfg: GuardCfg,
    now_ms: u64,
    /// A clock another thread sets (the window), read instead of `now_ms` when there is one.
    clock: Option<Arc<AtomicU64>>,
    tripped: Option<Trip>,
    last_position: Option<[f64; AXES]>,
    /// When `last_position` was read.
    read_at_ms: u64,
    /// The jog that is active: its axis, its direction (+1 or -1) and the moment it was ordered.
    jog: Jog,
    /// The time the distance of that jog takes at its feed, with room to speed up and slow down.
    jog_travel_ms: u64,
    /// What the guard did, in order, for the log and the tests.
    pub events: Vec<String>,
    /// The reads that were tried again.
    pub retried_reads: u32,
}

/// Whether a command can move the machine (or start something that does), and so is refused after a stop.
fn moves(c: &Command) -> bool {
    match c {
        Command::Jog { .. } | Command::Home(_) | Command::Resume | Command::ZeroWork(_) => true,
        Command::Spindle { rpm, .. } => *rpm != 0.0,
        Command::Coolant(on) => *on,
        Command::JogStop
        | Command::Pause
        | Command::Stop
        | Command::EmergencyStop
        | Command::Unlock => false,
    }
}

/// What a line of G-code does: (it moves an axis, it starts something that can hurt: the spindle, the coolant, a tool change). The line is read as the controller
/// reads it: comments and blanks count for nothing, so `(go) G 0 X1` is a move.
fn scan(line: &str) -> (bool, bool) {
    let spaced = crate::gcode::code_of(line).trim().to_ascii_uppercase();
    // a macro with a name of its own (Klipper) may do anything
    let first = spaced.split_ascii_whitespace().next().unwrap_or("");
    if first.len() > 1
        && first
            .chars()
            .take(2)
            .all(|c| c.is_ascii_alphabetic() || c == '_')
    {
        return (true, true);
    }
    let code: String = spaced.chars().filter(|c| !c.is_whitespace()).collect();
    if let Some(rest) = code.strip_prefix('$') {
        return (rest.starts_with("J=") || rest.starts_with('H'), false);
    }
    // the text of a message is not words
    if code.starts_with("M117") || code.starts_with("M118") {
        return (false, false);
    }
    let (mut motion, mut outputs) = (false, false);
    // axis words alone move in the modal way of moving, unless the code of the line says they are something else (an offset, a wait)
    let (mut axis, mut not_a_move) = (false, false);
    // by characters, not by bytes: a program read from a file in another code page has letters that take more than one byte, and a slice
    // that starts inside one of them is a panic
    for (i, c) in code.char_indices() {
        let tail: String = code[i + c.len_utf8()..]
            .chars()
            .take_while(|d| d.is_ascii_digit() || matches!(d, '.' | '-' | '+'))
            .collect();
        let Ok(n) = tail.parse::<f64>() else { continue };
        match c {
            'G' => {
                motion |= (0.0..=3.0).contains(&n)
                    || (28.0..=31.0).contains(&n)
                    || (38.0..39.0).contains(&n)
                    || (81.0..90.0).contains(&n);
                not_a_move |= n == 4.0 || n == 10.0 || (92.0..93.0).contains(&n);
            }
            'M' => outputs |= matches!(n as i32, 3 | 4 | 6 | 7 | 8),
            'X' | 'Y' | 'Z' | 'A' | 'B' | 'C' | 'U' | 'V' | 'W' => axis = true,
            _ => {}
        }
    }
    motion |= axis && !not_a_move && !code.starts_with('M');
    (motion, outputs)
}

/// Whether a line of G-code can move the machine or start something that hurts: a motion code, a cycle, the home, a jog, a tool change,
/// the spindle or the coolant.
pub fn line_moves(line: &str) -> bool {
    let (m, o) = scan(line);
    m || o
}

/// Whether a line of G-code moves an axis (the spindle and the coolant do not).
pub fn line_motion(line: &str) -> bool {
    scan(line).0
}

/// The axes a line moves in the coordinates of the machine (`G53`), or `None` when the line does not use them. The line is read as the
/// controller reads it: comments and blanks count for nothing.
pub fn machine_axes(line: &str) -> Option<[bool; AXES]> {
    let code: String = crate::gcode::code_of(line)
        .to_ascii_uppercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let mut machine = false;
    let mut named = [false; AXES];
    for (i, c) in code.char_indices() {
        match c {
            'G' => {
                let tail: String = code[i + 1..]
                    .chars()
                    .take_while(|d| d.is_ascii_digit() || *d == '.')
                    .collect();
                machine |= tail.parse::<f64>().is_ok_and(|n| n == 53.0);
            }
            'X' => named[0] = true,
            'Y' => named[1] = true,
            'Z' => named[2] = true,
            'A' => named[3] = true,
            'B' => named[4] = true,
            'C' => named[5] = true,
            _ => {}
        }
    }
    machine.then_some(named)
}

impl<C: Controller> Guarded<C> {
    pub fn new(inner: C, cfg: GuardCfg) -> Self {
        Guarded {
            inner,
            cfg,
            now_ms: 0,
            clock: None,
            tripped: None,
            last_position: None,
            read_at_ms: 0,
            jog: None,
            jog_travel_ms: 0,
            events: Vec::new(),
            retried_reads: 0,
        }
    }

    pub fn inner(&self) -> &C {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut C {
        &mut self.inner
    }

    /// Tells the guard what time it is (milliseconds on any clock that only goes forward).
    pub fn at(&mut self, now_ms: u64) -> &mut Self {
        self.now_ms = now_ms;
        self
    }

    /// Makes the guard read the time from a clock that another thread sets, so the window can keep it without waiting for the lock of the
    /// controller (an order that waits for its answer holds that lock).
    pub fn with_clock(mut self, clock: Arc<AtomicU64>) -> Self {
        self.clock = Some(clock);
        self
    }

    /// The time the guard goes by: the shared clock when there is one, else the last time it was told.
    fn now(&self) -> u64 {
        self.clock
            .as_ref()
            .map_or(self.now_ms, |c| c.load(Ordering::Relaxed))
    }

    /// Takes what the guard did since the last time, in order.
    pub fn take_events(&mut self) -> Vec<String> {
        std::mem::take(&mut self.events)
    }

    /// Why the machine is stopped, when it is.
    pub fn tripped(&self) -> Option<Trip> {
        self.tripped
    }

    /// The operator's all clear: the orders that move are taken again, and the guard forgets the last position and the jog.
    pub fn reset(&mut self) {
        if self.tripped.take().is_some() {
            self.events.push("reset".into());
        }
        self.last_position = None;
        self.jog = None;
    }

    /// The message to show for the state of the guard, in the language.
    pub fn message(&self, lang: &str) -> Option<&'static str> {
        self.tripped.map(|t| trip_text(t, lang))
    }

    /// The safe stop: the jog is cancelled and the job stopped; if the controller will not take that, the emergency stop is given.
    fn safe_stop(&mut self) {
        let _ = self.inner.command(Command::JogStop);
        if self.inner.command(Command::Stop).is_err() {
            let _ = self.inner.command(Command::EmergencyStop);
        } else if self.inner.family() == Family::Marlin {
            // the quick stop of Marlin halts the motors only
            let _ = self.inner.send_line("M5");
            let _ = self.inner.send_line("M9");
        }
        self.jog = None;
    }

    fn trip(&mut self, why: Trip) {
        self.events.push(format!("trip {why:?}"));
        self.tripped = Some(why);
        self.safe_stop();
    }

    fn refuse(&self) -> Error {
        Error::Alarm(Guard::Tripped.text("en").to_string())
    }

    /// The axes of the machine whose position the controller cannot vouch for (see [`Controller::machine_trusted`]); only the axes the
    /// controller has are looked at. A controller whose machine reports its own position has none.
    pub fn untrusted_axes(&self) -> [bool; AXES] {
        let trusted = self.inner.machine_trusted();
        let have = self.inner.capabilities().axes.min(AXES);
        let mut out = [false; AXES];
        for (i, o) in out.iter_mut().enumerate().take(have) {
            *o = !trusted[i];
        }
        out
    }

    /// The refusal of a move in machine coordinates over an axis whose position is not believed. It stops nothing and it is not a trip:
    /// the axes are homed and the same line goes.
    fn refuse_position(&mut self) -> Error {
        self.events.push("refused position_untrusted".into());
        Error::Refused(format!(
            "{}: {}",
            Guard::PositionUntrusted.code(),
            Guard::PositionUntrusted.text("en")
        ))
    }

    /// The time a jog is given: call it often (every poll). A jog that is still on `jog_stale_ms` after the time its distance takes at its
    /// feed (twice that time, for the speeding up and the slowing down) is stopped. Returns whether it stopped one.
    pub fn tick(&mut self) -> bool {
        if let Some((_, _, renewed)) = self.jog {
            let given = self.cfg.jog_stale_ms.saturating_add(self.jog_travel_ms);
            if self.now().saturating_sub(renewed) > given {
                self.events.push("stale jog".into());
                let _ = self.inner.command(Command::JogStop);
                self.jog = None;
                return true;
            }
        }
        false
    }

    fn plausible(&mut self, st: &Status) -> bool {
        if !self.cfg.check_position {
            return true;
        }
        let pos = st.machine_mm;
        if pos.iter().any(|v| !v.is_finite()) {
            return false;
        }
        // what the machine could have gone since the last read, at its fastest, is not a jump
        let now = self.now();
        let since_ms = now.saturating_sub(self.read_at_ms) as f64;
        let reach = self.cfg.max_jump_mm + self.cfg.max_speed_mm_min * since_ms / 60_000.0;
        let ok = match self.last_position {
            Some(prev) => pos
                .iter()
                .zip(prev.iter())
                .all(|(a, b)| (a - b).abs() <= reach),
            None => true,
        };
        self.last_position = Some(pos);
        self.read_at_ms = now;
        ok
    }
}

impl<C: Controller> Controller for Guarded<C> {
    fn family(&self) -> Family {
        self.inner.family()
    }

    fn capabilities(&self) -> Capabilities {
        self.inner.capabilities()
    }

    fn machine_trusted(&self) -> [bool; AXES] {
        self.inner.machine_trusted()
    }

    fn status(&mut self) -> Result<Status, Error> {
        let mut tries = 0;
        let st = loop {
            match self.inner.status() {
                Ok(st) => break st,
                Err(e @ (Error::Timeout | Error::Link(_))) => {
                    if tries >= self.cfg.status_retries {
                        if self.cfg.stop_on_silence {
                            self.trip(Trip::Deaf);
                        }
                        return Err(e);
                    }
                    tries += 1;
                    self.retried_reads += 1;
                }
                Err(e) => return Err(e),
            }
        };
        if !self.plausible(&st) {
            self.trip(Trip::Implausible);
            return Err(Error::Alarm(Guard::Implausible.text("en").to_string()));
        }
        // a jog is over when the controller is not jogging nor running any more
        if self.jog.is_some() && !matches!(st.state, State::Jog | State::Run) {
            self.jog = None;
        }
        Ok(st)
    }

    fn command(&mut self, command: Command) -> Result<(), Error> {
        if self.tripped.is_some() && moves(&command) {
            return Err(self.refuse());
        }
        // what the jog note was before this order, when the order is a jog: a jog the controller refuses must not leave its note behind
        let mut before_jog: Option<(Jog, u64)> = None;
        if let Command::Jog {
            axis,
            distance_mm,
            feed_mm_min,
        } = &command
        {
            let dir: i8 = if *distance_mm < 0.0 { -1 } else { 1 };
            if self.cfg.jog_one_order {
                if let Some((a, d, _)) = self.jog {
                    if a != *axis || d != dir {
                        // a second, different order while one is active: stop, and the new one is not sent
                        self.trip(Trip::TwoMoves);
                        return Err(Error::Alarm(Guard::TwoMoves.text("en").to_string()));
                    }
                }
            }
            before_jog = Some((self.jog, self.jog_travel_ms));
            self.jog = Some((*axis, dir, self.now()));
            let ms = distance_mm.abs() / feed_mm_min.abs() * 60_000.0;
            self.jog_travel_ms = if ms.is_finite() {
                // never longer than an hour
                (2.0 * ms).min(3_600_000.0) as u64
            } else {
                0
            };
        }
        if matches!(command, Command::Home(_) | Command::Resume)
            && self.jog.is_some()
            && self.cfg.jog_one_order
        {
            self.trip(Trip::TwoMoves);
            return Err(Error::Alarm(Guard::TwoMoves.text("en").to_string()));
        }
        if matches!(
            command,
            Command::JogStop | Command::Stop | Command::EmergencyStop
        ) {
            self.jog = None;
        }
        // an order is given once: a lost answer is not a reason to give it again
        match self.inner.command(command.clone()) {
            Err(Error::Timeout | Error::Link(_)) if moves(&command) => {
                if self.cfg.stop_on_silence {
                    self.trip(Trip::Silent);
                }
                Err(Error::Timeout)
            }
            Err(e) => {
                // the controller said no (an answer, not a silence): the jog it refused is not moving, so its note goes; the note that was
                // there before (a jog already running, which keeps its own clock) is put back, so nothing is relaxed
                if let Some((prev, travel)) = before_jog {
                    self.jog = prev;
                    self.jog_travel_ms = travel;
                }
                Err(e)
            }
            other => other,
        }
    }

    fn send_line(&mut self, line: &str) -> Result<(), Error> {
        let moving = line_moves(line);
        if self.tripped.is_some() && moving {
            return Err(self.refuse());
        }
        if self.cfg.refuse_untrusted_position {
            if let Some(named) = machine_axes(line) {
                let doubtful = self.untrusted_axes();
                if named.iter().zip(doubtful.iter()).any(|(n, d)| *n && *d) {
                    return Err(self.refuse_position());
                }
            }
        }
        if line_motion(line) && self.jog.is_some() && self.cfg.jog_one_order {
            self.trip(Trip::TwoMoves);
            return Err(Error::Alarm(Guard::TwoMoves.text("en").to_string()));
        }
        match self.inner.send_line(line) {
            Err(Error::Timeout | Error::Link(_)) => {
                // the line may or may not have run: with a line that moves, that is doubt, and doubt is a stop
                if moving && self.cfg.stop_on_silence {
                    self.trip(Trip::Silent);
                }
                Err(Error::Timeout)
            }
            other => other,
        }
    }

    fn set_travel(&mut self, travel: [(f64, f64); AXES]) -> bool {
        self.inner.set_travel(travel)
    }

    fn max_travel(&mut self) -> Result<Option<[f64; 3]>, Error> {
        self.inner.max_travel()
    }

    fn urgent_channel(&self) -> Option<UrgentChannel> {
        self.inner.urgent_channel()
    }
}

/// The controller that the session holds, as a controller the guard can wrap (a box of a trait object is not one).
struct Boxed(BoxedController);

impl Controller for Boxed {
    fn family(&self) -> Family {
        self.0.family()
    }

    fn capabilities(&self) -> Capabilities {
        self.0.capabilities()
    }

    fn machine_trusted(&self) -> [bool; AXES] {
        self.0.machine_trusted()
    }

    fn status(&mut self) -> Result<Status, Error> {
        self.0.status()
    }

    fn command(&mut self, command: Command) -> Result<(), Error> {
        self.0.command(command)
    }

    fn send_line(&mut self, line: &str) -> Result<(), Error> {
        self.0.send_line(line)
    }

    fn set_travel(&mut self, travel: [(f64, f64); AXES]) -> bool {
        self.0.set_travel(travel)
    }

    fn max_travel(&mut self) -> Result<Option<[f64; 3]>, Error> {
        self.0.max_travel()
    }

    fn urgent_channel(&self) -> Option<UrgentChannel> {
        self.0.urgent_channel()
    }
}

/// A guard that the session and the window share: the session holds one copy as its controller, the window keeps the other to tell the guard
/// the time every frame, to renew the jog, to read why it stopped the machine and to give the all clear. The time goes in through an atomic
/// clock and the reads that could wait for the controller use `try_lock`, so the window never waits for a line that is waiting for its answer.
#[derive(Clone)]
pub struct GuardHandle {
    guard: Arc<Mutex<Guarded<Boxed>>>,
    clock: Arc<AtomicU64>,
}

impl GuardHandle {
    /// Wraps the controller of the session in a guard.
    pub fn new(inner: BoxedController, cfg: GuardCfg) -> GuardHandle {
        let clock = Arc::new(AtomicU64::new(0));
        let guard = Guarded::new(Boxed(inner), cfg).with_clock(Arc::clone(&clock));
        GuardHandle {
            guard: Arc::new(Mutex::new(guard)),
            clock,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Guarded<Boxed>> {
        self.guard.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn try_lock(&self) -> Option<MutexGuard<'_, Guarded<Boxed>>> {
        match self.guard.try_lock() {
            Ok(g) => Some(g),
            Err(TryLockError::Poisoned(p)) => Some(p.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    /// Tells the guard what time it is (milliseconds since the start of the window) and looks at the jog: one that is still on long after
    /// its travel time is stopped. Returns whether it stopped one; when the controller is busy with an order it does nothing and
    /// returns `false`, to be tried again at the next frame.
    pub fn tick_at(&self, now_ms: u64) -> bool {
        self.clock.store(now_ms, Ordering::Relaxed);
        self.try_lock().is_some_and(|mut g| g.tick())
    }

    /// Why the machine is stopped, when it is (`None` also when the guard could not be asked this time: see [`GuardHandle::try_tripped`]).
    pub fn tripped(&self) -> Option<Trip> {
        self.try_tripped().flatten()
    }

    /// Why the machine is stopped: `Some(None)` when it is not, and `None` when an order holds the guard and it could not be asked.
    pub fn try_tripped(&self) -> Option<Option<Trip>> {
        self.try_lock().map(|g| g.tripped())
    }

    /// The text for the state of the guard in the language, when it stopped the machine.
    pub fn message(&self, lang: &str) -> Option<&'static str> {
        self.try_lock().and_then(|g| g.message(lang))
    }

    /// The operator's all clear.
    pub fn reset(&self) {
        self.lock().reset();
    }

    /// What the guard did since the last call, for the log.
    pub fn take_events(&self) -> Vec<String> {
        self.try_lock()
            .map(|mut g| g.take_events())
            .unwrap_or_default()
    }

    /// How many reads were tried again.
    pub fn retried_reads(&self) -> u32 {
        self.try_lock().map_or(0, |g| g.retried_reads)
    }
}

impl Controller for GuardHandle {
    fn family(&self) -> Family {
        self.lock().family()
    }

    fn capabilities(&self) -> Capabilities {
        self.lock().capabilities()
    }

    fn machine_trusted(&self) -> [bool; AXES] {
        self.lock().machine_trusted()
    }

    fn status(&mut self) -> Result<Status, Error> {
        self.lock().status()
    }

    fn command(&mut self, command: Command) -> Result<(), Error> {
        self.lock().command(command)
    }

    fn send_line(&mut self, line: &str) -> Result<(), Error> {
        self.lock().send_line(line)
    }

    fn set_travel(&mut self, travel: [(f64, f64); AXES]) -> bool {
        self.lock().set_travel(travel)
    }

    fn max_travel(&mut self) -> Result<Option<[f64; 3]>, Error> {
        self.lock().max_travel()
    }

    fn urgent_channel(&self) -> Option<UrgentChannel> {
        self.lock().urgent_channel()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eh3d_controller::faulty::{Fault, FaultyController};
    use eh3d_controller::marlin::{MarlinController, MarlinDevice};
    use eh3d_controller::sim::SimController;
    use eh3d_controller::wire::{Impair, WireLink};

    fn guarded(faults: Vec<Fault>) -> Guarded<FaultyController<SimController>> {
        Guarded::new(
            FaultyController::new(SimController::new(), faults),
            GuardCfg::default(),
        )
    }

    fn jog(axis: usize, d: f64) -> Command {
        Command::Jog {
            axis,
            distance_mm: d,
            feed_mm_min: 300.0,
        }
    }

    #[test]
    fn a_line_that_moves_is_known_from_one_that_does_not() {
        for l in [
            "G0 X1",
            "g1 x2 f100",
            "G2 X1 Y1 I1",
            "G28",
            "G38.2 Z-5 F20",
            "G81 Z-2 R2",
            "M3 S1000",
            "M6 T2",
            "$H",
            "$J=G91 X1 F100",
        ] {
            assert!(line_moves(l), "{l}");
        }
        for l in [
            "G21",
            "G90",
            "G54",
            "G17",
            "M5",
            "M9",
            "(G1 X5 comment)",
            "; G0 X1",
            "$G",
            "$$",
            "$X",
            "F100",
            "",
            "S12000",
        ] {
            assert!(!line_moves(l), "{l}");
        }
    }

    #[test]
    fn letters_of_other_alphabets_in_a_line_are_no_panic_and_change_nothing() {
        // a program read from a file in another code page has characters of more than one byte outside the comments
        let moving = [
            "G0 X1",
            "g1 x2 f100",
            "G28",
            "G38.2 Z-5 F20",
            "M3 S1000",
            "M6 T2",
            "$H",
            "$J=G91 X1 F100",
        ];
        let still = [
            "G21",
            "G54",
            "M5",
            "(G1 X5 comment)",
            "; G0 X1",
            "$G",
            "$X",
            "F100",
            "S12000",
            "",
        ];
        for tail in ["é", "ñ", "日本", "€", "😀", "\u{a0}", " \u{3000}"] {
            for l in moving {
                let line = format!("{l}{tail}");
                assert!(line_moves(&line), "{line:?}");
            }
            for l in still {
                let line = format!("{l}{tail}");
                assert!(!line_moves(&line), "{line:?}");
            }
        }
        assert!(line_motion("G1 X1 ñ Y2"));
        assert!(line_motion("é G1 X1"));
        assert!(!line_moves("ñ"));
        assert!(!line_moves("日本語"));
        assert_eq!(machine_axes("G53 G0 Z0 é").map(|n| n[2]), Some(true));
        assert_eq!(machine_axes("é G0 Z0"), None);
    }

    #[test]
    fn made_up_lines_with_text_of_any_alphabet_are_read_without_a_panic_from_a_fixed_seed() {
        let pieces = [
            "G",
            "0",
            "1",
            "2",
            "28",
            "38.2",
            "53",
            "92",
            "M",
            "3",
            "5",
            "6",
            "X",
            "Y",
            "Z",
            "-",
            "+",
            ".",
            "1.5",
            " ",
            "\t",
            "(",
            "just a comment",
            ")",
            ";",
            "$",
            "H",
            "J=",
            "é",
            "ñ",
            "日",
            "😀",
            "\u{a0}",
            "\u{7f}",
            "*",
            "/",
        ];
        let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
        let mut next = move || {
            seed ^= seed >> 12;
            seed ^= seed << 25;
            seed ^= seed >> 27;
            seed.wrapping_mul(0x2545_F491_4F6C_DD1D)
        };
        for _ in 0..20_000 {
            let n = (next() % 12) as usize + 1;
            let line: String = (0..n)
                .map(|_| pieces[(next() % pieces.len() as u64) as usize])
                .collect();
            let (motion, outputs) = scan(&line);
            assert_eq!(line_moves(&line), motion || outputs, "{line:?}");
            assert_eq!(line_motion(&line), motion, "{line:?}");
            // text that is no word, at the end of the line, changes nothing of what the line does
            let with = format!("{line}é日");
            assert_eq!(scan(&with), (motion, outputs), "{with:?}");
            assert_eq!(machine_axes(&with), machine_axes(&line), "{with:?}");
        }
    }

    #[test]
    fn a_read_is_tried_again_but_a_silence_that_goes_on_stops_the_machine() {
        // two silent reads then an answer: the tries (2) are enough and nothing is tripped
        let mut g = guarded(vec![Fault::Silence {
            from: 0,
            calls: Some(2),
        }]);
        assert!(g.status().is_ok());
        assert_eq!(g.retried_reads, 2);
        assert!(g.tripped().is_none());
        // a silence that does not end trips after the tries
        let mut g = guarded(vec![Fault::Silence {
            from: 0,
            calls: None,
        }]);
        assert_eq!(g.status(), Err(Error::Timeout));
        assert_eq!(g.retried_reads, 2);
        assert_eq!(g.tripped(), Some(Trip::Deaf));
        assert_eq!(g.message("es"), Some(Guard::Silent.text("es")));
        // it stops the machine: the stop reached the inner controller
        assert!(g.inner().delivered.iter().any(|d| d.contains("Stop")));
    }

    #[test]
    fn an_order_that_moves_is_never_sent_twice_and_the_silence_stops_the_machine() {
        let mut g = guarded(vec![Fault::Silence {
            from: 0,
            calls: Some(1),
        }]);
        assert_eq!(g.send_line("G1 X5 F100"), Err(Error::Timeout));
        // it went once, and the guard did not send it again
        let sent = g
            .inner()
            .delivered
            .iter()
            .filter(|d| d.as_str() == "G1 X5 F100")
            .count();
        assert_eq!(sent, 1);
        assert_eq!(g.tripped(), Some(Trip::Silent));
        // while stopped the orders that move are refused, the ones that make safe are not
        assert!(matches!(g.send_line("G1 X6"), Err(Error::Alarm(_))));
        assert!(matches!(g.command(jog(0, 1.0)), Err(Error::Alarm(_))));
        assert!(matches!(
            g.command(Command::Home(vec![])),
            Err(Error::Alarm(_))
        ));
        assert!(matches!(g.command(Command::Resume), Err(Error::Alarm(_))));
        assert!(g.send_line("G21").is_ok());
        assert!(g.command(Command::Pause).is_ok());
        assert!(g.command(Command::Stop).is_ok());
        assert!(g
            .command(Command::Spindle {
                rpm: 0.0,
                clockwise: true
            })
            .is_ok());
        assert!(matches!(
            g.command(Command::Spindle {
                rpm: 5000.0,
                clockwise: true
            }),
            Err(Error::Alarm(_))
        ));
        // the operator's all clear takes the orders again
        g.reset();
        assert!(g.tripped().is_none());
        assert!(g.send_line("G1 X6 F100").is_ok());
    }

    #[test]
    fn a_silence_on_a_command_that_moves_is_also_a_stop_and_not_a_resend() {
        let mut g = guarded(vec![Fault::Silence {
            from: 0,
            calls: Some(1),
        }]);
        assert_eq!(g.command(Command::Home(vec![])), Err(Error::Timeout));
        let homes = g
            .inner()
            .delivered
            .iter()
            .filter(|d| d.starts_with("Home"))
            .count();
        assert_eq!(homes, 1);
        assert_eq!(g.tripped(), Some(Trip::Silent));
    }

    #[test]
    fn the_switches_make_the_guard_less_strict_and_the_defaults_are_the_strict_ones() {
        let d = GuardCfg::default();
        assert!(d.stop_on_silence && d.check_position && d.jog_one_order);
        let cfg = GuardCfg {
            stop_on_silence: false,
            ..GuardCfg::default()
        };
        let mut g = Guarded::new(
            FaultyController::new(
                SimController::new(),
                vec![Fault::Silence {
                    from: 0,
                    calls: Some(1),
                }],
            ),
            cfg,
        );
        assert_eq!(g.send_line("G1 X5 F100"), Err(Error::Timeout));
        assert!(g.tripped().is_none());
    }

    #[test]
    fn a_position_that_jumps_or_is_not_a_number_is_not_believed() {
        let mut off = [0.0; AXES];
        off[1] = 400.0;
        let mut g = guarded(vec![Fault::FalsePosition {
            from: 1,
            offset_mm: off,
        }]);
        assert!(g.status().is_ok());
        assert!(matches!(g.status(), Err(Error::Alarm(_))));
        assert_eq!(g.tripped(), Some(Trip::Implausible));
        // the same fault with the check switched off passes
        let mut g = Guarded::new(
            FaultyController::new(
                SimController::new(),
                vec![Fault::FalsePosition {
                    from: 1,
                    offset_mm: off,
                }],
            ),
            GuardCfg {
                check_position: false,
                ..GuardCfg::default()
            },
        );
        assert!(g.status().is_ok() && g.status().is_ok());
        // not a number
        let mut nan = [0.0; AXES];
        nan[0] = f64::NAN;
        let mut g = guarded(vec![Fault::FalsePosition {
            from: 0,
            offset_mm: nan,
        }]);
        assert!(g.status().is_err());
        assert_eq!(g.tripped(), Some(Trip::Implausible));
    }

    #[test]
    fn a_second_move_order_while_one_is_active_is_a_stop_and_a_renewal_is_not() {
        let mut g = guarded(vec![]);
        g.at(0);
        assert!(g.command(jog(0, 1.0)).is_ok());
        // the same axis and direction renews the target
        g.at(100);
        assert!(g.command(jog(0, 1.0)).is_ok());
        assert!(g.tripped().is_none());
        // another axis while the first is active is two orders: stop, and the new one is not sent
        let before = g.inner().delivered.len();
        assert!(matches!(g.command(jog(1, 1.0)), Err(Error::Alarm(_))));
        assert_eq!(g.tripped(), Some(Trip::TwoMoves));
        assert!(!g.inner().delivered[before..]
            .iter()
            .any(|d| d.contains("axis: 1")));
        // the opposite direction is also a second order
        let mut g = guarded(vec![]);
        assert!(g.command(jog(0, 1.0)).is_ok());
        assert!(g.command(jog(0, -1.0)).is_err());
        assert_eq!(g.tripped(), Some(Trip::TwoMoves));
        // a line that moves while a jog is active is a second order too
        let mut g = guarded(vec![]);
        assert!(g.command(jog(2, 1.0)).is_ok());
        assert!(g.send_line("G1 X3 F100").is_err());
        assert_eq!(g.tripped(), Some(Trip::TwoMoves));
    }

    #[test]
    fn a_jog_that_ends_lets_the_next_one_in_and_a_stale_target_leaves_the_machine_still() {
        let mut g = guarded(vec![]);
        g.at(1000);
        assert!(g.command(jog(0, 1.0)).is_ok());
        // inside the time nothing happens
        g.at(1200);
        assert!(!g.tick());
        // past the time its distance takes and the margin the jog is stopped
        g.at(1701);
        assert!(g.tick());
        assert!(g.inner().delivered.iter().any(|d| d == "JogStop"));
        assert!(!g.tick());
        // a stopped jog frees the way for another axis
        assert!(g.command(jog(1, 1.0)).is_ok());
        // an explicit stop also frees it
        assert!(g.command(Command::JogStop).is_ok());
        assert!(g.command(jog(2, -1.0)).is_ok());
        assert!(g.tripped().is_none());
        // with the rule switched off a second order goes through
        let mut g = Guarded::new(
            FaultyController::new(SimController::new(), vec![]),
            GuardCfg {
                jog_one_order: false,
                ..GuardCfg::default()
            },
        );
        assert!(g.command(jog(0, 1.0)).is_ok() && g.command(jog(1, 1.0)).is_ok());
    }

    #[test]
    fn a_jog_the_controller_refuses_leaves_no_note_so_a_home_or_a_resume_after_it_is_not_a_second_order(
    ) {
        for after in [Command::Home(vec![]), Command::Resume] {
            let mut g = guarded(vec![Fault::Busy { from: 0, calls: 1 }]);
            let e = g.command(jog(0, 1.0)).unwrap_err();
            assert!(matches!(e, Error::Refused(_)), "{e:?}");
            assert!(g.tripped().is_none(), "a refusal is an answer, not a stop");
            assert!(g.command(after.clone()).is_ok(), "{after:?}");
            assert!(g.tripped().is_none(), "{after:?}");
            assert!(g
                .inner()
                .delivered
                .iter()
                .any(|d| d.contains("Home") || d.contains("Resume")));
        }
        // a line that moves and another axis are let in as well
        let mut g = guarded(vec![Fault::Busy { from: 0, calls: 1 }]);
        assert!(g.command(jog(0, 1.0)).is_err());
        assert!(g.command(jog(1, 1.0)).is_ok());
        assert!(g.tripped().is_none());
    }

    #[test]
    fn a_refused_renewal_keeps_the_jog_that_was_running_and_its_clock_and_a_silence_still_stops() {
        // the order before was taken: its note stays, with its own time, and the rules go on being kept
        let mut g = guarded(vec![Fault::Busy { from: 1, calls: 1 }]);
        g.at(1000);
        assert!(g.command(jog(0, 1.0)).is_ok());
        g.at(1100);
        assert!(g.command(jog(0, 1.0)).is_err());
        assert!(
            g.command(Command::Resume).is_err(),
            "the first jog is still on"
        );
        assert_eq!(g.tripped(), Some(Trip::TwoMoves));
        let mut g = guarded(vec![Fault::Busy { from: 1, calls: 1 }]);
        g.at(1000);
        assert!(g.command(jog(0, 1.0)).is_ok());
        g.at(1100);
        assert!(g.command(jog(0, 1.0)).is_err());
        g.at(1701);
        assert!(
            g.tick(),
            "the clock of the first order was not renewed by the refused one"
        );
        // a silence is doubt, not a refusal: it stops the machine
        let mut g = guarded(vec![Fault::Silence {
            from: 0,
            calls: Some(1),
        }]);
        assert!(matches!(g.command(jog(0, 1.0)), Err(Error::Timeout)));
        assert_eq!(g.tripped(), Some(Trip::Silent));
    }

    #[test]
    fn a_long_move_by_hand_is_given_the_time_it_takes() {
        // 10 mm at 300 mm/min take two seconds
        let mut g = guarded(vec![]);
        g.at(1000);
        assert!(g.command(jog(0, 10.0)).is_ok());
        for now in [1301, 2000, 3000, 5300] {
            g.at(now);
            assert!(!g.tick(), "{now}");
        }
        g.at(5301);
        assert!(g.tick(), "a move that never ends is still stopped");
    }

    #[test]
    fn a_position_far_from_the_last_one_is_believed_when_there_was_time_to_get_there() {
        let mut g = guarded(vec![]);
        let mut st = Status::default();
        g.at(1000);
        assert!(g.plausible(&st));
        st.machine_mm[0] = 300.0;
        g.at(21_000);
        assert!(g.plausible(&st), "300 mm in 20 s is not a jump");
        // and with no time to get there it still is one
        st.machine_mm[0] = 900.0;
        g.at(21_100);
        assert!(!g.plausible(&st));
    }

    #[test]
    fn the_refusals_of_the_controller_pass_through_and_do_not_stop_anything() {
        let mut g = guarded(vec![Fault::ErrorAtLine { line: 2, code: 22 }]);
        assert!(g.send_line("G21").is_ok());
        let e = g.send_line("G1 X5").unwrap_err();
        assert_eq!(e.code(), Some(22));
        assert!(g.tripped().is_none());
        // and the error of a line is explained in the language of the window
        assert_eq!(
            crate::ctltext::explain("error", e.code(), "error:22", "pt"),
            "Ainda não foi definido nenhum avanço."
        );
    }

    #[test]
    fn made_up_schedules_of_faults_never_send_a_move_twice_nor_leave_a_move_after_a_trip() {
        // a fixed seed walks many schedules: whatever the faults, no line that moves reaches the machine twice, and once tripped none does
        let mut seed: u64 = 0x5eed_cafe;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..200 {
            let from = (next() % 8) as usize;
            let calls = if next().is_multiple_of(3) {
                None
            } else {
                Some((next() % 4) as usize + 1)
            };
            let mut g = guarded(vec![Fault::Silence { from, calls }]);
            let mut lines = Vec::new();
            for i in 0..12 {
                let l = format!("G1 X{} F100", i + 1);
                let tripped_before = g.tripped().is_some();
                let _ = g.send_line(&l);
                if tripped_before {
                    assert!(!g.inner().delivered.contains(&l), "sent after a trip");
                }
                lines.push(l);
                let _ = g.status();
            }
            for l in &lines {
                let n = g.inner().delivered.iter().filter(|d| *d == l).count();
                assert!(n <= 1, "{l} went {n} times");
            }
        }
    }

    fn handle(faults: Vec<Fault>) -> GuardHandle {
        GuardHandle::new(
            Box::new(FaultyController::new(SimController::new(), faults)),
            GuardCfg::default(),
        )
    }

    #[test]
    fn the_handle_keeps_the_clock_stops_a_stale_jog_and_gives_the_all_clear() {
        let h = handle(vec![]);
        let mut session_side = h.clone();
        assert!(!h.tick_at(0));
        assert!(session_side.command(jog(0, 1.0)).is_ok());
        // renewed in time: nothing is stopped
        assert!(!h.tick_at(100));
        // the window stopped feeding the target: the jog is stopped and the guard says so
        assert!(h.tick_at(1000));
        assert!(h.take_events().iter().any(|e| e == "stale jog"));
        assert!(h.take_events().is_empty(), "the events are taken once");
        // a jog on another axis is let in now that the first is over
        assert!(session_side.command(jog(1, 1.0)).is_ok());
        assert_eq!(h.tripped(), None);
    }

    #[test]
    fn the_handle_shows_why_the_machine_was_stopped_and_the_operator_clears_it() {
        let h = handle(vec![Fault::Silence {
            from: 0,
            calls: None,
        }]);
        let mut session_side = h.clone();
        assert_eq!(session_side.send_line("G1 X5 F100"), Err(Error::Timeout));
        assert_eq!(h.tripped(), Some(Trip::Silent));
        assert_eq!(h.message("es"), Some(Guard::Silent.text("es")));
        assert!(matches!(
            session_side.command(jog(0, 1.0)),
            Err(Error::Alarm(_))
        ));
        h.reset();
        assert_eq!(h.tripped(), None);
        assert_eq!(h.message("en"), None);
    }

    #[test]
    fn a_handle_that_is_busy_is_not_waited_for() {
        let h = handle(vec![]);
        let held = h.guard.lock().unwrap();
        // the reads of the window give up at once while an order holds the guard
        assert_eq!(h.tripped(), None);
        assert!(!h.tick_at(5));
        assert!(h.take_events().is_empty());
        assert_eq!(h.retried_reads(), 0);
        drop(held);
        assert!(!h.tick_at(6));
    }

    #[test]
    fn what_the_guard_did_is_told_in_the_eight_languages() {
        for lang in ["en", "es", "it", "de", "fr", "pt", "zh", "ja"] {
            for trip in [Trip::Silent, Trip::Deaf, Trip::Implausible, Trip::TwoMoves] {
                assert!(!trip_text(trip, lang).is_empty(), "{lang} {trip:?}");
            }
            for event in [
                "trip Silent",
                "trip Deaf",
                "trip Implausible",
                "trip TwoMoves",
                "stale jog",
            ] {
                assert!(
                    event_text(event, lang).is_some_and(|t| !t.is_empty()),
                    "{lang} {event}"
                );
            }
        }
        // the words of a stop in Spanish are not the English ones, and what needs no words has none
        assert_ne!(trip_text(Trip::Silent, "es"), trip_text(Trip::Silent, "en"));
        assert_eq!(event_text("reset", "en"), None);
        assert_eq!(event_text("nothing", "es"), None);
        // the handle and the guard say the same thing
        let h = handle(vec![Fault::Silence {
            from: 0,
            calls: None,
        }]);
        let mut s = h.clone();
        let _ = s.send_line("G1 X1 F100");
        assert_eq!(h.message("de"), Some(trip_text(Trip::Silent, "de")));
        assert_eq!(h.try_tripped(), Some(Some(Trip::Silent)));
    }

    type Marlin = MarlinController<WireLink<MarlinDevice>>;

    fn marlin() -> Marlin {
        MarlinController::new(WireLink::new(MarlinDevice::new(), Impair::clean()))
    }

    fn marlin_guarded() -> Guarded<Marlin> {
        Guarded::new(marlin(), GuardCfg::default())
    }

    /// Whether the answer is the refusal of the guard for a position that cannot be believed.
    fn refused_for_position(r: &Result<(), Error>) -> bool {
        matches!(r, Err(Error::Refused(t)) if t.starts_with(Guard::PositionUntrusted.code()))
    }

    #[test]
    fn a_line_in_machine_coordinates_is_read_however_it_is_written() {
        let only = |axes: &[usize]| {
            let mut a = [false; AXES];
            for i in axes {
                a[*i] = true;
            }
            Some(a)
        };
        assert_eq!(machine_axes("G53 G0 Z0"), only(&[2]));
        assert_eq!(machine_axes("g53g0x1y2"), only(&[0, 1]));
        assert_eq!(machine_axes("N10 G90 G53 G1 X5 Z-2 F100"), only(&[0, 2]));
        assert_eq!(machine_axes("G53 G0 X1 ; Z5"), only(&[0]));
        assert_eq!(machine_axes("G53 (Y3) G0 A10"), only(&[3]));
        assert_eq!(machine_axes("G53"), only(&[]));
        for l in [
            "G0 X1",
            "G54 G0 X1 Y2",
            "G53.1 X1",
            "(G53 G0 Z0)",
            "; G53 G0 Z0",
            "G530 X1",
            "M3 S1000",
            "",
        ] {
            assert_eq!(machine_axes(l), None, "{l}");
        }
    }

    #[test]
    fn the_guard_refuses_a_move_in_machine_coordinates_on_a_marlin_that_was_not_homed_and_it_trips_nothing(
    ) {
        let mut g = marlin_guarded();
        assert_eq!(g.untrusted_axes()[..3], [true; 3]);
        let r = g.send_line("G53 G0 Z0");
        assert!(refused_for_position(&r), "{r:?}");
        assert_eq!(g.events, vec!["refused position_untrusted".to_string()]);
        assert!(g.tripped().is_none(), "a refusal is not a stop");
        // what does not depend on the position goes
        assert!(!refused_for_position(&g.send_line("G90")));
        assert!(!refused_for_position(&g.send_line("G54 G0 X1")));
        assert_eq!(g.take_events().len(), 1);
    }

    #[test]
    fn the_refusal_has_a_stable_code_and_a_text_in_every_language() {
        let mut g = marlin_guarded();
        let Err(Error::Refused(text)) = g.send_line("G53 G0 Z0") else {
            panic!("it was not refused");
        };
        assert!(text.starts_with("guard.position_untrusted: "), "{text}");
        let mut seen = Vec::new();
        for lang in crate::ctltext::LANGS {
            let words = event_text("refused position_untrusted", lang).expect(lang);
            assert_eq!(words, Guard::PositionUntrusted.text(lang));
            seen.push(words);
        }
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), 8, "the eight languages say it differently");
    }

    #[test]
    fn homing_gives_the_belief_back_and_the_same_line_goes() {
        let mut g = marlin_guarded();
        assert!(refused_for_position(&g.send_line("G53 G0 Z0")));
        g.command(Command::Home(vec![])).unwrap();
        assert_eq!(g.untrusted_axes(), [false; AXES]);
        let r = g.send_line("G53 G0 Z0");
        assert!(!refused_for_position(&r), "{r:?}");
        g.take_events();
        // a stop of the machine loses the place again, and the refusal comes back until the next homing
        let _ = g.command(Command::Stop);
        assert_eq!(g.untrusted_axes()[..3], [true; 3]);
        assert!(refused_for_position(&g.send_line("G53 G0 Z0")));
    }

    #[test]
    fn a_g92_after_the_homing_is_followed_and_before_it_leaves_that_axis_refused() {
        let mut g = marlin_guarded();
        g.command(Command::Home(vec![])).unwrap();
        g.send_line("G92 X5").unwrap();
        assert_eq!(
            g.untrusted_axes(),
            [false; AXES],
            "followed after the homing"
        );
        assert!(!refused_for_position(&g.send_line("G53 G0 X1")));
        // before the first homing the shift cannot be told from the position of the home
        let mut g = marlin_guarded();
        g.send_line("G1 X50 F600").unwrap();
        g.send_line("G92 X0").unwrap();
        g.command(Command::Home(vec![])).unwrap();
        assert_eq!(g.untrusted_axes()[..3], [true, false, false]);
        assert!(refused_for_position(&g.send_line("G53 G0 X1")));
        assert!(!refused_for_position(&g.send_line("G53 G0 Y1 Z1")));
    }

    #[test]
    fn the_guard_passes_on_what_the_controller_says_about_its_position() {
        let mut g = marlin_guarded();
        assert_eq!(g.machine_trusted()[..3], [false; 3]);
        g.command(Command::Home(vec![])).unwrap();
        assert_eq!(g.machine_trusted()[..3], [true; 3]);
        // the guard that the session and the window share passes it on too
        let mut h = GuardHandle::new(Box::new(marlin()), GuardCfg::default());
        assert_eq!(h.machine_trusted()[..3], [false; 3]);
        assert!(refused_for_position(&h.send_line("G53 G0 Z0")));
        h.command(Command::Home(vec![])).unwrap();
        assert_eq!(h.machine_trusted()[..3], [true; 3]);
        assert!(!refused_for_position(&h.send_line("G53 G0 Z0")));
    }

    #[test]
    fn a_controller_that_reports_its_own_position_is_always_believed() {
        let mut g = guarded(vec![]);
        assert_eq!(g.untrusted_axes(), [false; AXES]);
        assert_eq!(g.machine_trusted(), [true; AXES]);
        assert!(!refused_for_position(&g.send_line("G53 G0 Z0")));
        assert!(g.events.is_empty());
    }

    #[test]
    fn the_switch_lets_a_move_in_machine_coordinates_go_as_it_did_before() {
        let cfg = GuardCfg {
            refuse_untrusted_position: false,
            ..GuardCfg::default()
        };
        assert!(GuardCfg::default().refuse_untrusted_position);
        let mut g = Guarded::new(marlin(), cfg);
        let r = g.send_line("G53 G0 Z0");
        assert!(!refused_for_position(&r), "{r:?}");
        assert!(g.events.is_empty());
        // the controller still says what it says
        assert_eq!(g.machine_trusted()[..3], [false; 3]);
    }
}
