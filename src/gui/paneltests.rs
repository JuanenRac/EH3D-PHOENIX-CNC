// =============================================================================
// EH3D-PHOENIX-CNC - src/gui/paneltests.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The panels and the windows of the program drawn with no screen: in every language no word is cut at the sides, no two widgets share an
//! identity, the choice of the controller shows its warning whole and answers to the pointer, and the buttons that close the windows stay
//! inside the smallest window of the program. Everything runs on the simulator.

use eh3d_dock::menu::DockAction;

use super::shell::Shell;
use super::*;
use crate::link::Dialect;
use crate::panels::{self, id as pid};

/// The smallest window of the program, and a usual one.
const SIZES: [Vec2; 2] = [Vec2::new(1000.0, 600.0), Vec2::new(1400.0, 800.0)];

const PROGRAM: &str =
    "G21 G90\nM3 S10000\nG0 Z5\nG0 X0 Y0\nG1 Z-1 F100\nG1 X10 Y0\nG1 X10 Y10\nG1 X0 Y0\nG0 Z5\nM30";

fn app(lang: Lang) -> App {
    let mut a = App::isolated();
    a.lang = lang;
    a.settings.lang = lang;
    a.session.set_lang(lang.code());
    a.session.load(PROGRAM);
    a.refresh_path();
    a
}

fn input(size: Vec2, events: Vec<egui::Event>) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
        events,
        ..Default::default()
    }
}

/// A text that was drawn: its words, where it lies and what of it can be seen.
struct Drawn {
    text: String,
    place: Rect,
    room: Rect,
}

fn frame(
    ctx: &egui::Context,
    size: Vec2,
    events: Vec<egui::Event>,
    draw: &mut dyn FnMut(&mut egui::Ui),
) -> Vec<Drawn> {
    let out = ctx.run_ui(input(size, events), |ui| draw(ui));
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    let texts = out
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) if !t.galley.text().trim().is_empty() => Some(Drawn {
                text: t.galley.text().to_string(),
                place: c.shape.visual_bounding_rect(),
                room: c.clip_rect.intersect(screen),
            }),
            _ => None,
        })
        .collect();
    out.drop_without_applying_deltas();
    texts
}

/// Draws some frames until the sizes settle and gives back the texts of the last one.
fn settle(ctx: &egui::Context, size: Vec2, draw: &mut dyn FnMut(&mut egui::Ui)) -> Vec<Drawn> {
    for _ in 0..5 {
        frame(ctx, size, Vec::new(), draw);
    }
    frame(ctx, size, Vec::new(), draw)
}

/// What egui itself complains of: two widgets with one identity are painted as a text that starts with a flame.
fn clashes(texts: &[Drawn], at: &str, found: &mut Vec<String>) {
    for t in texts.iter().filter(|t| t.text.starts_with('\u{1f525}')) {
        found.push(format!("{at}: {}", t.text));
    }
}

/// What is cut at a side. A box that holds a path scrolls it by design.
fn cuts(texts: &[Drawn], at: &str, found: &mut Vec<String>) {
    clashes(texts, at, found);
    for t in texts {
        let path = t.text.starts_with('/') || t.text.contains(":\\");
        if !path && (t.place.min.x < t.room.min.x - 1.0 || t.place.max.x > t.room.max.x + 1.0) {
            found.push(format!(
                "{at}: cut '{}' at {:.0}..{:.0} in {:.0}..{:.0}",
                t.text, t.place.min.x, t.place.max.x, t.room.min.x, t.room.max.x
            ));
        }
    }
}

fn report(found: Vec<String>) {
    assert!(
        found.is_empty(),
        "{} faults, the first ones:\n{}",
        found.len(),
        found[..found.len().min(60)].join("\n")
    );
}

type Panel = fn(&mut App, &mut egui::Ui);

/// The panels made of words and boxes; the viewer of the path is a canvas and cuts its labels at its edges by design.
const WORD_PANELS: [(&str, Panel); 15] = [
    (pid::JOG, App::panel_jog),
    (pid::POSITION, App::panel_position),
    (pid::JOB, App::panel_job),
    (pid::FILES, App::panel_files),
    (pid::TOOL_TABLE, App::panel_tool_table),
    (pid::TOOLSETTER, App::panel_toolsetter),
    (pid::PROBE, App::panel_probe),
    (pid::IMPORT, App::panel_import),
    (pid::WIZARDS, App::panel_wizards),
    (pid::PLAN, App::panel_plan),
    (pid::REPORT, App::panel_report),
    (pid::STOCK, App::panel_stock),
    (pid::FLATTEN, App::panel_flatten),
    (pid::CONSOLE, App::panel_console),
    (pid::ATTACHMENTS, App::panel_attachments),
];

#[test]
fn no_panel_cuts_a_word_at_the_sides_in_any_language() {
    let mut found = Vec::new();
    for lang in Lang::ALL {
        let mut a = app(lang);
        for width in [300.0, 480.0, 900.0] {
            for (name, panel) in WORD_PANELS {
                let ctx = egui::Context::default();
                let texts = settle(&ctx, Vec2::new(width, 4000.0), &mut |ui| panel(&mut a, ui));
                cuts(&texts, &format!("{lang:?} {width} {name}"), &mut found);
            }
        }
    }
    report(found);
}

#[test]
fn the_choice_of_a_real_controller_shows_its_warning_whole_in_every_language() {
    let mut found = Vec::new();
    for lang in Lang::ALL {
        for dialect in Dialect::ALL {
            let mut a = app(lang);
            let ctx = egui::Context::default();
            let size = Vec2::new(300.0, 4000.0);
            let before = settle(&ctx, size, &mut |ui| a.panel_position(ui)).len();
            assert!(a.pick_real(dialect));
            let texts = settle(&ctx, size, &mut |ui| a.panel_position(ui));
            // the warning, the note, the box to accept it, the name of the port or address and the button to connect
            assert!(texts.len() >= before + 5, "{lang:?} {dialect:?}");
            cuts(&texts, &format!("{lang:?} {dialect:?}"), &mut found);
            assert!(a.sim_only && a.window_link.is_none());
        }
    }
    report(found);
}

fn click(ctx: &egui::Context, size: Vec2, at: Pos2, draw: &mut dyn FnMut(&mut egui::Ui)) {
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::default(),
    };
    frame(ctx, size, vec![egui::Event::PointerMoved(at)], draw);
    frame(ctx, size, vec![button(true)], draw);
    frame(ctx, size, vec![button(false)], draw);
}

#[test]
fn connecting_needs_the_box_of_the_warning_to_be_ticked_with_the_pointer() {
    let mut a = app(Lang::En);
    assert!(a.pick_real(Dialect::Klipper));
    // nothing listens at this address of the computer itself
    a.real_address = "127.0.0.1:1".to_string();
    let ctx = egui::Context::default();
    let size = Vec2::new(480.0, 4000.0);
    let place = |texts: &[Drawn], words: &str| {
        texts
            .iter()
            .find(|t| t.text == words)
            .unwrap_or_else(|| panic!("'{words}' was not drawn"))
            .place
            .center()
    };
    let texts = settle(&ctx, size, &mut |ui| a.panel_position(ui));
    let (accept, connect) = (
        place(&texts, "I know it is not tested"),
        place(&texts, "Connect"),
    );
    // without the box ticked the button does nothing
    click(&ctx, size, connect, &mut |ui| a.panel_position(ui));
    assert!(a.window_link.is_none() && a.sim_only);
    click(&ctx, size, accept, &mut |ui| a.panel_position(ui));
    assert!(a.real_accepted);
    click(&ctx, size, connect, &mut |ui| a.panel_position(ui));
    assert_eq!(a.window_link, Some(Dialect::Klipper), "{:?}", a.session.log);
    assert!(!a.session.running && a.session.next == 0);
}

#[test]
fn every_window_and_every_section_of_the_settings_cuts_nothing_at_the_sides() {
    let mut found = Vec::new();
    for lang in Lang::ALL {
        for size in SIZES {
            let mut a = app(lang);
            for name in crate::cli::WINDOWS {
                a.win = None;
                a.open_window(name);
                let ctx = egui::Context::default();
                let texts = settle(&ctx, size, &mut |ui| a.windows(ui.ctx()));
                assert!(!texts.is_empty(), "{lang:?} {name}");
                cuts(&texts, &format!("{lang:?} {} {name}", size.x), &mut found);
            }
            for section in 0..=prefs::LAST_SECTION {
                a.win = None;
                a.open_window("settings");
                if let Some(Win::Settings(d)) = a.win.as_mut() {
                    d.section = section;
                }
                let ctx = egui::Context::default();
                let texts = settle(&ctx, size, &mut |ui| a.windows(ui.ctx()));
                cuts(
                    &texts,
                    &format!("{lang:?} {} section {section}", size.x),
                    &mut found,
                );
            }
        }
    }
    report(found);
}

#[test]
fn the_buttons_that_close_the_windows_stay_inside_the_smallest_window() {
    let mut found = Vec::new();
    let size = SIZES[0];
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    for lang in Lang::ALL {
        let mut a = app(lang);
        let mut asked: Vec<(String, Option<usize>, Text)> = vec![
            ("open".to_string(), None, Text::McCancel),
            ("save".to_string(), None, Text::McCancel),
            ("edit".to_string(), None, Text::Close),
        ];
        asked.extend(
            (0..=prefs::LAST_SECTION).map(|s| ("settings".to_string(), Some(s), Text::McCancel)),
        );
        for (name, section, word) in asked {
            a.win = None;
            a.open_window(&name);
            if let (Some(section), Some(Win::Settings(d))) = (section, a.win.as_mut()) {
                d.section = section;
            }
            let words = a.t(word).to_string();
            let ctx = egui::Context::default();
            let texts = settle(&ctx, size, &mut |ui| a.windows(ui.ctx()));
            let inside = texts.iter().any(|t| {
                t.text == words
                    && screen.contains_rect(t.place)
                    && t.room.expand(1.0).contains_rect(t.place)
            });
            if !inside {
                found.push(format!(
                    "{lang:?} {name} {section:?}: '{words}' is out of the window"
                ));
            }
        }
    }
    report(found);
}

#[test]
fn the_whole_frame_draws_every_workspace_with_every_panel_in_front() {
    let mut found = Vec::new();
    for lang in [Lang::En, Lang::De, Lang::Ja] {
        for size in SIZES {
            let mut shell = Shell::new(app(lang));
            let ctx = egui::Context::default();
            for workspace in panels::WORKSPACES {
                shell
                    .app()
                    .borrow_mut()
                    .pending_dock
                    .push(DockAction::SwitchWorkspace(workspace.to_string()));
                for panel in pid::ALL {
                    shell
                        .app()
                        .borrow_mut()
                        .pending_dock
                        .push(DockAction::ShowPanel(panel.to_string()));
                    let texts = settle(&ctx, size, &mut |ui| shell.draw(ui));
                    clashes(
                        &texts,
                        &format!("{lang:?} {} {workspace} {panel}", size.x),
                        &mut found,
                    );
                }
            }
        }
    }
    report(found);
}
