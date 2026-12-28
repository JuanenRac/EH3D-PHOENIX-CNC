// =============================================================================
// EH3D-PHOENIX-CNC - src/gui/simchoice.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Choosing which **simulated** controller the window drives: the plain simulator or the dialect of GRBL, grblHAL, Marlin or Klipper on a
//! simulated cable (what `--sim` does on the command line). A real controller is never chosen here: it is named on the command line, and a
//! window opened on one does not show the choice. The change is refused while a program runs or is paused, a job of the server or the queue
//! is pending, or the program was corrected by a height map. The program stays; the position, the zeros and the guard start over.

use super::*;
use crate::link::Dialect;

/// What can be chosen: None is the plain simulator.
pub(super) const CHOICES: [Option<Dialect>; 5] = [
    None,
    Some(Dialect::Grbl),
    Some(Dialect::GrblHal),
    Some(Dialect::Marlin),
    Some(Dialect::Klipper),
];

/// The words of this part of the window, in the order en, es, de, fr, it, ja, zh, pt.
const TITLE: [&str; 8] = [
    "Simulated controller",
    "Controlador simulado",
    "Simulierte Steuerung",
    "Contrôleur simulé",
    "Controllore simulato",
    "模擬コントローラー",
    "模拟控制器",
    "Controlador simulado",
];
const PLAIN: [&str; 8] = [
    "Plain simulator",
    "Simulador básico",
    "Einfacher Simulator",
    "Simulateur simple",
    "Simulatore di base",
    "基本シミュレーター",
    "基本模拟器",
    "Simulador básico",
];
const SAID: [&str; 8] = [
    "Simulated controller: {0}. The position and the zeros start over; nothing is real.",
    "Controlador simulado: {0}. La posición y los ceros empiezan de nuevo; nada es real.",
    "Simulierte Steuerung: {0}. Position und Nullpunkte beginnen neu; nichts ist echt.",
    "Contrôleur simulé : {0}. La position et les zéros repartent de zéro ; rien n'est réel.",
    "Controllore simulato: {0}. Posizione e zeri ripartono da capo; niente è reale.",
    "模擬コントローラー：{0}。位置と原点は初期化されます。実機はありません。",
    "模拟控制器：{0}。位置和零点重新开始；没有任何真实设备。",
    "Controlador simulado: {0}. A posição e os zeros recomeçam; nada é real.",
];

fn word(lang: Lang, t: &'static [&'static str; 8]) -> &'static str {
    let i = ["es", "de", "fr", "it", "ja", "zh", "pt"]
        .iter()
        .position(|c| *c == lang.code())
        .map_or(0, |p| p + 1);
    t[i]
}

impl App {
    /// The name of a choice.
    fn sim_name(&self, choice: Option<Dialect>) -> &'static str {
        match choice {
            None => word(self.lang, &PLAIN),
            Some(Dialect::Grbl) => "GRBL",
            Some(Dialect::GrblHal) => "grblHAL",
            Some(Dialect::Marlin) => "Marlin",
            Some(Dialect::Klipper) => "Klipper",
        }
    }

    /// Whether the simulated controller can be changed now.
    fn sim_change_allowed(&self) -> bool {
        self.sim_only
            && self.machine_idle()
            && !self.session.paused
            && !self.session.corrected()
            && self.queue.is_empty()
    }

    /// Drives another simulated controller. False (and nothing changes) when it is not allowed now or it cannot be made.
    pub(super) fn use_simulated(&mut self, choice: Option<Dialect>) -> bool {
        if choice == self.sim_dialect || !self.sim_change_allowed() {
            return false;
        }
        // only the simulated option is ever filled in: no port and no address
        let o = Options {
            sim: choice.map(|d| d.key().to_string()),
            ..Options::default()
        };
        let busy = std::time::Duration::from_secs_f64(self.settings.busy_wait_s);
        let linked = match crate::link::guarded_for_settings(
            &o,
            busy,
            &self.motion,
            self.settings.grbl_spindle_stop_on_pause,
        ) {
            Ok(l) => l,
            Err(e) => {
                self.session.log.push(e);
                return false;
            }
        };
        let mut session = Session::new(linked.controller);
        session.set_lang(self.lang.code());
        session.load(&self.session.program.join("\n"));
        session.log = std::mem::take(&mut self.session.log);
        session.log_dropped = self.session.log_dropped;
        session.step_mm = self.session.step_mm;
        session.feed_mm_min = self.session.feed_mm_min;
        session.cancel_crossing_jog = self.motion.guard.jog_cancel_crossing;
        session.refuse_untrusted = self.motion.guard.refuse_untrusted_position;
        session.resume_plunge_feed_mm_min = self.settings.resume_plunge_feed_mm_min;
        session.set_travel(self.settings.travel);
        if self.settings.read_controller_travel {
            session.read_controller_travel();
        }
        session.spindle_stop_on_pause = linked.stop_spindle_on_pause;
        session
            .log
            .push(word(self.lang, &SAID).replace("{0}", self.sim_name(choice)));
        self.session = session;
        self.guard = linked.guard;
        self.guard_trip = None;
        self.sim_dialect = choice;
        true
    }

    /// The row of the choice (nothing on a window opened on a real controller).
    pub(super) fn sim_row(&mut self, ui: &mut egui::Ui) {
        if !self.sim_only {
            return;
        }
        let allowed = self.sim_change_allowed();
        let mut picked = self.sim_dialect;
        ui.add_enabled_ui(allowed, |ui| {
            egui::ComboBox::from_label(word(self.lang, &TITLE))
                .selected_text(self.sim_name(picked))
                .show_ui(ui, |ui| {
                    for c in CHOICES {
                        ui.selectable_value(&mut picked, c, self.sim_name(c));
                    }
                });
        });
        if picked != self.sim_dialect {
            self.use_simulated(picked);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LANGS: [Lang; 8] = [
        Lang::En,
        Lang::Es,
        Lang::De,
        Lang::Fr,
        Lang::It,
        Lang::Ja,
        Lang::Zh,
        Lang::Pt,
    ];

    #[test]
    fn every_simulated_controller_is_taken_and_the_program_stays() {
        let mut a = App::isolated();
        a.session.load("G0 X1\nG1 X2 F100");
        a.session.log.push("before".to_string());
        for c in CHOICES.into_iter().skip(1).chain([None]) {
            assert!(a.use_simulated(c), "{c:?}");
            assert_eq!(a.sim_dialect, c);
            assert_eq!(a.session.program, ["G0 X1", "G1 X2 F100"]);
            assert!(!a.session.running && a.session.next == 0);
            // the guard of the motion file (on by default) holds the new controller too
            assert!(a.guard.is_some());
        }
        assert!(a.session.log.iter().any(|l| l == "before"));
        assert!(a.session.log.iter().any(|l| l.contains("Marlin")));
    }

    #[test]
    fn nothing_changes_on_a_real_link_or_while_a_program_runs_or_waits() {
        let real = Some(Dialect::Grbl);
        let mut a = App::isolated();
        a.sim_only = false;
        assert!(!a.use_simulated(real));
        a.sim_only = true;
        a.session.running = true;
        assert!(!a.use_simulated(real));
        a.session.running = false;
        a.session.paused = true;
        assert!(!a.use_simulated(real));
        assert_eq!(a.sim_dialect, None);
    }

    #[test]
    fn a_window_over_a_controller_it_was_handed_offers_no_choice() {
        let a = App::with_controller(&Options::default(), Box::new(SimController::new()));
        assert!(!a.sim_only);
        assert!(App::new(&Options::default()).sim_only);
    }

    #[test]
    fn the_words_are_said_in_the_eight_languages() {
        for t in [&TITLE, &PLAIN, &SAID] {
            let en = word(Lang::En, t);
            for l in LANGS.into_iter().skip(1) {
                assert!(!word(l, t).is_empty() && word(l, t) != en, "{l:?}");
                assert_eq!(en.contains("{0}"), word(l, t).contains("{0}"), "{l:?}");
            }
        }
    }
}
