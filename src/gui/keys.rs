// =============================================================================
// EH3D-PHOENIX-CNC - src/gui/keys.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The keys of the keyboard: open, save, edit, settings, start (F5), pause (Space), stop (Esc), quit, the list of the keys and the view. Esc also closes a
//! window that is open (it never stops the job then), and with the keyboard in a box of text Space and Esc belong to the box.
//! The table is the one the menus and the list of keys read, so what is written beside a menu entry is what the key does. They can be turned
//! off in the settings (only the mouse then), and all but the stop can be changed there (see `userkeys`).

use super::*;
use crate::words::Msg;
use dialogs::Draft;
use std::borrow::Cow;

/// What a key asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shortcut {
    Open,
    Save,
    Edit,
    Settings,
    Start,
    Pause,
    Stop,
    Quit,
    Help,
    ResetView,
    ToggleView,
    ViewTop,
    ViewFront,
    ViewSide,
    ViewIso,
    BookmarkToggle,
    BookmarkNext,
    BookmarkPrev,
}

/// A key, the words it is shown with and the text of what it does.
#[derive(Clone)]
pub(super) struct Binding {
    pub shortcut: Shortcut,
    pub modifiers: egui::Modifiers,
    pub key: egui::Key,
    pub label: Cow<'static, str>,
    pub text: Text,
    /// The words of a key that has none in the shared list of texts (they are shown instead of `text`).
    pub msg: Option<Msg>,
}

const CMD: egui::Modifiers = egui::Modifiers::COMMAND;
const NONE: egui::Modifiers = egui::Modifiers::NONE;

pub(super) const BINDINGS: [Binding; 18] = [
    Binding {
        shortcut: Shortcut::Open,
        modifiers: CMD,
        key: egui::Key::O,
        label: Cow::Borrowed("Ctrl+O"),
        text: Text::McOpenGcode,
        msg: None,
    },
    Binding {
        shortcut: Shortcut::Save,
        modifiers: CMD,
        key: egui::Key::S,
        label: Cow::Borrowed("Ctrl+S"),
        text: Text::McSaveGcode,
        msg: None,
    },
    Binding {
        shortcut: Shortcut::Edit,
        modifiers: CMD,
        key: egui::Key::E,
        label: Cow::Borrowed("Ctrl+E"),
        text: Text::McEditProgram,
        msg: None,
    },
    Binding {
        shortcut: Shortcut::Settings,
        modifiers: CMD,
        key: egui::Key::Comma,
        label: Cow::Borrowed("Ctrl+,"),
        text: Text::SettingsTitle,
        msg: None,
    },
    Binding {
        shortcut: Shortcut::Start,
        modifiers: NONE,
        key: egui::Key::F5,
        label: Cow::Borrowed("F5"),
        text: Text::Start,
        msg: None,
    },
    Binding {
        shortcut: Shortcut::Pause,
        modifiers: NONE,
        key: egui::Key::Space,
        label: Cow::Borrowed("Space"),
        text: Text::Pause,
        msg: None,
    },
    Binding {
        shortcut: Shortcut::Stop,
        modifiers: NONE,
        key: egui::Key::Escape,
        label: Cow::Borrowed("Esc"),
        text: Text::Stop,
        msg: None,
    },
    Binding {
        shortcut: Shortcut::Quit,
        modifiers: CMD,
        key: egui::Key::Q,
        label: Cow::Borrowed("Ctrl+Q"),
        text: Text::MenuExit,
        msg: None,
    },
    Binding {
        shortcut: Shortcut::Help,
        modifiers: NONE,
        key: egui::Key::F1,
        label: Cow::Borrowed("F1"),
        text: Text::McShortcuts,
        msg: None,
    },
    Binding {
        shortcut: Shortcut::ResetView,
        modifiers: CMD,
        key: egui::Key::Num0,
        label: Cow::Borrowed("Ctrl+0"),
        text: Text::ResetView,
        msg: None,
    },
    Binding {
        shortcut: Shortcut::ToggleView,
        modifiers: NONE,
        key: egui::Key::F3,
        label: Cow::Borrowed("F3"),
        text: Text::ViewMachine,
        msg: None,
    },
    Binding {
        shortcut: Shortcut::ViewTop,
        modifiers: CMD,
        key: egui::Key::Num1,
        label: Cow::Borrowed("Ctrl+1"),
        text: Text::ViewPlan,
        msg: Some(Msg::ViewTop),
    },
    Binding {
        shortcut: Shortcut::ViewFront,
        modifiers: CMD,
        key: egui::Key::Num2,
        label: Cow::Borrowed("Ctrl+2"),
        text: Text::ViewMachine,
        msg: Some(Msg::ViewFront),
    },
    Binding {
        shortcut: Shortcut::ViewSide,
        modifiers: CMD,
        key: egui::Key::Num3,
        label: Cow::Borrowed("Ctrl+3"),
        text: Text::ViewMachine,
        msg: Some(Msg::ViewSide),
    },
    Binding {
        shortcut: Shortcut::ViewIso,
        modifiers: CMD,
        key: egui::Key::Num4,
        label: Cow::Borrowed("Ctrl+4"),
        text: Text::ViewMachine,
        msg: Some(Msg::ViewIso),
    },
    Binding {
        shortcut: Shortcut::BookmarkToggle,
        modifiers: CMD,
        key: egui::Key::B,
        label: Cow::Borrowed("Ctrl+B"),
        text: Text::ViewMachine,
        msg: Some(Msg::MenuBookmarkToggle),
    },
    // the key with Ctrl comes before the plain one, so that Ctrl+F2 is never taken for F2
    Binding {
        shortcut: Shortcut::BookmarkPrev,
        modifiers: CMD,
        key: egui::Key::F2,
        label: Cow::Borrowed("Ctrl+F2"),
        text: Text::ViewMachine,
        msg: Some(Msg::MenuBookmarkPrev),
    },
    Binding {
        shortcut: Shortcut::BookmarkNext,
        modifiers: NONE,
        key: egui::Key::F2,
        label: Cow::Borrowed("F2"),
        text: Text::ViewMachine,
        msg: Some(Msg::MenuBookmarkNext),
    },
];

/// The words of the key that does this.
#[cfg(test)]
pub(super) fn label_of(s: Shortcut) -> &'static str {
    BINDINGS
        .iter()
        .find(|b| b.shortcut == s)
        .map_or("", |b| match b.label {
            Cow::Borrowed(words) => words,
            Cow::Owned(_) => "",
        })
}

/// What a key asks for, or nothing when it is not one of ours.
#[cfg(test)]
pub(super) fn shortcut_of(key: egui::Key, modifiers: egui::Modifiers) -> Option<Shortcut> {
    BINDINGS
        .iter()
        .find(|b| b.key == key && b.modifiers == modifiers)
        .map(|b| b.shortcut)
}

impl App {
    /// The key pressed this frame that is one of ours (it is taken, so that no box types it).
    fn pressed_shortcut(&self, ctx: &egui::Context) -> Option<Shortcut> {
        // Space and Esc belong to a box of text that has the keyboard (Space is a letter there, Esc leaves what is being written), and Esc does
        // not close a window while any widget of it has the focus
        // egui lets go of the focus when Esc is pressed, before this runs: the focus of the frame before counts too
        let typing_text = ctx.text_edit_focused() || self.typing_prev;
        let focused = ctx.memory(|m| m.focused().is_some()) || self.focus_prev;
        let window = self.win.is_some();
        // while something runs Esc stops it, whatever has the keyboard
        let stops = self.can_stop();
        let (table, _) = userkeys::bound(&self.settings.key_lines, &self.settings.dock_lines);
        ctx.input_mut(|i| {
            table
                .iter()
                .filter(|b| match b.shortcut {
                    Shortcut::Pause => !typing_text,
                    Shortcut::Stop => stops || !(typing_text || focused && window),
                    _ => true,
                })
                .find(|b| i.consume_key(b.modifiers, b.key))
                .map(|b| b.shortcut)
        })
    }

    /// Called at the end of each frame: whether a box of text, or any widget, had the keyboard (see `pressed_shortcut`).
    pub(super) fn note_focus(&mut self, ctx: &egui::Context) {
        self.typing_prev = ctx.text_edit_focused();
        self.focus_prev = ctx.memory(|m| m.focused().is_some());
    }

    /// Reads the keyboard and does what it asked for.
    pub(super) fn keys(&mut self, ctx: &egui::Context) {
        if !self.settings.shortcuts {
            // Esc stops what runs also with the shortcuts off
            if self.can_stop()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            {
                self.shortcut(Shortcut::Stop);
            }
            return;
        }
        if let Some(s) = self.pressed_shortcut(ctx) {
            self.shortcut(s);
        }
    }

    /// Does what a key asks for. While a window is open only Esc (closes it), the list of the keys and the exit work, so that a key does not start
    /// a program behind the window the operator is looking at.
    pub(super) fn shortcut(&mut self, s: Shortcut) {
        // behind the question about closing nothing is started: Esc stops first and then puts the question away
        if self.leave.is_some() {
            if s == Shortcut::Stop {
                if self.can_stop() {
                    self.program_stop();
                } else {
                    self.leave_stay();
                }
            }
            return;
        }
        // whatever window is open, what stops or holds a job that runs acts on the job first
        if s == Shortcut::Stop && self.can_stop() {
            self.program_stop();
            return;
        }
        if s == Shortcut::Pause && self.can_pause() {
            self.program_pause();
            return;
        }
        // the question before a project is written is a window too: Esc says no and nothing is started behind it. While something
        // runs the keys do what they always do, so that Esc still stops it.
        // the notice of a project saved by another program is such a window as well
        if (self.suite.pending.is_some() || self.suite.changed.is_some()) && !self.can_stop() {
            match s {
                Shortcut::Stop => {
                    self.suite_cancel();
                    self.suite_dismiss_changed();
                }
                Shortcut::Quit => self.quit = true,
                _ => {}
            }
            return;
        }
        if s == Shortcut::Stop {
            if let Some(Win::Edit(st)) = &mut self.win {
                // Esc does not throw away text that is not applied: it asks
                if st.dirty() {
                    st.closing = !st.closing;
                    return;
                }
            }
        }
        if let Some(win) = &self.win {
            match s {
                // Esc is Stop without a window; with one it closes it
                Shortcut::Stop => {
                    // the questions that need an answer are not closed by accident
                    if !matches!(win, Win::Resume(_) | Win::Replace(..)) {
                        self.dialog_error = None;
                        self.win = None;
                    }
                }
                Shortcut::Quit => self.quit = true,
                Shortcut::Help => self.win = Some(Win::Shortcuts),
                _ => {}
            }
            return;
        }
        match s {
            Shortcut::Open => self.open_window("open"),
            Shortcut::Save => self.open_window("save"),
            Shortcut::Edit => self.open_window("edit"),
            Shortcut::Settings => {
                self.win = Some(Win::Settings(Box::new(Draft {
                    s: self.settings.clone(),
                    section: 0,
                    mats: Default::default(),
                })))
            }
            Shortcut::Start => {
                if self.can_start() {
                    self.request_start();
                }
            }
            Shortcut::Pause => {
                if self.can_pause() {
                    self.program_pause();
                }
            }
            Shortcut::Stop => {
                if self.can_stop() {
                    self.program_stop();
                }
            }
            Shortcut::Quit => self.quit = true,
            Shortcut::Help => self.win = Some(Win::Shortcuts),
            Shortcut::ResetView => self.reset_view(),
            Shortcut::ToggleView => self.toggle_view(),
            Shortcut::ViewTop => self.set_preset(crate::view::Preset::Top),
            Shortcut::ViewFront => self.set_preset(crate::view::Preset::Front),
            Shortcut::ViewSide => self.set_preset(crate::view::Preset::Side),
            Shortcut::ViewIso => self.set_preset(crate::view::Preset::Iso),
            Shortcut::BookmarkToggle => {
                self.toggle_bookmark_selected();
            }
            Shortcut::BookmarkNext => self.bookmark_step(true),
            Shortcut::BookmarkPrev => self.bookmark_step(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        App::isolated()
    }

    #[test]
    fn every_key_of_the_table_is_its_own_and_has_words() {
        for (i, a) in BINDINGS.iter().enumerate() {
            assert!(!a.label.is_empty());
            for b in &BINDINGS[i + 1..] {
                assert!(
                    (a.key, a.modifiers) != (b.key, b.modifiers),
                    "{} and {} are the same key",
                    a.label,
                    b.label
                );
                assert_ne!(a.shortcut, b.shortcut);
            }
        }
        assert_eq!(
            shortcut_of(egui::Key::O, egui::Modifiers::COMMAND),
            Some(Shortcut::Open)
        );
        assert_eq!(
            shortcut_of(egui::Key::F5, egui::Modifiers::NONE),
            Some(Shortcut::Start)
        );
        assert_eq!(shortcut_of(egui::Key::O, egui::Modifiers::NONE), None);
        assert_eq!(label_of(Shortcut::Stop), "Esc");
        assert_eq!(
            shortcut_of(egui::Key::Num2, egui::Modifiers::COMMAND),
            Some(Shortcut::ViewFront)
        );
        assert_eq!(label_of(Shortcut::ViewIso), "Ctrl+4");
        // the keys of the bookmarks
        assert_eq!(label_of(Shortcut::BookmarkToggle), "Ctrl+B");
        assert_eq!(label_of(Shortcut::BookmarkNext), "F2");
        assert_eq!(label_of(Shortcut::BookmarkPrev), "Ctrl+F2");
        assert_eq!(
            shortcut_of(egui::Key::F2, egui::Modifiers::COMMAND),
            Some(Shortcut::BookmarkPrev)
        );
        assert_eq!(
            shortcut_of(egui::Key::F2, egui::Modifiers::NONE),
            Some(Shortcut::BookmarkNext)
        );
        // the keys that have words of their own show them
        for b in BINDINGS.iter().filter(|b| b.msg.is_some()) {
            assert!(!b.label.is_empty());
        }
        assert_eq!(label_of(Shortcut::Pause), "Space");
        assert_eq!(label_of(Shortcut::Start), "F5");
        assert_eq!(
            shortcut_of(egui::Key::Space, egui::Modifiers::NONE),
            Some(Shortcut::Pause)
        );
        assert_eq!(
            shortcut_of(egui::Key::Escape, egui::Modifiers::NONE),
            Some(Shortcut::Stop)
        );
        assert_eq!(shortcut_of(egui::Key::F6, egui::Modifiers::NONE), None);
        assert_eq!(shortcut_of(egui::Key::F8, egui::Modifiers::NONE), None);
    }

    #[test]
    fn the_keys_of_the_bookmarks_toggle_and_step_and_do_nothing_behind_a_window() {
        let mut a = app();
        a.session
            .load("G21 G90\nG0 X1\nG0 X2\nG0 X3\nG0 X4\nG0 X5\nM30");
        a.refresh_path();
        // nothing selected: nothing is bookmarked
        a.shortcut(Shortcut::BookmarkToggle);
        assert!(a.bookmarks.is_empty());
        for line in [1, 3, 5] {
            a.focus_line = Some(line);
            a.shortcut(Shortcut::BookmarkToggle);
        }
        assert_eq!(a.bookmarks.lines(), [1, 3, 5]);
        a.focus_line = Some(1);
        a.shortcut(Shortcut::BookmarkNext);
        assert_eq!(a.focus_line, Some(3));
        a.shortcut(Shortcut::BookmarkPrev);
        assert_eq!(a.focus_line, Some(1));
        a.shortcut(Shortcut::BookmarkPrev);
        assert_eq!(a.focus_line, Some(5), "it goes round");
        // while a window is open the keys do not reach the program behind it
        a.win = Some(Win::About);
        a.shortcut(Shortcut::BookmarkToggle);
        assert_eq!(a.bookmarks.lines(), [1, 3, 5]);
    }

    #[test]
    fn the_keys_open_the_windows_and_start_the_program_through_the_summary() {
        let mut a = app();
        a.shortcut(Shortcut::Open);
        assert!(matches!(a.win, Some(Win::Open(_))));
        // while a window is open a key does not reach what is behind it
        a.session.load("G1 X10 F100");
        a.shortcut(Shortcut::Start);
        assert!(!a.session.running);
        a.shortcut(Shortcut::Stop);
        assert!(a.win.is_none());
        a.shortcut(Shortcut::Help);
        assert!(matches!(a.win, Some(Win::Shortcuts)));
        a.shortcut(Shortcut::Stop);
        a.shortcut(Shortcut::Start);
        assert!(
            matches!(a.win, Some(Win::Summary(_))),
            "the summary comes before the start"
        );
        assert!(!a.session.running);
    }

    #[test]
    fn a_question_that_needs_an_answer_is_not_closed_by_esc() {
        let mut a = app();
        a.win = Some(Win::Resume(crate::recovery::Recovery {
            file: "x.nc".into(),
            next: 3,
            total: 9,
            job: String::new(),
            sha256: String::new(),
            shifted: false,
        }));
        a.shortcut(Shortcut::Stop);
        assert!(matches!(a.win, Some(Win::Resume(_))));
    }

    #[test]
    fn with_the_keys_turned_off_nothing_happens() {
        let mut a = app();
        a.settings.shortcuts = false;
        let ctx = egui::Context::default();
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Key {
            key: egui::Key::F1,
            physical_key: Some(egui::Key::F1),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        ctx.run_pass(input, |ctx| a.keys(ctx))
            .textures_delta
            .clear();
        assert!(a.win.is_none());
        a.settings.shortcuts = true;
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Key {
            key: egui::Key::F1,
            physical_key: Some(egui::Key::F1),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        ctx.run_pass(input, |ctx| a.keys(ctx))
            .textures_delta
            .clear();
        assert!(matches!(a.win, Some(Win::Shortcuts)));
    }

    /// One frame of the window with a key pressed; `text_box` shows a box of text that keeps the keyboard.
    fn frame(a: &mut App, ctx: &egui::Context, key: Option<egui::Key>, text_box: bool) {
        let mut input = egui::RawInput::default();
        if let Some(key) = key {
            input.events.push(egui::Event::Key {
                key,
                physical_key: Some(key),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
        }
        let mut text = String::new();
        ctx.run_pass(input, |ctx| {
            a.keys(ctx);
            if text_box {
                egui::Area::new(egui::Id::NULL.with("box")).show(ctx, |ui| {
                    let r =
                        ui.add(egui::TextEdit::singleline(&mut text).id(egui::Id::NULL.with("t")));
                    if !r.has_focus() {
                        r.request_focus();
                    }
                });
            }
            a.note_focus(ctx);
        })
        .textures_delta
        .clear();
    }

    fn running_app() -> App {
        let mut a = app();
        a.settings.confirm_start = false;
        a.session.load("G1 X10 F100\nG1 X20\nG1 X30\n");
        a.request_start();
        assert!(a.session.running);
        a
    }

    #[test]
    fn space_pauses_and_escape_stops_the_job() {
        let mut a = running_app();
        let ctx = egui::Context::default();
        frame(&mut a, &ctx, Some(egui::Key::Space), false);
        assert!(a.session.paused, "Space pauses");
        frame(&mut a, &ctx, Some(egui::Key::Escape), false);
        assert!(!a.session.running && !a.session.paused, "Esc stops");
        // F6 and F8 no longer do anything
        let mut a = running_app();
        frame(&mut a, &ctx, Some(egui::Key::F6), false);
        frame(&mut a, &ctx, Some(egui::Key::F8), false);
        assert!(a.session.running && !a.session.paused);
        // F5 starts
        let mut a = app();
        a.session.load("G1 X1 F100");
        frame(&mut a, &ctx, Some(egui::Key::F5), false);
        assert!(matches!(a.win, Some(Win::Summary(_))));
    }

    #[test]
    fn with_the_keyboard_in_a_box_of_text_space_and_escape_do_not_touch_the_job() {
        let mut a = running_app();
        let ctx = egui::Context::default();
        // first frame gives the box the keyboard, the next ones press the keys
        frame(&mut a, &ctx, None, true);
        frame(&mut a, &ctx, None, true);
        assert!(ctx.text_edit_focused(), "the box has the keyboard");
        frame(&mut a, &ctx, Some(egui::Key::Space), true);
        assert!(!a.session.paused, "Space is a letter in the box");
        frame(&mut a, &ctx, Some(egui::Key::Escape), true);
        assert!(
            !a.session.running,
            "Esc stops the job, whatever has the keyboard"
        );
    }

    #[test]
    fn escape_asks_before_it_throws_away_text_of_the_editor() {
        let mut a = app();
        a.session.load("G0 X1");
        a.open_window("edit");
        let Some(Win::Edit(st)) = &mut a.win else {
            panic!("no editor")
        };
        st.text.push_str("\nG0 X2");
        a.shortcut(Shortcut::Stop);
        assert!(
            matches!(&a.win, Some(Win::Edit(st)) if st.closing && st.text.ends_with("X2")),
            "the question is open and the text is there"
        );
    }

    #[test]
    fn a_program_that_is_in_no_file_is_not_thrown_away_without_a_question() {
        let mut a = app();
        // what a drawing or a wizard leaves: a program no file holds
        a.session.load("G0 X1");
        a.clear_program();
        assert!(matches!(a.win, Some(Win::Unsaved(_))));
        assert_eq!(a.session.program, ["G0 X1"], "and it is still there");
        a.win = None;
        a.load_example(0);
        assert!(matches!(a.win, Some(Win::Unsaved(_))));
        assert_eq!(a.session.program, ["G0 X1"]);
        let Some(Win::Unsaved(what)) = a.win.take() else {
            panic!("no question")
        };
        a.throw_away(what);
        assert_ne!(a.session.program, ["G0 X1"]);
        // an example is in the program: it goes without a question
        a.clear_program();
        assert!(a.win.is_none() && a.session.program.is_empty());
    }

    #[test]
    fn with_a_window_open_one_escape_stops_the_job_and_space_holds_it() {
        let mut a = running_app();
        let ctx = egui::Context::default();
        a.win = Some(Win::About);
        frame(&mut a, &ctx, Some(egui::Key::Space), false);
        assert!(a.session.paused, "Space holds the job behind a window");
        frame(&mut a, &ctx, Some(egui::Key::Escape), false);
        assert!(!a.session.running, "one Esc stops it");
        assert!(a.win.is_some(), "the window stays for a second Esc");
        frame(&mut a, &ctx, Some(egui::Key::Escape), false);
        assert!(a.win.is_none());
    }

    #[test]
    fn escape_stops_the_job_with_the_shortcuts_off() {
        let mut a = running_app();
        let ctx = egui::Context::default();
        a.settings.shortcuts = false;
        frame(&mut a, &ctx, Some(egui::Key::Escape), false);
        assert!(!a.session.running);
    }
}
