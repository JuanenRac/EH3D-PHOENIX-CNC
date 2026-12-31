// =============================================================================
// EH3D-PHOENIX-CNC - src/gui/ribbonwin.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The ribbon inside the window: what it is told of the program, what its buttons do, the emergency stop over everything, the line of the state at the bottom and the list of what
//! does not exist yet. What each button holds is in `ribbon` and how it is drawn in `ribbonui`.

use eframe::egui::{self, Color32, Rect, RichText, Stroke, Vec2};
use eh3d_dock::menu::DockAction;
use eh3d_view::texts::Text;
use eh3d_view::theme::ThemeId;

use super::glyphs::Glyph;
use super::ribbon::{self, Act, Facts, View};
use super::ribbonui;
use super::{col, App};
use crate::view::Orbit;

/// The size of the words of the emergency stop.
const STOP_WORDS: f32 = 15.0;
/// The narrowest the button of the emergency stop is.
const STOP_MIN: f32 = 128.0;

/// What the window keeps for its ribbon between frames.
#[derive(Default)]
pub(super) struct RibbonUi {
    /// The view that is chosen.
    pub(super) view: View,
    /// A button of the views changed the arrangement of the panels in this frame, so the view is not taken from the arrangement.
    pub(super) switched: bool,
    /// The room the ribbon kept for the emergency stop.
    pub(super) stop_slot: Rect2,
    /// The list of what does not exist yet is on show.
    pub(super) not_yet: bool,
    /// A list of the ribbon kept unfolded, for a picture.
    pub(super) held: Option<Glyph>,
    /// The name of the real controller the window drives; `None` is the simulator.
    pub(super) controller: Option<String>,
}

/// A rectangle that starts as "nowhere".
#[derive(Clone, Copy)]
pub(super) struct Rect2(pub(super) Rect);

impl Default for Rect2 {
    fn default() -> Self {
        Rect2(Rect::NOTHING)
    }
}

/// The list of the ribbon that `--show` keeps open, by its name.
fn held_by_name(name: &str) -> Option<Glyph> {
    match name {
        "examples" => Some(Glyph::Example),
        "project" => Some(Glyph::Project),
        "angles" => Some(Glyph::Eye),
        "store" => Some(Glyph::Pin),
        "language" => Some(Glyph::Globe),
        "colours" => Some(Glyph::Palette),
        _ => None,
    }
}

impl App {
    /// What the command line asked of the ribbon and of the panels, for the pictures.
    pub(super) fn ribbon_from(&mut self, o: &crate::cli::Options) {
        if let Some(view) = o.ribbon.as_deref().and_then(View::from_key) {
            self.show_view(view);
        }
        if let Some(name) = o.show.as_deref() {
            self.ribbon.not_yet = name == "notyet";
            self.ribbon.held = held_by_name(name);
        }
        if let Some(panel) = &o.panel {
            self.pending_dock.push(DockAction::ShowPanel(panel.clone()));
        }
    }

    /// Chooses a view of the ribbon: the arrangement of panels that goes with it, with its main panel in front.
    pub(super) fn show_view(&mut self, view: View) {
        self.ribbon.view = view;
        self.ribbon.switched = true;
        self.pending_dock
            .push(DockAction::SwitchWorkspace(view.workspace().to_string()));
        self.pending_dock
            .push(DockAction::ShowPanel(view.front_panel().to_string()));
    }

    /// What decides which buttons the ribbon has now.
    pub(super) fn ribbon_facts(&self) -> Facts {
        let m = self.menu_facts();
        let s = &self.session;
        Facts {
            view: self.ribbon.view,
            off: !self.settings.show_toolbar,
            has_program: m.has_program,
            has_suite: m.has_suite,
            idle: m.idle,
            can_start: self.can_start(),
            resumable: s.paused || self.server_held() || s.held_at_door(),
            can_pause: m.can_pause,
            can_stop: m.can_stop,
            can_send: m.can_send,
            started: s.next > 0,
            can_undo: m.can_undo,
            has_line: m.has_line,
            has_bookmarks: m.has_bookmarks,
            alarm: s.alarm(),
            guard_stopped: m.guard_on && m.guard_stopped,
            has_map: m.has_map,
            corrected: m.corrected,
            spindle_on: s.status.spindle_rpm > 0.0 || s.modal.spindle != 5,
            coolant_on: s.modal.coolant != 9,
            view_3d: m.view_3d,
            view_moved: if m.view_3d {
                self.orbit != Orbit::default()
            } else {
                !self.plan2d.is_default()
            },
            fit_program: self.fit_program,
        }
    }

    /// The words of the emergency stop.
    fn stop_words(&self) -> String {
        self.t(Text::EmergencyStop).to_uppercase()
    }

    /// The ribbon under the menu bar; what is pressed is done at once.
    pub(super) fn ribbon_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let facts = self.ribbon_facts();
        let groups = ribbon::groups(&facts);
        // the stop is as wide as its longest word needs, so that no word of it is cut in two
        let longest = self
            .stop_words()
            .split_whitespace()
            .map(|w| {
                ui.painter()
                    .layout_no_wrap(
                        w.to_string(),
                        egui::FontId::proportional(STOP_WORDS),
                        Color32::PLACEHOLDER,
                    )
                    .size()
                    .x
            })
            .fold(0.0_f32, f32::max);
        let width = (longest + 28.0).max(STOP_MIN);
        let colour = if self.session.alarm() {
            col(self.theme.danger)
        } else {
            col(self.theme.ok)
        };
        let state = format!("{}: {}", self.t(Text::McState), self.state_text());
        let shown = ribbonui::show(
            ui,
            &groups,
            self.lang,
            width,
            &state,
            colour,
            self.ribbon.held,
        );
        self.ribbon.stop_slot = Rect2(shown.stop_slot);
        if let Some(act) = shown.chosen {
            self.ribbon_act(act, &ctx);
        }
    }

    /// Does what a button of the ribbon asks.
    pub(super) fn ribbon_act(&mut self, act: Act, ctx: &egui::Context) {
        match act {
            Act::Show(view) => self.show_view(view),
            Act::Do(cmd) => self.run_cmd(cmd, ctx),
            Act::Panel(id) => self
                .pending_dock
                .push(DockAction::ShowPanel(id.to_string())),
            Act::Example(i) => self.load_example(i),
            Act::Language(lang) => {
                self.settings.lang = lang;
                self.apply_settings();
                self.save_settings();
            }
            Act::Colours(choice) => {
                self.settings.theme = choice.unwrap_or(ThemeId::Forge);
                self.settings.phoenix_colours = choice.is_none();
                self.apply_settings();
                self.save_settings();
            }
            Act::NotYet => self.ribbon.not_yet = !self.ribbon.not_yet,
        }
    }

    /// Takes one of the example programs that come with the program as the program. Not while the machine moves.
    pub(super) fn load_example(&mut self, index: usize) {
        let Some((_, text)) = ribbon::EXAMPLES.get(index) else {
            return;
        };
        if !self.may_change_program() || !self.may_throw(super::leave::Throw::Example(index)) {
            return;
        }
        self.queue = crate::queue::Queue::default();
        self.queue_seen = false;
        self.queue_gate = None;
        self.session.load(text);
        self.mark_kept();
        self.bookmarks.clear();
        self.focus_line = None;
        self.path.clear();
        self.refresh_path();
    }

    /// The button of the emergency stop, drawn above everything (the windows, the floating panels and the lists) in the room the ribbon kept for it, first in every view.
    pub(super) fn stop_button(&mut self, ctx: &egui::Context) {
        let slot = self.ribbon.stop_slot.0;
        if !slot.is_positive() {
            return;
        }
        let words = self.stop_words();
        let clicked = egui::Area::new(egui::Id::unique("emergency-stop"))
            .order(egui::Order::Tooltip)
            .fixed_pos(slot.min)
            .constrain(false)
            .show(ctx, |ui| {
                let widgets = &mut ui.visuals_mut().widgets;
                widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::WHITE);
                widgets.hovered.bg_stroke = Stroke::new(3.0, Color32::WHITE);
                widgets.active.bg_stroke = Stroke::new(4.5, Color32::WHITE);
                widgets.active.expansion = -2.0;
                ui.spacing_mut().button_padding = Vec2::new(6.0, 4.0);
                let text = RichText::new(words)
                    .strong()
                    .size(STOP_WORDS)
                    .color(Color32::WHITE);
                ui.add_sized(
                    slot.size(),
                    egui::Button::new(text)
                        .wrap()
                        .fill(Color32::from_rgb(200, 30, 40)),
                )
                .clicked()
            })
            .inner;
        if clicked {
            self.emergency_stop();
        }
    }

    /// The line at the bottom: what the window drives, the program and where it is.
    pub(super) fn status_bar(&mut self, ui: &mut egui::Ui) {
        let controller = self
            .ribbon
            .controller
            .clone()
            .unwrap_or_else(|| self.t(Text::McSimulator).to_string());
        let name = std::path::Path::new(&self.path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string());
        let line = format!(
            "{} {} / {}",
            self.t(Text::McLine),
            self.program_line(),
            self.session.program.len()
        );
        let dim = col(self.theme.dim);
        let accent = col(self.theme.accent);
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                ui.label(RichText::new("EH3D PHOENIX-CNC").strong().color(accent));
                ui.separator();
                ui.label(format!("{}: {controller}", self.t(Text::McController)));
                if let Some(name) = name {
                    ui.separator();
                    ui.label(name);
                }
                ui.separator();
                ui.label(RichText::new(line).color(dim));
                ui.separator();
                ui.label(RichText::new(if self.settings.inches { "in" } else { "mm" }).color(dim));
            });
        });
    }

    /// The list of what does not exist yet, all of it turned off. Escape does here what it does without the list: it is the stop of the program.
    pub(super) fn not_yet_window(&mut self, ctx: &egui::Context) {
        if !self.ribbon.not_yet {
            return;
        }
        let lang = self.lang;
        let mut close = false;
        self.window(ribbon::W_NOT_YET_TITLE.get(lang))
            .id(egui::Id::unique("not-yet"))
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_max_width(520.0);
                ui.label(ribbon::W_NOT_YET_HINT.get(lang));
                ui.add_space(6.0);
                ui.add_enabled_ui(false, |ui| {
                    for line in ribbon::NOT_YET {
                        ui.add(egui::Button::new(line.get(lang)).wrap());
                    }
                });
                ui.add_space(6.0);
                close = ui.button(ribbon::W_CLOSE.get(lang)).clicked();
            });
        if close {
            self.ribbon.not_yet = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::shell::Shell;
    use super::*;
    use eh3d_view::texts::Lang;

    const SIZE: Vec2 = Vec2::new(1400.0, 800.0);

    fn input(events: Vec<egui::Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, SIZE)),
            events,
            ..Default::default()
        }
    }

    fn frame(ctx: &egui::Context, s: &mut Shell, events: Vec<egui::Event>) {
        ctx.run_ui(input(events), |ui| s.draw(ui))
            .textures_delta
            .clear();
    }

    fn click(ctx: &egui::Context, s: &mut Shell, at: egui::Pos2) {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(ctx, s, vec![egui::Event::PointerMoved(at)]);
        frame(ctx, s, vec![button(true)]);
        frame(ctx, s, vec![button(false)]);
    }

    fn running() -> App {
        let mut a = App::isolated();
        a.settings.confirm_start = false;
        a.session
            .load("G21 G90\nG0 Z5\nG1 X0 Y0 F100\nG1 X90 Y0\nG1 X90 Y90\nG1 X0 Y90\nM30");
        a.refresh_path();
        a.session.start();
        a
    }

    #[test]
    fn the_emergency_stop_is_first_in_every_view_and_language_and_stops_with_a_window_open() {
        for view in View::ALL {
            for lang in [Lang::En, Lang::Es, Lang::De, Lang::Fr, Lang::It, Lang::Ja] {
                let mut a = running();
                a.lang = lang;
                a.settings.lang = lang;
                a.show_view(view);
                // a window over the program and the list of what is not there yet, both open
                a.open_window("settings");
                a.ribbon.not_yet = true;
                let mut s = Shell::new(a);
                let ctx = egui::Context::default();
                for _ in 0..4 {
                    frame(&ctx, &mut s, Vec::new());
                }
                let slot = s.app().borrow().ribbon.stop_slot.0;
                assert!(slot.is_positive(), "{view:?} {lang:?}");
                // first: at the left end of the ribbon
                assert!(slot.left() < 60.0, "{view:?} {lang:?}: {slot:?}");
                let halts = s.app().borrow().session.halts();
                click(&ctx, &mut s, slot.center());
                // the stop is counted at once, also while a batch of lines is still in flight
                let app = s.app().borrow();
                assert_eq!(app.session.halts(), halts + 1, "{view:?} {lang:?}");
                assert!(!app.session.running, "{view:?} {lang:?}");
                let said = crate::logwords::text(lang.code(), crate::logwords::Lg::Estop);
                assert!(
                    app.session.log.iter().any(|l| l.contains(said)),
                    "{view:?} {lang:?}: {:?}",
                    app.session.log
                );
            }
        }
    }

    #[test]
    fn the_buttons_of_the_ribbon_follow_the_run_and_the_pause() {
        let ctx = egui::Context::default();
        let mut a = running();
        let f = a.ribbon_facts();
        assert!(f.can_pause && f.can_stop && !f.idle);
        a.ribbon_act(Act::Do(crate::panels::Cmd::Pause), &ctx);
        let f = a.ribbon_facts();
        assert!(a.session.paused && f.resumable && f.can_stop && !f.can_pause);
        a.ribbon_act(Act::Do(crate::panels::Cmd::Stop), &ctx);
        assert!(!a.session.running && !a.session.paused);
    }

    #[test]
    fn an_example_is_loaded_only_while_the_machine_stands() {
        let mut a = running();
        let before = a.session.program.clone();
        a.load_example(1);
        assert_eq!(a.session.program, before);
        let mut a = App::isolated();
        for i in 0..ribbon::EXAMPLES.len() {
            a.load_example(i);
            assert!(!a.session.program.is_empty() && !a.path_toolpath.is_empty());
            assert!(a.path.is_empty() && !a.session.running);
        }
        a.load_example(99);
    }

    #[test]
    fn the_colours_are_the_amethyst_of_the_program_until_another_theme_is_chosen() {
        let ctx = egui::Context::default();
        let mut a = App::isolated();
        assert!(a.settings.phoenix_colours);
        a.ribbon_act(Act::Colours(Some(ThemeId::Paper)), &ctx);
        assert_eq!(a.theme.id, ThemeId::Paper);
        assert!(!a.settings.phoenix_colours);
        a.ribbon_act(Act::Colours(None), &ctx);
        assert_eq!(a.theme, super::super::phoenix_theme());
        a.ribbon_act(Act::Language(Lang::De), &ctx);
        assert_eq!(a.lang, Lang::De);
        let _ = std::fs::remove_file(&a.settings_path);
    }

    #[test]
    fn a_view_brings_its_arrangement_and_the_window_menu_brings_its_view() {
        let ctx = egui::Context::default();
        let mut s = Shell::new(App::isolated());
        frame(&ctx, &mut s, Vec::new());
        for view in View::ALL {
            s.app().borrow_mut().show_view(view);
            frame(&ctx, &mut s, Vec::new());
            frame(&ctx, &mut s, Vec::new());
            assert_eq!(s.app().borrow().ribbon.view, view);
            assert_eq!(s.workspace(), view.workspace());
        }
        s.switch_workspace(crate::panels::WS_REVIEW);
        frame(&ctx, &mut s, Vec::new());
        assert_eq!(s.app().borrow().ribbon.view, View::Review);
    }
}
