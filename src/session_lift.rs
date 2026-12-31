// =============================================================================
// EH3D-PHOENIX-CNC - src/session_lift.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The pause of a GRBL or grblHAL program that takes the tool out of the work: off by default (`grbl_lift_on_pause`). Not tried on a real
//! machine.
//!
//! GRBL takes no move while its feed is held, so this pause does not hold the feed: no more lines of the program are sent, the moves
//! already sent are finished (`G4` answers when they are), and only then the tool goes straight up to the safe height and the spindle and
//! the coolant stop. A second press of Pause meanwhile holds the feed at once, as the ordinary pause does; the stop and the emergency stop
//! are heard at any moment. The first Start starts the spindle again and waits for it; only a second Start lowers the tool, at the plunge
//! feed or slower, and the program goes on.
//!
//! Nothing is moved unless the position is known (homed by this program and nothing since took that away) and, before the spindle is
//! started and again before the tool is lowered, the machine still stands where the pause left it.

use super::*;

/// What the pause that lifts the tool needs from the settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiftCfg {
    /// The Z (work coordinates, mm) the tool goes up to; a tool that is already higher is not moved.
    pub safe_z_mm: f64,
    /// How long the spindle gets to reach its speed before the tool may be lowered.
    pub spindle_wait_s: f64,
}

/// How far (mm) the machine may be from where the pause left it and still be the same place.
const SAME_PLACE: f64 = 0.01;

/// What the program had when it was paused, and where the tool was left.
#[derive(Debug, Clone)]
pub(super) struct Held {
    cfg: LiftCfg,
    modal: Modal,
    feed_in_inches: bool,
    /// The Z (work, mm) the tool was at in the cut.
    cut_z: f64,
    up_machine: [f64; 3],
    up_work: [f64; 3],
}

#[derive(Debug, Clone)]
pub(super) enum Lift {
    /// The moves already sent are being finished.
    Draining(LiftCfg),
    /// The tool is going up.
    Lifting(Held),
    /// Up, with the spindle stopped.
    Up(Held),
    /// The spindle is being started again.
    Spinning(Held),
    /// The spindle runs; the operator has to say that the tool may be lowered.
    Ready(Held),
    /// The tool is going down.
    Lowering,
}

/// Why the tool is not lifted.
enum Not {
    Position,
    State,
    Room,
}

fn units(inches: bool) -> &'static str {
    if inches {
        "G20"
    } else {
        "G21"
    }
}

impl Session {
    /// A program that stopped at a line it could not go past: the tool goes up to the safe height, when the pause is set to lift it and
    /// the position is known, and the spindle and the coolant stop.
    pub(super) fn leave_the_cut(&mut self) {
        if let Some(cfg) = self.lift_on_pause {
            if self.lift_family() && self.lift_position_known() {
                self.lift_settled();
                let z = self.status.work_mm[2];
                let rise = cfg.safe_z_mm - z;
                let past = self
                    .soft_limits
                    .is_some_and(|l| self.status.machine_mm[2] + rise > l[2].1 + 1e-6);
                if rise > 0.0005 && !past {
                    let up = format!("G0 Z{:.4}", cfg.safe_z_mm);
                    for line in ["G21", "G90", up.as_str()] {
                        let sent = self.ctl().send_line(line);
                        if let Err(e) = sent {
                            self.failed("stop", e);
                            break;
                        }
                        self.modal.apply(line);
                    }
                }
            }
        }
        self.send_off();
    }

    /// The moves already sent are being finished before the tool is lifted: a second press of Pause holds the feed at once.
    pub fn lift_draining(&self) -> bool {
        matches!(self.lift, Some(Lift::Draining(_)))
    }

    fn lift_family(&self) -> bool {
        matches!(
            self.family,
            Family::Grbl | Family::GrblHal | Family::FluidNc
        )
    }

    /// The position is known: homed, nothing since took that away, and the controller vouches for the three axes.
    fn lift_position_known(&self) -> bool {
        self.homed && !self.alarm() && self.position_trusted().iter().all(|t| *t)
    }

    fn lift_state_known(&self) -> bool {
        crate::startline::state_refusal(&self.program, self.next).is_none()
    }

    fn say_not_lifted(&mut self, why: Not, safe_z_mm: f64) {
        match why {
            Not::Position => self.note(Lg::LiftNoPosition),
            Not::State => {
                let line = (self.next + 1).to_string();
                self.tell(Lg::LiftNoState, &[line]);
            }
            Not::Room => self.tell(Lg::LiftNoRoom, &[format!("{safe_z_mm:.3}")]),
        }
    }

    /// Takes the pause for the lift when it is asked for and can be made; `false` leaves it to the ordinary pause.
    pub(super) fn lift_pause(&mut self) -> bool {
        let Some(cfg) = self.lift_on_pause else {
            return false;
        };
        if !self.lift_family() {
            return false;
        }
        let why = if !self.lift_position_known() {
            Some(Not::Position)
        } else if !self.lift_state_known() {
            Some(Not::State)
        } else {
            None
        };
        if let Some(why) = why {
            self.say_not_lifted(why, cfg.safe_z_mm);
            return false;
        }
        self.paused = true;
        self.halt.store(true, Ordering::SeqCst);
        self.lift = Some(Lift::Draining(cfg));
        self.note(Lg::LiftDraining);
        if self.inflight.is_none() {
            self.lift_drain();
        }
        true
    }

    /// Sends the line whose `ok` comes only when every move already sent has ended.
    pub(super) fn lift_drain(&mut self) {
        self.post(
            vec![Step::Line("G4 P0.01".to_string())],
            false,
            Then::Drained,
        );
    }

    /// The status once the report of the last move has passed.
    fn lift_settled(&mut self) -> State {
        for _ in 0..20 {
            self.refresh();
            if self.status.state != State::Run {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.status.state
    }

    /// The machine stands: the tool goes up and the spindle stops. When that cannot be done the ordinary pause is made instead.
    pub(super) fn lift_up(&mut self) {
        let Some(Lift::Draining(cfg)) = self.lift.take() else {
            return;
        };
        let state = self.lift_settled();
        if !self.running {
            return;
        }
        let z = self.status.work_mm[2];
        let rise = (cfg.safe_z_mm - z).max(0.0);
        let past = self
            .soft_limits
            .is_some_and(|l| rise > 0.0 && self.status.machine_mm[2] + rise > l[2].1 + 1e-6);
        let why = if state != State::Idle || !self.lift_position_known() || !z.is_finite() {
            Some(Not::Position)
        } else if !self.lift_state_known() {
            Some(Not::State)
        } else if past {
            Some(Not::Room)
        } else {
            None
        };
        if let Some(why) = why {
            self.say_not_lifted(why, cfg.safe_z_mm);
            self.hold_now();
            return;
        }
        let (feed_in_inches, _) = crate::startline::units_of_values(&self.program, self.next);
        let held = Held {
            cfg,
            modal: self.modal.clone(),
            feed_in_inches,
            cut_z: z,
            up_machine: [0.0; 3],
            up_work: [0.0; 3],
        };
        let mut lines = vec!["G21".to_string(), "G90".to_string()];
        if rise > 0.0005 {
            lines.push(format!("G0 Z{:.4}", cfg.safe_z_mm));
        }
        lines.extend(["M5", "M9", "G4 P0.01"].map(str::to_string));
        self.lift = Some(Lift::Lifting(held));
        self.post(Self::steps_of(&lines), false, Then::Lifted);
    }

    /// The lift ended well: where the tool was left is kept.
    pub(super) fn lift_done(&mut self) {
        let Some(Lift::Lifting(mut held)) = self.lift.take() else {
            return;
        };
        self.lift_settled();
        if !self.running {
            return;
        }
        held.up_machine
            .copy_from_slice(&self.status.machine_mm[..3]);
        held.up_work.copy_from_slice(&self.status.work_mm[..3]);
        let z = format!("{:.3}", held.up_work[2]);
        self.lift = Some(Lift::Up(held));
        self.tell(Lg::LiftUp, &[z]);
    }

    /// Whether the machine still stands where the pause left it, with its position known.
    fn lift_still_there(&mut self, held: &Held) -> bool {
        let state = self.lift_settled();
        let near =
            |a: &[f64], b: &[f64; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() <= SAME_PLACE);
        state == State::Idle
            && self.lift_position_known()
            && self.modal.wcs == held.modal.wcs
            && near(&self.status.machine_mm[..3], &held.up_machine)
            && near(&self.status.work_mm[..3], &held.up_work)
    }

    /// The feed (mm/min) the tool is lowered with: the one of the program when it is slower than the plunge feed.
    fn lift_feed(&self, held: &Held) -> f64 {
        let plunge = self.resume_plunge_feed_mm_min;
        let unit = if held.feed_in_inches { 25.4 } else { 1.0 };
        held.modal.feed.map_or(plunge, |f| (f * unit).min(plunge))
    }

    /// A Start while the program stands in the lift pause. Says whether there was one (then nothing else is done with the Start).
    pub(super) fn lift_start(&mut self) -> bool {
        let held = match &self.lift {
            None => return false,
            Some(Lift::Up(h)) | Some(Lift::Ready(h)) => h.clone(),
            Some(_) => {
                self.note(Lg::LiftWait);
                return true;
            }
        };
        if self.refuse_busy("resume") {
            return true;
        }
        if !self.lift_still_there(&held) {
            self.note(Lg::LiftMoved);
            return true;
        }
        // the look above may have found the controller gone, which ends the program
        if !self.running {
            return true;
        }
        if matches!(self.lift, Some(Lift::Up(_))) {
            let m = held.modal.clone();
            let mut lines = Vec::new();
            if m.spindle != 5 {
                let speed = m.speed.map(|s| format!(" S{s}")).unwrap_or_default();
                lines.push(format!("M{}{speed}", m.spindle));
                if held.cfg.spindle_wait_s > 0.0 {
                    lines.push(format!("{WAIT_MARK}{}", held.cfg.spindle_wait_s));
                }
            }
            if m.coolant != 9 {
                lines.push(format!("M{}", m.coolant));
            }
            self.lift = Some(Lift::Spinning(held));
            self.post(Self::steps_of(&lines), false, Then::Spun);
            return true;
        }
        let m = held.modal.clone();
        let mut lines = vec!["G21".to_string(), "G90".to_string()];
        if held.up_work[2] - held.cut_z > 0.0005 {
            lines.push(format!("G1 Z{:.4} F{}", held.cut_z, self.lift_feed(&held)));
            lines.push("G4 P0.01".to_string());
        }
        // the modes of the program, as it had them
        if let Some(f) = m.feed {
            lines.push(units(held.feed_in_inches).to_string());
            lines.push(format!("F{f}"));
        }
        lines.push(units(m.inches).to_string());
        if !m.absolute {
            lines.push("G91".to_string());
        }
        if m.motion <= 1 {
            lines.push(format!("G{}", m.motion));
        }
        self.lift = Some(Lift::Lowering);
        self.post(Self::steps_of(&lines), false, Then::Lowered);
        true
    }

    /// The spindle runs again: the operator is asked to say that the tool may be lowered.
    pub(super) fn lift_spun(&mut self) {
        let Some(Lift::Spinning(held)) = self.lift.take() else {
            return;
        };
        let z = format!("{:.3}", held.cut_z);
        let feed = self.lift_feed(&held).to_string();
        self.lift = Some(Lift::Ready(held));
        self.tell(Lg::LiftReady, &[z, feed]);
    }

    /// The tool is down again and the program goes on.
    pub(super) fn lift_lowered(&mut self) {
        if matches!(self.lift, Some(Lift::Lowering)) {
            self.lift = None;
            self.paused = false;
        }
    }
}
