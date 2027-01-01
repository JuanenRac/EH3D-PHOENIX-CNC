// =============================================================================
// EH3D-PHOENIX-CNC - src/gui/remote.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The program sent to the EH3D server: the window sends the text of the program as a job, follows it and passes on the pause, the go-on and the stop. A job
//! that stopped is taken up again from the line the server reached, and the server asks the operator before the first move (the job waits, and Start lets it go).

use super::keepout::KeepCheck;
use super::*;
use crate::logwords::Lg;
use crate::server::{add_keepouts, job_request, Client, Follow, Start};

impl App {
    pub(super) fn server_client(&self) -> Option<Client> {
        Client::from_settings(&self.settings).map(|c| c.with_login(self.server_login.clone()))
    }

    /// A job on the server is being followed (it runs or waits), or the server was lost and nobody knows whether it still does.
    pub(super) fn server_busy(&self) -> bool {
        self.server.is_some()
            && (!self.server_snap.over || (self.server_snap.unknown && !self.server_let_go))
    }

    fn server_state(&self) -> Option<&str> {
        self.server_snap
            .info
            .as_ref()
            .filter(|_| self.server_busy() && !self.server_snap.unknown)
            .map(|i| i.state.as_str())
    }

    pub(super) fn server_held(&self) -> bool {
        self.server_state() == Some("waiting_operator")
    }

    fn server_going(&self) -> bool {
        matches!(self.server_state(), Some("connecting" | "running"))
    }

    /// The emergency stop of the window: the controller of this computer at once and the machine of the server that is configured, whoever
    /// moves it.
    pub(super) fn emergency_stop(&mut self) {
        self.session.estop();
        let may_run = self.server.is_some()
            && !self
                .server_snap
                .info
                .as_ref()
                .is_some_and(crate::server::JobInfo::finished);
        let Some(client) = self.server_client() else {
            if may_run {
                let lang = self.server_lang();
                let said = crate::server::estop_lost_notice(lang);
                self.log_tell(Lg::SrvSays, &[said.to_string()]);
            }
            return;
        };
        self.server_estops.push(crate::server::emergency_now(
            client,
            self.lang.code().to_string(),
        ));
        self.log_note(Lg::SrvEstopSent);
    }

    /// A message of the log with no holes, in the language of the window.
    pub(super) fn log_note(&mut self, message: Lg) {
        let line = crate::logwords::text(self.lang.code(), message);
        self.session.log.push(line.to_string());
    }

    /// A message of the log in the language of the window.
    pub(super) fn log_tell(&mut self, message: Lg, args: &[String]) {
        let line = crate::logwords::say(self.lang.code(), message, args);
        self.session.log.push(line);
    }

    fn server_lang(&self) -> eh3d_serverclient::Lang {
        eh3d_serverclient::Lang::from_tag(self.lang.code()).unwrap_or(eh3d_serverclient::Lang::En)
    }

    /// Writes in the log what the server answered to the emergency stops that were sent.
    fn estop_tick(&mut self, ctx: &egui::Context) {
        let code = self.lang.code();
        let log = &mut self.session.log;
        self.server_estops.retain(|answer| match answer.try_recv() {
            Ok(Ok(said) | Err(said)) => {
                log.push(crate::logwords::say(code, Lg::SrvSays, &[&said]));
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => false,
        });
        if !self.server_estops.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(crate::server::POLL_MS));
        }
    }

    /// The program can be sent: the server is set, there is a program and nothing runs.
    pub(super) fn can_send_to_server(&self) -> bool {
        self.server_client().is_some()
            && !self.session.program.is_empty()
            && !self.session.running
            && !self.server_busy()
    }

    /// The line the program has got to, from the controller or from the server.
    pub(super) fn program_line(&self) -> usize {
        match (&self.server_snap.info, self.server_busy()) {
            (Some(i), true) => i.line.min(self.session.program.len()),
            _ => self.session.next.min(self.session.program.len()),
        }
    }

    pub(super) fn can_start(&self) -> bool {
        if self.server_busy() {
            return self.server_held();
        }
        !(self.session.running && !self.session.paused)
            || self.session.held_at_door()
            || self.session.held_by_program()
    }

    pub(super) fn can_pause(&self) -> bool {
        if self.server_busy() {
            return self.server_going();
        }
        // a second press while the moves are being finished for a lift holds the feed at once
        self.session.running && (!self.session.paused || self.session.lift_draining())
    }

    pub(super) fn can_stop(&self) -> bool {
        // an order in progress (a homing, a typed line) is stopped like a program
        self.server_busy() || self.session.running || self.session.paused || self.session.busy()
    }

    pub(super) fn program_start(&mut self) {
        match (&self.server, self.server_busy()) {
            (Some(f), true) => f.resume(),
            _ => {
                self.hand_boxes();
                self.session.start()
            }
        }
    }

    pub(super) fn program_pause(&mut self) {
        match (&self.server, self.server_busy()) {
            (Some(f), true) => f.pause(),
            _ => {
                // read at each pause, so that the setting counts as soon as it is saved
                self.session.lift_on_pause =
                    self.settings
                        .grbl_lift_on_pause
                        .then_some(crate::session::LiftCfg {
                            safe_z_mm: self.settings.resume_safe_z_mm,
                            spindle_wait_s: self.settings.resume_spindle_wait_s,
                        });
                self.session.pause()
            }
        }
    }

    pub(super) fn program_stop(&mut self) {
        // stopping a single order leaves the program left in the middle by an earlier run to be offered again
        let program = self.server_busy() || self.session.running || self.session.paused;
        // with the server lost the stop is sent all the same, the window is given back and the mark to go on from is kept
        let unknown = self.server_busy() && self.server_snap.unknown;
        match (&self.server, self.server_busy()) {
            (Some(f), true) => f.cancel(),
            _ => self.session.stop(),
        }
        if unknown {
            self.server_let_go = true;
        }
        if program && !unknown {
            self.forget_recovery();
        }
    }

    fn program_name(&self) -> String {
        Path::new(&self.path).file_name().map_or_else(
            || "program".to_string(),
            |n| n.to_string_lossy().to_string(),
        )
    }

    fn program_request(&self, skip: usize) -> serde_json::Value {
        let mut request = job_request(
            &self.program_name(),
            &self.session.program.join("\n"),
            skip,
            self.settings.server_restore_outputs,
        );
        add_keepouts(&mut request, &self.settings.tuning);
        request
    }

    /// Sends the program to the server and starts it there. `skip` is how many lines are already done.
    pub(super) fn send_to_server(&mut self, skip: usize) {
        let Some(client) = self.server_client() else {
            self.log_note(Lg::SrvNoSettings);
            return;
        };
        if self.session.program.is_empty() {
            return;
        }
        if let Some((n, code)) = crate::cycles::first_spindle_cycle(&self.session.program) {
            self.log_tell(Lg::SpindleCycle, &[(n + 1).to_string(), code.to_string()]);
            return;
        }
        let request = self.program_request(skip);
        self.start_following(Follow::start(client, Start::Send(request)));
        let name = self.program_name();
        let count = self.session.program.len().to_string();
        self.log_tell(Lg::SrvSending, &[name, count]);
    }

    /// Takes up a job the server already has (the program was closed while it ran); if it ended without finishing, the program goes on from `skip`.
    pub(super) fn attach_to_server(&mut self, id: String, skip: usize) {
        // a job that still runs is followed; a new one is made only where the program can really go on from
        let again = self.job_again(skip);
        let Some(client) = self.server_client() else {
            self.log_note(Lg::SrvNoSettings);
            return;
        };
        self.start_following(Follow::start(client, Start::Attach { id, again }));
        self.log_tell(Lg::SrvFollowing, &[(skip + 1).to_string()]);
    }

    /// The job that is made when the one followed is gone, from line `skip`; or why none is made.
    pub(super) fn job_again(&mut self, skip: usize) -> Result<serde_json::Value, String> {
        let back = self.settings.resume_backoff_lines as usize;
        if let Some(why) = self.session.recovery_refusal(skip, back) {
            return Err(why);
        }
        match self.keepout_check() {
            KeepCheck::Refused(why) => Err(why),
            KeepCheck::Unchecked(why) if !self.zones_confirmed => Err(why),
            _ => Ok(self.program_request(skip)),
        }
    }

    fn start_following(&mut self, f: Follow) {
        self.server = Some(f);
        self.server_snap = crate::server::Snapshot::default();
        self.server_let_go = false;
        self.server_key = None;
        self.server_err = None;
    }

    /// Reads how the job on the server goes: logs what changes, keeps the file the program is taken up from, and asks for another frame while it lives.
    pub(super) fn server_tick(&mut self, ctx: &egui::Context) {
        self.estop_tick(ctx);
        let Some(f) = &self.server else { return };
        let snap = f.snapshot();
        let key = snap
            .info
            .as_ref()
            .map(|i| (i.state.clone(), i.pause.clone()));
        let total = self.session.program.len();
        if key != self.server_key {
            if let Some(i) = &snap.info {
                let code = self.lang.code();
                let mut state = crate::logwords::job_state(code, &i.state);
                if !i.pause.is_empty() {
                    let pause = crate::logwords::job_state(code, &i.pause);
                    state = format!("{state} ({pause})");
                }
                self.log_tell(
                    Lg::SrvState,
                    &[state, i.percent().to_string(), (i.line + 1).to_string()],
                );
                if i.pause == "resume" {
                    let lang = eh3d_serverclient::Lang::from_tag(self.settings.lang.code())
                        .unwrap_or(eh3d_serverclient::Lang::En);
                    let notice = crate::server::resume_notice(lang);
                    self.log_tell(Lg::SrvSays, &[notice.to_string()]);
                }
                if !i.message.is_empty() {
                    let line = crate::logwords::say(self.lang.code(), Lg::SrvSays, &[&i.message]);
                    self.session.log.push(line);
                }
            }
            self.server_key = key;
        }
        if snap.error != self.server_err || snap.failed_orders > self.server_snap.failed_orders {
            if let Some(e) = &snap.error {
                let line = crate::logwords::say(self.lang.code(), Lg::SrvSays, &[e]);
                self.session.log.push(line);
            }
            self.server_err = snap.error.clone();
        }
        if let Some(i) = &snap.info {
            let path = recovery::recovery_path(&self.settings_path);
            if i.state == "done" {
                Recovery::clear(&path);
                self.recovery_saved = None;
            } else if (i.active() || i.state == "failed")
                && !self.path.is_empty()
                && i.line < total
                && !cfg!(test)
                && (i.state == "failed" || recovery::due(self.recovery_saved, i.line, 20))
            {
                let r = Recovery {
                    file: self.path.clone(),
                    // like on the controller of this computer: the last moves it took may not have been made
                    next: recovery::backed_off(
                        &self.session.program,
                        i.line,
                        self.settings.resume_backoff_lines as usize,
                    ),
                    total,
                    job: i.id.clone(),
                    sha256: recovery::program_hash(&self.session.program),
                    shifted: false,
                };
                if r.save(&path).is_ok() {
                    self.recovery_saved = Some(i.line);
                }
            }
        }
        if snap.link != self.server_snap.link {
            if let Some(link) = snap.link {
                let word =
                    crate::logwords::job_state(self.lang.code(), crate::server::link_word(link));
                self.log_tell(Lg::SrvLink, &[word]);
            }
        }
        let over = snap.over;
        self.server_snap = snap;
        if !over || self.server_snap.unknown {
            ctx.request_repaint_after(std::time::Duration::from_millis(crate::server::POLL_MS));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eh3d_controller::State;

    #[test]
    fn a_program_sent_to_the_server_takes_the_keep_out_boxes_along() {
        let mut a = App::isolated();
        a.settings.tuning = crate::tuning::Tuning::parse("keepout = clamp 10 0 -10 20 20 10\n");
        let request = a.program_request(0);
        assert_eq!(request["keepouts"][0], "clamp 10 0 -10 20 20 10");
        assert_eq!(request["keepout_margin_mm"], 1.0);
    }

    #[test]
    fn the_emergency_stop_reaches_the_server_machine_that_was_given_no_job() {
        let mut a = App::isolated();
        // nothing answers at this address
        a.settings.server_address = "127.0.0.1:1".to_string();
        a.settings.server_machine = "router".to_string();
        a.emergency_stop();
        assert_eq!(a.server_estops.len(), 1);
    }

    #[test]
    fn with_the_server_lost_stop_stays_and_the_mark_to_go_on_from_is_kept() {
        let mut a = App::isolated();
        // nothing answers at this address
        a.settings.server_address = "127.0.0.1:1".to_string();
        a.settings.server_machine = "router".to_string();
        let client = a.server_client().expect("a server is set");
        a.start_following(Follow::start(
            client,
            Start::Attach {
                id: "1".to_string(),
                again: Err("no".to_string()),
            },
        ));
        a.server_snap = crate::server::Snapshot {
            over: true,
            unknown: true,
            ..Default::default()
        };
        assert!(a.server_busy() && a.can_stop() && !a.can_send_to_server());
        assert!(!a.server_held() && !a.can_start());
        let folder =
            std::env::temp_dir().join(format!("eh3d-phoenix-cnc-lost-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        a.settings_path = folder.join("settings.cfg");
        let kept = recovery::recovery_path(&a.settings_path);
        std::fs::write(&kept, "kept").unwrap();
        a.program_stop();
        assert!(kept.is_file(), "the mark to go on from was dropped");
        assert!(!a.server_busy() && !a.can_stop());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_program_held_by_its_own_stop_can_be_gone_on_with() {
        let mut a = App::isolated();
        a.session.load("G0 X1\nM0\nG0 X2");
        a.session.running = true;
        a.session.next = 2;
        a.session.status.state = State::Hold;
        assert!(a.can_start());
        a.session.start();
        // it goes on: it does not start over
        assert_eq!(a.session.next, 2);
    }
}
