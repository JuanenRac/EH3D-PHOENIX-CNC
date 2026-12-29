// =============================================================================
// EH3D-PHOENIX-CNC - src/gui/notice.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The notice of a new version of the program (crate `eh3d-update-notice` of EH3D-COMMON, `docs/UPDATE_NOTICE.md` there): off until the person turns it on with the entry at
//! the end of a menu, only in the window a person runs (a picture or a test asks nothing), and it downloads and installs nothing.

use eframe::egui;
use eh3d_dock::menu::{Entry, Item, Label, MenuBar};
use eh3d_dock::texts::Text8;
use eh3d_update_notice::{words, Notifier};

/// What the notice says about this program.
const THIS_PROGRAM: eh3d_update_notice::App = eh3d_update_notice::App {
    repository: "EH3D-PHOENIX-CNC",
    program: "eh3d-phoenix-cnc",
    version: env!("CARGO_PKG_VERSION"),
};

/// The id of the entry of the menu that turns the notice on or off.
pub(super) const ENTRY: &str = "help.update_notice";

/// Puts the switch of the notice at the end of its menu, in the words every program of the suite uses.
pub(super) fn add_entry<A>(bar: &mut MenuBar<A>, action: A) {
    let [en, es, de, fr, it, ja, zh, pt] = words::SWITCH;
    // the order of the texts of the frame
    let label = Label::Own(Text8([en, es, it, de, fr, pt, zh, ja]));
    if let Some(menu) = bar.menus.iter_mut().find(|m| m.id == "help") {
        menu.items
            .push(Item::Entry(Entry::app(ENTRY, label, action)));
    }
}

/// The notice and what the window shows of it.
#[derive(Default)]
pub(super) struct Notice {
    notifier: Option<Notifier>,
    /// What the notice does is shown after it was turned on, until the person closes it.
    explain: bool,
}

impl Notice {
    /// Starts the notice for the window of a person. Nothing is asked while it is off.
    pub(super) fn start(&mut self) {
        let mut notifier = Notifier::new(THIS_PROGRAM);
        notifier.start();
        self.notifier = Some(notifier);
    }

    /// Whether the notice is on.
    pub(super) fn on(&self) -> bool {
        self.notifier.as_ref().is_some_and(Notifier::enabled)
    }

    /// Turns the notice on or off.
    pub(super) fn turn(&mut self) {
        if let Some(notifier) = self.notifier.as_mut() {
            let on = !notifier.enabled();
            // a settings folder that cannot be written keeps the switch for this run only
            let _ = notifier.set_enabled(on);
            self.explain = on;
        }
    }

    /// The line with the new version, when the notice is on and there is one, or with what the notice does when it was just turned on.
    pub(super) fn strip(&mut self, ui: &mut egui::Ui, code: &str) {
        let lang = eh3d_i18n::Lang::from_code(code).unwrap_or(eh3d_i18n::Lang::En);
        let Some(notifier) = self.notifier.as_mut() else {
            return;
        };
        if notifier.poll() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
        }
        let message = notifier.message(lang);
        let explain = self.explain.then(|| words::explain(lang));
        if message.is_none() && explain.is_none() {
            return;
        }
        let mut close = false;
        egui::Panel::bottom("notice_bar").show(ui, |ui| {
            if let Some(text) = &message {
                ui.label(egui::RichText::new(text).strong());
            }
            if let Some(text) = explain {
                ui.horizontal_wrapped(|ui| {
                    ui.label(text);
                    close = ui.small_button("x").clicked();
                });
            }
        });
        if close {
            self.explain = false;
        }
    }
}
