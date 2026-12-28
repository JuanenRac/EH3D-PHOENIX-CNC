// =============================================================================
// EH3D-PHOENIX-CNC - src/session_lift_tests.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// The lift pause on the simulated GRBL, with every byte it was sent kept (included in the tests of `session.rs`).

use super::*;
use eh3d_controller::grblsim::{Flavor, GrblDevice};
use eh3d_controller::sim::SimController;
use eh3d_controller::wire::{Device, Impair, WireLink};

/// What the simulated machine heard and how it stands.
#[derive(Default)]
struct Heard {
    /// The lines and the real-time bytes other than the status question, in order.
    lines: Vec<String>,
    partial: Vec<u8>,
    position: [f64; 3],
    spindle: f64,
}

struct Recorder {
    device: GrblDevice,
    heard: Arc<Mutex<Heard>>,
}

impl Device for Recorder {
    fn input(&mut self, bytes: &[u8]) -> Vec<u8> {
        let out = self.device.input(bytes);
        let mut heard = self.heard.lock().unwrap();
        for &b in bytes {
            match b {
                b'?' | b'\r' => {}
                b'!' | b'~' | 0x18 | 0x84 => heard.lines.push(format!("<{b:02X}>")),
                b'\n' => {
                    let line = String::from_utf8_lossy(&std::mem::take(&mut heard.partial)).into();
                    heard.lines.push(line);
                }
                _ => heard.partial.push(b),
            }
        }
        heard.position = self.device.position();
        heard.spindle = self.device.spindle_rpm();
        out
    }
}

/// The program of the tests: cuts at Z -2 (machine -12, the zero of the work being at Z -10).
const CUT: &str = "G21 G90\nM3 S8000\nM8\nG0 X10 Y10\nG1 Z-2 F50\nG1 X20 F300\nG1 X30";

/// A session on the simulated GRBL, homed, with the zero of the work at machine X0 Y0 Z-10 and the program run up to line 6 (the tool is
/// in the cut), and what the machine heard from then on.
fn lift_session(program: &str, lines: usize, homed: bool) -> (Session, Arc<Mutex<Heard>>) {
    use eh3d_controller::grbl::GrblController;

    let heard = Arc::new(Mutex::new(Heard::default()));
    let device = Recorder {
        device: GrblDevice::new(Flavor::Grbl),
        heard: Arc::clone(&heard),
    };
    let controller = GrblController::new(WireLink::new(device, Impair::clean()));
    let mut s = Session::new(Box::new(controller));
    if homed {
        s.home();
    }
    s.mdi("G0 Z-10");
    s.mdi("G10 L20 P1 Z0");
    s.lift_on_pause = Some(LiftCfg {
        safe_z_mm: 5.0,
        spindle_wait_s: 0.01,
    });
    s.load(program);
    s.start();
    for _ in 0..lines {
        s.pump(1);
    }
    heard.lock().unwrap().lines.clear();
    (s, heard)
}

fn taken(heard: &Arc<Mutex<Heard>>) -> Vec<String> {
    std::mem::take(&mut heard.lock().unwrap().lines)
}

/// The lines that move the machine or turn the spindle on.
fn acting(lines: &[String]) -> Vec<&String> {
    lines
        .iter()
        .filter(|l| {
            l.starts_with("G0 Z")
                || l.starts_with("G1")
                || l.starts_with("M3")
                || l.starts_with("$J")
        })
        .collect()
}

fn said(s: &Session, message: Lg, args: &[&str]) -> bool {
    s.log.contains(&logwords::say("en", message, args))
}

#[test]
fn a_lift_pause_lifts_then_stops_the_spindle_and_two_starts_bring_it_back_in_order() {
    let (mut s, heard) = lift_session(CUT, 6, true);
    assert_eq!(heard.lock().unwrap().position, [20.0, 10.0, -12.0]);
    s.pause();
    s.wait_idle();
    assert_eq!(
        taken(&heard),
        [
            "G4 P0.01",
            "G21",
            "G90",
            "G0 Z5.0000",
            "M5",
            "M9",
            "G4 P0.01"
        ]
    );
    assert!(s.running && s.paused && s.next == 6, "{:?}", s.log);
    assert_eq!(heard.lock().unwrap().position, [20.0, 10.0, -5.0]);
    assert_eq!(heard.lock().unwrap().spindle, 0.0);
    assert!(said(&s, Lg::LiftUp, &["5.000"]), "{:?}", s.log);
    // nothing goes out by itself
    s.pump(8);
    assert_eq!(taken(&heard), Vec::<String>::new());

    s.start();
    s.wait_idle();
    assert_eq!(taken(&heard), ["M3 S8000", "M8"]);
    assert!(s.paused, "the tool is not lowered by the first Start");
    assert_eq!(heard.lock().unwrap().position, [20.0, 10.0, -5.0]);
    assert_eq!(heard.lock().unwrap().spindle, 8000.0);
    s.pump(8);
    assert_eq!(taken(&heard), Vec::<String>::new());

    s.start();
    s.wait_idle();
    assert_eq!(
        taken(&heard),
        [
            "G21",
            "G90",
            "G1 Z-2.0000 F100",
            "G4 P0.01",
            "G21",
            "F300",
            "G21",
            "G1"
        ]
    );
    assert!(s.running && !s.paused, "{:?}", s.log);
    assert_eq!(heard.lock().unwrap().position, [20.0, 10.0, -12.0]);
    s.pump(8);
    assert_eq!(taken(&heard), ["G1 X30"]);
    assert!(!s.running);
}

#[test]
fn the_lift_is_off_by_default_and_the_pause_is_the_feed_hold() {
    let (mut s, heard) = lift_session(CUT, 6, true);
    assert!(Session::new(Box::new(SimController::new()))
        .lift_on_pause
        .is_none());
    s.lift_on_pause = None;
    s.pause();
    s.wait_idle();
    assert_eq!(taken(&heard), ["<21>"]);
}

#[test]
fn without_a_homing_nothing_is_lifted_and_the_log_says_so() {
    let (mut s, heard) = lift_session(CUT, 6, false);
    s.pause();
    s.wait_idle();
    assert_eq!(taken(&heard), ["<21>"]);
    assert!(said(&s, Lg::LiftNoPosition, &[]), "{:?}", s.log);
    assert!(s.paused && !s.lift_draining());
    s.start();
    s.wait_idle();
    assert_eq!(taken(&heard), ["<7E>"]);
}

#[test]
fn nothing_is_started_or_lowered_when_the_machine_was_moved_during_the_pause() {
    for after_spindle in [false, true] {
        let (mut s, heard) = lift_session(CUT, 6, true);
        s.pause();
        s.wait_idle();
        if after_spindle {
            s.start();
            s.wait_idle();
        }
        s.jog(0, 1.0);
        taken(&heard);
        s.start();
        s.wait_idle();
        let lines = taken(&heard);
        assert!(acting(&lines).is_empty(), "{lines:?}");
        assert!(said(&s, Lg::LiftMoved, &[]), "{:?}", s.log);
        assert!(s.running && s.paused);
    }
}

#[test]
fn nothing_is_started_or_lowered_when_the_homing_was_lost_or_the_zero_changed() {
    for lost in [true, false] {
        let (mut s, heard) = lift_session(CUT, 6, true);
        s.pause();
        s.wait_idle();
        if lost {
            s.lose_homing();
        } else {
            s.zero_axes(&[2]);
        }
        taken(&heard);
        s.start();
        s.wait_idle();
        let lines = taken(&heard);
        assert!(acting(&lines).is_empty(), "{lines:?}");
        assert!(said(&s, Lg::LiftMoved, &[]), "{:?}", s.log);
    }
}

#[test]
fn a_tool_that_is_already_above_the_safe_height_is_not_moved_down() {
    let (mut s, heard) = lift_session("G21 G90\nM3 S8000\nG0 Z8\nG0 X5", 3, true);
    s.pause();
    s.wait_idle();
    let lines = taken(&heard);
    assert!(!lines.iter().any(|l| l.starts_with("G0 Z")), "{lines:?}");
    assert!(lines.contains(&"M5".to_string()));
    s.start();
    s.wait_idle();
    s.start();
    s.wait_idle();
    let lines = taken(&heard);
    assert!(!lines.iter().any(|l| l.starts_with("G1 Z")), "{lines:?}");
    assert!(!s.paused);
}

#[test]
fn a_safe_height_past_the_travel_is_not_gone_to() {
    let (mut s, heard) = lift_session(CUT, 6, true);
    s.soft_limits = Some([(0.0, 300.0), (0.0, 200.0), (-50.0, -8.0)]);
    s.pause();
    s.wait_idle();
    let lines = taken(&heard);
    assert!(acting(&lines).is_empty(), "{lines:?}");
    assert!(lines.contains(&"<21>".to_string()), "{lines:?}");
    assert!(said(&s, Lg::LiftNoRoom, &["5.000"]), "{:?}", s.log);
}

#[test]
fn an_arc_that_is_not_said_again_keeps_the_ordinary_pause() {
    let (mut s, heard) = lift_session("G21 G90\nM3 S8000\nG1 X1 F100\nG0 X2\nX3", 4, true);
    s.program[4] = "X3 Y0".to_string();
    s.program[3] = "G2 X2 Y0 I0.5 J0".to_string();
    s.pause();
    s.wait_idle();
    assert_eq!(taken(&heard), ["<21>"]);
    assert!(said(&s, Lg::LiftNoState, &["5"]), "{:?}", s.log);
}

#[test]
fn a_stop_after_the_lift_resets_and_nothing_is_started_or_lowered() {
    let (mut s, heard) = lift_session(CUT, 6, true);
    s.pause();
    s.wait_idle();
    taken(&heard);
    s.stop();
    s.wait_idle();
    let lines = taken(&heard);
    assert!(acting(&lines).is_empty(), "{lines:?}");
    assert!(!s.running && !s.paused && !s.lift_draining());
    assert_eq!(heard.lock().unwrap().spindle, 0.0);
}

#[test]
fn a_stop_while_the_spindle_gets_to_speed_stops_it() {
    let (mut s, heard) = lift_session(CUT, 6, true);
    s.lift_on_pause = Some(LiftCfg {
        safe_z_mm: 5.0,
        spindle_wait_s: 30.0,
    });
    s.pause();
    s.wait_idle();
    let t0 = std::time::Instant::now();
    s.start();
    std::thread::sleep(Duration::from_millis(100));
    s.stop();
    s.wait_idle();
    assert!(t0.elapsed() < Duration::from_secs(10));
    assert!(taken(&heard).contains(&"<18>".to_string()));
    assert_eq!(heard.lock().unwrap().spindle, 0.0);
    assert!(!s.running && !s.paused);
}

#[test]
fn a_lift_that_fails_half_way_ends_the_program_and_says_to_look_at_the_machine() {
    let (mut s, heard) = lift_session(CUT, 6, true);
    s.soft_limits = None;
    s.lift_on_pause = Some(LiftCfg {
        safe_z_mm: 500.0,
        spindle_wait_s: 0.0,
    });
    s.pause();
    s.wait_idle();
    assert!(said(&s, Lg::LiftFailed, &[]), "{:?}", s.log);
    assert!(!s.running && !s.paused);
    taken(&heard);
    s.pump(8);
    assert!(acting(&taken(&heard)).is_empty());
}

#[test]
fn a_second_press_of_pause_while_the_moves_finish_holds_the_feed_and_lifts_nothing() {
    let (mut s, heard) = lift_session(CUT, 6, true);
    s.pause();
    assert!(s.lift_draining());
    s.pause();
    assert!(s.paused && !s.lift_draining());
    s.wait_idle();
    let lines = taken(&heard);
    assert!(acting(&lines).is_empty(), "{lines:?}");
    assert!(lines.contains(&"<21>".to_string()), "{lines:?}");
}

#[test]
fn a_pause_while_a_line_is_in_flight_lifts_once_the_line_ended_and_the_program_goes_on_from_there()
{
    let (mut s, heard) = lift_session(CUT, 6, true);
    s.pump_async(1);
    s.pause();
    s.wait_idle();
    assert_eq!(heard.lock().unwrap().position[2], -5.0);
    assert_eq!(heard.lock().unwrap().spindle, 0.0);
    let lines = taken(&heard);
    let drain = lines.iter().position(|l| l == "G4 P0.01").unwrap();
    let up = lines.iter().position(|l| l == "G0 Z5.0000").unwrap();
    assert!(drain < up, "{lines:?}");
    s.start();
    s.wait_idle();
    s.start();
    s.wait_idle();
    s.pump(8);
    assert_eq!(heard.lock().unwrap().position, [30.0, 10.0, -12.0]);
    assert!(!s.running);
}
