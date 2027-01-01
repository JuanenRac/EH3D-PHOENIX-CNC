// =============================================================================
// EH3D-PHOENIX-CNC - src/gui/summary.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The summary before a program starts (the dry run of its moves, the time, the reach of the axes and what looks wrong) and the list of the
//! keys. The measure is made by `plan`; this only asks for it, shows it and starts the program when the operator says so.

use super::keepout::KeepCheck;
use super::*;
use crate::plan::{analyse, Checks, Report};
use crate::words::Msg;
use eh3d_summary::summary::Limits;

/// A start that waits for the operator's yes.
pub(super) struct PendingStart {
    pub report: Report,
    /// The program goes to the EH3D server (true) or to the controller of this window (false).
    pub server: bool,
    /// The operator ticked that a program whose keep-out boxes cannot be tested is started all the same.
    pub unchecked_ok: bool,
    /// The program, the zero and the travel the report was measured with.
    key: String,
}

impl PendingStart {
    pub fn new(report: Report, server: bool, key: String) -> PendingStart {
        PendingStart {
            report,
            server,
            unchecked_ok: false,
            key,
        }
    }
}

impl App {
    /// What the check needs, from the settings and from where the work zero is now.
    pub(super) fn checks(&self) -> Checks {
        Checks {
            travel: crate::session::effective_travel(
                self.settings.travel,
                self.settings
                    .read_controller_travel
                    .then_some(self.session.controller_travel)
                    .flatten(),
            ),
            offset: self.work_offset(),
            default_feed: self.settings.feed_mm_min,
            rapid_mm_min: self.settings.rapid_mm_min,
            change_s: self
                .settings
                .tuning
                .change_seconds(self.settings.rapid_mm_min),
            accel_mm_s2: self.settings.tuning.accel_mm_s2,
            limits: Limits {
                tiny_mm: self.settings.summary_tiny_mm,
                far_mm: self.settings.summary_far_mm,
                margin_mm: self.settings.summary_margin_mm,
                reject: self.settings.reject_out_of_travel,
            },
            lint: self.settings.lint,
        }
    }

    /// What a summary was measured with: another program, zero or travel needs another measure.
    pub(super) fn start_key(&self) -> String {
        format!(
            "{} {:?} {:?}",
            crate::recovery::program_hash(&self.session.program),
            self.work_offset(),
            self.checks().travel
        )
    }

    /// A summary of the program that is loaded now.
    pub(super) fn pending_start(&self, server: bool) -> Box<PendingStart> {
        Box::new(PendingStart::new(self.report(), server, self.start_key()))
    }

    /// The measure of the program that is loaded.
    pub(super) fn report(&self) -> Report {
        analyse(&self.session.program, &self.checks())
    }

    /// Start asked for: a program that is not running yet waits for the summary (unless the settings turn it off); one that is paused goes on.
    pub(super) fn request_start(&mut self) {
        let fresh = !self.session.running && !self.server_busy();
        if fresh {
            // a yes is for one run
            self.zones_confirmed = false;
        }
        let asked = fresh && self.settings.confirm_start && !self.session.program.is_empty();
        if asked || self.must_confirm_zones() {
            self.win = Some(Win::Summary(self.pending_start(false)));
        } else if self.start_refused() {
            // the summary is off: the refusal of the check still applies, and the reason goes to the log
        } else {
            self.program_start();
        }
    }

    /// Whether the check refuses the loaded program (it leaves the travel and the settings say to reject that). The reason is put in the log. Used where no summary window is shown
    /// (the summary turned off, the queue, the start of a screenshot run), so that turning the window off never turns the refusal off.
    pub(super) fn start_refused(&mut self) -> bool {
        if self.session.program.is_empty() {
            return false;
        }
        // without the summary window the log says what the checks could not look at
        if let Some(w) = crate::report::machine_warning(&self.session.program, self.lang.code()) {
            self.session.log.push(w.1);
        }
        if let Some(why) = self.report().refusal(self.lang) {
            self.session.log.push(why);
            return true;
        }
        self.zones_refused()
    }

    /// Whether the keep-out boxes keep the loaded program from moving the machine: it enters one, or it cannot be tested and the operator has not
    /// said yes. The reason is put in the log. A start and the preparation of a start from a line ask it.
    pub(super) fn zones_refused(&mut self) -> bool {
        if self.session.program.is_empty() {
            return false;
        }
        match self.keepout_check() {
            KeepCheck::Clear => false,
            KeepCheck::Refused(why) => {
                self.session.log.push(why);
                true
            }
            KeepCheck::Unchecked(_) if self.zones_confirmed => false,
            KeepCheck::Unchecked(why) => {
                self.session.log.push(why);
                let how = self.ws(Msg::KeepUncheckedNotStarted, &[]);
                self.session.log.push(how);
                true
            }
        }
    }

    /// Whether the loaded program can only start after the operator says so, and has not said it yet.
    pub(super) fn must_confirm_zones(&mut self) -> bool {
        !self.zones_confirmed
            && !self.session.program.is_empty()
            && matches!(self.keepout_check(), KeepCheck::Unchecked(_))
            && self.report().refusal(self.lang).is_none()
    }

    /// The operator said yes to a program whose keep-out boxes cannot be tested: it goes in the log with the warning.
    pub(super) fn take_the_yes(&mut self) {
        if let KeepCheck::Unchecked(why) = self.keepout_check() {
            self.zones_confirmed = true;
            self.session.log.push(why);
        }
    }

    /// The start of `--start`: the same checks, with `--unchecked-zones` as the yes of the operator.
    pub(super) fn start_as_asked(&mut self, unchecked_zones: bool) {
        self.zones_confirmed = false;
        self.hand_boxes();
        if unchecked_zones {
            self.take_the_yes();
        }
        if !self.start_refused() {
            self.session.start();
        }
    }

    #[cfg(test)]
    pub(super) fn confirm_unchecked(&mut self) {
        self.take_the_yes();
        self.program_start();
    }

    /// Send to the server asked for: the same check comes first.
    pub(super) fn request_send(&mut self) {
        let asked = self.settings.confirm_start && !self.session.program.is_empty();
        if asked || self.must_confirm_zones() {
            self.win = Some(Win::Summary(self.pending_start(true)));
        } else if self.start_refused() {
            // refused: see the log
        } else {
            self.send_to_server(0);
        }
    }

    pub(super) fn summary_window(
        &mut self,
        ctx: &egui::Context,
        mut p: Box<PendingStart>,
    ) -> Option<Win> {
        // what was loaded or zeroed since the summary was opened is measured again, and the yes given before is not kept
        if p.key != self.start_key() {
            p = self.pending_start(p.server);
        }
        let mut go = false;
        let mut cancel = false;
        let mut unchecked_ok = p.unchecked_ok;
        let (refused, unchecked) = match self.keepout_check() {
            KeepCheck::Clear => (None, None),
            KeepCheck::Refused(why) => (Some(why), None),
            KeepCheck::Unchecked(why) => (None, Some(why)),
        };
        let refusal = p.report.refusal(self.lang).or(refused);
        // the figures and checks below leave `G53` moves out when the zero of the machine is not known
        let left =
            crate::report::machine_warning(&self.session.program, self.lang.code()).map(|w| w.1);
        self.window(self.t(Text::SummaryTitle))
            .default_width(520.0)
            .show(ctx, |ui| {
                if p.report.is_empty() {
                    ui.label(self.t(Text::NoFile));
                }
                let lines = p.report.lines(self.lang);
                let facts = lines.len() - p.report.warnings(self.lang).len();
                for (n, l) in lines.iter().enumerate() {
                    if n < facts {
                        ui.label(RichText::new(l).monospace());
                    } else {
                        ui.colored_label(col(self.theme.warn), l);
                    }
                }
                if let Some(text) = &left {
                    ui.colored_label(col(self.theme.warn), text);
                }
                if let Some(why) = &refusal {
                    ui.add_space(6.0);
                    ui.colored_label(col(self.theme.danger), why);
                }
                if let Some(why) = &unchecked {
                    ui.add_space(6.0);
                    ui.colored_label(col(self.theme.danger), why);
                    ui.checkbox(&mut unchecked_ok, self.w(Msg::KeepUncheckedConfirm));
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let label = if p.report.has_warnings() {
                        self.t(Text::McSumStartAnyway)
                    } else {
                        self.t(Text::Start)
                    };
                    let can = refusal.is_none()
                        && !p.report.is_empty()
                        && (unchecked.is_none() || unchecked_ok);
                    if ui.add_enabled(can, egui::Button::new(label)).clicked() {
                        go = true;
                    }
                    if ui.button(self.t(Text::McCancel)).clicked() {
                        cancel = true;
                    }
                });
            });
        p.unchecked_ok = unchecked_ok;
        if go {
            if unchecked.is_some() {
                self.take_the_yes();
            }
            if p.server {
                self.send_to_server(0);
            } else {
                self.program_start();
            }
            return None;
        }
        if cancel {
            return None;
        }
        Some(Win::Summary(p))
    }

    /// The list of the keys.
    pub(super) fn shortcuts_window(&mut self, ctx: &egui::Context) -> Option<Win> {
        let mut close = false;
        self.window(self.t(Text::McShortcuts)).show(ctx, |ui| {
            egui::Grid::new("keys")
                .num_columns(2)
                .spacing([16.0, 4.0])
                .show(ui, |ui| {
                    let (table, _) =
                        userkeys::bound(&self.settings.key_lines, &self.settings.dock_lines);
                    for b in &table {
                        ui.label(
                            RichText::new(b.label.as_ref())
                                .monospace()
                                .color(col(self.theme.accent)),
                        );
                        ui.label(b.msg.map_or_else(|| self.t(b.text), |m| self.w(m)));
                        ui.end_row();
                        if b.shortcut == keys::Shortcut::Stop {
                            // the same key closes a window that is open
                            ui.label(
                                RichText::new(b.label.as_ref())
                                    .monospace()
                                    .color(col(self.theme.accent)),
                            );
                            ui.label(self.t(Text::Close));
                            ui.end_row();
                        }
                    }
                });
            ui.separator();
            if ui.button(self.t(Text::Close)).clicked() {
                close = true;
            }
        });
        (!close).then_some(Win::Shortcuts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        App::new(&Options::default())
    }

    #[test]
    fn a_fresh_start_waits_for_the_summary_and_a_paused_program_goes_on_without_it() {
        let mut a = app();
        a.session.load("G1 X10 F100\nG1 X20");
        a.request_start();
        let Some(Win::Summary(p)) = &a.win else {
            panic!("no summary")
        };
        assert!(!p.server && p.report.within_travel());
        assert!(!a.session.running);
        // a paused program is not asked again
        a.win = None;
        a.program_start();
        a.program_pause();
        a.request_start();
        assert!(a.win.is_none());
    }

    #[test]
    fn with_the_summary_turned_off_the_program_starts_at_once() {
        let mut a = app();
        a.settings.confirm_start = false;
        a.session.load("G1 X10 F100");
        a.request_start();
        assert!(a.win.is_none() && a.session.running);
    }

    #[test]
    fn with_the_summary_turned_off_a_program_out_of_travel_still_does_not_start() {
        let mut a = app();
        a.settings.confirm_start = false;
        a.settings.travel[0] = (0.0, 300.0);
        a.session.load("G1 X450 F100");
        a.request_start();
        assert!(a.win.is_none() && !a.session.running);
        assert!(!a.session.log.is_empty());
        // the same program starts when the setting that rejects it is off
        a.settings.reject_out_of_travel = false;
        a.request_start();
        assert!(a.session.running);
    }

    #[test]
    fn the_summary_reads_the_travel_and_the_work_zero_of_the_settings() {
        let mut a = app();
        a.session.load("G1 X450 F100");
        // the sample travel of X ends at 500, so the program fits; narrowing the travel from the settings makes it leave
        assert!(a.report().within_travel());
        a.settings.travel[0] = (0.0, 300.0);
        let r = a.report();
        assert!(!r.within_travel());
        assert!(r.refusal(a.lang).is_some());
        a.settings.reject_out_of_travel = false;
        assert!(a.report().refusal(a.lang).is_none());
    }

    #[test]
    fn the_server_send_goes_through_the_same_summary() {
        let mut a = app();
        a.session.load("G1 X10 F100");
        a.request_send();
        let Some(Win::Summary(p)) = &a.win else {
            panic!("no summary")
        };
        assert!(p.server);
    }

    #[test]
    fn a_summary_is_measured_again_when_another_program_is_loaded_under_it() {
        let mut a = app();
        a.session.load("G1 X10 F100");
        a.request_start();
        let Some(Win::Summary(p)) = a.win.take() else {
            panic!("no summary")
        };
        a.session.load("G1 X450 F100");
        a.settings.travel[0] = (0.0, 300.0);
        let ctx = egui::Context::default();
        let mut given = Some(p);
        let mut back = None;
        ctx.run_ui(egui::RawInput::default(), |ui| {
            if let Some(p) = given.take() {
                back = a.summary_window(ui.ctx(), p);
            }
        })
        .drop_without_applying_deltas();
        let Some(Win::Summary(p)) = back else {
            panic!("the summary was closed")
        };
        assert!(!p.report.within_travel());
    }
}
