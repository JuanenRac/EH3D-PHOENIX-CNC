// =============================================================================
// EH3D-PHOENIX-CNC - src/gui/queue.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The queue of programs in the window: the programs picked in the Open window (or given on the command line, or kept from the last run) run
//! one after the other. Each one is loaded and goes through the same start as any program, so its summary comes first; the queue stops when a
//! program does not finish. A program can run several times: between two runs of it the operator confirms (the work has to be changed) or a
//! wait of some seconds runs out, as the settings say. The queue is kept in a file between runs, and nothing in it starts by itself.

use super::*;
use crate::jobs::{After, Rules};
use crate::queue::{Queue, State};
use crate::sim::hms;
use crate::words::Msg;
use std::time::{Duration, Instant};

/// Where the queue is kept: next to the settings, with the name of the settings file in front (`phoenix-cnc-queue.state`).
pub(super) fn queue_state_path(settings: &Path) -> PathBuf {
    let stem = settings.file_stem().map_or_else(
        || "phoenix-cnc".to_string(),
        |s| s.to_string_lossy().to_string(),
    );
    settings.with_file_name(format!("{stem}-queue.state"))
}

impl App {
    /// Takes the files as a queue and loads the first. One file is just opened.
    pub fn start_queue(&mut self, paths: Vec<PathBuf>) {
        match paths.len() {
            0 => {}
            1 => self.open(&paths[0]),
            _ => {
                if !self.machine_idle() {
                    self.log_note(crate::logwords::Lg::QueueBusy);
                    return;
                }
                self.queue = Queue::new(paths);
                self.queue_seen = false;
                self.queue_gate = None;
                let count = self.queue.items.len().to_string();
                self.log_tell(crate::logwords::Lg::QueueCount, &[count]);
                self.queue_next();
            }
        }
    }

    /// Loads the next program of the queue and asks to start it (the summary comes first, unless the settings turn it off).
    pub(super) fn queue_next(&mut self) {
        self.queue_seen = false;
        let Some(i) = self.queue.begin_next() else {
            if self.queue.finished() {
                self.queue.active = false;
                self.log_note(crate::logwords::Lg::QueueAllDone);
            }
            return;
        };
        self.queue_load_and_start(i);
    }

    /// Loads the program `i` of the queue (the one that is marked as loaded) and asks to start it. A file that cannot be read or is empty
    /// stops the queue.
    fn queue_load_and_start(&mut self, i: usize) {
        let path = self.queue.items[i].path.clone();
        if !self.load_file(&path) || self.session.program.iter().all(|l| l.trim().is_empty()) {
            self.queue.finish(false);
            let name = self.queue.name_of(i);
            self.log_tell(crate::logwords::Lg::QueueCannotRun, &[name]);
            return;
        }
        self.request_start();
    }

    /// The program that is loaded runs once more (its file is read again, so a change is seen).
    pub(super) fn queue_rerun(&mut self) {
        // a program started by hand, or a job on the server, is never loaded over
        if self.session.running || self.server_busy() {
            return;
        }
        self.queue_seen = false;
        self.queue_gate = None;
        if let Some(i) = self.queue.current() {
            self.queue_load_and_start(i);
        }
    }

    /// The rules between two runs of a program, from the settings.
    fn queue_rules(&self) -> Rules {
        let t = &self.settings.tuning;
        Rules {
            confirm_between: t.confirm_between,
            pause_s: t.pause_s,
            repeat_max: t.repeat_max,
        }
    }

    /// A run of the program `i` ended and it has more: the operator confirms, a wait runs out, or the next run begins at once.
    fn queue_between(&mut self, i: usize) {
        self.queue_seen = false;
        self.queue_halts = self.session.halts();
        match self.queue_rules().between() {
            After::Confirm => self.win = Some(Win::Between(i)),
            After::Wait(s) => {
                self.queue_gate = Some(Instant::now() + Duration::from_secs_f64(s));
                let said = self.ws(Msg::WaitJob, &[format!("{s}"), self.queue_run_text(i)]);
                self.session.log.push(said);
            }
            After::Nothing => self.queue_rerun(),
        }
    }

    /// The name of a program in the list, and in words that its file is not there when it is not.
    pub(super) fn queue_label(&self, i: usize) -> String {
        let name = self.queue.name_of(i);
        if self.queue.file_missing(i) {
            self.ws(Msg::QueueFileMissing, &[name])
        } else {
            name
        }
    }

    /// `name (run 2 of 5)` for the program `i` of the queue.
    fn queue_run_text(&self, i: usize) -> String {
        let it = &self.queue.items[i];
        if it.repeat > 1 {
            format!(
                "{} ({})",
                self.queue.name_of(i),
                self.ws(
                    Msg::QueueRun,
                    &[it.round.to_string(), it.repeat.to_string()]
                )
            )
        } else {
            self.queue.name_of(i)
        }
    }

    /// Watches the program of the queue: when it ends the next one is loaded (or the same one again if it has runs left); when it does not
    /// finish, or its start is left, the queue stops.
    pub(super) fn queue_tick(&mut self) {
        let Some(i) = self.queue.current() else {
            return;
        };
        // a wait between two runs: it ends the queue after a stop, an alarm or a job sent to the server, and it never starts over another action
        if let Some(until) = self.queue_gate {
            if self.session.halts() != self.queue_halts
                || self.session.alarm()
                || self.server_busy()
            {
                self.queue_gate = None;
                self.queue.unstart();
                self.log_note(crate::logwords::Lg::QueueStoppedNext);
            } else if self.session.running {
                // the operator started the run by hand: it is that run
                self.queue_gate = None;
            } else if Instant::now() >= until && !self.session.busy() {
                self.queue_rerun();
            }
            return;
        }
        if self.session.running {
            if !self.queue_seen {
                self.queue_halts = self.session.halts();
            }
            self.queue_seen = true;
            return;
        }
        if self.queue_seen {
            // a stop or an alarm on the last lines is not a program that finished
            let ok = self.session.next >= self.session.program.len()
                && self.session.halts() == self.queue_halts
                && !self.session.alarm();
            if ok && self.queue.next_round() {
                self.queue_between(i);
                return;
            }
            self.queue.finish(ok);
            if ok {
                self.queue_next();
            } else {
                let name = self.queue.name_of(i);
                self.log_tell(crate::logwords::Lg::QueueNotFinished, &[name]);
            }
        } else if !matches!(self.win, Some(Win::Summary(_) | Win::Between(_))) {
            // the start did not happen: a controller in alarm is a failure, a summary that was closed is the operator's choice
            if self.session.alarm() {
                self.queue.finish(false);
                let name = self.queue.name_of(i);
                self.log_tell(crate::logwords::Lg::QueueNotStarted, &[name]);
            } else {
                self.queue.unstart();
                self.log_note(crate::logwords::Lg::QueueStoppedBefore);
            }
        }
    }

    /// Skips program `i`: one that waits is never run; the loaded one is stopped and the next is loaded.
    pub(super) fn queue_skip(&mut self, i: usize) {
        let loaded = self.queue.current() == Some(i);
        if !self.queue.skip(i) {
            return;
        }
        if loaded {
            if self.session.running || self.session.paused {
                self.program_stop();
            }
            if matches!(self.win, Some(Win::Summary(_) | Win::Between(_))) {
                self.win = None;
            }
            self.queue_gate = None;
            self.queue_seen = false;
            if self.queue.active {
                self.queue_next();
            }
        }
    }

    /// Goes on with the queue after it stopped.
    pub(super) fn queue_continue(&mut self) {
        if !self.may_change_program() {
            return;
        }
        self.queue.resume();
        self.queue_next();
    }

    /// The runs still to do and the time they take, from the estimates that are kept: each run of each program that is left, plus the waits
    /// between the runs of a program when the settings say to wait. A program that cannot be measured counts no time.
    pub(super) fn queue_total(&mut self) -> (u32, f64) {
        let rates = self.sim_rates();
        let wait = match self.queue_rules().between() {
            After::Wait(s) => s,
            _ => 0.0,
        };
        let (mut runs, mut seconds) = (0u32, 0.0f64);
        for (i, n) in self.queue.remaining_runs() {
            let path = self.queue.items[i].path.clone();
            let one = self
                .estimate
                .file_seconds_accel(
                    &path,
                    rates,
                    self.settings
                        .tuning
                        .change_seconds(self.settings.rapid_mm_min),
                    self.settings.tuning.accel_mm_s2,
                )
                .unwrap_or(0.0);
            runs += n;
            seconds += one * f64::from(n) + wait * f64::from(n.saturating_sub(1));
        }
        (runs, seconds)
    }

    /// Keeps the queue in its file when it changed (and takes the file away when nothing is left to run or the settings say not to keep it).
    pub(super) fn queue_persist(&mut self) {
        let want = if self.settings.tuning.queue_remember {
            self.queue.to_state()
        } else {
            String::new()
        };
        if want == self.queue_saved {
            return;
        }
        let file = queue_state_path(&self.settings_path);
        let written = if want.is_empty() {
            Queue::default().save_state(&file)
        } else {
            self.queue.save_state(&file)
        };
        if written.is_ok() {
            self.queue_saved = want;
        }
    }

    /// Takes the queue of the last run back: every program waits, and nothing starts until the operator says so.
    pub(super) fn restore_queue(&mut self) {
        if !self.settings.tuning.queue_remember || !self.queue.is_empty() {
            return;
        }
        let file = queue_state_path(&self.settings_path);
        if let Some(q) = Queue::load_state(&file, self.settings.tuning.repeat_max) {
            let said = self.ws(Msg::QueueRestored, &[q.items.len().to_string()]);
            self.queue = q;
            self.queue_saved = self.queue.to_state();
            self.session.log.push(said);
        }
    }

    /// The question between two runs of a program: place the work and confirm, or leave the queue.
    pub(super) fn between_window(&mut self, ctx: &egui::Context, i: usize) -> Option<Win> {
        if i >= self.queue.items.len() {
            return None;
        }
        let mut answer: Option<bool> = None;
        self.window(self.t(Text::McQueue))
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(self.ws(Msg::NextJob, &[self.queue_run_text(i)]));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(self.w(Msg::QueueAgainBtn)).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(self.t(Text::McCancel)).clicked() {
                        answer = Some(false);
                    }
                });
            });
        match answer {
            Some(true) => {
                self.queue_rerun();
                None
            }
            Some(false) => {
                // the run waits: going on with the queue begins it again
                self.queue.unstart();
                self.log_note(crate::logwords::Lg::QueueStoppedNext);
                None
            }
            None => Some(Win::Between(i)),
        }
    }

    /// The list of the queue in the program panel: the state of each program and the buttons to take it out, skip it and move it.
    pub(super) fn queue_panel(&mut self, ui: &mut egui::Ui) {
        if self.queue.is_empty() {
            return;
        }
        ui.add_space(4.0);
        ui.label(RichText::new(self.t(Text::McQueue).to_uppercase()).color(col(self.theme.accent)));
        let (mut remove, mut skip, mut up, mut down) = (None, None, None, None);
        let mut repeat: Option<(usize, u32)> = None;
        let count = self.queue.items.len();
        let repeat_max = f64::from(self.settings.tuning.repeat_max);
        egui::ScrollArea::vertical()
            .id_salt("queue")
            .max_height(110.0)
            .show(ui, |ui| {
                for i in 0..count {
                    let state = self.queue.items[i].state;
                    let (word, color) = match state {
                        State::Waiting => (self.t(Text::McQueueWaiting), self.theme.dim),
                        State::Running => (self.t(Text::McStRun), self.theme.accent),
                        State::Done => (self.t(Text::McQueueDone), self.theme.ok),
                        State::Failed => (self.t(Text::McQueueFailed), self.theme.danger),
                        State::Skipped => (self.t(Text::McQueueSkipped), self.theme.dim),
                    };
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{}.", i + 1)).monospace());
                        ui.label(RichText::new(word).color(col(color)));
                        ui.label(self.queue_label(i))
                            .on_hover_text(self.queue.items[i].path.display().to_string());
                        let item = &self.queue.items[i];
                        if state == State::Waiting {
                            let mut runs = f64::from(item.repeat);
                            if numfield::field(
                                ui,
                                ("queue-repeat", i),
                                &mut runs,
                                (1.0, repeat_max),
                                1.0,
                                "x",
                            ) {
                                repeat = Some((i, runs as u32));
                            }
                        } else if item.repeat > 1 {
                            ui.label(
                                RichText::new(self.ws(
                                    Msg::QueueRun,
                                    &[item.round.to_string(), item.repeat.to_string()],
                                ))
                                .color(col(self.theme.dim)),
                            );
                        }
                        let waiting = state == State::Waiting;
                        if ui
                            .add_enabled(waiting && i > 0, egui::Button::new("^"))
                            .clicked()
                        {
                            up = Some(i);
                        }
                        if ui
                            .add_enabled(waiting && i + 1 < count, egui::Button::new("v"))
                            .clicked()
                        {
                            down = Some(i);
                        }
                        if ui
                            .add_enabled(
                                matches!(state, State::Waiting | State::Running),
                                egui::Button::new(">>"),
                            )
                            .on_hover_text(self.t(Text::McQueueSkip))
                            .clicked()
                        {
                            skip = Some(i);
                        }
                        if ui
                            .add_enabled(state != State::Running, egui::Button::new("x"))
                            .on_hover_text(self.t(Text::McQueueRemove))
                            .clicked()
                        {
                            remove = Some(i);
                        }
                    });
                }
            });
        let (runs, seconds) = self.queue_total();
        if runs > 0 {
            ui.label(
                RichText::new(self.ws(Msg::QueueTotal, &[runs.to_string(), hms(seconds)]))
                    .color(col(self.theme.dim)),
            );
        }
        let mut cont = false;
        let mut clear = false;
        let mut cancel_wait = false;
        if let Some(until) = self.queue_gate {
            let left = until
                .saturating_duration_since(Instant::now())
                .as_secs_f64();
            ui.colored_label(col(self.theme.warn), format!("{} ...", hms(left)));
            cancel_wait = ui.button(self.t(Text::McCancel)).clicked();
        }
        if self.queue.halted() {
            ui.colored_label(col(self.theme.warn), self.t(Text::McQueueHalted));
        }
        // a queue that stopped, was left before it started or was kept from the last run waits for the operator
        if self.queue.current().is_none() && !self.queue.active && self.queue.waiting() > 0 {
            cont = ui
                .add_enabled(
                    self.machine_idle(),
                    egui::Button::new(self.t(Text::McQueueContinue)),
                )
                .clicked();
        }
        if ui.button(self.t(Text::McQueueClear)).clicked() {
            clear = true;
        }
        if let Some((i, n)) = repeat {
            self.queue.set_repeat(i, n, self.settings.tuning.repeat_max);
        }
        if let Some(i) = up {
            self.queue.move_up(i);
        }
        if let Some(i) = down {
            self.queue.move_down(i);
        }
        if let Some(i) = skip {
            self.queue_skip(i);
        }
        if let Some(i) = remove {
            self.queue.remove(i);
        }
        if clear {
            self.queue.clear();
        }
        if cancel_wait {
            self.queue_gate = None;
            self.queue.unstart();
            self.log_note(crate::logwords::Lg::QueueStoppedNext);
        }
        if cont {
            self.queue_continue();
        }
        ui.separator();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        App::isolated()
    }

    fn jobs(tag: &str, programs: &[&str]) -> Vec<PathBuf> {
        let dir = std::env::temp_dir().join(format!("eh3d_mc_queue_{}_{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        programs
            .iter()
            .enumerate()
            .map(|(i, text)| {
                let p = dir.join(format!("job{i}.nc"));
                std::fs::write(&p, text).unwrap();
                p
            })
            .collect()
    }

    /// Lets the program of the queue run to its end, the way the frames of the window would.
    fn run_to_the_end(a: &mut App) {
        for _ in 0..200 {
            if !a.session.running {
                break;
            }
            a.session.pump(1);
        }
        a.queue_tick();
    }

    fn states(a: &App) -> Vec<State> {
        a.queue.items.iter().map(|i| i.state).collect()
    }

    #[test]
    fn two_files_run_one_after_the_other_and_each_one_shows_its_summary_first() {
        let mut a = app();
        let files = jobs("two", &["G21 G90\nG1 X10 F600\n", "G21 G90\nG1 Y10 F600\n"]);
        a.start_queue(files.clone());
        // the first program is loaded and waits for its summary
        assert_eq!(states(&a), vec![State::Running, State::Waiting]);
        assert!(matches!(a.win, Some(Win::Summary(_))));
        assert!(!a.session.running);
        a.queue_tick();
        assert_eq!(
            a.queue.current(),
            Some(0),
            "the summary is open: nothing changes"
        );
        // the operator says start
        a.win = None;
        a.program_start();
        a.queue_tick();
        assert!(a.session.running);
        run_to_the_end(&mut a);
        // the second one is loaded with its own summary
        assert_eq!(states(&a), vec![State::Done, State::Running]);
        assert!(matches!(a.win, Some(Win::Summary(_))));
        assert_eq!(a.path, files[1].display().to_string());
        a.win = None;
        a.program_start();
        a.queue_tick();
        run_to_the_end(&mut a);
        assert_eq!(states(&a), vec![State::Done, State::Done]);
        assert!(a.queue.finished() && !a.queue.active);
    }

    #[test]
    fn with_the_summary_turned_off_the_programs_start_by_themselves() {
        let mut a = app();
        a.settings.confirm_start = false;
        a.start_queue(jobs("auto", &["G1 X1 F600\n", "G1 X2 F600\n"]));
        assert!(a.session.running && a.win.is_none());
        a.queue_tick();
        run_to_the_end(&mut a);
        assert!(a.session.running, "the second program started by itself");
        a.queue_tick();
        run_to_the_end(&mut a);
        assert!(a.queue.finished());
    }

    #[test]
    fn a_program_that_stops_before_its_end_stops_the_queue() {
        let mut a = app();
        a.settings.confirm_start = false;
        a.start_queue(jobs(
            "fail",
            &["G1 X1 F600\nG1 X2\nG1 X3\n", "G1 X5 F600\n"],
        ));
        a.queue_tick();
        a.session.pump(1);
        // the operator (or the controller) ends it in the middle
        a.program_stop();
        a.queue_tick();
        assert_eq!(states(&a), vec![State::Failed, State::Waiting]);
        assert!(a.queue.halted() && !a.session.running);
        // the operator goes on with the one that waits
        a.queue_continue();
        assert_eq!(a.queue.current(), Some(1));
        assert!(a.session.running);
    }

    #[test]
    fn a_file_that_cannot_be_read_or_is_empty_stops_the_queue_with_a_line_in_the_log() {
        let mut a = app();
        let mut files = jobs("bad", &["G1 X1 F600\n", "   \n\n"]);
        files.insert(0, files[0].with_file_name("missing.nc"));
        a.start_queue(files);
        assert_eq!(states(&a)[0], State::Failed);
        assert!(a.queue.halted());
        assert!(a.session.log.iter().any(|l| l.contains("cannot be run")));
        a.queue_continue();
        assert_eq!(states(&a)[1], State::Running, "{:?}", states(&a));
        // the empty one is refused when it comes
        a.queue_skip(1);
        assert_eq!(states(&a)[2], State::Failed, "{:?}", states(&a));
    }

    #[test]
    fn a_summary_that_is_closed_leaves_the_queue_waiting_and_a_controller_in_alarm_fails_it() {
        let mut a = app();
        a.start_queue(jobs("closed", &["G1 X1 F600\n", "G1 X2 F600\n"]));
        a.win = None;
        a.queue_tick();
        assert_eq!(states(&a), vec![State::Waiting, State::Waiting]);
        assert!(!a.queue.active && !a.queue.halted());
        // going on shows the summary again, now the machine is in alarm
        a.queue_continue();
        a.win = None;
        a.session.mdi("G0 X9999");
        assert!(a.session.alarm());
        a.queue_tick();
        assert_eq!(states(&a)[0], State::Failed);
    }

    #[test]
    fn skipping_the_loaded_program_loads_the_next_and_a_single_file_is_not_a_queue() {
        let mut a = app();
        let files = jobs("skip", &["G1 X1 F600\n", "G1 X2 F600\n"]);
        a.start_queue(files.clone());
        a.queue_skip(0);
        assert_eq!(states(&a), vec![State::Skipped, State::Running]);
        assert_eq!(a.path, files[1].display().to_string());
        // opening a file by itself drops the queue
        a.open(&files[0]);
        assert!(a.queue.is_empty());
        a.start_queue(vec![files[0].clone()]);
        assert!(a.queue.is_empty());
        assert_eq!(a.path, files[0].display().to_string());
    }

    fn repeated(tag: &str, runs: u32, programs: &[&str]) -> App {
        let mut a = app();
        a.settings.confirm_start = false;
        a.queue = Queue::new(jobs(tag, programs));
        a.queue.set_repeat(0, runs, 100);
        a.queue_next();
        a.queue_tick();
        a
    }

    #[test]
    fn a_program_that_repeats_asks_before_each_new_run_and_then_the_next_program_comes() {
        let mut a = repeated("rep", 2, &["G1 X1 F600\n", "G1 X2 F600\n"]);
        assert!(a.session.running);
        run_to_the_end(&mut a);
        // the first run ended: the operator is asked (the default), the program is still the loaded one
        assert!(matches!(a.win, Some(Win::Between(0))));
        assert_eq!(a.queue.round_of_current(), Some((2, 2)));
        assert_eq!(states(&a), vec![State::Running, State::Waiting]);
        a.queue_tick();
        assert_eq!(states(&a)[0], State::Running, "the question is open");
        // the operator says yes: it runs again
        a.win = None;
        a.queue_rerun();
        assert!(a.session.running);
        a.queue_tick();
        run_to_the_end(&mut a);
        assert_eq!(states(&a), vec![State::Done, State::Running]);
        assert!(a.win.is_none());
    }

    #[test]
    fn without_a_confirmation_or_a_wait_the_next_run_begins_at_once() {
        let mut a = repeated("now", 3, &["G1 X1 F600\n"]);
        a.settings.tuning.confirm_between = false;
        a.settings.tuning.pause_s = 0.0;
        run_to_the_end(&mut a);
        assert!(a.session.running && a.win.is_none());
        assert_eq!(a.queue.round_of_current(), Some((2, 3)));
        a.queue_tick();
        run_to_the_end(&mut a);
        assert!(a.session.running);
        assert_eq!(a.queue.round_of_current(), Some((3, 3)));
        a.queue_tick();
        run_to_the_end(&mut a);
        assert!(a.queue.finished());
    }

    #[test]
    fn a_wait_between_two_runs_runs_out_by_itself_and_can_be_cancelled() {
        let mut a = repeated("wait", 2, &["G1 X1 F600\n"]);
        a.settings.tuning.confirm_between = false;
        a.settings.tuning.pause_s = 30.0;
        run_to_the_end(&mut a);
        assert!(a.queue_gate.is_some() && a.win.is_none() && !a.session.running);
        assert!(a
            .session
            .log
            .iter()
            .any(|l| l.contains("Waiting 30 s before")));
        // nothing happens while the wait lasts
        a.queue_tick();
        assert!(!a.session.running && a.queue_gate.is_some());
        // it runs out: the program runs again
        a.queue_gate = Some(std::time::Instant::now());
        a.queue_tick();
        assert!(a.session.running && a.queue_gate.is_none());
    }

    #[test]
    fn a_run_left_before_it_begins_goes_on_from_the_same_run() {
        let mut a = repeated("left", 3, &["G1 X1 F600\n"]);
        run_to_the_end(&mut a);
        assert_eq!(a.queue.round_of_current(), Some((2, 3)));
        // the operator does not confirm
        a.win = None;
        a.queue.unstart();
        assert_eq!(states(&a), vec![State::Waiting]);
        a.queue_continue();
        assert_eq!(a.queue.round_of_current(), Some((2, 3)));
        assert!(a.session.running);
    }

    fn in_a_wait(tag: &str) -> App {
        let mut a = repeated(tag, 2, &["G1 X1 F600\n"]);
        a.settings.tuning.confirm_between = false;
        a.settings.tuning.pause_s = 30.0;
        run_to_the_end(&mut a);
        assert!(a.queue_gate.is_some() && !a.session.running);
        a
    }

    #[test]
    fn a_stop_or_an_emergency_stop_during_the_wait_ends_it_and_nothing_starts() {
        for (tag, estop) in [("waitstop", false), ("waitestop", true)] {
            let mut a = in_a_wait(tag);
            if estop {
                a.emergency_stop();
                // even once the controller is unlocked again
                a.session.unlock();
            } else {
                a.session.stop();
            }
            a.queue_gate = Some(std::time::Instant::now());
            a.queue_tick();
            assert!(a.queue_gate.is_none() && !a.session.running, "{tag}");
            assert_eq!(states(&a), vec![State::Waiting], "{tag}");
            assert!(!a.queue.active, "{tag}");
        }
    }

    #[test]
    fn the_wait_never_loads_the_program_again_over_a_run_started_by_hand() {
        let mut a = in_a_wait("byhand");
        a.session.start();
        a.queue_gate = Some(std::time::Instant::now());
        a.queue_tick();
        assert!(a.queue_gate.is_none() && a.session.running);
        assert_eq!(a.queue.round_of_current(), Some((2, 2)));
        a.queue_tick();
        run_to_the_end(&mut a);
        assert!(a.queue.finished());
    }

    #[test]
    fn a_stop_after_the_last_line_went_out_stops_the_queue() {
        let mut a = app();
        a.settings.confirm_start = false;
        a.start_queue(jobs("lastline", &["G1 X1 F600\n", "G1 X2 F600\n"]));
        a.queue_tick();
        // every line is out, and the operator stops before the window sees the end
        a.session.pump(1);
        assert_eq!(a.session.next, a.session.program.len());
        a.program_stop();
        a.queue_tick();
        assert_eq!(states(&a), vec![State::Failed, State::Waiting]);
        assert!(!a.session.running);
    }

    #[test]
    fn a_running_program_is_not_replaced_cleared_rewound_or_overtaken_by_the_queue() {
        let mut a = app();
        a.settings.confirm_start = false;
        let files = jobs("busy", &["G1 X1 F600\nG1 X2\n", "G1 X5 F600\n"]);
        a.open(&files[0]);
        a.request_start();
        assert!(a.session.running);
        let program = a.session.program.clone();
        a.open(&files[1]);
        a.start_queue(vec![files[1].clone()]);
        a.clear_program();
        a.rewind_program();
        a.queue = Queue::new(files.clone());
        a.queue_continue();
        assert!(a.session.running && a.session.program == program);
        assert!(a.queue.current().is_none());
        assert!(a
            .session
            .log
            .iter()
            .any(|l| l.contains("A program is running")));
    }

    #[test]
    fn skipping_a_program_in_a_wait_ends_the_wait() {
        let mut a = repeated("skipwait", 2, &["G1 X1 F600\n", "G1 X2 F600\n"]);
        a.settings.tuning.confirm_between = false;
        a.settings.tuning.pause_s = 60.0;
        run_to_the_end(&mut a);
        assert!(a.queue_gate.is_some());
        a.queue_skip(0);
        assert!(a.queue_gate.is_none());
        assert_eq!(states(&a)[0], State::Skipped);
        assert_eq!(a.queue.current(), Some(1));
    }

    #[test]
    fn the_time_of_the_queue_counts_every_run_and_the_waits_between_runs() {
        let mut a = app();
        // 60 mm at 600 mm/min: 6 seconds each run
        a.queue = Queue::new(jobs("total", &["G1 X60 F600\n", "G1 X60 F600\n"]));
        a.queue.set_repeat(0, 2, 100);
        assert_eq!(a.queue_total(), (3, 18.0));
        // a wait between the runs of a program is counted once for the one that repeats
        a.settings.tuning.confirm_between = false;
        a.settings.tuning.pause_s = 30.0;
        assert_eq!(a.queue_total(), (3, 48.0));
        // the programs were measured once each
        assert_eq!(a.estimate.misses, 2);
        assert!(a.estimate.hits >= 2);
    }

    #[test]
    fn the_queue_is_kept_in_a_file_and_comes_back_waiting() {
        let files = jobs("keep", &["G1 X1 F600\n", "G1 X2 F600\n"]);
        let mut a = app();
        a.queue = Queue::new(files.clone());
        a.queue.set_repeat(1, 3, 100);
        a.queue_persist();
        let file = queue_state_path(&a.settings_path);
        assert!(file.is_file());
        // another run of the program takes it back: nothing starts and the repeats are kept
        let mut b = app();
        b.settings_path = a.settings_path.clone();
        b.restore_queue();
        assert_eq!(b.queue.items.len(), 2);
        assert_eq!(b.queue.items[1].repeat, 3);
        assert!(!b.queue.active && !b.session.running && b.win.is_none());
        assert!(b.session.log.iter().any(|l| l.contains("restored")));
        // the operator goes on with it
        b.queue_continue();
        assert_eq!(b.queue.current(), Some(0));
        // when nothing is left the file goes away
        b.queue = Queue::default();
        b.queue_persist();
        assert!(!file.exists());
    }

    #[test]
    fn the_queue_is_not_kept_when_the_settings_say_so() {
        let mut a = app();
        a.settings.tuning.queue_remember = false;
        a.queue = Queue::new(jobs("nokeep", &["G1 X1 F600\n"]));
        a.queue_persist();
        assert!(!queue_state_path(&a.settings_path).exists());
        // and a queue already in the window is not replaced by the one of the file
        a.settings.tuning.queue_remember = true;
        a.queue_persist();
        let mut b = app();
        b.settings_path = a.settings_path.clone();
        b.queue = Queue::new(jobs("other", &["G1 X9 F600\n"]));
        b.restore_queue();
        assert_eq!(b.queue.items.len(), 1);
        assert!(b.queue.items[0].path.ends_with("job0.nc"));
        assert!(!b.session.log.iter().any(|l| l.contains("restored")));
        a.queue = Queue::default();
        a.queue_persist();
    }
}
