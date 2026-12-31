// =============================================================================
// EH3D-PHOENIX-CNC - src/gui/simchoice.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Choosing which controller the window drives: the plain simulator, the dialect of GRBL, grblHAL, Marlin or Klipper on a simulated cable
//! (what `--sim` does on the command line) or a **real** one of those four. Choosing a real one only shows a warning and the box of its
//! port or address: nothing is opened and nothing moves until the warning is accepted and Connect is pressed. No real controller has been
//! tried on a machine. The change is refused while a program runs or is paused, the machine moves, holds or has its door open, a job of the
//! server or the queue is pending, or the program was corrected by a height map. The program stays; the position, the zeros and the guard
//! start over. A window opened on a real controller from the command line does not show the choice.

use super::*;
use crate::link::Dialect;

/// The simulated choices: None is the plain simulator.
pub(super) const CHOICES: [Option<Dialect>; 5] = [
    None,
    Some(Dialect::Grbl),
    Some(Dialect::GrblHal),
    Some(Dialect::Marlin),
    Some(Dialect::Klipper),
];

/// The words of this part of the window, in the order en, es, de, fr, it, ja, zh, pt.
const TITLE: [&str; 8] = [
    "Controller",
    "Controlador",
    "Steuerung",
    "Contrôleur",
    "Controllore",
    "コントローラー",
    "控制器",
    "Controlador",
];
const REAL: [&str; 8] = [
    "{0} (real)",
    "{0} (real)",
    "{0} (echt)",
    "{0} (réel)",
    "{0} (reale)",
    "{0}（実機）",
    "{0}（真实设备）",
    "{0} (real)",
];
const WARNING: [&str; 8] = [
    "A real controller has not been tried on a machine. Keep the emergency stop of the machine at hand. Choosing it connects and moves nothing; Connect opens the link, and many boards restart when it opens.",
    "Ningún controlador real se ha probado en una máquina. Ten a mano la seta de emergencia de la máquina. Elegirlo no conecta ni mueve nada; Conectar abre el enlace, y muchas placas se reinician al abrirlo.",
    "Keine echte Steuerung wurde an einer Maschine erprobt. Halten Sie den Not-Halt der Maschine bereit. Die Wahl verbindet und bewegt nichts; Verbinden öffnet die Verbindung, und viele Platinen starten dabei neu.",
    "Aucun contrôleur réel n'a été essayé sur une machine. Gardez l'arrêt d'urgence de la machine à portée de main. Le choisir ne connecte et ne déplace rien ; Connecter ouvre la liaison, et beaucoup de cartes redémarrent à l'ouverture.",
    "Nessun controllore reale è stato provato su una macchina. Tieni a portata il fungo di emergenza della macchina. Sceglierlo non collega e non muove nulla; Collega apre il collegamento, e molte schede si riavviano all'apertura.",
    "実機のコントローラーは機械で試されていません。機械の非常停止をすぐ押せるようにしてください。選ぶだけでは接続も動作もしません。「接続」で通信を開きます。開くと再起動する基板が多くあります。",
    "真实控制器尚未在机器上试用过。请随时能按到机器的急停按钮。仅选择它不会连接，也不会移动任何东西；点击“连接”才打开链路，许多控制板在打开时会重启。",
    "Nenhum controlador real foi experimentado numa máquina. Tenha à mão a paragem de emergência da máquina. Escolhê-lo não liga nem move nada; Ligar abre a ligação, e muitas placas reiniciam quando ela abre.",
];
const ACCEPT: [&str; 8] = [
    "I know it is not tested",
    "Sé que no está probado",
    "Ich weiß, dass es nicht erprobt ist",
    "Je sais qu'il n'est pas éprouvé",
    "So che non è stato provato",
    "未検証であることを理解しています",
    "我知道它未经测试",
    "Sei que não está testado",
];
const PORT: [&str; 8] = [
    "Serial port (PORT or PORT@BAUD)",
    "Puerto serie (PUERTO o PUERTO@BAUDIOS)",
    "Serielle Schnittstelle (PORT oder PORT@BAUD)",
    "Port série (PORT ou PORT@BAUDS)",
    "Porta seriale (PORTA o PORTA@BAUD)",
    "シリアルポート（ポート または ポート@ボーレート）",
    "串口（端口 或 端口@波特率）",
    "Porta série (PORTA ou PORTA@BAUD)",
];
const ADDRESS: [&str; 8] = [
    "Address of Moonraker (HOST or HOST:PORT)",
    "Dirección de Moonraker (EQUIPO o EQUIPO:PUERTO)",
    "Adresse von Moonraker (HOST oder HOST:PORT)",
    "Adresse de Moonraker (HÔTE ou HÔTE:PORT)",
    "Indirizzo di Moonraker (HOST o HOST:PORTA)",
    "Moonraker のアドレス（ホスト または ホスト:ポート）",
    "Moonraker 地址（主机 或 主机:端口）",
    "Endereço do Moonraker (ANFITRIÃO ou ANFITRIÃO:PORTA)",
];
const CONNECT: [&str; 8] = [
    "Connect",
    "Conectar",
    "Verbinden",
    "Connecter",
    "Collega",
    "接続",
    "连接",
    "Ligar",
];
const NOT_YET: [&str; 8] = [
    "Not connected: the window still drives the simulator.",
    "Sin conectar: la ventana sigue manejando el simulador.",
    "Nicht verbunden: Das Fenster steuert weiter den Simulator.",
    "Non connecté : la fenêtre pilote encore le simulateur.",
    "Non collegato: la finestra guida ancora il simulatore.",
    "未接続：ウィンドウは引き続きシミュレーターを操作します。",
    "未连接：窗口仍在操作模拟器。",
    "Não ligado: a janela continua a comandar o simulador.",
];
const OPENED: [&str; 8] = [
    "Real controller chosen in the window: {0} at {1}. The position and the zeros start over. Not tried on a machine.",
    "Controlador real elegido en la ventana: {0} en {1}. La posición y los ceros empiezan de nuevo. No probado en máquina.",
    "Echte Steuerung im Fenster gewählt: {0} an {1}. Position und Nullpunkte beginnen neu. Nicht an einer Maschine erprobt.",
    "Contrôleur réel choisi dans la fenêtre : {0} sur {1}. La position et les zéros repartent de zéro. Non essayé sur machine.",
    "Controllore reale scelto nella finestra: {0} su {1}. Posizione e zeri ripartono da capo. Non provato su macchina.",
    "ウィンドウで実機コントローラーを選びました：{0}（{1}）。位置と原点は初期化されます。機械では未検証です。",
    "已在窗口中选择真实控制器：{0}（{1}）。位置和零点重新开始。未在机器上测试。",
    "Controlador real escolhido na janela: {0} em {1}. A posição e os zeros recomeçam. Não testado numa máquina.",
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

const OUTPUTS_ON: [&str; 8] = [
    "Turn the spindle and the coolant off before leaving this controller.",
    "Apaga el husillo y el refrigerante antes de dejar este controlador.",
    "Spindel und Kühlmittel ausschalten, bevor diese Steuerung verlassen wird.",
    "Arrêtez la broche et l'arrosage avant de quitter ce contrôleur.",
    "Spegni il mandrino e il refrigerante prima di lasciare questo controllore.",
    "このコントローラーを離れる前に、主軸とクーラントを停止してください。",
    "离开此控制器前，请先关闭主轴和冷却液。",
    "Desligue a árvore e o refrigerante antes de deixar este controlador.",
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

    /// Whether the spindle or the coolant of a real controller is on: it is not let go, nothing here could turn them off afterwards.
    fn outputs_on(&self) -> bool {
        self.window_link.is_some()
            && (self.session.modal.spindle != 5
                || self.session.modal.coolant != 9
                || self.session.status.spindle_rpm > 0.0)
    }

    /// Whether the controller can be changed now.
    fn change_allowed(&self) -> bool {
        // a machine that is real may still move after the last line was taken: its own state has to say that it rests
        let rests = self.window_link.is_none()
            || !matches!(
                self.session.status.state,
                State::Run | State::Jog | State::Home | State::Hold | State::Door
            );
        (self.sim_only || self.window_link.is_some())
            && rests
            && !self.outputs_on()
            && self.machine_idle()
            && !self.session.paused
            && !self.session.corrected()
            && self.queue.is_empty()
    }

    /// Drives a simulated controller (leaving a real one the window had connected). False (and nothing changes) when it is not allowed now
    /// or it cannot be made.
    pub(super) fn use_simulated(&mut self, choice: Option<Dialect>) -> bool {
        if (choice == self.sim_dialect && self.window_link.is_none()) || !self.change_allowed() {
            return false;
        }
        // only the simulated option is ever filled in: no port and no address
        let o = Options {
            sim: choice.map(|d| d.key().to_string()),
            ..Options::default()
        };
        let said = word(self.lang, &SAID).replace("{0}", self.sim_name(choice));
        if !self.drive(&o, said) {
            return false;
        }
        self.sim_only = true;
        self.sim_dialect = choice;
        self.window_link = None;
        self.real_pick = None;
        self.ribbon.controller = None;
        true
    }

    /// Chooses a real controller without opening anything: the window shows the warning and the box of its port or address.
    pub(super) fn pick_real(&mut self, dialect: Dialect) -> bool {
        if !self.sim_only || !self.change_allowed() {
            return false;
        }
        if self.real_pick != Some(dialect) {
            self.real_address.clear();
            self.real_accepted = false;
            self.real_pick = Some(dialect);
        }
        true
    }

    /// Whether Connect may be pressed: a real controller is chosen, the warning was accepted, there is an address and a change is allowed.
    fn connect_ready(&self) -> bool {
        self.sim_only
            && self.real_pick.is_some()
            && self.real_accepted
            && !self.real_address.trim().is_empty()
            && self.change_allowed()
    }

    /// Opens the link to the real controller chosen. False (and the simulator stays, with the reason in the log) when it cannot.
    pub(super) fn connect_real(&mut self) -> bool {
        let Some(dialect) = self.real_pick.filter(|_| self.connect_ready()) else {
            return false;
        };
        let address = self.real_address.trim().to_string();
        let mut o = Options {
            lang: Some(self.lang),
            ..Options::default()
        };
        match dialect {
            Dialect::Grbl => o.grbl = Some(address.clone()),
            Dialect::GrblHal => o.grblhal = Some(address.clone()),
            Dialect::Marlin => o.marlin = Some(address.clone()),
            Dialect::Klipper => o.klipper = Some(address.clone()),
        }
        let said = word(self.lang, &OPENED)
            .replace("{0}", self.sim_name(Some(dialect)))
            .replace("{1}", &address);
        if !self.drive(&o, said) {
            return false;
        }
        self.sim_only = false;
        self.sim_dialect = None;
        self.window_link = Some(dialect);
        self.real_pick = None;
        self.real_accepted = false;
        self.ribbon.controller = Some(address);
        true
    }

    /// Replaces the session with one over the controller the options ask for, keeping the program and the log.
    fn drive(&mut self, o: &Options, said: String) -> bool {
        let busy = std::time::Duration::from_secs_f64(self.settings.busy_wait_s);
        let linked = match crate::link::guarded_for_settings(
            o,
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
        session.log.push(said);
        self.session = session;
        self.guard = linked.guard;
        self.guard_trip = None;
        true
    }

    /// The row of the choice (nothing on a window opened on a real controller from the command line).
    pub(super) fn sim_row(&mut self, ui: &mut egui::Ui) {
        if !self.sim_only && self.window_link.is_none() {
            return;
        }
        let allowed = self.change_allowed();
        let sim_only = self.sim_only;
        // what is shown: the real one connected or chosen, or the simulated one (true: a real one)
        let shown = match self.window_link.or(self.real_pick) {
            Some(d) => (true, Some(d)),
            None => (false, self.sim_dialect),
        };
        let real_name = |d: Dialect| word(self.lang, &REAL).replace("{0}", self.sim_name(Some(d)));
        let selected = match shown {
            (true, Some(d)) => real_name(d),
            (_, d) => self.sim_name(d).to_string(),
        };
        let mut picked = shown;
        ui.add_enabled_ui(allowed, |ui| {
            egui::ComboBox::from_label(word(self.lang, &TITLE))
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    for c in CHOICES {
                        ui.selectable_value(&mut picked, (false, c), self.sim_name(c));
                    }
                    ui.add_enabled_ui(sim_only, |ui| {
                        for d in Dialect::ALL {
                            ui.selectable_value(&mut picked, (true, Some(d)), real_name(d));
                        }
                    });
                });
        });
        if self.outputs_on() {
            ui.colored_label(col(self.theme.warn), word(self.lang, &OUTPUTS_ON));
        }
        if picked != shown {
            match picked {
                (true, Some(d)) => {
                    self.pick_real(d);
                }
                (_, c) => {
                    if !self.use_simulated(c) && self.change_allowed() {
                        self.real_pick = None;
                    }
                }
            }
        }
        let Some(dialect) = self.real_pick else {
            return;
        };
        ui.colored_label(col(self.theme.warn), word(self.lang, &WARNING));
        ui.label(word(self.lang, &NOT_YET));
        ui.checkbox(&mut self.real_accepted, word(self.lang, &ACCEPT));
        let hint = if dialect == Dialect::Klipper {
            &ADDRESS
        } else {
            &PORT
        };
        ui.label(word(self.lang, hint));
        ui.text_edit_singleline(&mut self.real_address);
        let ready = self.connect_ready();
        if ui
            .add_enabled(ready, egui::Button::new(word(self.lang, &CONNECT)))
            .clicked()
        {
            self.connect_real();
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
        for t in [
            &PLAIN, &SAID, &WARNING, &ACCEPT, &PORT, &ADDRESS, &CONNECT, &NOT_YET, &OPENED,
        ] {
            let en = word(Lang::En, t);
            for l in LANGS.into_iter().skip(1) {
                assert!(!word(l, t).is_empty() && word(l, t) != en, "{l:?}");
                for mark in ["{0}", "{1}"] {
                    assert_eq!(en.contains(mark), word(l, t).contains(mark), "{l:?}");
                }
            }
        }
        for t in [&TITLE, &REAL] {
            assert!(LANGS.into_iter().all(|l| !word(l, t).is_empty()));
        }
    }

    #[test]
    fn choosing_a_real_controller_opens_and_changes_nothing() {
        let mut a = App::isolated();
        a.session.load("G0 X1");
        for d in Dialect::ALL {
            assert!(a.pick_real(d), "{d:?}");
            assert_eq!(a.real_pick, Some(d));
            assert!(a.sim_only && a.window_link.is_none() && a.sim_dialect.is_none());
            // neither without the warning accepted nor without an address
            assert!(!a.connect_real());
            a.real_address = "COM9".to_string();
            assert!(!a.connect_real());
            a.real_address.clear();
            a.real_accepted = true;
            assert!(!a.connect_real());
        }
        // a choice of the simulator takes the real one back
        assert!(a.use_simulated(Some(Dialect::Marlin)));
        assert_eq!(a.real_pick, None);
        assert!(a.sim_only);
    }

    #[test]
    fn a_real_controller_is_not_chosen_nor_connected_while_a_change_is_not_allowed() {
        let mut a = App::isolated();
        a.session.running = true;
        assert!(!a.pick_real(Dialect::Grbl));
        a.session.running = false;
        assert!(a.pick_real(Dialect::Klipper));
        a.real_address = "127.0.0.1:1".to_string();
        a.real_accepted = true;
        a.session.paused = true;
        assert!(!a.connect_real());
        assert!(a.sim_only && a.window_link.is_none());
    }

    #[test]
    fn a_connected_real_controller_is_left_only_when_it_rests() {
        let mut a = App::isolated();
        a.session.load("G0 X1");
        assert!(a.pick_real(Dialect::Klipper));
        // nothing answers at this address: the link is made and nothing is sent to move
        a.real_address = "127.0.0.1:1".to_string();
        a.real_accepted = true;
        assert!(a.connect_real(), "{:?}", a.session.log);
        assert!(!a.sim_only && a.window_link == Some(Dialect::Klipper));
        assert!(!a.session.running && a.session.next == 0);
        assert_eq!(a.session.program, ["G0 X1"]);
        assert_eq!(a.ribbon.controller.as_deref(), Some("127.0.0.1:1"));
        // another real one is not chosen over it
        assert!(!a.pick_real(Dialect::Grbl));
        for moving in [
            State::Run,
            State::Jog,
            State::Home,
            State::Hold,
            State::Door,
        ] {
            a.session.status.state = moving;
            assert!(!a.use_simulated(None), "{moving:?}");
        }
        a.session.status.state = State::Idle;
        assert!(a.use_simulated(None), "{:?}", a.session.log);
        assert!(a.sim_only && a.window_link.is_none() && a.ribbon.controller.is_none());
    }

    #[cfg(not(feature = "serial"))]
    #[test]
    fn a_build_without_the_serial_port_says_so_and_stays_on_the_simulator() {
        let mut a = App::isolated();
        assert!(a.pick_real(Dialect::Grbl));
        a.real_address = "COM9".to_string();
        a.real_accepted = true;
        assert!(!a.connect_real());
        assert!(a.sim_only && a.window_link.is_none());
        assert!(a.session.log.iter().any(|l| l.contains("serial")));
    }

    #[test]
    fn a_real_controller_is_not_left_with_its_spindle_on() {
        let mut a = App::isolated();
        a.window_link = Some(Dialect::Grbl);
        a.session.status.state = State::Idle;
        a.session.modal.spindle = 3;
        assert!(!a.use_simulated(None), "{:?}", a.session.log);
        assert_eq!(a.window_link, Some(Dialect::Grbl));
        a.session.modal.spindle = 5;
        a.session.modal.coolant = 8;
        assert!(!a.use_simulated(None), "{:?}", a.session.log);
        a.session.modal.coolant = 9;
        assert!(a.use_simulated(None), "{:?}", a.session.log);
    }
}
