// =============================================================================
// EH3D-PHOENIX-CNC - src/session.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! What a machine-control program does with a controller: show where the machine is, move it by hand, zero it, send a line, and run a
//! program that can be paused, stopped and cut by the emergency stop. It knows nothing of the window, so it is tested on the simulated
//! controller.
//!
//! The lines of a program are sent by a thread of their own (the emitter), because a controller can take a long time to answer a line
//! (GRBL answers `ok` only when its buffer has room, which with a long move in front can be minutes). The window never waits for it: it
//! asks for the next lines with [`Session::pump_async`] and looks at what was done, and the pause, the stop and the emergency stop go
//! to the controller out of turn through its urgent channel, so they are heard while a line is still waiting for its `ok`. What the
//! window shows meanwhile is the report the controller reads while it waits (a status request sent out of turn), or the last status
//! until one comes.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use eh3d_controller::urgent::{Urgent, UrgentChannel};
use eh3d_controller::{Command, Controller, Error, Family, State, Status, AXES};

use crate::gcode::{end_position, words, Modal};
use crate::heightmap::HeightMap;
use crate::jog::{limit_step, Step as JogStep};
use crate::logwords::{self, Lg};
use crate::motioncfg::{AutolevelCfg, SetterCfg};
use crate::probe::{grid_script, z_touch_off_lines, z_touch_off_lines_marlin, Act, ProbeCfg};

#[path = "session_lift.rs"]
mod lift;
pub use lift::LiftCfg;

/// The jog steps offered, in mm.
pub const STEPS: [f64; 5] = [0.01, 0.1, 1.0, 10.0, 100.0];

/// The mark of a pause (in seconds) inside the lines that put the controller back in its state.
const WAIT_MARK: &str = "@wait ";

/// How often the report of a controller that is busy with a line is asked for out of turn.
const LIVE_EVERY: Duration = Duration::from_millis(200);

/// How often a controller with nothing to do is asked how it is while a window looks at the session; a slow answer makes it wider.
const IDLE_EVERY: Duration = Duration::from_millis(300);

/// How long after a pause that asks for the spindle to stop the controller has to say that it is in its door state.
const DOOR_WAIT: Duration = Duration::from_secs(3);

/// A controller that can be handed to the thread of the emitter.
pub type BoxedController = Box<dyn Controller + Send>;

/// One thing the emitter does with the controller.
#[derive(Debug, Clone, PartialEq)]
enum Step {
    /// Sends a line and waits for the controller to take it.
    Line(String),
    /// An empty line or a comment: it counts as sent and nothing goes out.
    Skip,
    /// Waits this many seconds (cut short by a stop).
    Wait(f64),
    /// Tells the controller to go on after a hold.
    Resume,
    /// Reads the machine Z where the probe stands and keeps it (the height of a contact of a grid).
    Sample,
    /// An order of the operator (homing, zero, unlock).
    Order(Command),
}

/// What a batch of steps came to: how many were done and why it stopped early, if it did.
struct Outcome {
    done: usize,
    error: Option<Error>,
}

/// What follows when a batch ends well.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Then {
    /// Lines of the program: `ends` is that the program has no more lines after them.
    Program {
        ends: bool,
    },
    /// The controller is back in the state of the program and goes on.
    Resumed,
    /// The controller is back in the state of the program and waits for the operator to lower the tool.
    Positioned,
    /// The cycle of the Z probe.
    Probed,
    /// The grid of the height map: when it ends well the map is built from the heights read.
    Grid {
        area: [f64; 4],
        nx: usize,
        ny: usize,
    },
    /// The touch on the tool setter: when it ends well the length of the tool is worked out from the height read.
    Setter {
        cfg: SetterCfg,
    },
    /// The lift pause (see `session_lift.rs`): the moves already sent ended, the tool went up, the spindle runs again, the tool is down.
    Drained,
    Lifted,
    Spun,
    Lowered,
    /// An order of the operator (homing, a typed line, a macro, the zero).
    Order,
}

/// A batch the emitter is working on.
struct InFlight {
    rx: Receiver<Outcome>,
    steps: Vec<Step>,
    /// How many steps have been taken into account (the codes in force, the next line).
    applied: usize,
    /// Each step done is a line of the program.
    advances: bool,
    then: Then,
    /// The controller was in inches before a probe cycle, which runs in millimetres.
    inches_before: bool,
    /// How many of the first steps are not lines of the program (the modes set before its first line).
    lead: usize,
    /// What was asked, for the log, when the batch is an order of the operator.
    what: &'static str,
}

/// The last move of a resumed program: lowering the tool to where the program had it, at a cutting feed, once the operator says so.
#[derive(Debug, Clone, PartialEq)]
struct Descent {
    lines: Vec<String>,
    text: String,
}

pub struct Session {
    controller: Arc<Mutex<BoxedController>>,
    /// The family of the controller, and the language its errors are told in (the numbers of Klipper have words of their own).
    family: Family,
    lang: String,
    /// The way in for the bytes that cannot wait (see `eh3d_controller::urgent`); `None` when the controller has none.
    urgent: Option<UrgentChannel>,
    /// The emitter stops before its next step while this is set (a pause, a stop).
    halt: Arc<AtomicBool>,
    /// How many steps of the batch in flight are done.
    progress: Arc<AtomicUsize>,
    inflight: Option<InFlight>,
    /// When the status was last asked while a line waits for its `ok`, or while a door state is awaited.
    live_asked: Option<Instant>,
    /// The controller was opened with the pause that also stops the spindle and the coolant (the safety door of GRBL).
    pub spindle_stop_on_pause: bool,
    /// The keep-out boxes the way back to a resumed program is tested against, and their margin.
    pub return_boxes: Vec<crate::boxes::KeepOut>,
    pub return_margin: f64,
    /// The safe height of the moves back that wait to be made.
    resume_safe_z: f64,
    /// The pause lifts the tool and stops the spindle (`grbl_lift_on_pause`); `None`, the default, is the ordinary pause.
    pub lift_on_pause: Option<LiftCfg>,
    /// Where the lift pause is, while there is one.
    lift: Option<lift::Lift>,
    /// A pause sent out of turn asked for the spindle to stop: the controller has until then to say that it is in its door state.
    door_due: Option<Instant>,
    /// A stop or an emergency stop was asked while a batch was in flight: the line it cuts short is not a failure.
    aborted: bool,
    /// How many times a stop or an emergency stop was asked.
    halts: u64,
    pub status: Status,
    pub program: Vec<String>,
    /// The next line of the program to send.
    pub next: usize,
    pub running: bool,
    pub paused: bool,
    /// What was said between the program and the controller, the oldest first.
    pub log: Vec<String>,
    /// How many lines were dropped from the front of `log` to keep it short, so a reader can tell where it was.
    pub log_dropped: usize,
    pub step_mm: f64,
    pub feed_mm_min: f64,
    /// The codes in force, from the lines the controller took.
    pub modal: Modal,
    /// The zero of the operator, apart from the work zero: a position of the machine the operator chose to measure from.
    pub operator_zero: [f64; AXES],
    /// The lines that put the controller back in the state the program had reached; they go out when a program that was left in the middle is resumed.
    pub resume_preamble: Vec<String>,
    /// The tool is lowered to where the program had it only when the operator presses Start a second time.
    resume_descent: Option<Descent>,
    /// The feed (mm/min) of that descent when the program had set none.
    pub resume_plunge_feed_mm_min: f64,
    /// The longest travel of X, Y and Z (mm) the controller said it has (GRBL `$130` to `$132`); `None` when it was not asked or did not say.
    pub controller_travel: Option<[f64; 3]>,
    /// The controller was asked for its travel already.
    pub travel_asked: bool,
    /// Lines that start with `$` (settings and commands of the controller) are sent when the program has them; off by default, and then the program stops at such a line.
    pub allow_system_lines: bool,
    /// The travel of X, Y and Z in the coordinates of the machine: a step of the jog that would pass it is refused whole (`None`: no limit).
    pub soft_limits: Option<[(f64, f64); 3]>,
    /// The soft limits hold only after the machine was homed (before that its coordinates mean nothing).
    pub limits_need_homing: bool,
    /// The machine was homed, and nothing since (reset, alarm, stop, lost link, failed homing) took the homing away.
    homed: bool,
    /// The homing was there and something took it away: going on after a stop asks for a second Start.
    homing_lost: bool,
    /// Something was moved or typed by hand during the pause: going on asks for a second Start.
    moved_in_pause: bool,
    /// The height map measured with the probe, and the program as it was before the map corrected it (to put it back).
    pub height_map: Option<HeightMap>,
    uncorrected: Option<Vec<String>>,
    /// The heights the emitter read during a grid.
    samples: Arc<Mutex<Vec<f64>>>,
    /// The axis and the direction (+1 or -1) of the jog that may still be moving: a jog in another direction cancels it first.
    last_jog: Option<(usize, i8)>,
    /// A jog that crosses the last one (another axis, or the other way) cancels the move in progress first; off, the order goes as it is.
    pub cancel_crossing_jog: bool,
    /// The length of the tool the last measure on the tool setter gave (mm), until the operator writes it into the table or drops it.
    pub setter_length: Option<f64>,
    /// The work zero was shifted by hand (`G92`, typed or by the zero button): a reset of the controller would take the shift away.
    pub hand_shift: bool,
    /// What depends on the machine position is refused while the controller cannot vouch for it (`guard_refuse_untrusted_position`).
    pub refuse_untrusted: bool,
    /// A window looks at this session: homing, typed lines and the other orders that wait for an answer go out by the thread of the
    /// emitter, so the stop is heard meanwhile, and a controller with nothing to do is asked how it is every so often.
    pub live: bool,
    /// When the idle controller was last asked, and how long to leave it.
    polled: Option<(Instant, Duration)>,
    /// The idle controller did not answer: it is not asked again until it answers something else.
    poll_dead: bool,
    /// The modes the check of a program supposes are still to be set before its first line.
    prelude_due: bool,
    /// A stop of a Marlin still has to turn the spindle and the coolant off.
    off_due: bool,
    /// The program stopped at a line it could not go past: the spindle is stopped once the lines before it have ended.
    leave_due: bool,
}

/// The travel the summary and the refusal use: where the settings put it, shortened to the longest travel the controller reports when that is
/// smaller (the start of each axis stays as the settings have it).
pub fn effective_travel(
    configured: [(f64, f64); 3],
    controller: Option<[f64; 3]>,
) -> [(f64, f64); 3] {
    let mut out = configured;
    if let Some(c) = controller {
        for (i, (lo, hi)) in out.iter_mut().enumerate() {
            if c[i].is_finite() && c[i] > 0.0 {
                *hi = (*hi).min(*lo + c[i]);
            }
        }
    }
    out
}

/// Whether a line typed by the operator homes all the axes: `$H` on the GRBL family, a bare `G28` on Marlin and Klipper (on GRBL `G28`
/// only goes to a stored position, and a `G28` that names axes homes a part of the machine).
fn is_homing_line(family: Family, line: &str) -> bool {
    let line = line.split([';', '(']).next().unwrap_or("").trim();
    match family {
        Family::Grbl | Family::GrblHal | Family::FluidNc => line.eq_ignore_ascii_case("$H"),
        Family::Marlin | Family::Klipper => line.eq_ignore_ascii_case("G28"),
        _ => false,
    }
}

/// Waits `seconds`, in short slices, and gives up as soon as `halt` is set. Says whether the wait was completed.
fn wait_unless_halted(seconds: f64, halt: &AtomicBool) -> bool {
    let seconds = if seconds.is_finite() {
        seconds.clamp(0.0, 120.0)
    } else {
        0.0
    };
    let end = std::time::Instant::now() + Duration::from_secs_f64(seconds);
    while std::time::Instant::now() < end {
        if halt.load(Ordering::SeqCst) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    !halt.load(Ordering::SeqCst)
}

/// The work of the emitter: the steps one after the other, until they end, one fails or `halt` is set.
fn run_steps(
    controller: &Mutex<BoxedController>,
    steps: &[Step],
    halt: &AtomicBool,
    progress: &AtomicUsize,
    samples: &Mutex<Vec<f64>>,
) -> Outcome {
    let mut c = controller.lock().unwrap_or_else(PoisonError::into_inner);
    for (i, step) in steps.iter().enumerate() {
        if halt.load(Ordering::SeqCst) {
            return Outcome {
                done: i,
                error: None,
            };
        }
        let result = match step {
            Step::Skip => Ok(()),
            Step::Order(command) => c.command(command.clone()),
            Step::Line(line) => c.send_line(line),
            Step::Wait(seconds) => {
                if !wait_unless_halted(*seconds, halt) {
                    return Outcome {
                        done: i,
                        error: None,
                    };
                }
                Ok(())
            }
            Step::Resume => c.command(Command::Resume),
            Step::Sample => c.status().map(|s| {
                samples
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(s.machine_mm[2]);
            }),
        };
        match result {
            Ok(()) => progress.store(i + 1, Ordering::SeqCst),
            Err(e) => {
                return Outcome {
                    done: i,
                    error: Some(e),
                }
            }
        }
    }
    Outcome {
        done: steps.len(),
        error: None,
    }
}

impl Session {
    pub fn new(controller: BoxedController) -> Self {
        let urgent = controller.urgent_channel();
        let family = controller.family();
        let mut s = Session {
            controller: Arc::new(Mutex::new(controller)),
            family,
            lang: "en".to_string(),
            urgent,
            halt: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(AtomicUsize::new(0)),
            inflight: None,
            live_asked: None,
            spindle_stop_on_pause: false,
            return_boxes: Vec::new(),
            return_margin: 0.0,
            resume_safe_z: 0.0,
            lift_on_pause: None,
            lift: None,
            door_due: None,
            aborted: false,
            halts: 0,
            status: Status::default(),
            program: Vec::new(),
            next: 0,
            running: false,
            paused: false,
            log: Vec::new(),
            log_dropped: 0,
            step_mm: 1.0,
            feed_mm_min: 600.0,
            modal: Modal::default(),
            operator_zero: [0.0; AXES],
            resume_preamble: Vec::new(),
            resume_descent: None,
            resume_plunge_feed_mm_min: 100.0,
            controller_travel: None,
            travel_asked: false,
            allow_system_lines: false,
            soft_limits: None,
            limits_need_homing: false,
            homed: false,
            homing_lost: false,
            moved_in_pause: false,
            height_map: None,
            uncorrected: None,
            samples: Arc::new(Mutex::new(Vec::new())),
            last_jog: None,
            cancel_crossing_jog: true,
            setter_length: None,
            hand_shift: false,
            refuse_untrusted: true,
            live: false,
            polled: None,
            poll_dead: false,
            prelude_due: false,
            off_due: false,
            leave_due: false,
        };
        s.refresh();
        s
    }

    fn ctl(&self) -> MutexGuard<'_, BoxedController> {
        self.controller
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// A message of the log in the language of the window.
    fn tell<S: AsRef<str>>(&mut self, message: Lg, args: &[S]) {
        let line = logwords::say(&self.lang, message, args);
        self.say(line);
    }

    /// A message of the log about something that was asked (`jog`, `probe`...), with both in the language of the window.
    fn tell_about(&mut self, message: Lg, what: &str) {
        let what = logwords::what(&self.lang, what);
        self.tell(message, &[what]);
    }

    /// A message of the log with no holes.
    fn note(&mut self, message: Lg) {
        self.tell(message, &[] as &[&str]);
    }

    /// The reason of a probe, a tool setter or a height map that failed, after the name of what was asked.
    fn trouble(&mut self, what: &str, why: &str) {
        let why = logwords::reason(&self.lang, why);
        let what = logwords::what(&self.lang, what);
        self.say(format!("{what}: {why}"));
    }

    fn say(&mut self, line: impl Into<String>) {
        self.log.push(line.into());
        if self.log.len() > 500 {
            self.log.drain(..100);
            self.log_dropped += 100;
        }
    }

    /// What went wrong stops a program that is running, and is written in the log.
    fn failed(&mut self, what: &str, e: Error) {
        // a lost link, a silence and an alarm leave the position unknown
        if matches!(e, Error::Link(_) | Error::Timeout | Error::Alarm(_)) {
            self.lose_homing();
        }
        let what = logwords::what(&self.lang, what);
        let text = if self.family == Family::Klipper {
            crate::ctltext::explain_error(self.family, &e, &self.lang)
        } else {
            e.to_string()
        };
        self.say(format!("{what}: {text}"));
        self.running = false;
        self.paused = false;
        self.lift = None;
    }

    /// The language of the log (the code of the window; English for one the tables do not have).
    pub fn set_lang(&mut self, code: &str) {
        if self.lang != code {
            self.lang = code.to_string();
        }
    }

    /// The emitter is sending lines: the controller is not free for anything else but the urgent bytes.
    pub fn busy(&self) -> bool {
        self.inflight.is_some()
    }

    /// Says (in the log) that the controller is busy, and tells so.
    fn refuse_busy(&mut self, what: &str) -> bool {
        if self.inflight.is_some() {
            self.tell_about(Lg::Busy, what);
            true
        } else {
            false
        }
    }

    /// Asks the controller how it is. While the emitter works the controller is not asked in the usual way: a status request goes out of
    /// turn, the report that comes back while the line waits for its `ok` replaces the status, and until one comes the window keeps the
    /// last status.
    pub fn refresh(&mut self) {
        if self.inflight.is_some() {
            self.live_status();
            return;
        }
        self.confirm_status();
    }

    /// Asks the controller how it is and says whether it answered; while the emitter works it is not asked and the answer is `false`.
    pub fn confirm_status(&mut self) -> bool {
        if self.inflight.is_some() {
            return false;
        }
        let r = self.ctl().status();
        match r {
            Ok(s) => {
                self.take_status(s);
                true
            }
            Err(e) => {
                self.lose_homing();
                self.failed("status", e);
                false
            }
        }
    }

    /// Whether the spindle may be turning: the controller reports a speed, or it is a family whose report does not say what a typed or a
    /// program line did and the last spindle code taken turns it on.
    pub fn spindle_may_turn(&self) -> bool {
        self.status.spindle_rpm > 0.0
            || (matches!(self.family, Family::Marlin | Family::Klipper) && self.modal.spindle != 5)
    }

    /// Nothing runs or waits, nothing is being sent, no axis moves and the spindle is off (a controller in alarm was stopped).
    pub fn at_rest(&self) -> bool {
        !self.running
            && !self.paused
            && !self.busy()
            && (self.status.state == State::Alarm
                || (!matches!(
                    self.status.state,
                    State::Run | State::Jog | State::Hold | State::Home | State::Door
                ) && !self.spindle_may_turn()))
    }

    /// Keeps a status the controller gave.
    fn take_status(&mut self, s: Status) {
        // an alarm may have lost the position
        if s.state == State::Alarm {
            self.lose_homing();
        }
        if !matches!(s.state, State::Jog | State::Run) {
            self.last_jog = None;
        }
        self.poll_dead = false;
        self.status = s;
    }

    /// The status of a controller that is busy with a line: takes the report that has come and asks for the next one out of turn.
    fn live_status(&mut self) {
        let Some(channel) = self.urgent.clone() else {
            return;
        };
        if let Some(report) = channel.take_report() {
            self.take_status(report);
        }
        if self.live_asked.is_none_or(|at| at.elapsed() >= LIVE_EVERY) {
            channel.send(Urgent::Status);
            self.live_asked = Some(Instant::now());
        }
    }

    /// Looks whether the controller said that it is in its door state after a pause sent out of turn, and says so when it did not.
    fn check_door(&mut self) {
        let Some(due) = self.door_due else {
            return;
        };
        if self.status.state == State::Door {
            self.door_due = None;
        } else if Instant::now() >= due {
            self.door_due = None;
            self.note(Lg::SpindleNotStopped);
        }
    }

    /// The program runs but the controller stands in its door state (a resume given before the door state was complete, or a safety door
    /// of the machine): a start gives the resume again.
    pub fn held_at_door(&self) -> bool {
        self.running && !self.paused && self.status.state == State::Door
    }

    /// The controller has an input for a probe (the probe, the height map and the tool setter need one). A controller that is busy sending
    /// answers no, to be asked again.
    pub fn has_probe(&self) -> bool {
        self.inflight.is_none() && self.ctl().capabilities().probe
    }

    pub fn alarm(&self) -> bool {
        self.status.state == State::Alarm
    }

    /// Moves an axis by one step, in the direction `dir` (1 or -1).
    pub fn jog(&mut self, axis: usize, dir: f64) {
        if self.running && !self.paused {
            self.note(Lg::JogRunning);
            return;
        }
        if self.refuse_busy("jog") {
            return;
        }
        let mut distance_mm = dir * self.step_mm;
        // limits that wait for the homing hold only while it is known: by this program, and by the controller for this axis (a Marlin
        // whose motors were freed, or a Klipper that restarted, no longer knows where it is)
        let mut holds = !self.limits_need_homing || self.homed;
        if self.limits_need_homing && self.homed && axis < 3 && !self.ctl().machine_trusted()[axis]
        {
            holds = false;
            if self.soft_limits.is_some() {
                self.note(Lg::HomingLost);
            }
        }
        if let (Some(limits), true, true) = (self.soft_limits, axis < 3, holds) {
            // the limits are in the coordinates of the machine: where the controller cannot say where the axis is, they say nothing
            if !self.position_trusted()[axis] {
                self.note(Lg::JogUntrusted);
                return;
            }
            match limit_step(self.status.machine_mm[axis], distance_mm, limits[axis]) {
                JogStep::Go(d) => distance_mm = d,
                JogStep::Past(room) => {
                    self.tell(
                        Lg::JogPast,
                        &[format!("{distance_mm:.3}"), format!("{room:.3}")],
                    );
                    return;
                }
                JogStep::Refuse => {
                    self.note(Lg::JogEnd);
                    return;
                }
            }
        }
        // two jogs that cross (X+ and then Y+ while the first still moves) are normal for a person; the guard takes a second, different move
        // order while one is active for a fault, so the move in progress is cancelled before the new one is given
        let way = (axis, if distance_mm < 0.0 { -1i8 } else { 1 });
        if self.cancel_crossing_jog
            && matches!(self.status.state, State::Jog | State::Run)
            && self.last_jog.is_some_and(|prev| prev != way)
        {
            let stop = self.ctl().command(Command::JogStop);
            if let Err(e) = stop {
                self.failed("jog", e);
                self.refresh();
                return;
            }
        }
        self.last_jog = Some(way);
        self.hand_move();
        let command = Command::Jog {
            axis,
            distance_mm,
            feed_mm_min: self.feed_mm_min,
        };
        let r = self.ctl().command(command);
        if let Err(e) = r {
            self.failed("jog", e);
        }
        self.refresh();
    }

    /// Gives an order to the controller; says whether it was taken.
    fn order(&mut self, what: &str, command: Command) -> bool {
        if self.refuse_busy(what) {
            return false;
        }
        let r = self.ctl().command(command);
        let taken = r.is_ok();
        if let Err(e) = r {
            self.failed(what, e);
        }
        self.refresh();
        taken
    }

    /// Sends a line of the program's own making (a move to a stored position, to the zero) and keeps what it sets.
    fn own_line(&mut self, what: &'static str, line: &str) {
        if self.refuse_busy(what) {
            return;
        }
        self.hand_move();
        if self.live {
            self.post_order(what, vec![Step::Line(line.to_string())]);
            return;
        }
        let r = self.ctl().send_line(line);
        match r {
            Ok(()) => {
                self.modal.apply(line);
                self.note_shift(line);
            }
            Err(e) => self.failed(what, e),
        }
        self.refresh();
    }

    /// Goes to the position stored with `G28` (the first one).
    pub fn go_g28(&mut self) {
        self.own_line("G28", "G28");
    }

    /// Goes to the position stored with `G30` (the second one).
    pub fn go_g30(&mut self) {
        self.own_line("G30", "G30");
    }

    /// Goes to the work zero in X and Y.
    pub fn go_zero_xy(&mut self) {
        self.own_line("go to zero", "G90 G0 X0 Y0");
    }

    /// Goes to the work zero in Z.
    pub fn go_zero_z(&mut self) {
        self.own_line("go to zero", "G90 G0 Z0");
    }

    /// Makes the work position here zero on these axes only.
    pub fn zero_axes(&mut self, axes: &[usize]) {
        self.zero_work(axes);
    }

    /// Makes the position here the zero of the work system in use. The order of a GRBL controller writes `G54` only, so with another system
    /// (`G55` to `G59`) the line that names the one in use (`P0`) is sent instead. On Marlin and Klipper the zero is a shift (`G92`) that a
    /// reset takes away, which is kept in mind.
    fn zero_work(&mut self, axes: &[usize]) {
        let grbl = matches!(
            self.family,
            Family::Grbl | Family::GrblHal | Family::FluidNc
        );
        if grbl && self.modal.wcs != 54 {
            let words: String = axes
                .iter()
                .filter_map(|&a| ['X', 'Y', 'Z', 'A', 'B', 'C'].get(a))
                .map(|letter| format!(" {letter}0"))
                .collect();
            self.own_line("zero", &format!("G10 L20 P0{words}"));
            return;
        }
        self.hand_move();
        if self.live {
            if !self.refuse_busy("zero") {
                self.post_order("zero", vec![Step::Order(Command::ZeroWork(axes.to_vec()))]);
            }
            return;
        }
        if self.order("zero", Command::ZeroWork(axes.to_vec()))
            && matches!(self.family, Family::Marlin | Family::Klipper)
        {
            self.hand_shift = true;
        }
    }

    /// Keeps in mind a shift of the zero (`G92`) given by hand: a reset of the controller takes it away, and no line of the program
    /// gives it back.
    fn note_shift(&mut self, line: &str) {
        for (letter, v) in words(line) {
            if letter != 'G' {
                continue;
            }
            match (v * 10.0).round() as i32 {
                920 | 923 => self.hand_shift = true,
                921 | 922 => self.hand_shift = false,
                _ => {}
            }
        }
    }

    /// Which of X, Y and Z the controller vouches for the machine position of (`Controller::machine_trusted`, which the guard passes on).
    /// All of them when the switch `guard_refuse_untrusted_position` is off, and while the controller is busy sending (it is not asked
    /// then: what looks here refuses a busy controller first).
    fn position_trusted(&self) -> [bool; 3] {
        if !self.refuse_untrusted || self.inflight.is_some() {
            return [true; 3];
        }
        let t = self.ctl().machine_trusted();
        [t[0], t[1], t[2]]
    }

    /// The number (from 1) of the first line of the program that moves, in the coordinates of the machine, an axis whose position the
    /// controller does not vouch for.
    fn first_untrusted_machine_move(&self) -> Option<usize> {
        let trusted = self.position_trusted();
        if trusted.iter().all(|t| *t) {
            return None;
        }
        self.program
            .iter()
            .position(|line| {
                crate::guard::machine_axes(line).is_some_and(|named| {
                    named
                        .iter()
                        .zip(trusted.iter())
                        .any(|(named, trusted)| *named && !*trusted)
                })
            })
            .map(|i| i + 1)
    }

    /// Makes the operator's position here zero on these axes.
    pub fn zero_operator(&mut self, axes: &[usize]) {
        for &a in axes {
            if a < AXES {
                self.operator_zero[a] = self.status.machine_mm[a];
            }
        }
    }

    /// Where the machine is measured from the operator's zero.
    pub fn operator_mm(&self) -> [f64; AXES] {
        let mut o = [0.0; AXES];
        for (i, v) in o.iter_mut().enumerate() {
            *v = self.status.machine_mm[i] - self.operator_zero[i];
        }
        o
    }

    /// Tells the controller the limits of the travel of X, Y and Z (mm); the other axes are left as they are. Says whether the controller
    /// took them: one that keeps its own limits does not.
    pub fn set_travel(&mut self, xyz: [(f64, f64); 3]) -> bool {
        if self.refuse_busy("travel") {
            return false;
        }
        let mut all = [(0.0, 0.0); AXES];
        all[..3].copy_from_slice(&xyz);
        let ok = self.ctl().set_travel(all);
        if !ok {
            self.note(Lg::TravelKeeps);
        }
        ok
    }

    /// Asks the controller for its longest travel and keeps the answer; it says in the log what it took: the smaller of this and the settings,
    /// or the settings alone when the controller does not give it or does not answer.
    pub fn read_controller_travel(&mut self) -> Option<[f64; 3]> {
        if self.refuse_busy("travel") {
            return self.controller_travel;
        }
        self.travel_asked = true;
        self.controller_travel = None;
        let r = self.ctl().max_travel();
        match r {
            Ok(Some(t)) => {
                self.tell(Lg::TravelAllows, &t.map(|v| format!("{v:.1}")));
                self.controller_travel = Some(t);
            }
            Ok(None) => self.note(Lg::TravelNotGiven),
            Err(e) => self.tell(Lg::TravelSilent, &[e.to_string()]),
        }
        self.controller_travel
    }

    /// Stores the place where the machine is as `G28` or `G30`.
    pub fn store_position(&mut self, which: u8) {
        let line = if which == 28 { "G28.1" } else { "G30.1" };
        self.own_line(line, line);
    }

    pub fn spindle(&mut self, rpm: Option<f64>) {
        match rpm {
            Some(r) => self.own_line("spindle", &format!("M3 S{r:.0}")),
            None => self.own_line("spindle", "M5"),
        }
    }

    pub fn coolant(&mut self, on: bool) {
        self.own_line("coolant", if on { "M8" } else { "M9" });
    }

    /// The next line to send is the first again.
    pub fn rewind(&mut self) {
        self.running = false;
        self.paused = false;
        self.lift = None;
        self.next = 0;
    }

    /// Takes the program away.
    pub fn clear_program(&mut self) {
        self.load("");
    }

    pub fn home(&mut self) {
        if self.refuse_busy("home") {
            return;
        }
        self.hand_move();
        if self.live {
            self.post_order("home", vec![Step::Order(Command::Home(Vec::new()))]);
            return;
        }
        let r = self.ctl().command(Command::Home(Vec::new()));
        match r {
            Ok(()) => self.homed = true,
            Err(e) => {
                self.lose_homing();
                self.failed("home", e)
            }
        }
        self.refresh();
    }

    /// Whether the machine was homed and nothing since took the homing away.
    pub fn homed(&self) -> bool {
        self.homed
    }

    /// Forgets the homing. When the limits of the jog were waiting for it, the log says that they no longer hold.
    pub fn lose_homing(&mut self) {
        if !std::mem::take(&mut self.homed) {
            return;
        }
        self.homing_lost = true;
        if self.limits_need_homing && self.soft_limits.is_some() {
            self.note(Lg::HomingLost);
        }
    }

    /// Keeps in mind that the machine was touched by hand while the program waited paused.
    fn hand_move(&mut self) {
        if self.paused {
            self.moved_in_pause = true;
        }
    }

    /// Makes the work position here zero on X, Y and Z.
    pub fn zero(&mut self) {
        self.zero_work(&[0, 1, 2]);
    }

    pub fn unlock(&mut self) {
        if self.live {
            if !self.refuse_busy("unlock") {
                self.post_order("unlock", vec![Step::Order(Command::Unlock)]);
            }
            return;
        }
        self.order("unlock", Command::Unlock);
    }

    /// Hands an order of the operator to the emitter.
    fn post_order(&mut self, what: &'static str, steps: Vec<Step>) {
        self.post(steps, false, Then::Order);
        if let Some(f) = self.inflight.as_mut() {
            f.what = what;
        }
    }

    /// Sends several typed lines one after the other (a macro) by the emitter; the first one the controller refuses ends it. Says whether
    /// they were handed over.
    pub fn mdi_lines(&mut self, lines: &[String]) -> bool {
        let lines: Vec<String> = lines
            .iter()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        for line in &lines {
            self.say(format!("> {line}"));
        }
        if self.refuse_busy("mdi") {
            return false;
        }
        for (n, line) in lines.iter().enumerate() {
            if let Some(code) = crate::cycles::spindle_cycle(line) {
                self.tell(Lg::SpindleCycle, &[(n + 1).to_string(), code.to_string()]);
                return false;
            }
        }
        self.hand_move();
        self.post_order("mdi", lines.into_iter().map(Step::Line).collect());
        true
    }

    /// Puts an urgent byte in the way in of the controller, which sends it without waiting for the line in progress. Says whether it could.
    fn send_urgent(&mut self, what: &str, u: Urgent) -> bool {
        let channel = self.urgent.clone();
        match channel {
            Some(c) => {
                c.send(u);
                true
            }
            None => {
                self.tell_about(Lg::NoUrgent, what);
                false
            }
        }
    }

    /// How many times a stop or an emergency stop was asked since the session began.
    pub fn halts(&self) -> u64 {
        self.halts
    }

    /// Stops everything at once; the controller stays in alarm until it is unlocked. It does not wait for the line that is waiting for its `ok`.
    pub fn estop(&mut self) {
        self.halts += 1;
        self.lose_homing();
        self.running = false;
        self.paused = false;
        self.lift = None;
        self.door_due = None;
        self.resume_preamble.clear();
        self.resume_descent = None;
        self.halt.store(true, Ordering::SeqCst);
        self.off_due = false;
        if self.inflight.is_some() {
            self.aborted = true;
            self.send_urgent("emergency stop", Urgent::Reset);
        } else {
            self.order("emergency stop", Command::EmergencyStop);
        }
        self.note(Lg::Estop);
    }

    /// One line typed by the operator.
    pub fn mdi(&mut self, line: &str) {
        self.mdi_checked(line);
    }

    /// One line sent like a typed one, saying whether the controller took it (an empty line, a controller that is busy sending a program and a
    /// line the controller refuses give `false`). A macro stops at the first line that gives `false`.
    pub fn mdi_checked(&mut self, line: &str) -> bool {
        let line = line.trim();
        if line.is_empty() {
            return false;
        }
        self.say(format!("> {line}"));
        if self.refuse_busy("mdi") {
            return false;
        }
        if let Some(code) = crate::cycles::spindle_cycle(line) {
            self.tell(Lg::SpindleCycle, &["1".to_string(), code.to_string()]);
            return false;
        }
        self.hand_move();
        if self.live {
            self.post_order("mdi", vec![Step::Line(line.to_string())]);
            return true;
        }
        let r = self.ctl().send_line(line);
        let taken = r.is_ok();
        match r {
            Ok(()) => {
                self.modal.apply(line);
                self.note_shift(line);
                if is_homing_line(self.family, line) {
                    self.homed = true;
                }
                self.say("ok")
            }
            Err(e) => self.failed("mdi", e),
        }
        self.refresh();
        taken
    }

    /// Takes a program (the lines of a G-code file); a program that was running is stopped.
    pub fn load(&mut self, text: &str) {
        self.running = false;
        self.paused = false;
        self.lift = None;
        self.program = text.lines().map(|l| l.trim_end().to_string()).collect();
        self.uncorrected = None;
        self.next = 0;
    }

    /// The lines that bring a controller back to the state of the program at line `next`: units and absolute distances, the plane, the work
    /// coordinate system and the tool length offset in force, up to a safe Z, the spindle with the time to reach its speed, the coolant, over the
    /// point the program had reached, and then the modal state of the program (inches, the feed and the way of moving). The program is never in
    /// relative distances here: [`Session::resume_at_safe`] does not resume one.
    pub fn preamble_for(&self, next: usize, safe_z_mm: f64, spindle_wait_s: f64) -> Vec<String> {
        let m = &self.modal;
        // the tool length offset and the feed are written in the units of the lines that set them, not in the ones in force now
        let (feed_in_inches, offset_in_inches) =
            crate::startline::units_of_values(&self.program, next);
        let mut out = vec!["G21".to_string(), "G90".to_string()];
        if m.plane != 17 {
            out.push(format!("G{}", m.plane));
        }
        if m.wcs != 54 {
            out.push(format!("G{}", m.wcs));
        }
        if let Some(z) = m.tool_length {
            if offset_in_inches {
                out.push("G20".to_string());
            }
            out.push(format!("G43.1 Z{z}"));
            if offset_in_inches {
                out.push("G21".to_string());
            }
        }
        out.push(format!("G0 Z{safe_z_mm}"));
        if m.spindle != 5 {
            let speed = m.speed.map(|s| format!(" S{s}")).unwrap_or_default();
            out.push(format!("M{}{}", m.spindle, speed));
            if spindle_wait_s > 0.0 {
                out.push(format!("{WAIT_MARK}{spindle_wait_s}"));
            }
        }
        if m.coolant != 9 {
            out.push(format!("M{}", m.coolant));
        }
        if let Some(last) = end_position(&self.program[..next.min(self.program.len())]) {
            out.push(format!("G0 X{:.4} Y{:.4}", last.0, last.1));
        }
        if m.inches {
            out.push("G20".to_string());
        }
        if let Some(f) = m.feed {
            let units = |inches: bool| if inches { "G20" } else { "G21" }.to_string();
            if feed_in_inches == m.inches {
                out.push(format!("F{f}"));
            } else {
                out.extend([units(feed_in_inches), format!("F{f}"), units(m.inches)]);
            }
        }
        if m.motion == 1 {
            out.push("G1".to_string());
        }
        out
    }

    /// The move that takes the tool from the safe height down to where the program had it, at a cutting feed. `None` when the line the
    /// program goes on with has a Z of its own (it lowers the tool itself), or the program was not below the safe height.
    fn descent_for(&self, next: usize, safe_z_mm: f64) -> Option<Descent> {
        let next = next.min(self.program.len());
        let z = end_position(&self.program[..next])?.2;
        let line_has_z = self
            .program
            .get(next)
            .is_some_and(|l| words(l).iter().any(|&(c, _)| c == 'Z'));
        if line_has_z || z >= safe_z_mm - 1e-9 {
            return None;
        }
        let m = &self.modal;
        // the lines are in the units the preamble puts back
        let unit = if m.inches { 25.4 } else { 1.0 };
        let (feed_in_inches, _) = crate::startline::units_of_values(&self.program, next);
        let given = if feed_in_inches { 25.4 } else { 1.0 };
        // the way down is a plunge: never faster than the plunge feed, however fast the program cut
        let plunge = self.resume_plunge_feed_mm_min / unit;
        let cut = m.feed.map(|f| f * given / unit);
        let feed = cut.map_or(plunge, |f| f.min(plunge));
        let z_cmd = z / unit;
        let mut lines = vec![format!("G1 Z{z_cmd:.4} F{feed}")];
        // the cuts that follow go at the feed of the program again
        if let Some(f) = cut.filter(|f| *f > feed) {
            lines.push(format!("F{f}"));
        }
        if m.motion == 0 {
            lines.push("G0".to_string());
        }
        Some(Descent {
            lines,
            text: logwords::say(
                &self.lang,
                Lg::DescentWait,
                &[format!("{z:.3}"), feed.to_string()],
            ),
        })
    }

    /// Why the program cannot go on from line `next` after the controller was stopped or reset; `None` when its state can be rebuilt from the lines
    /// before it. Refused: relative distances (`G91`), a canned cycle or a cutter compensation still on, a shift of the zero (`G92`), which the reset
    /// takes away and the lines cannot give back, and an axis last moved by `G28`, `G30` or `G53`, whose place in the work coordinates is not known.
    pub fn resume_refusal(&self, next: usize) -> Option<String> {
        let next = next.min(self.program.len());
        let line = next + 1;
        let mut m = Modal::default();
        let mut shifted: Option<usize> = None;
        let (mut cycle, mut comp): (Option<usize>, Option<usize>) = (None, None);
        // for X, Y and Z: the line that left the axis where the work coordinates do not say
        let mut lost: [Option<usize>; 3] = [None; 3];
        for (n, text) in self.program[..next].iter().enumerate() {
            let t = text.trim();
            if t.is_empty() || t.starts_with(';') {
                continue;
            }
            m.apply(t);
            let all = words(t);
            let (mut home, mut machine, mut offset) = (false, false, false);
            for &(l, v) in &all {
                if l != 'G' {
                    continue;
                }
                match (v * 10.0).round() as i32 {
                    800 => cycle = None,
                    t if crate::cycles::stays_on(t) => cycle = Some(n + 1),
                    400 => comp = None,
                    410 | 411 | 420 | 421 => comp = Some(n + 1),
                    520 | 920 | 923 => {
                        shifted = Some(n + 1);
                        offset = true;
                    }
                    921 | 922 => shifted = None,
                    100 | 431 => offset = true,
                    280 | 300 => home = true,
                    530 => machine = true,
                    _ => {}
                }
            }
            let named = ['X', 'Y', 'Z'].map(|axis| all.iter().any(|&(l, _)| l == axis));
            // `G28` and `G30` with no axis take every axis away
            let every = home && !named.contains(&true);
            for (axis, here) in lost.iter_mut().zip(named) {
                if (home || machine) && (here || every) {
                    *axis = Some(n + 1);
                } else if !(home || machine || offset) && here && m.absolute {
                    *axis = None;
                }
            }
        }
        let why = |message: Lg, first: usize| {
            Some(logwords::say(
                &self.lang,
                message,
                &[first.to_string(), line.to_string()],
            ))
        };
        if !m.absolute {
            return why(Lg::ResRelative, line);
        }
        if let Some(l) = cycle {
            return why(Lg::ResCycle, l);
        }
        if let Some(l) = comp {
            return why(Lg::ResComp, l);
        }
        if let Some(l) = shifted {
            return why(Lg::ResShift, l);
        }
        if let Some(l) = lost.iter().flatten().next() {
            return why(Lg::ResLost, *l);
        }
        use crate::startline::Refusal;
        match crate::startline::state_refusal(&self.program, next) {
            Some(Refusal::Motion(l)) => Some(logwords::say(
                &self.lang,
                Lg::ResMotion,
                &[line.to_string(), l.to_string()],
            )),
            Some(Refusal::FeedMode(l)) => why(Lg::ResFeedMode, l),
            Some(Refusal::TableLength(l)) => why(Lg::ResTable, l),
            _ => None,
        }
    }

    /// As [`Session::resume_refusal`], for a program that was cut short by a failure and saved: lines past `next` may have run already, so an offset
    /// set there (`G10`), which the controller keeps, refuses it too. `margin` is the number of lines that move the saved line was taken back.
    pub fn recovery_refusal(&self, next: usize, margin: usize) -> Option<String> {
        self.resume_refusal(next).or_else(|| {
            // the recovery file is written every twenty lines, so the program may have gone that much further
            crate::recovery::offset_set_again(&self.program, next, margin, 20).map(|n| {
                logwords::say(
                    &self.lang,
                    Lg::ResOffsetAgain,
                    &[(n + 1).to_string(), (next + 1).to_string()],
                )
            })
        })
    }

    /// Like `resume_at`, and the controller is brought back to the state of the program when the operator resumes. Says whether the program
    /// waits to be resumed: it does not where [`Session::resume_refusal`] says the state at that line cannot be rebuilt (the controller may have
    /// run fewer lines than were sent).
    pub fn resume_at_safe(&mut self, next: usize, safe_z_mm: f64, spindle_wait_s: f64) -> bool {
        self.resume_preamble.clear();
        self.resume_descent = None;
        if let Some(why) = self.resume_refusal(next) {
            self.running = false;
            self.paused = false;
            self.say(why);
            return false;
        }
        self.resume_at(next);
        self.resume_safe_z = safe_z_mm;
        self.resume_preamble = self.preamble_for(self.next, safe_z_mm, spindle_wait_s);
        self.resume_descent = self.descent_for(self.next, safe_z_mm);
        true
    }

    /// Why line `next` cannot be gone back to from where the tool is: up to the safe height, over to the point or down to it, a move would go
    /// through a keep-out box.
    pub fn return_refusal(&self, next: usize, safe_z_mm: f64) -> Option<String> {
        self.way_back_crosses(next, safe_z_mm, true)
    }

    /// As [`Session::return_refusal`]; with `over` false only the way down is left to be made. A program in another coordinate system than
    /// `G54` cannot be placed: it was started only with the yes of the operator, and is not tested here.
    fn way_back_crosses(&self, next: usize, safe_z_mm: f64, over: bool) -> Option<String> {
        if self.return_boxes.is_empty() {
            return None;
        }
        let next = next.min(self.program.len());
        let mut m = Modal::default();
        for line in &self.program[..next] {
            let t = line.trim();
            if !t.is_empty() && !t.starts_with(';') {
                m.apply(t);
            }
        }
        if m.wcs != 54 {
            return None;
        }
        let end = end_position(&self.program[..next]);
        let now = self.status.machine_mm;
        let work = self.status.work_mm;
        let off: [f64; 3] = std::array::from_fn(|i| now[i] - work[i]);
        // the length of the tool is put back by the moves themselves, after a reset that took it away: both places are tested
        let (_, offset_in_inches) = crate::startline::units_of_values(&self.program, next);
        let length = m
            .tool_length
            .map_or(0.0, |z| if offset_in_inches { z * 25.4 } else { z });
        let at = [now[0], now[1], now[2]];
        for z_off in [off[2], off[2] + length] {
            let mut way = vec![at];
            if over {
                way.push([at[0], at[1], safe_z_mm + z_off]);
                if let Some(e) = end {
                    let (x, y) = (e.0 + off[0], e.1 + off[1]);
                    way.push([x, y, safe_z_mm + z_off]);
                    if e.2 < safe_z_mm {
                        way.push([x, y, e.2 + z_off]);
                    }
                }
            } else if let Some(e) = end {
                way.push([at[0], at[1], e.2 + z_off]);
            }
            for b in &self.return_boxes {
                let grown = b.grown(self.return_margin);
                if way.windows(2).any(|w| grown.crossed_by(w[0], w[1])) {
                    return Some(return_text(&self.lang, &b.name));
                }
            }
        }
        None
    }

    /// The program runs, nobody paused it and the controller holds: a stop the program itself wrote (`M0`), which is gone on with.
    pub fn held_by_program(&self) -> bool {
        self.running && !self.paused && !self.lift_draining() && self.status.state == State::Hold
    }

    /// The steps of the lines that put the controller back (a mark of a wait is a wait).
    fn steps_of(lines: &[String]) -> Vec<Step> {
        lines
            .iter()
            .map(|line| match line.strip_prefix(WAIT_MARK) {
                // a wait is made here, not by the controller: a simulator or a controller that does not know G4 works the same
                Some(seconds) => Step::Wait(seconds.parse::<f64>().unwrap_or(0.0)),
                None => Step::Line(line.clone()),
            })
            .collect()
    }

    /// Hands a batch of steps to the emitter.
    fn post(&mut self, steps: Vec<Step>, advances: bool, then: Then) {
        self.halt.store(false, Ordering::SeqCst);
        self.progress.store(0, Ordering::SeqCst);
        self.aborted = false;
        let (tx, rx) = mpsc::channel();
        let controller = Arc::clone(&self.controller);
        let halt = Arc::clone(&self.halt);
        let progress = Arc::clone(&self.progress);
        let work = steps.clone();
        let samples = Arc::clone(&self.samples);
        samples
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        std::thread::spawn(move || {
            let outcome = run_steps(&controller, &work, &halt, &progress, &samples);
            // the controller is free before the answer is given
            let _ = tx.send(outcome);
        });
        self.inflight = Some(InFlight {
            rx,
            steps,
            applied: 0,
            advances,
            then,
            inches_before: false,
            lead: 0,
            what: "",
        });
    }

    /// Hands a probe cycle to the emitter: its distances and feeds are millimetres whatever units the program left the controller in, and
    /// a controller that was in inches goes back to them after it.
    fn post_cycle(&mut self, mut steps: Vec<Step>, then: Then) {
        let inches = self.modal.inches;
        steps.insert(0, Step::Line("G21".to_string()));
        if inches {
            steps.push(Step::Line("G20".to_string()));
        }
        self.post(steps, false, then);
        if let Some(f) = self.inflight.as_mut() {
            f.inches_before = inches;
        }
    }

    /// Takes into account the steps of the batch done up to `done`: the codes they set and the line the program is at.
    fn apply_done(&mut self, f: &mut InFlight, done: usize) {
        let done = done.min(f.steps.len());
        while f.applied < done {
            if let Step::Line(line) = &f.steps[f.applied] {
                self.modal.apply(line);
            }
            if f.then == Then::Order {
                self.order_done(&f.steps[f.applied]);
            }
            if f.advances && f.applied >= f.lead {
                self.next += 1;
            }
            f.applied += 1;
        }
    }

    /// What an order the controller took leaves behind.
    fn order_done(&mut self, step: &Step) {
        match step {
            Step::Line(line) => {
                self.note_shift(line);
                if is_homing_line(self.family, line) {
                    self.homed = true;
                }
            }
            Step::Order(Command::Home(_)) => self.homed = true,
            Step::Order(Command::ZeroWork(_)) => {
                if matches!(self.family, Family::Marlin | Family::Klipper) {
                    self.hand_shift = true;
                }
            }
            _ => {}
        }
    }

    /// Turns the spindle and the coolant of a Marlin off after a stop: its quick stop only halts the motors. A line the quick stop itself
    /// cuts short is sent once more.
    fn send_off(&mut self) {
        for line in ["M5", "M9"] {
            let mut r = self.ctl().send_line(line);
            if r.is_err() {
                r = self.ctl().send_line(line);
            }
            match r {
                Ok(()) => self.modal.apply(line),
                Err(e) => {
                    self.failed("stop", e);
                    self.note(Lg::SpindleNotStopped);
                    return;
                }
            }
        }
        self.note(Lg::StopSpindleOff);
    }

    /// Looks at what the emitter has done since the last look; when its batch ended, the outcome is dealt with and the controller is asked how it is.
    pub fn collect(&mut self) {
        let Some(mut f) = self.inflight.take() else {
            return;
        };
        let received = f.rx.try_recv();
        let (outcome, finished) = match received {
            Ok(o) => (Some(o), true),
            Err(TryRecvError::Empty) => (None, false),
            Err(TryRecvError::Disconnected) => (None, true),
        };
        let done = match &outcome {
            Some(o) => o.done,
            None => self.progress.load(Ordering::SeqCst),
        };
        self.apply_done(&mut f, done);
        if !finished {
            self.inflight = Some(f);
            return;
        }
        // a pause before the modes of the check were set: they are still due
        if f.applied < f.lead {
            self.prelude_due = true;
        }
        match outcome {
            None => {
                self.note(Lg::ThreadStopped);
                self.running = false;
                self.paused = false;
            }
            Some(Outcome { error: Some(e), .. }) => {
                // what a stop cut short is not a failure
                if !self.aborted {
                    let what = match f.then {
                        Then::Order => {
                            if matches!(f.steps.get(f.applied), Some(Step::Order(Command::Home(_))))
                            {
                                self.lose_homing();
                            }
                            logwords::what(&self.lang, f.what).to_string()
                        }
                        Then::Program { .. } => {
                            let n = self.next + 1;
                            let line = match f.steps.get(f.applied) {
                                Some(Step::Line(l)) => l.clone(),
                                _ => String::new(),
                            };
                            logwords::say(&self.lang, Lg::LineWhat, &[n.to_string(), line])
                        }
                        Then::Drained | Then::Lifted | Then::Spun | Then::Lowered => {
                            let line = match f.steps.get(f.applied) {
                                Some(Step::Line(l)) => l.clone(),
                                _ => String::new(),
                            };
                            self.note(Lg::LiftFailed);
                            let what = match f.then {
                                Then::Drained | Then::Lifted => "pause",
                                _ => "resume",
                            };
                            format!("{} ({line})", logwords::what(&self.lang, what))
                        }
                        Then::Resumed | Then::Positioned => {
                            let line = match f.steps.get(f.applied) {
                                Some(Step::Line(l)) => l.clone(),
                                _ => String::new(),
                            };
                            format!("{} ({line})", logwords::what(&self.lang, "resume"))
                        }
                        Then::Probed | Then::Grid { .. } | Then::Setter { .. } => {
                            let line = match f.steps.get(f.applied) {
                                Some(Step::Line(l)) => l.clone(),
                                _ => String::new(),
                            };
                            // a touch that fails leaves the controller in relative distances, and a cycle is run in millimetres
                            let _ = self.ctl().send_line("G90");
                            if f.inches_before && self.ctl().send_line("G20").is_ok() {
                                self.modal.apply("G20");
                            }
                            format!("{} ({line})", logwords::what(&self.lang, "probe"))
                        }
                    };
                    self.failed(&what, e);
                    // no more lines go out: the tool must not be left turning in the work
                    if matches!(f.then, Then::Program { .. }) {
                        self.leave_due = false;
                        self.leave_the_cut();
                    }
                }
            }
            Some(o) => {
                if o.done == f.steps.len() {
                    match f.then {
                        Then::Order => {
                            if f.what == "mdi" {
                                self.say("ok");
                            }
                        }
                        Then::Program { .. } => {
                            if std::mem::take(&mut self.leave_due) {
                                self.leave_the_cut();
                            }
                        }
                        Then::Drained => self.lift_up(),
                        Then::Lifted => self.lift_done(),
                        Then::Spun => self.lift_spun(),
                        Then::Lowered => self.lift_lowered(),
                        Then::Resumed => self.paused = false,
                        Then::Positioned => {
                            if let Some(d) = &self.resume_descent {
                                let text = d.text.clone();
                                self.say(text);
                            }
                        }
                        Then::Probed => self.note(Lg::ProbeTouched),
                        Then::Grid { area, nx, ny } => self.finish_grid(area, nx, ny),
                        Then::Setter { cfg } => self.finish_setter(&cfg),
                    }
                }
            }
        }
        if std::mem::take(&mut self.off_due) {
            self.send_off();
        }
        self.refresh();
        // a pause asked while a line was waiting for its answer: now that the emitter is free the moves are waited for
        let program = matches!(f.then, Then::Program { .. });
        if program && self.lift_draining() && self.inflight.is_none() && self.running {
            self.lift_drain();
        } else if f.then == (Then::Program { ends: true }) && self.next >= self.program.len() {
            self.end_when_still();
        }
    }

    /// Calls a program done once every line of it was taken and the machine stands still: the `ok` of the last line only says
    /// that it was taken, so until then the program counts as running and can still be paused and stopped.
    fn end_when_still(&mut self) {
        if !self.running || self.paused || self.inflight.is_some() {
            return;
        }
        if !self.confirm_status() {
            return;
        }
        match self.status.state {
            State::Run | State::Jog | State::Home | State::Hold | State::Door => {}
            State::Alarm => {
                self.running = false;
                self.lift = None;
            }
            _ => {
                self.running = false;
                self.lift = None;
                self.note(Lg::ProgramDone);
            }
        }
    }

    /// Whether a probe cannot start now (and why, in the log). A probe moves the machine, so it is only made when the operator confirmed it.
    fn probe_refused(&mut self, what: &str, confirmed: bool) -> bool {
        if !confirmed {
            self.tell_about(Lg::NotConfirmed, what);
            return true;
        }
        if self.running {
            self.tell_about(Lg::ProgramRunning, what);
            return true;
        }
        if self.alarm() {
            self.tell_about(Lg::InAlarm, what);
            return true;
        }
        if self.refuse_busy(what) {
            return true;
        }
        let has_probe = self.ctl().capabilities().probe;
        if !has_probe {
            self.tell_about(Lg::NoProbe, what);
            return true;
        }
        false
    }

    /// The cycle of the Z probe: down until the probe closes, the Z of the work set to the thickness of the plate, and up. The lines go out by the
    /// emitter, so the stop is heard meanwhile. It moves the machine: nothing happens unless `confirmed`.
    pub fn probe_z(&mut self, cfg: &ProbeCfg, confirmed: bool) -> bool {
        if self.probe_refused("probe", confirmed) {
            return false;
        }
        // on Marlin the zero of the work after the touch is `G92` (it does not take `G10 L20`), which the controller follows; the touch does not
        // need the Z of the machine to be believed (the owner allowed it without homing), so a Marlin that was not homed probes with a warning
        let marlin = self.family == Family::Marlin;
        if marlin && !self.position_trusted()[2] {
            self.note(Lg::ProbeUntrusted);
        }
        let lines = if marlin {
            z_touch_off_lines_marlin(cfg)
        } else {
            z_touch_off_lines(cfg)
        };
        match lines {
            Ok(lines) => {
                self.tell(
                    Lg::ProbeStart,
                    &[cfg.depth_mm, cfg.feed_mm_min, cfg.plate_mm].map(|v| v.to_string()),
                );
                self.post_cycle(Self::steps_of(&lines), Then::Probed);
                true
            }
            Err(e) => {
                self.trouble("probe", &e);
                false
            }
        }
    }

    /// The grid of the height map: the head visits the points of `area` (`[x0, y0, x1, y1]`, work coordinates) and touches at each; when it ends
    /// the map is in `height_map`. It moves the machine: nothing happens unless `confirmed`.
    pub fn probe_grid(
        &mut self,
        area: [f64; 4],
        nx: usize,
        ny: usize,
        cfg: &ProbeCfg,
        confirmed: bool,
    ) -> bool {
        if self.probe_refused("probe", confirmed) {
            return false;
        }
        match grid_script(area, nx, ny, cfg) {
            Ok(script) => {
                let steps: Vec<Step> = script
                    .into_iter()
                    .map(|a| match a {
                        Act::Mark(_) => Step::Skip,
                        Act::Line(l) => Step::Line(l),
                        Act::Sample => Step::Sample,
                    })
                    .collect();
                self.tell(Lg::GridStart, &[nx.to_string(), ny.to_string()]);
                self.post_cycle(steps, Then::Grid { area, nx, ny });
                true
            }
            Err(e) => {
                self.trouble("probe", &e);
                false
            }
        }
    }

    /// Measures the tool in the spindle by touching the tool setter (see `toolsetter`): the head goes to the setter, touches it and lifts, and
    /// when it ends well the length is in `setter_length`. It moves the machine: nothing happens unless `confirmed`, and with `setter_confirm`
    /// on in the motion file the caller must have asked the operator whether the setter is there and clear.
    pub fn measure_tool(&mut self, cfg: &SetterCfg, confirmed: bool) -> bool {
        if self.probe_refused("tool setter", confirmed) {
            return false;
        }
        // the setter goes to its place in the coordinates of the machine
        if !self.position_trusted().iter().all(|t| *t) {
            self.note(Lg::SetterUntracked);
            return false;
        }
        self.setter_length = None;
        match crate::toolsetter::script(cfg) {
            Ok(script) => {
                let steps: Vec<Step> = script
                    .into_iter()
                    .map(|a| match a {
                        Act::Mark(_) => Step::Skip,
                        Act::Line(l) => Step::Line(l),
                        Act::Sample => Step::Sample,
                    })
                    .collect();
                self.note(Lg::SetterStart);
                self.post_cycle(steps, Then::Setter { cfg: *cfg });
                true
            }
            Err(e) => {
                self.trouble("tool setter", &e);
                false
            }
        }
    }

    /// The touch ended well: the length of the tool is worked out from the height read.
    fn finish_setter(&mut self, cfg: &SetterCfg) {
        let z = self
            .samples
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .first()
            .copied();
        match z
            .ok_or_else(|| "no reading".to_string())
            .and_then(|z| crate::toolsetter::length_from_touch(z, cfg))
        {
            Ok(length) => {
                self.tell(Lg::SetterResult, &[format!("{length:.3}")]);
                self.setter_length = Some(length);
            }
            Err(e) => self.trouble("tool setter", &e),
        }
    }

    /// The grid ended well: the map is built from the heights read.
    fn finish_grid(&mut self, area: [f64; 4], nx: usize, ny: usize) {
        let readings = self
            .samples
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        match HeightMap::from_readings(area, nx, ny, &readings) {
            Ok(map) => {
                let (lo, hi) = map.span();
                self.tell(
                    Lg::MapPoints,
                    &[
                        readings.len().to_string(),
                        format!("{lo:.3}"),
                        format!("{hi:.3}"),
                    ],
                );
                self.height_map = Some(map);
            }
            Err(e) => self.trouble("heightmap", &e),
        }
    }

    /// Corrects the loaded program to follow the height map (the program as it was is kept, see [`Session::drop_height_correction`]).
    pub fn apply_height_map(&mut self, segment_mm: f64) -> bool {
        if self.running {
            self.tell_about(Lg::ProgramRunning, "heightmap");
            return false;
        }
        if self.uncorrected.is_some() {
            self.note(Lg::MapAlready);
            return false;
        }
        let Some(result) = self
            .height_map
            .as_ref()
            .map(|m| m.correct(&self.program, segment_mm))
        else {
            self.note(Lg::MapNone);
            return false;
        };
        match result {
            Ok(out) => {
                self.tell(
                    Lg::MapDone,
                    &[out.len().to_string(), self.program.len().to_string()],
                );
                self.uncorrected = Some(std::mem::replace(&mut self.program, out));
                self.next = 0;
                true
            }
            Err(e) => {
                let why = e.text(&self.lang);
                self.trouble("heightmap", &why);
                false
            }
        }
    }

    /// Corrects the loaded program with the autolevel of the motion file (its limits, its pieces and its arcs; see [`crate::autolevel::level`]).
    /// The program as it was is kept, as with [`Session::apply_height_map`]. It does nothing while the autolevel is off, and moves no machine.
    pub fn apply_autolevel(&mut self, cfg: &AutolevelCfg) -> bool {
        if self.running {
            self.tell_about(Lg::ProgramRunning, "heightmap");
            return false;
        }
        if self.uncorrected.is_some() {
            self.note(Lg::MapAlready);
            return false;
        }
        let Some(result) = self
            .height_map
            .as_ref()
            .map(|m| crate::autolevel::level(m, &self.program, cfg))
        else {
            self.note(Lg::MapNone);
            return false;
        };
        match result {
            Ok(done) => {
                self.tell(
                    Lg::MapDone,
                    &[done.lines.len().to_string(), self.program.len().to_string()],
                );
                self.uncorrected = Some(std::mem::replace(&mut self.program, done.lines));
                self.next = 0;
                true
            }
            Err(e) => {
                let why = e.text(&self.lang);
                self.trouble("heightmap", &why);
                false
            }
        }
    }

    /// Puts back the program as it was before the height map corrected it.
    pub fn drop_height_correction(&mut self) -> bool {
        if self.running {
            return false;
        }
        match self.uncorrected.take() {
            Some(original) => {
                self.program = original;
                self.next = 0;
                self.note(Lg::MapBack);
                true
            }
            None => false,
        }
    }

    /// Whether the loaded program has been corrected by the height map.
    pub fn corrected(&self) -> bool {
        self.uncorrected.is_some()
    }

    /// Waits until the emitter has nothing in hand (for what has to see the outcome now: a script, the tests).
    pub fn wait_idle(&mut self) {
        while self.inflight.is_some() {
            self.collect();
            if self.inflight.is_some() {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    /// Starts the program from its first line, or goes on if it was paused.
    pub fn start(&mut self) {
        let waited = self.paused;
        self.collect();
        // the batch that ends a resume ended just now: this Start was for the pause and must not start the program from the top
        if waited && !self.paused && self.running {
            return;
        }
        if self.alarm() {
            self.tell_about(Lg::InAlarm, "start");
            return;
        }
        self.door_due = None;
        if self.lift_start() {
            return;
        }
        if self.held_at_door() || self.held_by_program() {
            if self.inflight.is_some() {
                self.send_urgent("resume", Urgent::Resume);
            } else {
                self.order("resume", Command::Resume);
            }
            return;
        }
        if self.paused {
            if self.resume_preamble.is_empty()
                && self.resume_descent.is_none()
                && std::mem::take(&mut self.moved_in_pause)
            {
                self.note(Lg::MovedInPause);
                return;
            }
            // what was stopped or cut short lost the homing: the origin is looked at before the first move
            if !self.resume_preamble.is_empty()
                && std::mem::take(&mut self.homing_lost)
                && !self.homed
            {
                self.note(Lg::ResumeNotHomed);
                return;
            }
            if self.inflight.is_some() {
                // the pause came while a line was waiting: the controller is only told to go on (out of turn, it is busy with that line)
                self.halt.store(false, Ordering::SeqCst);
                if self.pauses_between_lines() || self.send_urgent("resume", Urgent::Resume) {
                    self.paused = false;
                }
                return;
            }
            // the tool may have been moved by hand since the program was prepared: the way back is tested from where it is now
            let back = if !self.resume_preamble.is_empty() {
                Some(true)
            } else {
                self.resume_descent.as_ref().map(|_| false)
            };
            if let Some(over) = back {
                if let Some(why) = self.way_back_crosses(self.next, self.resume_safe_z, over) {
                    self.say(why);
                    return;
                }
            }
            // after a failure the controller may have been reset: its state is put back before anything moves
            if !self.resume_preamble.is_empty() {
                let preamble = std::mem::take(&mut self.resume_preamble);
                let mut steps = Self::steps_of(&preamble);
                let then = if self.resume_descent.is_some() {
                    // the tool is not lowered without the operator saying so: it stays paused over the point
                    Then::Positioned
                } else {
                    steps.push(Step::Resume);
                    Then::Resumed
                };
                self.post(steps, false, then);
                return;
            }
            if let Some(d) = self.resume_descent.take() {
                let mut steps = Self::steps_of(&d.lines);
                steps.push(Step::Resume);
                self.post(steps, false, Then::Resumed);
                return;
            }
            if !self.pauses_between_lines() {
                self.order("resume", Command::Resume);
            }
            self.paused = false;
            return;
        }
        if self.program.is_empty() {
            return;
        }
        if let Some(line) = self.first_untrusted_machine_move() {
            self.tell(Lg::StartUntrusted, &[line.to_string()]);
            return;
        }
        if let Some((n, code)) = crate::cycles::first_spindle_cycle(&self.program) {
            self.tell(Lg::SpindleCycle, &[(n + 1).to_string(), code.to_string()]);
            return;
        }
        // a line the program would be stopped at is looked for before the first one is sent, not found with the work half done
        if !self.allow_system_lines {
            let system = self.program.iter().enumerate().find(|(_, l)| {
                crate::gcode::code_of(l.trim())
                    .trim_start()
                    .starts_with('$')
            });
            if let Some((n, line)) = system {
                let line = line.trim().to_string();
                self.tell(Lg::SystemLine, &[(n + 1).to_string(), line]);
                return;
            }
        }
        self.next = 0;
        self.running = true;
        self.prelude_due = true;
        self.leave_due = false;
    }

    /// Marlin and Klipper cannot hold a line in progress and go on with it: their quick stop empties the queue. A pause of theirs only
    /// stops sending lines.
    fn pauses_between_lines(&self) -> bool {
        matches!(self.family, Family::Marlin | Family::Klipper)
    }

    /// Goes on with a program that was left in the middle: the codes in force are rebuilt from the lines that were sent, and the program waits paused at `next`,
    /// so the operator looks at the machine (where the tool is, the spindle) before it moves again.
    pub fn resume_at(&mut self, next: usize) {
        let next = next.min(self.program.len());
        self.modal = Modal::default();
        for line in &self.program[..next] {
            let t = line.trim();
            if !t.is_empty() && !t.starts_with(';') {
                self.modal.apply(t);
            }
        }
        self.next = next;
        self.running = true;
        self.prelude_due = false;
        self.paused = true;
        self.lift = None;
        self.tell(Lg::ResumedAt, &[(next + 1).to_string()]);
    }

    /// Holds the program. While a line waits for its `ok` the hold goes to the controller out of turn.
    ///
    /// With `lift_on_pause` the tool is lifted and the spindle stopped once the moves already sent end (see `session_lift.rs`); a second
    /// press meanwhile holds the feed at once.
    pub fn pause(&mut self) {
        if self.running && self.lift_draining() {
            self.lift = None;
            self.hold_now();
        } else if self.running && !self.paused && !self.lift_pause() {
            self.hold_now();
        }
    }

    /// The ordinary pause: the feed hold, with the safety door when the spindle stop is on.
    fn hold_now(&mut self) {
        self.moved_in_pause = false;
        self.paused = true;
        self.halt.store(true, Ordering::SeqCst);
        if self.pauses_between_lines() {
            self.note(Lg::PausedBetweenLines);
            return;
        }
        if self.inflight.is_some() {
            // out of turn the controller cannot wait for the door state: the reports are looked at (see `check_door`)
            if self.send_urgent("pause", Urgent::Hold) && self.spindle_stop_on_pause {
                self.door_due = Some(Instant::now() + DOOR_WAIT);
            }
        } else if self.spindle_stop_on_pause {
            self.pause_with_door();
        } else {
            self.order("pause", Command::Pause);
        }
    }

    /// The pause that also stops the spindle, with no line in progress. When the door state is not confirmed but the feed is held, the
    /// program stays paused (so it can be gone on with or stopped) and the log says that the spindle may still turn.
    fn pause_with_door(&mut self) {
        let r = self.ctl().command(Command::Pause);
        let Err(e) = r else {
            self.refresh();
            return;
        };
        self.refresh();
        if self.paused && self.status.state == State::Hold {
            self.note(Lg::SpindleNotStopped);
        } else {
            self.failed("pause", e);
        }
    }

    /// Stops the program. While a line waits for its `ok` the stop goes to the controller out of turn (a hold, and a reset once the machine stands still).
    pub fn stop(&mut self) {
        self.halts += 1;
        self.leave_due = false;
        // a stop may reset the controller, so the homing is not counted on after it
        self.lose_homing();
        self.running = false;
        self.paused = false;
        self.lift = None;
        self.door_due = None;
        self.resume_preamble.clear();
        self.resume_descent = None;
        self.halt.store(true, Ordering::SeqCst);
        let marlin = self.family == Family::Marlin;
        if self.inflight.is_some() {
            self.aborted = true;
            // the spindle is turned off once the line in progress has been cut and the controller is free
            self.off_due = marlin;
            self.send_urgent("stop", Urgent::StopJob);
        } else {
            self.order("stop", Command::Stop);
            if marlin {
                self.send_off();
            }
        }
    }

    /// The idle controller is asked every so often, so the window has to draw itself again for it.
    pub fn polls(&self) -> bool {
        self.live && !self.poll_dead
    }

    /// Asks a controller with nothing to do how it is, every so often while a window looks: a move made by hand, an alarm or the end
    /// of the last lines of a program are only seen this way. A slow answer makes the pause wider, and a controller that did not
    /// answer is left alone until it answers something else.
    fn poll_idle(&mut self) {
        if !self.live || self.poll_dead {
            return;
        }
        if self.polled.is_some_and(|(at, leave)| at.elapsed() < leave) {
            return;
        }
        let began = Instant::now();
        let answered = self.confirm_status();
        self.poll_dead = !answered;
        self.polled = Some((Instant::now(), IDLE_EVERY.max(began.elapsed() * 10)));
    }

    /// Hands the emitter the next lines of the running program (at most `max_lines`), the empty ones and the comments counting as sent, and
    /// takes into account what it has done meanwhile. It never waits for the controller. A line the controller refuses stops the program
    /// at that line; a line that starts with `$` stops it before it is sent unless the settings allow it.
    pub fn pump_async(&mut self, max_lines: usize) {
        self.collect();
        if self.inflight.is_some() {
            // the line waits for its answer: the position follows the reports asked for out of turn
            self.live_status();
            self.check_door();
            return;
        }
        if self.door_due.is_some() && self.live_asked.is_none_or(|at| at.elapsed() >= LIVE_EVERY) {
            self.live_asked = Some(Instant::now());
            self.refresh();
        }
        self.check_door();
        if !self.running || self.paused {
            self.poll_idle();
            return;
        }
        let mut steps = Vec::new();
        let mut ends = false;
        let mut at = self.next;
        let mut stopped_here = false;
        while steps.len() < max_lines {
            let Some(line) = self.program.get(at).cloned() else {
                ends = true;
                break;
            };
            let trimmed = line.trim();
            // a comment in front of it does not hide it: the comments are taken out before the line is sent
            let code = crate::gcode::code_of(trimmed);
            if code.trim_start().starts_with('$') && !self.allow_system_lines {
                let n = at + 1;
                self.tell(Lg::SystemLine, &[n.to_string(), trimmed.to_string()]);
                self.running = false;
                self.paused = false;
                stopped_here = true;
                break;
            }
            // the same for a program that was gone on with in the middle
            if let Some(cycle) = crate::cycles::spindle_cycle(trimmed) {
                let n = at + 1;
                self.tell(Lg::SpindleCycle, &[n.to_string(), cycle.to_string()]);
                self.running = false;
                self.paused = false;
                stopped_here = true;
                break;
            }
            steps.push(if trimmed.is_empty() || trimmed.starts_with(';') {
                Step::Skip
            } else {
                Step::Line(trimmed.to_string())
            });
            at += 1;
        }
        if stopped_here && (self.next > 0 || !steps.is_empty()) {
            // once the lines before it have ended
            self.leave_due = true;
        }
        if steps.is_empty() {
            if std::mem::take(&mut self.leave_due) {
                self.leave_the_cut();
            }
            if !ends || stopped_here {
                self.refresh();
            } else if self.live_asked.is_none_or(|at| at.elapsed() >= LIVE_EVERY) {
                // the last lines may still be moving: it is asked again until the machine stands still
                self.live_asked = Some(Instant::now());
                self.end_when_still();
            }
            return;
        }
        let mut lead = 0;
        if std::mem::take(&mut self.prelude_due) && self.next == 0 {
            // what the check of the program supposes: millimetres and absolute distances, whatever the last program left
            let modes = ["G21", "G90"];
            self.tell(Lg::ModesSet, &[modes.join(" ")]);
            lead = modes.len();
            steps.splice(0..0, modes.iter().map(|m| Step::Line((*m).to_string())));
        }
        self.post(steps, true, Then::Program { ends });
        if let Some(f) = self.inflight.as_mut() {
            f.lead = lead;
        }
    }

    /// Sends the next lines of the running program (at most `max_lines`) and waits until they are sent: like [`Session::pump_async`] for
    /// whoever has nothing else to do meanwhile (a script, the tests).
    pub fn pump(&mut self, max_lines: usize) {
        let all_sent = self.next >= self.program.len();
        self.pump_async(max_lines);
        self.wait_idle();
        self.refresh();
        // nothing was left to send: whoever waits here does not wait for the next look of the window to hear that it ended
        if all_sent {
            self.end_when_still();
        }
    }
}

#[cfg(test)]
#[path = "session_lift_tests.rs"]
mod lift_tests;

/// What is said of a program that is not gone on with because the way back to it goes through a keep-out box.
fn return_text(lang: &str, name: &str) -> String {
    let row: [&str; 8] = [
        "Not resumed: the way back to the point goes through the keep-out box {0}. Move the tool clear of it or change the box",
        "No se reanuda: el camino de vuelta al punto cruza la caja prohibida {0}. Aparta la herramienta de ella o cambia la caja",
        "Nicht fortgesetzt: Der Rückweg zum Punkt führt durch die Sperrzone {0}. Das Werkzeug davon wegfahren oder die Zone ändern",
        "Pas de reprise : le retour au point traverse la zone interdite {0}. Éloignez l'outil ou modifiez la zone",
        "Non ripreso: il ritorno al punto attraversa la zona vietata {0}. Allontana l'utensile o cambia la zona",
        "再開しません。元の位置へ戻る経路が進入禁止ボックス {0} を通ります。工具を離すか、ボックスを変更してください",
        "未恢复：返回该点的路径穿过禁入区 {0}。请将刀具移开或修改该区域",
        "Não retomado: o caminho de volta ao ponto atravessa a caixa proibida {0}. Afaste a ferramenta ou altere a caixa",
    ];
    let at = crate::words::LANGS
        .iter()
        .position(|l| *l == lang)
        .unwrap_or(0);
    row[at].replace("{0}", name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eh3d_controller::sim::SimController;

    #[test]
    fn a_refusal_of_klipper_is_logged_in_the_language_of_the_window() {
        use crate::link::{simulated_with, Dialect};
        use eh3d_controller::wire::Impair;
        let mut texts = Vec::new();
        for lang in crate::ctltext::LANGS {
            let mut s = Session::new(simulated_with(
                Dialect::Klipper,
                Impair::clean(),
                false,
                Some(1),
            ));
            s.set_lang(lang);
            s.mdi("G1 X1 F100");
            let last = s.log.last().cloned().unwrap_or_default();
            let asked = format!("{}: ", crate::logwords::what(lang, "mdi"));
            assert!(last.starts_with(&asked), "{last}");
            assert!(!last.contains("Must home"), "{lang}: {last}");
            texts.push(last);
        }
        texts.sort_unstable();
        texts.dedup();
        assert_eq!(texts.len(), 8, "eight languages, eight texts");
    }

    #[test]
    fn a_resume_is_refused_where_an_arc_a_feed_mode_or_a_table_offset_cannot_be_written_back() {
        for (program, at, want) in [
            (
                "G21 G90 F100\nG2 X2 Y0 I1 J0\nX4 I1 J0",
                2,
                "goes on in the way of moving of line 2",
            ),
            ("G93\nG1 X1 F2\nG1 X2 F2", 2, "G93, G95"),
            ("G43 H1\nG0 Z5\nG0 X1", 2, "(G43)"),
        ] {
            let mut s = Session::new(Box::new(SimController::new()));
            s.load(program);
            let why = s.resume_refusal(at).unwrap();
            assert!(why.contains(want), "{why}");
            assert!(!s.resume_at_safe(at, 5.0, 0.0) && !s.running, "{program}");
        }
    }

    #[test]
    fn a_resume_writes_the_feed_in_the_units_it_was_given_in_and_stops_are_counted() {
        let mut s = Session::new(Box::new(SimController::new()));
        s.load("G20 G90 F10\nG21\nG1 X1\nG1 X2");
        assert!(s.resume_at_safe(3, 5.0, 0.0));
        let at = s.resume_preamble.iter().position(|l| l == "F10").unwrap();
        assert_eq!(
            (
                s.resume_preamble[at - 1].as_str(),
                s.resume_preamble[at + 1].as_str()
            ),
            ("G20", "G21")
        );
        assert_eq!(s.halts(), 0);
        s.stop();
        s.estop();
        assert_eq!(s.halts(), 2);
    }

    #[test]
    fn a_program_left_in_the_middle_goes_on_paused_with_its_codes_rebuilt() {
        let mut s = Session::new(Box::new(SimController::new()));
        s.load("G21\nG91\nG0 X1\nG0 X1\nG0 X1\n");
        s.resume_at(3);
        assert!(s.running && s.paused && s.next == 3);
        assert!(
            s.modal == {
                let mut m = Modal::default();
                m.apply("G21");
                m.apply("G91");
                m.apply("G0 X1");
                m
            }
        );
        // nothing is sent until the operator resumes
        s.pump(10);
        assert_eq!(s.next, 3);
        // a line past the end is the end
        s.resume_at(99);
        assert_eq!(s.next, s.program.len());
    }

    fn session() -> Session {
        Session::new(Box::new(SimController::new()))
    }

    #[test]
    fn a_program_line_that_starts_with_a_dollar_stops_the_program_unless_it_is_allowed() {
        let mut s = session();
        s.load("G21\n$130=9999\nG0 X1\n");
        s.start();
        s.pump(10);
        assert!(!s.running, "the program is not started");
        assert_eq!(s.next, 0, "nothing is sent");
        assert!(
            s.log.iter().any(|l| l.contains("starts with $")),
            "{:?}",
            s.log
        );
        let mut allowed = session();
        allowed.allow_system_lines = true;
        allowed.load("G21\n$130=9999\nG0 X1\n");
        allowed.start();
        allowed.pump(10);
        assert!(
            !allowed.log.iter().any(|l| l.contains("starts with $")),
            "{:?}",
            allowed.log
        );
    }

    #[test]
    fn a_program_or_a_typed_line_with_g76_g87_or_g88_is_not_sent_and_the_reason_is_said() {
        for code in ["G76", "G87", "G88"] {
            let mut s = session();
            s.load(&format!("G21\nG0 X1\n{code} Z-1 R1\n"));
            s.start();
            s.pump(10);
            assert!(!s.running && s.next == 0, "{code}: nothing is sent");
            assert!(!s.mdi_checked(&format!("{code} Z-1")), "{code}");
            let said = format!("{code} is not sent to a machine");
            assert!(s.log.iter().any(|l| l.contains(&said)), "{:?}", s.log);
        }
    }

    #[test]
    fn a_resumed_program_first_puts_the_controller_back_in_the_state_it_had() {
        let mut s = session();
        s.load("G21 G90\nM3 S12000\nM8\nG0 X5 Y6 Z2\nG1 Z-1 F150\nG1 X20 Y6\nG1 X30\n");
        s.resume_at_safe(6, 4.0, 0.01);
        let want = [
            "G21",
            "G90",
            "G0 Z4",
            "M3 S12000",
            "@wait 0.01",
            "M8",
            "G0 X20.0000 Y6.0000",
            "F150",
            "G1",
        ];
        assert_eq!(s.resume_preamble, want);
        // nothing goes out until the operator resumes; then the preamble goes first and only once, and the tool is not lowered yet
        s.pump(10);
        assert_eq!(s.next, 6);
        s.start();
        s.wait_idle();
        assert!(s.resume_preamble.is_empty() && s.paused);
        assert!(s.log.iter().all(|l| !l.contains("resume (")), "{:?}", s.log);
        // the second Start lowers the tool to where the program had it and goes on
        s.start();
        s.wait_idle();
        assert!(!s.paused);
        assert!(s.log.iter().all(|l| !l.contains("resume (")), "{:?}", s.log);
    }

    #[test]
    fn a_jog_moves_by_the_step_and_zero_makes_the_work_position_nothing() {
        let mut s = session();
        s.step_mm = 10.0;
        s.jog(0, 1.0);
        s.jog(1, 1.0);
        assert_eq!(
            (s.status.machine_mm[0], s.status.machine_mm[1]),
            (10.0, 10.0)
        );
        s.zero();
        s.jog(0, -1.0);
        s.step_mm = 1.0;
        s.jog(0, 1.0);
        assert_eq!(s.status.work_mm[0], -9.0);
    }

    #[test]
    fn a_program_runs_line_by_line_and_ends_by_itself() {
        let mut s = session();
        s.load("G21 G90\nG0 X10 Y10\n\n; a comment\nG1 X20 F300\nM30");
        s.start();
        assert!(s.running);
        s.pump(2);
        assert_eq!((s.next, s.status.machine_mm[0]), (2, 10.0));
        s.pump(100);
        assert!(!s.running);
        assert_eq!(s.status.machine_mm[0], 20.0);
        assert!(s.log.last().unwrap().contains("program done"));
    }

    #[test]
    fn a_pause_holds_the_program_and_start_goes_on() {
        let mut s = session();
        s.load("G0 X1\nG0 X2\nG0 X3");
        s.start();
        s.pump(1);
        s.pause();
        s.pump(10);
        assert_eq!(s.next, 1, "lines went out while it was paused");
        s.start();
        s.pump(10);
        assert_eq!(s.status.machine_mm[0], 3.0);
    }

    #[test]
    fn a_refused_line_stops_the_program_where_it_is_and_says_which() {
        let mut s = session();
        s.load("G0 X1\nG2 X5 I1\nG0 X9");
        s.start();
        s.pump(10);
        assert!(!s.running);
        assert_eq!(s.next, 1);
        assert!(s.log.iter().any(|l| l.contains("line 2")), "{:?}", s.log);
        assert_eq!(s.status.machine_mm[0], 1.0);
    }

    #[test]
    fn the_emergency_stop_ends_the_run_and_blocks_it_until_unlocked() {
        let mut s = session();
        s.load("G0 X1\nG0 X2");
        s.start();
        s.pump(1);
        s.estop();
        assert!(!s.running && s.alarm());
        s.start();
        assert!(!s.running, "a program started in alarm");
        s.jog(0, 1.0);
        assert_eq!(s.status.machine_mm[0], 1.0, "it moved in alarm");
        s.unlock();
        assert!(!s.alarm());
        s.start();
        assert!(s.running);
    }

    #[test]
    fn a_move_by_hand_during_a_pause_asks_for_a_second_start() {
        let mut s = session();
        s.load("G0 X1\nG0 X2");
        s.start();
        s.pause();
        s.jog(1, 1.0);
        s.start();
        assert!(s.paused, "{:?}", s.log);
        assert_eq!(said(&s, Lg::MovedInPause), 1, "{:?}", s.log);
        s.start();
        assert!(!s.paused, "{:?}", s.log);
        // a pause with nothing touched goes on at once
        s.pause();
        s.start();
        assert!(!s.paused, "{:?}", s.log);
        assert_eq!(said(&s, Lg::MovedInPause), 1, "{:?}", s.log);
    }

    #[test]
    fn going_on_after_the_homing_was_lost_asks_for_a_second_start() {
        let mut s = session();
        s.load("G21 G90 F100\nG0 X1 Y1\nG0 X2\nG0 X3");
        s.home();
        s.estop();
        s.unlock();
        assert!(s.resume_at_safe(2, 4.0, 0.0), "{:?}", s.log);
        s.start();
        assert!(s.paused, "{:?}", s.log);
        assert_eq!(said(&s, Lg::ResumeNotHomed), 1, "{:?}", s.log);
        s.start();
        assert_eq!(said(&s, Lg::ResumeNotHomed), 1, "{:?}", s.log);
    }

    #[test]
    fn a_jog_is_refused_while_a_program_runs_and_the_mdi_line_is_logged() {
        let mut s = session();
        s.load("G0 X1");
        s.start();
        s.jog(0, 1.0);
        assert!(s.log.last().unwrap().contains("running"));
        s.stop();
        s.mdi("G0 X7");
        assert_eq!(s.status.machine_mm[0], 7.0);
        assert!(s.log.iter().any(|l| l == "> G0 X7"));
    }

    #[test]
    fn the_stored_positions_the_axis_zero_and_the_operator_zero_work_on_their_own() {
        let mut s = session();
        s.mdi("G0 X30 Y40 Z-5");
        s.zero_axes(&[0]);
        s.mdi("G0 X50");
        assert_eq!((s.status.work_mm[0], s.status.work_mm[1]), (50.0, 40.0));
        s.zero_operator(&[1]);
        s.mdi("G0 Y60");
        assert_eq!(s.operator_mm()[1], 20.0);
        s.go_zero_xy();
        assert_eq!((s.status.work_mm[0], s.status.work_mm[1]), (0.0, 0.0));
        s.go_g28();
        assert_eq!(s.status.machine_mm[2], 50.0);
        s.go_zero_z();
        assert_eq!(s.status.work_mm[2], 0.0);
    }

    #[test]
    fn the_codes_in_force_come_from_what_the_controller_took() {
        let mut s = session();
        s.mdi("G91 M3 S500");
        assert_eq!(s.modal.m_codes()[0], "M3");
        assert!(s.modal.g_codes().contains(&"G91".to_string()));
        s.load(
            "G90
M5",
        );
        s.start();
        s.pump(5);
        assert!(s.modal.g_codes().contains(&"G90".to_string()));
        assert_eq!(s.modal.m_codes()[0], "M5");
        // a refused line changes nothing
        s.mdi("G2 X1");
        assert!(s.modal.g_codes().contains(&"G90".to_string()));
    }

    #[test]
    fn the_menu_orders_set_the_spindle_the_coolant_the_stored_positions_and_the_travel() {
        let mut s = session();
        s.spindle(Some(12_000.0));
        assert_eq!(s.status.spindle_rpm, 12_000.0);
        assert_eq!(s.modal.m_codes()[0], "M3");
        s.spindle(None);
        assert_eq!(s.status.spindle_rpm, 0.0);
        s.coolant(true);
        assert_eq!(s.modal.m_codes()[1], "M8");
        s.coolant(false);
        s.mdi("G0 X10 Y20 Z-3");
        s.store_position(30);
        s.mdi("G0 X0 Y0 Z0");
        s.go_g30();
        assert_eq!(s.status.machine_mm[0], 10.0);
        assert!(s.set_travel([(0.0, 50.0), (0.0, 50.0), (-10.0, 10.0)]));
        s.mdi("G0 X90");
        assert!(s.alarm());
        s.unlock();
        s.load(
            "G0 X1
G0 X2",
        );
        s.start();
        s.pump(1);
        s.rewind();
        assert_eq!((s.next, s.running), (0, false));
        s.clear_program();
        assert!(s.program.iter().all(|l| l.is_empty()));
    }

    #[test]
    fn homing_and_an_alarm_from_the_travel_are_shown() {
        let mut s = session();
        s.mdi("G0 X400");
        s.home();
        assert_eq!(s.status.machine_mm[0], 0.0);
        s.mdi("G0 X9000");
        assert!(s.alarm());
    }

    fn grbl_session(replies: &[&str]) -> Session {
        use eh3d_controller::grbl::GrblController;
        use eh3d_controller::mock::MockTransport;
        let mut all = vec!["<Idle|MPos:0.000,0.000,0.000|FS:0,0>"];
        all.extend_from_slice(replies);
        Session::new(Box::new(GrblController::new(MockTransport::with_replies(
            &all,
        ))))
    }

    #[test]
    fn the_travel_of_the_controller_shortens_the_travel_of_the_settings_and_never_lengthens_it() {
        let cfg = [(0.0, 500.0), (0.0, 300.0), (-100.0, 50.0)];
        assert_eq!(effective_travel(cfg, None), cfg);
        // X and Z are shorter in the controller, Y is longer in it: the smaller span wins on each axis
        let t = effective_travel(cfg, Some([300.0, 400.0, 45.0]));
        assert_eq!(t, [(0.0, 300.0), (0.0, 300.0), (-100.0, -55.0)]);
        // a value that makes no sense is ignored
        assert_eq!(effective_travel(cfg, Some([0.0, f64::NAN, -5.0])), cfg);
    }

    #[test]
    fn the_travel_is_read_from_grbl_and_said_in_the_log() {
        let mut s = grbl_session(&["$130=300.000", "$131=200.000", "$132=45.000", "ok"]);
        assert_eq!(s.read_controller_travel(), Some([300.0, 200.0, 45.0]));
        assert_eq!(s.controller_travel, Some([300.0, 200.0, 45.0]));
        assert!(s.travel_asked);
        assert!(s.log.last().unwrap().contains("smaller"), "{:?}", s.log);
    }

    #[test]
    fn without_an_answer_or_without_the_values_the_settings_stay_and_the_log_says_so() {
        // it answers with no travel settings
        let mut s = grbl_session(&["$100=250.000", "ok"]);
        assert_eq!(s.read_controller_travel(), None);
        assert!(s.log.last().unwrap().contains("settings are used"));
        // it does not answer at all
        let mut s = grbl_session(&[]);
        assert_eq!(s.read_controller_travel(), None);
        assert!(s.log.last().unwrap().contains("did not answer"));
        // the simulator keeps no such settings
        let mut s = session();
        assert_eq!(s.read_controller_travel(), None);
        assert!(s.controller_travel.is_none() && s.travel_asked);
    }

    /// A controller that never answers a line by itself, as GRBL with a long move in front: the line waits until the machine is told to go on
    /// (resume) or is stopped (reset or stop of the job), and everything it was told out of turn is kept.
    struct Stalled {
        urgent: UrgentChannel,
        seen: Arc<Mutex<Vec<Urgent>>>,
        /// Set when a line has been handed to the controller and waits for its answer.
        entered: Arc<AtomicBool>,
        alarm: bool,
    }

    impl Stalled {
        fn new() -> (Stalled, Arc<Mutex<Vec<Urgent>>>, Arc<AtomicBool>) {
            let seen = Arc::new(Mutex::new(Vec::new()));
            let entered = Arc::new(AtomicBool::new(false));
            (
                Stalled {
                    urgent: UrgentChannel::new(),
                    seen: Arc::clone(&seen),
                    entered: Arc::clone(&entered),
                    alarm: false,
                },
                seen,
                entered,
            )
        }
    }

    impl Controller for Stalled {
        fn family(&self) -> eh3d_controller::Family {
            eh3d_controller::Family::Grbl
        }
        fn capabilities(&self) -> eh3d_controller::Capabilities {
            SimController::new().capabilities()
        }
        fn status(&mut self) -> Result<Status, Error> {
            Ok(Status {
                state: if self.alarm { State::Alarm } else { State::Run },
                ..Status::default()
            })
        }
        fn command(&mut self, _command: Command) -> Result<(), Error> {
            Ok(())
        }
        fn send_line(&mut self, _line: &str) -> Result<(), Error> {
            self.entered.store(true, Ordering::SeqCst);
            loop {
                for u in self.urgent.take() {
                    self.seen.lock().unwrap().push(u);
                    if u.ends_job() {
                        self.alarm = u == Urgent::Reset;
                        return Err(Error::Refused("interrupted by an urgent stop".into()));
                    }
                    if u == Urgent::Resume {
                        return Ok(());
                    }
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        fn urgent_channel(&self) -> Option<UrgentChannel> {
            Some(self.urgent.clone())
        }
    }

    fn stalled_session(program: &str) -> (Session, Arc<Mutex<Vec<Urgent>>>) {
        let (c, seen, entered) = Stalled::new();
        let mut s = Session::new(Box::new(c));
        s.load(program);
        s.start();
        // these tests look at a line of the program that waits, not at the modes set before it
        s.prelude_due = false;
        s.pump_async(1);
        assert!(s.busy(), "the line is waiting for its answer");
        // the stop must find the line waiting in the controller, not still on its way there
        let t0 = std::time::Instant::now();
        while !entered.load(Ordering::SeqCst) {
            assert!(
                t0.elapsed() < Duration::from_secs(5),
                "the line never arrived"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        (s, seen)
    }

    fn quickly(t0: std::time::Instant) {
        assert!(
            t0.elapsed() < Duration::from_secs(5),
            "the window waited for the line"
        );
    }

    /// A controller that writes down what it is told, answers as late as it is asked to and reports the state it is given.
    struct Recorder {
        family: eh3d_controller::Family,
        told: Arc<Mutex<Vec<String>>>,
        state: Arc<Mutex<State>>,
        slow: Duration,
        urgent: UrgentChannel,
    }

    type Told = Arc<Mutex<Vec<String>>>;

    fn recorder(
        family: eh3d_controller::Family,
        slow: Duration,
    ) -> (Session, Told, Arc<Mutex<State>>, UrgentChannel) {
        let told = Told::default();
        let state = Arc::new(Mutex::new(State::Idle));
        let urgent = UrgentChannel::new();
        let c = Recorder {
            family,
            told: Arc::clone(&told),
            state: Arc::clone(&state),
            slow,
            urgent: urgent.clone(),
        };
        (Session::new(Box::new(c)), told, state, urgent)
    }

    impl Controller for Recorder {
        fn family(&self) -> eh3d_controller::Family {
            self.family
        }
        fn capabilities(&self) -> eh3d_controller::Capabilities {
            SimController::new().capabilities()
        }
        fn status(&mut self) -> Result<Status, Error> {
            Ok(Status {
                state: *self.state.lock().unwrap(),
                ..Status::default()
            })
        }
        fn command(&mut self, command: Command) -> Result<(), Error> {
            std::thread::sleep(self.slow);
            self.told.lock().unwrap().push(format!("{command:?}"));
            Ok(())
        }
        fn send_line(&mut self, line: &str) -> Result<(), Error> {
            std::thread::sleep(self.slow);
            self.told.lock().unwrap().push(line.to_string());
            Ok(())
        }
        fn urgent_channel(&self) -> Option<UrgentChannel> {
            Some(self.urgent.clone())
        }
    }

    #[test]
    fn with_a_window_a_homing_or_a_typed_line_does_not_hold_it_and_the_stop_is_heard() {
        for what in 0..3 {
            let (mut s, _, _, urgent) =
                recorder(eh3d_controller::Family::Grbl, Duration::from_millis(1500));
            s.live = true;
            let t0 = Instant::now();
            match what {
                0 => s.home(),
                1 => s.mdi("G0 X1"),
                _ => s.go_zero_xy(),
            }
            assert!(t0.elapsed() < Duration::from_millis(700), "{what}");
            assert!(s.busy(), "{what}");
            s.estop();
            assert!(t0.elapsed() < Duration::from_millis(700), "{what}");
            assert!(urgent.take().contains(&Urgent::Reset), "{what}");
            s.wait_idle();
        }
    }

    #[test]
    fn with_a_window_a_homing_that_ends_counts_and_a_macro_goes_in_order() {
        let (mut s, told, _, _) = recorder(eh3d_controller::Family::Grbl, Duration::ZERO);
        s.live = true;
        s.home();
        s.wait_idle();
        assert!(s.homed());
        assert!(s.mdi_lines(&["M3 S100".to_string(), "G0 X1".to_string()]));
        s.wait_idle();
        assert_eq!(s.modal.spindle, 3);
        let told = told.lock().unwrap();
        assert_eq!(&told[told.len() - 2..], ["M3 S100", "G0 X1"]);
    }

    #[test]
    fn with_a_window_an_idle_controller_is_asked_how_it_is() {
        let (mut s, _, state, _) = recorder(eh3d_controller::Family::Grbl, Duration::ZERO);
        *state.lock().unwrap() = State::Run;
        s.refresh();
        assert_eq!(s.status.state, State::Run);
        s.live = true;
        // nothing is sent and nothing is asked for: the machine comes to rest by itself
        *state.lock().unwrap() = State::Idle;
        let t0 = Instant::now();
        while s.status.state != State::Idle {
            assert!(t0.elapsed() < Duration::from_secs(5), "never asked");
            s.pump_async(8);
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_program_is_not_done_while_the_machine_still_moves() {
        let (mut s, _, state, _) = recorder(eh3d_controller::Family::Grbl, Duration::ZERO);
        *state.lock().unwrap() = State::Run;
        s.load("G0 X10");
        s.start();
        s.pump(10);
        assert_eq!(s.next, 1);
        assert!(s.running, "the last line was only taken, not made");
        assert!(!s.log.iter().any(|l| l.contains("program done")));
        *state.lock().unwrap() = State::Idle;
        let t0 = Instant::now();
        while s.running {
            assert!(t0.elapsed() < Duration::from_secs(5), "never done");
            s.pump_async(8);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(s.log.last().unwrap().contains("program done"));
    }

    #[test]
    fn a_program_is_sent_after_millimetres_and_absolute_distances() {
        let (mut s, told, _, _) = recorder(eh3d_controller::Family::Grbl, Duration::ZERO);
        s.load("G0 X10");
        s.start();
        s.pump(10);
        assert_eq!(*told.lock().unwrap(), ["G21", "G90", "G0 X10"]);
        assert_eq!(
            s.next, 1,
            "the lines of the modes are not lines of the program"
        );
        // and whatever a typed line left behind
        let mut s = session();
        s.mdi("G20");
        s.load("G0 X10");
        s.start();
        s.pump(10);
        assert_eq!(s.status.machine_mm[0], 10.0);
    }

    #[test]
    fn a_stop_of_marlin_turns_the_spindle_and_the_coolant_off() {
        let (mut s, told, _, _) = recorder(eh3d_controller::Family::Marlin, Duration::ZERO);
        s.load("M3 S1000\nG1 X5 F100\nG1 X9");
        s.start();
        s.pump(2);
        s.stop();
        assert_eq!(s.modal.spindle, 5);
        let told = told.lock().unwrap();
        assert_eq!(&told[told.len() - 3..], ["Stop", "M5", "M9"]);
        drop(told);
        // with a line waiting for its answer: once the emitter is free
        let (mut s, told, _, _) =
            recorder(eh3d_controller::Family::Marlin, Duration::from_millis(100));
        s.load("G1 X5 F100\nG1 X9");
        s.start();
        s.pump_async(4);
        s.stop();
        s.wait_idle();
        let told = told.lock().unwrap();
        assert_eq!(&told[told.len() - 2..], ["M5", "M9"]);
    }

    #[test]
    fn a_pause_of_marlin_and_klipper_only_stops_sending_and_the_program_goes_on() {
        for family in [
            eh3d_controller::Family::Marlin,
            eh3d_controller::Family::Klipper,
        ] {
            let (mut s, told, _, urgent) = recorder(family, Duration::from_millis(100));
            s.load("G1 X1 F100\nG1 X2\nG1 X3");
            s.start();
            s.pump_async(8);
            s.pause();
            assert!(urgent.take().is_empty(), "no quick stop");
            s.wait_idle();
            assert!(s.paused && s.running, "{family:?}");
            let at = s.next;
            assert!(at < 3, "{family:?}");
            s.start();
            s.pump(8);
            assert!(!s.running, "{family:?}");
            let told = told.lock().unwrap();
            let moves = told.iter().filter(|l| l.starts_with("G1 ")).count();
            assert_eq!(moves, 3, "{family:?}: {told:?}");
            // the modes a pause cut off are set before the first line all the same
            let at = |w: &str| told.iter().position(|l| l == w);
            assert!(at("G90") < at("G1 X1 F100"), "{family:?}: {told:?}");
            assert!(told.iter().all(|l| l != "Pause" && l != "Resume"));
        }
    }

    #[test]
    fn the_position_follows_the_machine_while_a_line_waits_for_its_answer() {
        let (mut s, seen) = stalled_session("G1 X1\nG1 X2");
        let channel = s
            .urgent
            .clone()
            .expect("the controller has an urgent channel");
        let before = s.status.machine_mm[0];
        s.refresh();
        assert_eq!(
            s.status.machine_mm[0], before,
            "no report yet: the last status stays"
        );
        // the window calls `pump_async` every frame: that is what has to follow the machine
        for x in [12.5, 13.0] {
            let mut live = Status::default();
            live.machine_mm[0] = x;
            channel.publish_report(live);
            s.pump_async(1);
            assert!(s.busy(), "the line is still waiting");
            assert_eq!(s.status.machine_mm[0], x, "the report that came is shown");
        }
        s.stop();
        s.wait_idle();
        assert!(
            seen.lock().unwrap().contains(&Urgent::Status),
            "a status request went out of turn"
        );
    }

    fn door_session(no_door: bool) -> Session {
        use eh3d_controller::grbl::GrblController;
        use eh3d_controller::grblsim::{Flavor, GrblDevice};
        use eh3d_controller::wire::{Impair, WireLink};

        let mut device = GrblDevice::new(Flavor::Grbl);
        device.no_door = no_door;
        let controller = GrblController::new(WireLink::new(device, Impair::clean()))
            .with_spindle_stop_on_pause(true);
        let mut s = Session::new(Box::new(controller));
        s.spindle_stop_on_pause = true;
        s.mdi("M3 S8000");
        s.load("G0 X1\nG0 X2");
        s.start();
        s
    }

    #[test]
    fn a_pause_that_stops_the_spindle_goes_to_the_door_state_and_a_start_goes_on() {
        let mut s = door_session(false);
        s.pause();
        assert!(s.paused && s.running, "{:?}", s.log);
        assert_eq!((s.status.state, s.status.spindle_rpm), (State::Door, 0.0));
        s.start();
        assert!(!s.paused && s.running);
        assert_eq!(
            (s.status.state, s.status.spindle_rpm),
            (State::Idle, 8000.0)
        );
    }

    #[test]
    fn a_pause_whose_door_state_is_not_confirmed_stays_paused_and_says_so() {
        let mut s = door_session(true);
        s.pause();
        assert!(s.paused && s.running, "{:?}", s.log);
        assert_eq!(s.status.state, State::Hold);
        let said = logwords::say("en", Lg::SpindleNotStopped, &[] as &[&str]);
        assert!(s.log.contains(&said), "{:?}", s.log);
    }

    #[test]
    fn a_start_resumes_a_running_program_that_stands_in_the_door_state_without_rewinding_it() {
        let mut s = door_session(false);
        s.pump(1);
        let next = s.next;
        s.status.state = State::Door;
        assert!(s.held_at_door());
        s.start();
        assert_eq!(s.next, next, "the program was not started again");
        assert!(s.running && !s.paused && !s.held_at_door());
    }

    #[test]
    fn a_pause_out_of_turn_that_does_not_reach_the_door_state_is_said_once() {
        let (mut s, seen) = stalled_session("G1 X1");
        s.spindle_stop_on_pause = true;
        s.pause();
        assert!(s.door_due.is_some());
        let said = logwords::say("en", Lg::SpindleNotStopped, &[] as &[&str]);
        s.pump_async(1);
        assert!(!s.log.contains(&said), "the controller still has time");
        s.door_due = Some(Instant::now());
        s.pump_async(1);
        s.pump_async(1);
        assert_eq!(
            s.log.iter().filter(|l| **l == said).count(),
            1,
            "{:?}",
            s.log
        );
        s.stop();
        s.wait_idle();
        assert!(seen.lock().unwrap().contains(&Urgent::Hold));
    }

    #[test]
    fn the_emergency_stop_is_heard_while_a_line_waits_for_its_answer() {
        let (mut s, seen) = stalled_session("G1 X1\nG1 X2");
        let t0 = std::time::Instant::now();
        s.estop();
        quickly(t0);
        assert!(!s.running && !s.paused);
        s.wait_idle();
        assert_eq!(*seen.lock().unwrap(), vec![Urgent::Reset]);
        assert!(s.alarm(), "the status after the reset says alarm");
        assert!(s.log.iter().any(|l| l == "EMERGENCY STOP"));
        assert!(
            s.log.iter().all(|l| !l.contains("interrupted")),
            "a line cut short by the stop is not a failure: {:?}",
            s.log
        );
    }

    #[test]
    fn the_stop_is_heard_while_a_line_waits_for_its_answer() {
        let (mut s, seen) = stalled_session("G1 X1\nG1 X2");
        let t0 = std::time::Instant::now();
        s.stop();
        quickly(t0);
        s.wait_idle();
        assert_eq!(*seen.lock().unwrap(), vec![Urgent::StopJob]);
        assert!(!s.running && s.log.iter().all(|l| !l.contains("interrupted")));
    }

    #[test]
    fn the_pause_is_heard_and_the_program_goes_on_when_the_operator_starts_again() {
        let (mut s, seen) = stalled_session("G1 X1");
        let t0 = std::time::Instant::now();
        s.pause();
        quickly(t0);
        assert!(s.paused && s.busy(), "the line is still waiting");
        // nothing but the urgent bytes is asked of a controller that is busy
        s.mdi("G0 X9");
        assert!(s.log.iter().any(|l| l.contains("busy")), "{:?}", s.log);
        s.start();
        assert!(!s.paused);
        s.wait_idle();
        assert_eq!(*seen.lock().unwrap(), vec![Urgent::Hold, Urgent::Resume]);
        assert_eq!(s.next, 1, "the line was taken once the machine went on");
    }

    #[test]
    fn a_controller_with_no_urgent_channel_says_that_the_stop_cannot_be_given_out_of_turn() {
        struct Plain(SimController);
        impl Controller for Plain {
            fn family(&self) -> eh3d_controller::Family {
                self.0.family()
            }
            fn capabilities(&self) -> eh3d_controller::Capabilities {
                self.0.capabilities()
            }
            fn status(&mut self) -> Result<Status, Error> {
                self.0.status()
            }
            fn command(&mut self, c: Command) -> Result<(), Error> {
                self.0.command(c)
            }
            fn send_line(&mut self, line: &str) -> Result<(), Error> {
                std::thread::sleep(Duration::from_millis(150));
                self.0.send_line(line)
            }
        }
        let mut s = Session::new(Box::new(Plain(SimController::new())));
        s.load("G0 X1");
        s.start();
        s.pump_async(1);
        assert!(s.busy());
        s.stop();
        assert!(
            s.log.iter().any(|l| l.contains("cannot take it")),
            "{:?}",
            s.log
        );
        s.wait_idle();
        assert!(!s.running);
    }

    #[test]
    fn the_program_goes_to_the_emitter_in_batches_and_the_window_sees_its_progress() {
        let mut s = session();
        s.load("G0 X1\nG0 X2\nG0 X3\nG0 X4");
        s.start();
        s.pump_async(3);
        s.wait_idle();
        assert_eq!((s.next, s.status.machine_mm[0]), (3, 3.0));
        assert!(s.running);
        s.pump_async(3);
        s.wait_idle();
        assert!(!s.running);
        assert_eq!(s.status.machine_mm[0], 4.0);
        assert!(s.log.last().unwrap().contains("program done"));
    }

    #[test]
    fn a_program_in_relative_distances_is_not_resumed_and_the_codes_of_the_work_are_put_back() {
        let mut s = session();
        s.load("G21 G91\nG1 X5 F100\nG1 X5\nG1 X5\n");
        assert!(!s.resume_at_safe(2, 4.0, 0.0));
        assert!(!s.running && !s.paused && s.resume_preamble.is_empty());
        assert!(s.log.iter().any(|l| l.contains("G91")), "{:?}", s.log);
        // in absolute distances the work coordinate system, the plane and the tool length come back before the tool moves
        let mut s = session();
        s.load("G21 G90 G55 G18\nG43.1 Z-2.5\nG0 X5 Y6 Z6\nG1 X9 F100\nG1 X10");
        assert!(s.resume_at_safe(4, 4.0, 0.0));
        let p = s.resume_preamble.clone();
        let at = |t: &str| {
            p.iter()
                .position(|l| l == t)
                .unwrap_or_else(|| panic!("{t} in {p:?}"))
        };
        assert!(at("G90") < at("G55") && at("G55") < at("G0 Z4"));
        assert!(at("G18") < at("G0 Z4") && at("G43.1 Z-2.5") < at("G0 Z4"));
        let g = s.modal.g_codes();
        assert!(g.contains(&"G55".to_string()) && g.contains(&"G18".to_string()));
        assert!(g.contains(&"G43.1".to_string()));
    }

    #[test]
    fn a_resumed_program_lowers_the_tool_only_when_the_operator_says_so() {
        let mut s = session();
        s.load("G21 G90\nG0 X5 Y6 Z2\nG1 Z-1.5 F150\nG1 X20 Y6\nG1 X30");
        assert!(s.resume_at_safe(4, 4.0, 0.0));
        // first Start: over the point, at the safe height, still paused
        s.start();
        s.wait_idle();
        assert!(s.paused, "the tool waits over the point");
        assert_eq!(s.status.machine_mm[2], 4.0);
        assert!(
            s.log.iter().any(|l| l.contains("press Start again")),
            "{:?}",
            s.log
        );
        // second Start: down to the Z the program had, at the feed of the program, and on
        s.start();
        s.wait_idle();
        assert!(!s.paused && s.running);
        assert_eq!(s.status.machine_mm[2], -1.5);
        assert_eq!(s.modal.feed, Some(150.0));
        // a line with a Z of its own lowers the tool by itself: no descent
        let mut s = session();
        s.load("G21 G90\nG0 X5 Y6 Z2\nG1 Z-1.5 F150\nG1 X20 Y6\nG1 Z-3 X30");
        assert!(s.resume_at_safe(4, 4.0, 0.0));
        s.start();
        s.wait_idle();
        assert!(!s.paused, "nothing to confirm");
        assert_eq!(s.status.machine_mm[2], 4.0);
        // a program that was above the safe height has nothing to lower
        let mut s = session();
        s.load("G21 G90\nG0 X5 Y6 Z6\nG1 X20 Y6\nG1 X30");
        assert!(s.resume_at_safe(3, 4.0, 0.0));
        s.start();
        s.wait_idle();
        assert!(!s.paused);
    }

    #[test]
    fn the_descent_is_never_faster_than_the_plunge_feed() {
        let mut s = session();
        s.resume_plunge_feed_mm_min = 100.0;
        s.load("G21 G90\nG0 X5 Y6 Z2\nG1 Z-1 F3000\nG1 X20 Y6\nG1 X30");
        assert!(s.resume_at_safe(4, 4.0, 0.0));
        let d = s.resume_descent.clone().expect("a descent");
        assert_eq!(d.lines[0], "G1 Z-1.0000 F100");
    }

    #[test]
    fn the_descent_uses_the_feed_of_the_settings_when_the_program_had_none() {
        let mut s = session();
        s.resume_plunge_feed_mm_min = 80.0;
        s.load("G21 G90\nG0 X5 Y6 Z2\nG1 Z-1\nG1 X20 Y6\nG1 X30");
        assert!(s.resume_at_safe(4, 4.0, 0.0));
        let d = s.resume_descent.clone().expect("a descent");
        assert_eq!(d.lines[0], "G1 Z-1.0000 F80");
    }

    #[test]
    fn a_shifted_zero_a_lost_place_or_a_mode_still_on_is_never_resumed_and_nothing_is_sent() {
        for (program, next, want) in [
            (
                "G21 G90\nG0 X5 Y5 Z5\nG92 X0 Y0 Z0\nG1 X1 F100\nG1 X2",
                4,
                "G92",
            ),
            ("G21 G90\nG92.3\nG0 X1 Y1 Z5\nG0 X2", 3, "G92"),
            ("G21 G90\nG81 X1 Y1 Z-1 R1 F50\nX2\nG80", 3, "canned cycle"),
            ("G21 G90\nG41 D1 G1 X1 F50\nG1 X5", 2, "compensation"),
            ("G21 G90\nG0 X5 Y6 Z2\nG53 G0 Z0\nG0 X9", 3, "G53"),
            ("G21 G90\nG0 X5 Y6 Z2\nG28\nG0 X9 Y9\nG1 X10", 4, "G28"),
            ("G21 G90\nG0 X5 Y6 Z2\nG28 G91 Z0\nG90\nG0 X9", 5, "G28"),
        ] {
            let (mut s, sent) = touchy_session(|_, _| 0.0);
            s.load(program);
            let why = s.recovery_refusal(next, 16).unwrap_or_default();
            assert!(why.contains(want), "{program}: {why}");
            assert!(!s.resume_at_safe(next, 4.0, 0.0), "{program}");
            assert!(!s.running && !s.paused && s.resume_preamble.is_empty());
            s.pump(10);
            assert!(sent.lock().unwrap().is_empty(), "{program}");
        }
        // an offset the controller keeps, set where lines may have run, refuses the recovery of a program that failed
        let mut s = session();
        s.load("G21 G90\nG0 X5 Y6 Z2\nG1 X6 F50\nG1 X7\nG10 L20 P1 X0\nG1 X8");
        let why = s.recovery_refusal(2, 16).unwrap_or_default();
        assert!(why.contains("line 5") && why.contains("G10"), "{why}");
        // once the shift is taken away, or every axis was named again, the program goes on
        for (program, next) in [
            ("G21 G90\nG92 X0\nG92.1\nG0 X1 Y1 Z5\nG0 X2", 4),
            ("G21 G90\nG28 G91 Z0\nG90\nG0 X1 Y1\nG0 Z5\nG0 X2", 5),
            ("G21 G90\nG53 G0 Z0\nG0 X1 Y1 Z5\nG0 X2", 3),
        ] {
            let mut s = session();
            s.load(program);
            assert_eq!(s.recovery_refusal(next, 16), None, "{program}");
        }
    }

    #[test]
    fn the_lines_of_a_resume_reach_the_controller_exactly_and_the_offset_keeps_its_units() {
        let (mut s, sent) = touchy_session(|_, _| 0.0);
        s.load("G20 G90\nG43.1 Z-1.5\nM3 S9000\nG0 X1 Y2 Z1\nG1 X2 F10\nG1 X3\n");
        assert!(s.resume_at_safe(5, 4.0, 0.0));
        assert!(sent.lock().unwrap().is_empty());
        s.start();
        s.wait_idle();
        s.pump(10);
        assert_eq!(
            *sent.lock().unwrap(),
            [
                "G21",
                "G90",
                "G20",
                "G43.1 Z-1.5",
                "G21",
                "G0 Z4",
                "M3 S9000",
                "G0 X50.8000 Y50.8000",
                "G20",
                "F10",
                "G1",
                "G1 X3",
            ]
        );
    }

    #[test]
    fn a_program_taken_up_after_a_failure_sends_again_the_moves_the_buffer_may_have_lost() {
        let (mut s, sent) = touchy_session(|_, _| 0.0);
        s.load("G21 G90\nG0 X0 Y0 Z6\nG1 X1 F100\n; a\nG1 X2\n; b\nG1 X3\n; c\n");
        // all eight lines were taken, and the buffer held the last two moves
        let next = crate::recovery::backed_off(&s.program, 8, 2);
        assert_eq!(next, 4);
        assert!(s.resume_at_safe(next, 4.0, 0.0));
        s.start();
        s.wait_idle();
        s.pump(10);
        assert_eq!(
            *sent.lock().unwrap(),
            [
                "G21",
                "G90",
                "G0 Z4",
                "G0 X1.0000 Y0.0000",
                "F100",
                "G1",
                "G1 X2",
                "G1 X3",
            ]
        );
    }

    /// A controller with a probe: it keeps where the head is, takes the lines of a touch and answers a contact at the height of a surface.
    struct Touchy {
        sent: Arc<Mutex<Vec<String>>>,
        at: (f64, f64, f64),
        surface: fn(f64, f64) -> f64,
        miss_at: Option<usize>,
        touches: usize,
        family: eh3d_controller::Family,
    }

    impl Touchy {
        fn new(surface: fn(f64, f64) -> f64) -> (Touchy, Arc<Mutex<Vec<String>>>) {
            let sent = Arc::new(Mutex::new(Vec::new()));
            (
                Touchy {
                    sent: Arc::clone(&sent),
                    at: (0.0, 0.0, 5.0),
                    surface,
                    miss_at: None,
                    touches: 0,
                    family: eh3d_controller::Family::Grbl,
                },
                sent,
            )
        }
    }

    impl Controller for Touchy {
        fn family(&self) -> eh3d_controller::Family {
            self.family
        }
        fn capabilities(&self) -> eh3d_controller::Capabilities {
            eh3d_controller::Capabilities {
                probe: true,
                ..SimController::new().capabilities()
            }
        }
        fn status(&mut self) -> Result<Status, Error> {
            let mut machine_mm = [0.0; AXES];
            machine_mm[..3].copy_from_slice(&[self.at.0, self.at.1, self.at.2]);
            Ok(Status {
                state: State::Idle,
                machine_mm,
                ..Status::default()
            })
        }
        fn command(&mut self, _command: Command) -> Result<(), Error> {
            Ok(())
        }
        fn send_line(&mut self, line: &str) -> Result<(), Error> {
            self.sent.lock().unwrap().push(line.to_string());
            if line.starts_with("G38.2") {
                self.touches += 1;
                if Some(self.touches) == self.miss_at {
                    return Err(Error::Refused("error:9".into()));
                }
                self.at.2 = (self.surface)(self.at.0, self.at.1);
            } else if let Some(rest) = line.strip_prefix("G0 X") {
                let (x, y) = rest.split_once(" Y").unwrap();
                self.at.0 = x.parse().unwrap();
                self.at.1 = y.parse().unwrap();
            } else if let Some(z) = line.strip_prefix("G0 Z") {
                self.at.2 = z.parse().unwrap();
            }
            Ok(())
        }
    }

    fn marlin_session() -> Session {
        use eh3d_controller::marlin::{MarlinController, MarlinDevice};
        use eh3d_controller::wire::{Impair, WireLink};
        Session::new(Box::new(MarlinController::new(WireLink::new(
            MarlinDevice::new(),
            Impair::clean(),
        ))))
    }

    fn said(s: &Session, message: Lg) -> usize {
        let text = logwords::text("en", message);
        s.log.iter().filter(|l| *l == text).count()
    }

    #[test]
    fn the_z_probe_on_a_marlin_that_was_not_homed_goes_ahead_with_one_warning_and_the_z_stays_not_believed(
    ) {
        let mut s = marlin_session();
        assert!(s.probe_z(&ProbeCfg::default(), true), "{:?}", s.log);
        assert_eq!(said(&s, Lg::ProbeUntrusted), 1, "{:?}", s.log);
        s.wait_idle();
        assert!(!s.position_trusted()[2], "{:?}", s.log);
        // a Marlin that was homed gets no warning
        let mut s = marlin_session();
        s.home();
        assert!(s.probe_z(&ProbeCfg::default(), true), "{:?}", s.log);
        assert_eq!(said(&s, Lg::ProbeUntrusted), 0, "{:?}", s.log);
        // an order that was not confirmed is refused first, whatever the position
        let mut s = marlin_session();
        assert!(!s.probe_z(&ProbeCfg::default(), false));
        assert_eq!(said(&s, Lg::ProbeUntrusted), 0, "{:?}", s.log);
    }

    #[test]
    fn the_z_probe_on_marlin_sets_the_zero_with_g92_and_never_with_g10() {
        let (mut c, sent) = Touchy::new(|_, _| 0.0);
        c.family = eh3d_controller::Family::Marlin;
        let mut s = Session::new(Box::new(c));
        let cfg = ProbeCfg {
            plate_mm: 1.2,
            ..ProbeCfg::default()
        };
        assert!(s.probe_z(&cfg, true), "{:?}", s.log);
        s.wait_idle();
        let lines = sent.lock().unwrap().clone();
        assert!(lines.iter().any(|l| l == "G38.2 Z-10 F20"), "{lines:?}");
        assert!(lines.iter().any(|l| l == "G92 Z1.2"), "{lines:?}");
        assert!(lines.iter().all(|l| !l.starts_with("G10")), "{lines:?}");
        // a controller that is not Marlin keeps `G10 L20`
        let (mut s, sent) = touchy_session(|_, _| 0.0);
        assert!(s.probe_z(&cfg, true), "{:?}", s.log);
        s.wait_idle();
        let lines = sent.lock().unwrap().clone();
        assert!(lines.iter().any(|l| l == "G10 L20 P0 Z1.2"), "{lines:?}");
    }

    /// Whether a line of the log says (in English) what the text of `needle` says.
    #[test]
    fn a_program_with_a_system_line_is_not_started() {
        let (mut s, told, ..) = recorder(eh3d_controller::Family::Grbl, Duration::ZERO);
        s.load("M3 S1000\nG1 Z-1 F100\n$H");
        s.start();
        assert!(!s.running, "{:?}", s.log);
        s.pump(8);
        assert!(told.lock().unwrap().iter().all(|l| l != "M3 S1000"));
    }

    #[test]
    fn a_program_cut_short_by_a_line_it_cannot_send_leaves_the_spindle_stopped() {
        let (mut s, told, ..) = recorder(eh3d_controller::Family::Grbl, Duration::ZERO);
        s.load("M3 S1000\nG1 Z-1 F100\n$H");
        // gone on with in the middle, past what the start looks for
        s.resume_at(0);
        s.start();
        for _ in 0..4 {
            s.pump(8);
        }
        assert!(!s.running, "{:?}", s.log);
        let told = told.lock().unwrap().clone();
        let at = |w: &str| told.iter().rposition(|l| l == w);
        assert!(at("M5") > at("G1 Z-1 F100"), "{told:?}");
    }

    fn told(s: &Session, needle: &str) -> usize {
        s.log.iter().filter(|l| l.contains(needle)).count()
    }

    #[test]
    fn a_marlin_that_was_not_homed_is_not_believed_and_homing_gives_the_belief_back() {
        let mut s = marlin_session();
        assert_eq!(s.position_trusted(), [false; 3]);
        s.home();
        assert_eq!(s.position_trusted(), [true; 3], "{:?}", s.log);
    }

    #[test]
    fn a_g92_that_marlin_follows_after_the_homing_leaves_the_position_believed() {
        let mut s = marlin_session();
        s.home();
        s.mdi("G92 Z0");
        s.mdi("G92 X5");
        assert_eq!(s.position_trusted(), [true; 3], "{:?}", s.log);
        s.zero();
        assert_eq!(s.position_trusted(), [true; 3], "{:?}", s.log);
    }

    #[test]
    fn a_g92_before_the_first_homing_leaves_that_axis_not_believed_and_the_tool_setter_refused() {
        let mut s = marlin_session();
        // a shift made away from the home cannot be told from the place of the home: it is not believed after the homing
        s.mdi("G1 X50 F600");
        s.mdi("G92 X0");
        s.home();
        assert_eq!(s.position_trusted(), [false, true, true], "{:?}", s.log);
        assert!(!s.measure_tool(&SetterCfg::default(), true));
        assert_eq!(said(&s, Lg::SetterUntracked), 1, "{:?}", s.log);
        assert!(s.inflight.is_none());
    }

    #[test]
    fn the_tool_setter_is_refused_on_a_marlin_that_was_not_homed() {
        let mut s = marlin_session();
        assert!(!s.measure_tool(&SetterCfg::default(), true));
        assert_eq!(said(&s, Lg::SetterUntracked), 1, "{:?}", s.log);
        assert!(s.inflight.is_none());
    }

    #[test]
    fn grbl_is_always_believed_whatever_a_line_did_to_the_zero() {
        let (mut s, _) = touchy_session(|_, _| 0.0);
        s.mdi("G92 Z0");
        assert_eq!(s.position_trusted(), [true; 3]);
        s.measure_tool(&SetterCfg::default(), true);
        assert_eq!(said(&s, Lg::SetterUntracked), 0, "{:?}", s.log);
    }

    #[test]
    fn a_jog_held_by_the_soft_limits_is_refused_where_the_position_is_not_believed_and_goes_after_the_homing(
    ) {
        let mut s = marlin_session();
        s.soft_limits = Some([(0.0, 100.0), (0.0, 100.0), (0.0, 50.0)]);
        s.limits_need_homing = false;
        s.step_mm = 1.0;
        let before = s.status.machine_mm[0];
        s.jog(0, 1.0);
        assert_eq!(said(&s, Lg::JogUntrusted), 1, "{:?}", s.log);
        assert_eq!(s.status.machine_mm[0], before, "nothing was sent");
        s.home();
        let homed = s.status.machine_mm[0];
        s.jog(0, 1.0);
        assert_eq!(said(&s, Lg::JogUntrusted), 1, "not again: {:?}", s.log);
        assert_eq!(s.status.machine_mm[0], homed + 1.0, "{:?}", s.log);
    }

    #[test]
    fn a_jog_with_no_limits_or_with_limits_that_wait_for_the_homing_goes_before_the_homing() {
        let mut s = marlin_session();
        s.step_mm = 1.0;
        let before = s.status.machine_mm[0];
        s.jog(0, 1.0);
        assert_eq!(
            s.status.machine_mm[0],
            before + 1.0,
            "no limits: {:?}",
            s.log
        );
        let mut s = marlin_session();
        s.step_mm = 1.0;
        s.soft_limits = Some([(0.0, 100.0), (0.0, 100.0), (0.0, 50.0)]);
        s.limits_need_homing = true;
        let before = s.status.machine_mm[0];
        s.jog(0, 1.0);
        assert_eq!(
            s.status.machine_mm[0],
            before + 1.0,
            "limits that wait: {:?}",
            s.log
        );
        assert_eq!(said(&s, Lg::JogUntrusted), 0, "{:?}", s.log);
    }

    #[test]
    fn a_program_that_moves_in_machine_coordinates_does_not_start_where_the_position_is_not_believed(
    ) {
        let mut s = marlin_session();
        s.load("G21 G90\nG0 X1\nG53 G0 Z0\n");
        s.start();
        assert!(!s.running, "{:?}", s.log);
        assert_eq!(
            told(&s, "line 3 moves in machine coordinates"),
            1,
            "{:?}",
            s.log
        );
        s.home();
        s.start();
        assert!(s.running, "after the homing it starts: {:?}", s.log);
    }

    #[test]
    fn a_program_in_work_coordinates_starts_on_a_marlin_that_was_not_homed() {
        let mut s = marlin_session();
        s.load("G21 G90\nG0 X1\n");
        s.start();
        assert!(s.running, "{:?}", s.log);
        assert_eq!(told(&s, "machine coordinates"), 0, "{:?}", s.log);
    }

    #[test]
    fn the_switch_of_the_motion_file_lifts_every_refusal_of_the_position() {
        let mut s = marlin_session();
        s.refuse_untrusted = false;
        assert_eq!(s.position_trusted(), [true; 3]);
        s.soft_limits = Some([(0.0, 100.0), (0.0, 100.0), (0.0, 50.0)]);
        s.jog(0, 1.0);
        assert_eq!(said(&s, Lg::JogUntrusted), 0, "{:?}", s.log);
        s.load("G53 G0 Z0\n");
        s.start();
        assert!(s.running, "{:?}", s.log);
    }

    fn touchy_session(surface: fn(f64, f64) -> f64) -> (Session, Arc<Mutex<Vec<String>>>) {
        let (c, sent) = Touchy::new(surface);
        (Session::new(Box::new(c)), sent)
    }

    /// A controller whose jog goes on after the order: it says `Jog` until it is told to stop.
    struct Sticky {
        sent: Arc<Mutex<Vec<String>>>,
        jogging: bool,
    }

    impl Controller for Sticky {
        fn family(&self) -> eh3d_controller::Family {
            eh3d_controller::Family::Grbl
        }
        fn capabilities(&self) -> eh3d_controller::Capabilities {
            SimController::new().capabilities()
        }
        fn status(&mut self) -> Result<Status, Error> {
            Ok(Status {
                state: if self.jogging {
                    State::Jog
                } else {
                    State::Idle
                },
                ..Status::default()
            })
        }
        fn command(&mut self, command: Command) -> Result<(), Error> {
            match command {
                Command::Jog { .. } => {
                    self.jogging = true;
                    self.sent.lock().unwrap().push("jog".into());
                }
                Command::JogStop => {
                    self.jogging = false;
                    self.sent.lock().unwrap().push("stop".into());
                }
                _ => {}
            }
            Ok(())
        }
        fn send_line(&mut self, _line: &str) -> Result<(), Error> {
            Ok(())
        }
    }

    #[test]
    fn jogs_that_cross_are_normal_and_do_not_trip_the_guard_because_the_move_in_progress_is_cancelled_first(
    ) {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let inner = Sticky {
            sent: Arc::clone(&sent),
            jogging: false,
        };
        let guard =
            crate::guard::GuardHandle::new(Box::new(inner), crate::motioncfg::GuardCfg::default());
        let mut s = Session::new(Box::new(guard.clone()));
        s.step_mm = 1.0;
        s.jog(0, 1.0);
        // the first jog still moves: another axis, then the other way
        s.jog(1, 1.0);
        s.jog(1, -1.0);
        assert_eq!(guard.tripped(), None, "{:?}", s.log);
        assert!(s.log.iter().all(|l| !l.contains("jog:")), "{:?}", s.log);
        assert_eq!(
            sent.lock().unwrap().join(","),
            "jog,stop,jog,stop,jog",
            "a stop goes before each jog that changes the axis or the way"
        );
        // the same axis and way again renews the target: no stop between
        s.jog(1, -1.0);
        assert_eq!(sent.lock().unwrap().join(","), "jog,stop,jog,stop,jog,jog");
        assert_eq!(guard.tripped(), None);
    }

    #[test]
    fn with_the_cancel_turned_off_a_crossing_jog_is_a_second_move_order_and_the_guard_stops_the_machine(
    ) {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let inner = Sticky {
            sent: Arc::clone(&sent),
            jogging: false,
        };
        let guard =
            crate::guard::GuardHandle::new(Box::new(inner), crate::motioncfg::GuardCfg::default());
        let mut s = Session::new(Box::new(guard.clone()));
        s.cancel_crossing_jog = false;
        s.step_mm = 1.0;
        s.jog(0, 1.0);
        s.jog(1, 1.0);
        assert_eq!(guard.tripped(), Some(crate::guard::Trip::TwoMoves));
        // the second order was not sent, and the machine was told to stop
        assert_eq!(sent.lock().unwrap().join(","), "jog,stop");
        assert!(s.log.iter().any(|l| l.contains("jog:")), "{:?}", s.log);
    }

    #[test]
    fn jogs_in_any_order_from_a_fixed_seed_never_trip_the_guard_and_never_send_two_moves_in_a_row()
    {
        let mut seed: u64 = 0x1065_EED0_0000_0005;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let sent = Arc::new(Mutex::new(Vec::new()));
        let inner = Sticky {
            sent: Arc::clone(&sent),
            jogging: false,
        };
        let guard =
            crate::guard::GuardHandle::new(Box::new(inner), crate::motioncfg::GuardCfg::default());
        let mut s = Session::new(Box::new(guard.clone()));
        s.step_mm = 1.0;
        for _ in 0..300 {
            let axis = (next() % 3) as usize;
            let dir = if next() % 2 == 0 { 1.0 } else { -1.0 };
            s.jog(axis, dir);
            assert_eq!(guard.tripped(), None, "{:?}", s.log);
        }
        // two different jog orders never follow each other without a stop between them
        let sent = sent.lock().unwrap();
        let mut last_jog_since_stop = false;
        let mut jogs = 0;
        for c in sent.iter() {
            match c.as_str() {
                "jog" => {
                    jogs += 1;
                    last_jog_since_stop = true;
                }
                "stop" => assert!(last_jog_since_stop, "a stop with nothing to stop"),
                other => panic!("{other}"),
            }
            if c == "stop" {
                last_jog_since_stop = false;
            }
        }
        assert_eq!(jogs, 300);
    }

    #[test]
    fn a_jog_after_the_last_one_ended_needs_no_stop_and_without_the_cancel_the_guard_would_have_tripped(
    ) {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let inner = Sticky {
            sent: Arc::clone(&sent),
            jogging: false,
        };
        // the guard alone, as the session used to meet it: a crossing jog is a second move order
        let mut bare = crate::guard::Guarded::new(inner, crate::motioncfg::GuardCfg::default());
        let jog = |axis| Command::Jog {
            axis,
            distance_mm: 1.0,
            feed_mm_min: 300.0,
        };
        assert!(bare.command(jog(0)).is_ok());
        assert!(bare.command(jog(1)).is_err());
        assert_eq!(bare.tripped(), Some(crate::guard::Trip::TwoMoves));
        // the session over a controller that is idle when the next jog comes: nothing is cancelled and nothing is said
        let (mut s, sent) = touchy_session(|_, _| 0.0);
        s.step_mm = 1.0;
        s.jog(0, 1.0);
        s.jog(1, 1.0);
        assert!(sent.lock().unwrap().is_empty());
        assert!(s.log.is_empty(), "{:?}", s.log);
    }

    #[test]
    fn the_tool_setter_moves_nothing_unconfirmed_and_gives_the_length_of_a_believable_touch() {
        let cfg = SetterCfg::default();
        let (mut s, sent) = touchy_session(|_, _| -23.5);
        assert!(!s.measure_tool(&cfg, false));
        assert!(sent.lock().unwrap().is_empty());
        assert_eq!(s.setter_length, None);
        assert!(s.measure_tool(&cfg, true));
        s.wait_idle();
        assert_eq!(s.setter_length, Some(-23.5), "{:?}", s.log);
        assert!(sent.lock().unwrap().iter().any(|l| l == "G38.2 Z-60 F60"));
        // a touch outside the travel of the cycle is not believed and gives no length
        let (mut s, _) = touchy_session(|_, _| -90.0);
        assert!(s.measure_tool(&cfg, true));
        s.wait_idle();
        assert_eq!(s.setter_length, None);
        assert!(
            s.log.iter().any(|l| l.contains("outside the travel")),
            "{:?}",
            s.log
        );
        // the simulator has no probe: refused, with the reason
        let mut sim = session();
        assert!(!sim.measure_tool(&cfg, true));
        assert!(
            sim.log.iter().any(|l| l.contains("no probe")),
            "{:?}",
            sim.log
        );
    }

    #[test]
    fn a_jog_stops_at_the_end_of_the_travel_when_the_limits_are_on() {
        let mut s = session();
        s.step_mm = 10.0;
        s.soft_limits = Some([(0.0, 15.0), (0.0, 100.0), (-50.0, 50.0)]);
        s.jog(0, 1.0);
        assert_eq!(s.status.machine_mm[0], 10.0);
        // the second step would reach 20, past the 15 where the travel ends: refused whole, not cut to fit
        s.jog(0, 1.0);
        assert_eq!(s.status.machine_mm[0], 10.0);
        assert!(s.log.iter().any(|l| l.contains("refused")), "{:?}", s.log);
        // a step that fits goes, up to the limit itself
        s.step_mm = 5.0;
        s.jog(0, 1.0);
        assert_eq!(s.status.machine_mm[0], 15.0);
        // from the limit outwards nothing moves
        s.jog(0, 1.0);
        assert_eq!(s.status.machine_mm[0], 15.0);
        assert!(
            s.log.iter().any(|l| l.contains("end of its travel")),
            "{:?}",
            s.log
        );
        // and the way back is free
        s.step_mm = 10.0;
        s.jog(0, -1.0);
        assert_eq!(s.status.machine_mm[0], 5.0);
    }

    #[test]
    fn the_limits_that_need_homing_hold_only_after_the_machine_was_homed() {
        let mut s = session();
        s.step_mm = 10.0;
        s.soft_limits = Some([(0.0, 15.0), (0.0, 100.0), (-50.0, 50.0)]);
        s.limits_need_homing = true;
        assert!(!s.homed());
        // before homing nothing stops the step past the limit
        s.jog(0, 1.0);
        s.jog(0, 1.0);
        assert_eq!(s.status.machine_mm[0], 20.0);
        s.jog(0, -1.0);
        s.jog(0, -1.0);
        s.home();
        assert!(s.homed());
        s.jog(0, 1.0);
        s.jog(0, 1.0);
        assert_eq!(s.status.machine_mm[0], 10.0, "{:?}", s.log);
        // a reset takes the homing away
        s.estop();
        assert!(!s.homed());
    }

    /// A session whose limits (0 to 15 mm in X) wait for the homing, with steps of 10 mm.
    fn waiting_session() -> Session {
        let mut s = session();
        s.step_mm = 10.0;
        s.soft_limits = Some([(0.0, 15.0), (0.0, 100.0), (-50.0, 50.0)]);
        s.limits_need_homing = true;
        s
    }

    /// Two steps of 10 mm after a homing: the second would pass the 15 mm and is refused.
    fn assert_the_limits_hold(s: &mut Session) {
        assert!(s.homed(), "{:?}", s.log);
        let before = s.status.machine_mm[0];
        s.jog(0, 1.0);
        s.jog(0, 1.0);
        assert_eq!(s.status.machine_mm[0], before + 10.0, "{:?}", s.log);
    }

    /// Two steps of 10 mm with no homing known: both go.
    fn assert_the_jog_is_free(s: &mut Session) {
        assert!(!s.homed(), "{:?}", s.log);
        let before = s.status.machine_mm[0];
        s.jog(0, 1.0);
        s.jog(0, 1.0);
        assert_eq!(s.status.machine_mm[0], before + 20.0, "{:?}", s.log);
    }

    #[test]
    fn an_alarm_a_stop_and_an_emergency_stop_take_the_homing_away_and_the_jog_is_free_again() {
        let mut s = waiting_session();
        assert_the_jog_is_free(&mut s);
        assert_eq!(said(&s, Lg::HomingLost), 0, "nothing to lose: {:?}", s.log);
        s.home();
        assert_the_limits_hold(&mut s);
        s.mdi("G0 X9000");
        assert!(s.alarm());
        assert_eq!(said(&s, Lg::HomingLost), 1, "{:?}", s.log);
        s.unlock();
        assert_the_jog_is_free(&mut s);
        s.home();
        assert_the_limits_hold(&mut s);
        s.stop();
        assert_eq!(said(&s, Lg::HomingLost), 2, "{:?}", s.log);
        assert_the_jog_is_free(&mut s);
        s.home();
        assert_the_limits_hold(&mut s);
        s.estop();
        assert_eq!(said(&s, Lg::HomingLost), 3, "{:?}", s.log);
        s.unlock();
        assert_the_jog_is_free(&mut s);
    }

    #[test]
    fn a_homing_typed_by_hand_counts_and_a_part_of_one_does_not() {
        for family in [Family::Grbl, Family::GrblHal, Family::FluidNc] {
            assert!(is_homing_line(family, " $h "), "{family:?}");
            assert!(!is_homing_line(family, "G28"), "{family:?}");
        }
        for family in [Family::Marlin, Family::Klipper] {
            assert!(is_homing_line(family, "g28 ; all"), "{family:?}");
            assert!(!is_homing_line(family, "G28 X"), "{family:?}");
            assert!(!is_homing_line(family, "$H"), "{family:?}");
        }
        let mut s = waiting_session();
        s.mdi("$H");
        assert_the_limits_hold(&mut s);
    }

    #[test]
    fn motors_freed_on_a_marlin_lift_the_limits_until_the_next_homing() {
        let mut s = marlin_session();
        s.step_mm = 10.0;
        s.soft_limits = Some([(0.0, 5.0), (0.0, 100.0), (0.0, 50.0)]);
        s.limits_need_homing = true;
        s.home();
        let homed = s.status.machine_mm[0];
        s.jog(0, 1.0);
        assert_eq!(s.status.machine_mm[0], homed, "held: {:?}", s.log);
        s.mdi("M84");
        s.jog(0, 1.0);
        assert_eq!(s.status.machine_mm[0], homed + 10.0, "free: {:?}", s.log);
        assert_eq!(said(&s, Lg::HomingLost), 1, "{:?}", s.log);
        assert_eq!(said(&s, Lg::JogUntrusted), 0, "{:?}", s.log);
        s.mdi("G28");
        let homed = s.status.machine_mm[0];
        s.jog(0, 1.0);
        assert_eq!(s.status.machine_mm[0], homed, "held again: {:?}", s.log);
    }

    #[test]
    fn a_controller_that_stops_answering_takes_the_homing_away() {
        struct Unplugged(SimController, Arc<AtomicBool>);
        impl Controller for Unplugged {
            fn family(&self) -> eh3d_controller::Family {
                self.0.family()
            }
            fn capabilities(&self) -> eh3d_controller::Capabilities {
                self.0.capabilities()
            }
            fn status(&mut self) -> Result<Status, Error> {
                if self.1.load(Ordering::SeqCst) {
                    return Err(Error::Link("unplugged".to_string()));
                }
                self.0.status()
            }
            fn command(&mut self, c: Command) -> Result<(), Error> {
                self.0.command(c)
            }
            fn send_line(&mut self, line: &str) -> Result<(), Error> {
                self.0.send_line(line)
            }
        }
        let gone = Arc::new(AtomicBool::new(false));
        let mut s = Session::new(Box::new(Unplugged(SimController::new(), gone.clone())));
        s.soft_limits = Some([(0.0, 15.0), (0.0, 100.0), (-50.0, 50.0)]);
        s.limits_need_homing = true;
        s.home();
        assert!(s.homed());
        gone.store(true, Ordering::SeqCst);
        s.refresh();
        assert!(!s.homed());
        assert_eq!(said(&s, Lg::HomingLost), 1, "{:?}", s.log);
    }

    #[test]
    fn a_probe_moves_nothing_without_the_confirmation_and_not_on_a_controller_without_a_probe() {
        let (mut s, sent) = touchy_session(|_, _| 0.0);
        assert!(!s.probe_z(&ProbeCfg::default(), false));
        assert!(!s.probe_grid([0.0, 0.0, 10.0, 10.0], 2, 2, &ProbeCfg::default(), false));
        assert!(sent.lock().unwrap().is_empty());
        assert!(
            s.log.iter().any(|l| l.contains("not confirmed")),
            "{:?}",
            s.log
        );
        // the simulator has no probe
        let mut sim = session();
        assert!(!sim.probe_z(&ProbeCfg::default(), true));
        assert!(
            sim.log.iter().any(|l| l.contains("no probe")),
            "{:?}",
            sim.log
        );
        // values that make no sense are refused before anything is sent
        let bad = ProbeCfg {
            depth_mm: 0.0,
            ..ProbeCfg::default()
        };
        assert!(!s.probe_z(&bad, true));
        assert!(sent.lock().unwrap().is_empty());
        // a program that runs does not share the controller with a probe
        s.load("G0 X1");
        s.start();
        assert!(!s.probe_z(&ProbeCfg::default(), true));
    }

    #[test]
    fn the_z_probe_sends_its_cycle_through_the_emitter() {
        let (mut s, sent) = touchy_session(|_, _| 0.0);
        let cfg = ProbeCfg {
            plate_mm: 1.2,
            ..ProbeCfg::default()
        };
        assert!(s.probe_z(&cfg, true));
        s.wait_idle();
        assert_eq!(
            *sent.lock().unwrap(),
            vec![
                "G21",
                "G91",
                "G38.2 Z-10 F20",
                "G90",
                "G10 L20 P0 Z1.2",
                "G91",
                "G0 Z2",
                "G90"
            ]
        );
        assert!(
            s.log.iter().any(|l| l.contains("zero of Z is set")),
            "{:?}",
            s.log
        );
        assert!(!s.busy());
    }

    #[test]
    fn a_probe_cycle_runs_in_millimetres_and_a_controller_in_inches_goes_back_to_them() {
        let (mut s, sent) = touchy_session(|_, _| 0.0);
        s.mdi("G20");
        sent.lock().unwrap().clear();
        assert!(s.probe_z(&ProbeCfg::default(), true));
        s.wait_idle();
        {
            let lines = sent.lock().unwrap();
            assert_eq!(lines.first().map(String::as_str), Some("G21"), "{lines:?}");
            assert_eq!(lines.last().map(String::as_str), Some("G20"), "{lines:?}");
        }
        assert!(s.modal.inches);
        sent.lock().unwrap().clear();
        assert!(s.probe_grid([0.0, 0.0, 10.0, 10.0], 2, 2, &ProbeCfg::default(), true));
        s.wait_idle();
        assert_eq!(
            sent.lock().unwrap().first().map(String::as_str),
            Some("G21")
        );
        assert_eq!(sent.lock().unwrap().last().map(String::as_str), Some("G20"));
        // a touch that fails puts the distances and the units back too
        let (mut c, sent) = Touchy::new(|_, _| 0.0);
        c.miss_at = Some(1);
        let mut s = Session::new(Box::new(c));
        s.mdi("G20");
        assert!(s.probe_z(&ProbeCfg::default(), true));
        s.wait_idle();
        let lines = sent.lock().unwrap().clone();
        assert_eq!(&lines[lines.len() - 2..], ["G90", "G20"], "{lines:?}");
        assert!(s.modal.inches);
        // in millimetres nothing else is added at the end
        let (mut s, sent) = touchy_session(|_, _| 0.0);
        assert!(s.probe_z(&ProbeCfg::default(), true));
        s.wait_idle();
        assert_eq!(sent.lock().unwrap().last().map(String::as_str), Some("G90"));
    }

    #[test]
    fn zero_writes_the_work_system_in_use_and_not_always_the_first() {
        let (mut s, sent) = touchy_session(|_, _| 0.0);
        // in G54 the order of the controller is used
        s.zero();
        assert!(sent.lock().unwrap().is_empty());
        s.mdi("G55");
        s.zero_axes(&[0, 2]);
        assert_eq!(
            sent.lock().unwrap().last().map(String::as_str),
            Some("G10 L20 P0 X0 Z0")
        );
        s.zero();
        assert_eq!(
            sent.lock().unwrap().last().map(String::as_str),
            Some("G10 L20 P0 X0 Y0 Z0")
        );
        assert!(!s.hand_shift);
    }

    #[test]
    fn a_shift_of_the_zero_given_by_hand_is_kept_in_mind_until_it_is_taken_back() {
        let (mut s, _) = touchy_session(|_, _| 0.0);
        assert!(!s.hand_shift);
        s.mdi("G92 X0");
        assert!(s.hand_shift);
        s.mdi("G4 P1");
        assert!(s.hand_shift);
        s.mdi("G92.1");
        assert!(!s.hand_shift);
        s.mdi("G92 Y0");
        s.mdi("(a note) G92.2");
        assert!(!s.hand_shift);
        s.mdi("G92.3");
        assert!(s.hand_shift);
    }

    #[test]
    fn the_log_and_the_reasons_not_to_resume_are_told_in_the_language_of_the_window() {
        let mut s = session();
        s.set_lang("es");
        s.load("G91\nG1 X1 F10\nG1 X2");
        assert!(!s.resume_at_safe(2, 4.0, 0.0));
        assert!(
            s.log
                .last()
                .is_some_and(|l| l.starts_with("reanudación:") && l.contains("(G91)")),
            "{:?}",
            s.log
        );
        s.load("G0 X1\nG92 X0\nG0 X2");
        let why = s.resume_refusal(2).unwrap();
        assert!(why.contains("línea 2") && why.contains("línea 3"), "{why}");
        s.load("G0 X1");
        s.start();
        s.jog(0, 1.0);
        assert!(s
            .log
            .iter()
            .any(|l| l == "desplazamiento manual: hay un programa en marcha"));
        s.pump(10);
        assert!(
            s.log.iter().any(|l| l == "programa terminado"),
            "{:?}",
            s.log
        );
        s.set_lang("de");
        s.estop();
        assert_eq!(s.log.last().map(String::as_str), Some("NOT-HALT"));
    }

    #[test]
    fn a_grid_builds_the_height_map_that_then_corrects_the_program_and_can_be_put_back() {
        let (mut s, _) = touchy_session(|x, _| -1.0 + x * 0.1);
        assert!(s.probe_grid([0.0, 0.0, 10.0, 10.0], 3, 3, &ProbeCfg::default(), true));
        s.wait_idle();
        let map = s.height_map.clone().expect("a map");
        assert_eq!((map.nx, map.ny), (3, 3));
        assert!(
            (map.offset_at(10.0, 10.0) - 1.0).abs() < 1e-9,
            "{:?}",
            map.z
        );
        // no map, no correction
        let (mut empty, _) = touchy_session(|_, _| 0.0);
        empty.load("G1 X1 F10");
        assert!(!empty.apply_height_map(1.0));
        // the program is corrected, and put back as it was
        s.load("M3 S100\nG0 X0 Y0\nG1 Z-1 F100\nG1 X10\nM30");
        let original = s.program.clone();
        assert!(s.apply_height_map(5.0));
        assert!(s.corrected() && s.program.len() > original.len());
        assert!(!s.apply_height_map(5.0), "it is not corrected twice");
        assert!(
            s.program.iter().any(|l| l == "G1 X10 Y0 Z0"),
            "{:?}",
            s.program
        );
        assert!(s.drop_height_correction());
        assert!(!s.corrected() && s.program == original);
        // a program that leaves the probed area is not corrected
        s.load("G0 X0 Y0 Z1\nG1 X50 F10");
        assert!(!s.apply_height_map(5.0));
        assert!(
            s.log.iter().any(|l| l.contains("probed area")),
            "{:?}",
            s.log
        );
        // loading another program forgets the way back
        s.load("G0 X0 Y0 Z1\nG1 X1 F10");
        assert!(s.apply_height_map(5.0));
        s.load("G1 X2 F10");
        assert!(!s.corrected());
    }

    #[test]
    fn a_touch_that_misses_ends_the_grid_and_puts_the_distances_back() {
        let (mut c, sent) = Touchy::new(|_, _| 0.0);
        c.miss_at = Some(2);
        let mut s = Session::new(Box::new(c));
        assert!(s.probe_grid([0.0, 0.0, 10.0, 10.0], 2, 2, &ProbeCfg::default(), true));
        s.wait_idle();
        assert!(s.height_map.is_none());
        assert!(
            s.log.iter().any(|l| l.contains("probe (G38.2")),
            "{:?}",
            s.log
        );
        assert_eq!(sent.lock().unwrap().last().map(String::as_str), Some("G90"));
    }
}
