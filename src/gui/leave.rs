// =============================================================================
// EH3D-PHOENIX-CNC - src/gui/leave.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Closing the window while the machine works. The close box of the window and Quit are held while a program runs or waits, an axis moves
//! or the spindle is on: the person chooses to stop and leave or to keep working. After "stop and leave" the window closes only once the
//! controller says that the machine is at rest; when it does not say so in time the person decides. A job on the EH3D server is not stopped
//! by closing the window.

use std::time::{Duration, Instant};

use eh3d_controller::State;
use eh3d_filedialog::Mode;

use super::*;
use crate::words::Msg;

/// How often the controller is asked while the stop is waited for.
const ASK_EVERY: Duration = Duration::from_millis(100);

/// Where the question about closing is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Leave {
    /// Stop and leave, or keep working.
    Asking,
    /// The stop was sent; `off_sent` once the spindle and the coolant were told to stop too.
    Stopping { since: Instant, off_sent: bool },
    /// The controller did not confirm in time that the machine is at rest.
    Unsure,
}

/// What was asked that would throw the program away.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Throw {
    Clear,
    Open(PathBuf),
    Example(usize),
    Quit,
}

impl App {
    /// The program now in the window is the one of a file (or an example): nothing is lost by leaving it.
    pub(super) fn mark_kept(&mut self) {
        self.kept = crate::workflow::program_key(&self.session.program);
    }

    /// Whether the program has something that no file holds: it was imported, made, transformed or edited since it was read or saved.
    pub(super) fn unsaved(&self) -> bool {
        self.session.program.iter().any(|l| !l.trim().is_empty())
            && self.kept != crate::workflow::program_key(&self.session.program)
    }

    /// Says whether `what` may go on now; with a program that would be lost the question is asked instead.
    pub(super) fn may_throw(&mut self, what: Throw) -> bool {
        if !self.unsaved() {
            return true;
        }
        self.win = Some(Win::Unsaved(what));
        false
    }

    pub(super) fn unsaved_window(&mut self, ctx: &egui::Context, what: Throw) -> Option<Win> {
        let mut discard = false;
        let mut save = false;
        let mut cancel = false;
        self.window(self.w(Msg::UnsavedTitle))
            .order(egui::Order::Foreground)
            .resizable(false)
            .default_width(440.0)
            .show(ctx, |ui| {
                ui.label(self.w(Msg::UnsavedAsk));
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    save = ui.button(self.w(Msg::UnsavedSave)).clicked();
                    discard = ui.button(self.w(Msg::UnsavedDiscard)).clicked();
                    cancel = ui.button(self.t(Text::McCancel)).clicked();
                });
            });
        if save {
            self.file_purpose = Purpose::Program;
            return Some(Win::Save(self.browser(Mode::Save)));
        }
        if discard {
            self.throw_away(what);
            return None;
        }
        (!cancel).then_some(Win::Unsaved(what))
    }

    /// The person said that the program may be lost: what was asked is done.
    pub(super) fn throw_away(&mut self, what: Throw) {
        self.mark_kept();
        match what {
            Throw::Clear => self.clear_program(),
            Throw::Open(path) => self.open(&path),
            Throw::Example(index) => self.load_example(index),
            Throw::Quit => self.quit = true,
        }
    }

    /// Takes the close box and Quit of this frame, goes on with a stop that was asked and draws the question.
    pub(super) fn leave_tick(&mut self, ctx: &egui::Context) {
        // the window of a picture closes by itself
        let close_box = self.shot.is_none() && ctx.input(|i| i.viewport().close_requested());
        let quit = std::mem::take(&mut self.quit);
        if (close_box || quit) && !self.leaving {
            if self.leave.is_none() {
                self.session.collect();
                // a controller that does not answer ends the program of the session, not the movement: then what was known before stands
                let was_at_rest = self.session.at_rest();
                let at_rest = if self.session.confirm_status() {
                    self.session.at_rest()
                } else {
                    was_at_rest
                };
                if at_rest && self.unsaved() {
                    self.win = Some(Win::Unsaved(Throw::Quit));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                } else if at_rest {
                    self.leaving = true;
                    if !close_box {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                } else {
                    self.leave = Some(Leave::Asking);
                    // the question has to be seen, also when the window was minimised
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
            }
            if close_box && !self.leaving {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        } else if quit {
            // chosen by hand, with no confirmation
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.leave_drive(ctx);
        self.leave_window(ctx);
    }

    /// Stops the program, then the spindle and the coolant; the window closes when the controller confirms it.
    pub(super) fn leave_stop(&mut self) {
        // the line the program had reached stays saved, so that the next start can offer to go on from it
        self.session.stop();
        self.leave = Some(Leave::Stopping {
            since: Instant::now(),
            off_sent: false,
        });
    }

    /// The question is put away and the window stays.
    pub(super) fn leave_stay(&mut self) {
        self.leave = None;
    }

    /// The window closes with no confirmation: only offered when the controller did not give one.
    pub(super) fn leave_anyway(&mut self) {
        self.leave = None;
        self.quit = true;
        self.leaving = true;
    }

    fn leave_close(&mut self, ctx: &egui::Context) {
        self.leave = None;
        // the machine is at rest; a program that is in no file is still asked about
        if self.unsaved() {
            self.win = Some(Win::Unsaved(Throw::Quit));
            return;
        }
        self.leaving = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn leave_drive(&mut self, ctx: &egui::Context) {
        let Some(Leave::Stopping { since, off_sent }) = self.leave else {
            return;
        };
        ctx.request_repaint_after(ASK_EVERY);
        self.session.collect();
        if !self.session.busy() {
            if !off_sent {
                // a controller in alarm was reset: it takes no line and its spindle is off
                if self.session.status.state != State::Alarm {
                    let mut lines = Vec::new();
                    if self.session.spindle_may_turn() || self.session.modal.spindle != 5 {
                        lines.push("M5".to_string());
                    }
                    if self.session.modal.coolant != 9 {
                        lines.push("M9".to_string());
                    }
                    if self.session.live && !lines.is_empty() {
                        // both in one hand-over: the second would find the controller busy with the first
                        self.session.mdi_lines(&lines);
                    } else {
                        for line in &lines {
                            self.session.mdi(line);
                        }
                    }
                }
                self.leave = Some(Leave::Stopping {
                    since,
                    off_sent: true,
                });
            }
            if !self.session.busy() && self.session.confirm_status() && self.session.at_rest() {
                self.leave_close(ctx);
                return;
            }
        }
        if since.elapsed().as_secs_f64() >= self.settings.tuning.leave_wait_s {
            self.leave = Some(Leave::Unsure);
        }
    }

    fn leave_window(&mut self, ctx: &egui::Context) {
        let Some(leave) = self.leave else { return };
        let mut stop = false;
        let mut stay = false;
        let mut anyway = false;
        self.window(self.w(Msg::LeaveTitle))
            .order(egui::Order::Foreground)
            .resizable(false)
            .default_width(440.0)
            .show(ctx, |ui| {
                let text = match leave {
                    Leave::Asking => Msg::LeaveAsk,
                    Leave::Stopping { .. } => Msg::LeaveStopping,
                    Leave::Unsure => Msg::LeaveUnsure,
                };
                ui.label(self.w(text));
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    match leave {
                        Leave::Asking => stop = ui.button(self.w(Msg::LeaveStop)).clicked(),
                        Leave::Stopping { .. } => {}
                        Leave::Unsure => {
                            stop = ui.button(self.w(Msg::LeaveRetry)).clicked();
                            anyway = ui.button(self.w(Msg::LeaveAnyway)).clicked();
                        }
                    }
                    stay = ui.button(self.w(Msg::LeaveStay)).clicked();
                });
            });
        if stop {
            self.leave_stop();
        } else if anyway {
            self.leave_anyway();
            ctx.request_repaint();
        } else if stay {
            self.leave_stay();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::shell::Shell;
    use super::*;
    use crate::link::Dialect;
    use egui::ViewportCommand;
    use eh3d_controller::faulty::{Fault, FaultyController};
    use eh3d_controller::sim::SimController;

    /// One frame of the whole window, with the close box pressed or not; what the window asked of the system.
    fn frame(s: &mut Shell, ctx: &egui::Context, close_box: bool) -> Vec<ViewportCommand> {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::Vec2::new(1400.0, 800.0),
            )),
            ..Default::default()
        };
        if close_box {
            input
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .events
                .push(egui::ViewportEvent::Close);
        }
        let mut out = ctx.run_ui(input, |ui| s.draw(ui));
        out.textures_delta.clear();
        out.viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|v| v.commands.clone())
            .unwrap_or_default()
    }

    /// Frames until the window asks to be closed; false when it never does.
    fn closes(s: &mut Shell, ctx: &egui::Context) -> bool {
        (0..500).any(|_| {
            std::thread::sleep(Duration::from_millis(2));
            frame(s, ctx, false).contains(&ViewportCommand::Close)
        })
    }

    /// A program with the spindle on, long enough not to end during a test.
    fn long_program() -> String {
        format!(
            "G21 G90\nM3 S1000\n{}M5\nM30",
            "G1 X1 F100\nG1 X0\n".repeat(5000)
        )
    }

    fn running() -> (Shell, egui::Context) {
        let mut a = App::isolated();
        a.session.load(&long_program());
        // as if it came from a file: the question about a program no file holds has its own tests
        a.mark_kept();
        a.session.start();
        let mut s = Shell::new(a);
        let ctx = egui::Context::default();
        for _ in 0..3 {
            frame(&mut s, &ctx, false);
        }
        assert!(s.app().borrow().session.running);
        (s, ctx)
    }

    #[test]
    fn the_close_box_asks_while_a_program_runs_and_the_window_stays_open() {
        let (mut s, ctx) = running();
        let asked = frame(&mut s, &ctx, true);
        assert!(asked.contains(&ViewportCommand::CancelClose), "{asked:?}");
        assert_eq!(s.app().borrow().leave, Some(Leave::Asking));
        // nothing was stopped by the question, and a second press does not close either
        assert!(s.app().borrow().session.running);
        assert!(frame(&mut s, &ctx, true).contains(&ViewportCommand::CancelClose));
        for lang in [
            Lang::En,
            Lang::Es,
            Lang::It,
            Lang::De,
            Lang::Fr,
            Lang::Pt,
            Lang::Zh,
            Lang::Ja,
        ] {
            s.app().borrow_mut().lang = lang;
            frame(&mut s, &ctx, false);
        }
    }

    #[test]
    fn quit_from_the_menu_asks_while_the_spindle_is_on() {
        let mut a = App::isolated();
        a.session.spindle(Some(1000.0));
        a.shortcut(keys::Shortcut::Quit);
        let mut s = Shell::new(a);
        let ctx = egui::Context::default();
        let asked = frame(&mut s, &ctx, false);
        assert!(!asked.contains(&ViewportCommand::Close), "{asked:?}");
        assert_eq!(s.app().borrow().leave, Some(Leave::Asking));
    }

    #[test]
    fn a_machine_at_rest_closes_without_a_question() {
        let ctx = egui::Context::default();
        let mut s = Shell::new(App::isolated());
        let asked = frame(&mut s, &ctx, true);
        assert!(!asked.contains(&ViewportCommand::CancelClose), "{asked:?}");
        assert_eq!(s.app().borrow().leave, None);

        let mut a = App::isolated();
        a.shortcut(keys::Shortcut::Quit);
        let mut s = Shell::new(a);
        assert!(frame(&mut s, &ctx, false).contains(&ViewportCommand::Close));
        assert!(!frame(&mut s, &ctx, true).contains(&ViewportCommand::CancelClose));
    }

    #[test]
    fn stop_and_leave_stops_the_program_and_the_spindle_and_then_closes() {
        let (mut s, ctx) = running();
        frame(&mut s, &ctx, true);
        s.app().borrow_mut().leave_stop();
        assert!(closes(&mut s, &ctx));
        let a = s.app().borrow();
        assert!(!a.session.running && !a.session.busy());
        assert_eq!(a.session.status.spindle_rpm, 0.0);
        assert_eq!(a.session.modal.spindle, 5);
    }

    #[test]
    fn keep_working_closes_the_question_and_stops_nothing() {
        let (mut s, ctx) = running();
        frame(&mut s, &ctx, true);
        s.app().borrow_mut().leave_stay();
        let after = frame(&mut s, &ctx, false);
        assert!(!after.contains(&ViewportCommand::Close), "{after:?}");
        let a = s.app().borrow();
        assert_eq!(a.leave, None);
        assert!(a.session.running);
    }

    #[test]
    fn escape_stops_first_and_then_closes_the_question() {
        let (mut s, ctx) = running();
        frame(&mut s, &ctx, true);
        s.app().borrow_mut().shortcut(keys::Shortcut::Stop);
        assert!(!s.app().borrow().session.running);
        assert_eq!(s.app().borrow().leave, Some(Leave::Asking));
        s.app().borrow_mut().shortcut(keys::Shortcut::Stop);
        assert_eq!(s.app().borrow().leave, None);
    }

    #[test]
    fn a_stop_that_is_not_confirmed_keeps_the_window_open_until_the_operator_decides() {
        let silent = Box::new(FaultyController::new(
            SimController::new(),
            vec![Fault::Silence {
                from: 0,
                calls: None,
            }],
        ));
        let mut a = App::with_controller(&crate::cli::Options::default(), silent);
        a.settings_path =
            std::env::temp_dir().join(format!("eh3d-phoenix-cnc-leave-{}.cfg", std::process::id()));
        a.settings.tuning.leave_wait_s = 0.0;
        // a program that waits paused
        a.session.running = true;
        a.session.paused = true;
        let mut s = Shell::new(a);
        let ctx = egui::Context::default();
        assert!(frame(&mut s, &ctx, true).contains(&ViewportCommand::CancelClose));
        s.app().borrow_mut().leave_stop();
        let after = frame(&mut s, &ctx, false);
        assert!(!after.contains(&ViewportCommand::Close), "{after:?}");
        assert_eq!(s.app().borrow().leave, Some(Leave::Unsure));
        s.app().borrow_mut().leave_anyway();
        assert!(frame(&mut s, &ctx, false).contains(&ViewportCommand::Close));
    }

    #[test]
    fn a_spindle_turned_on_by_hand_on_marlin_is_asked_about_and_turned_off() {
        let mut a = App::isolated();
        assert!(a.use_simulated(Some(Dialect::Marlin)));
        a.session.spindle(Some(9000.0));
        let mut s = Shell::new(a);
        let ctx = egui::Context::default();
        assert!(frame(&mut s, &ctx, true).contains(&ViewportCommand::CancelClose));
        s.app().borrow_mut().leave_stop();
        assert!(closes(&mut s, &ctx));
        assert_eq!(s.app().borrow().session.modal.spindle, 5);
    }
}
