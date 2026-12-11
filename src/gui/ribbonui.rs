// =============================================================================
// EH3D-PHOENIX-CNC - src/gui/ribbonui.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The drawing of the ribbon (`ribbon` says what is in it) and of the buttons of the panels. Every button has a drawing and its words, answers the pointer (it lights up and lifts its
//! drawing when the pointer is over it, and sinks while it is pressed) and a group goes to a further row as a whole when the window is narrow, so that no button is cut and no word is
//! broken in two.

use std::sync::Arc;

use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Layout, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2,
};
use eh3d_dock::icons::Mark;
use eh3d_dock::tokens::SMALL;
use eh3d_view::texts::Lang;

use super::glyphs::Glyph;
use super::ribbon::{Act, Group, Item, Size, Tint};

/// The height of a tall button, and of two short ones in a column.
pub const BUTTON_H: f32 = 62.0;
const SHORT_H: f32 = 30.0;
const GAP: f32 = 2.0;
/// The room of the line after a group.
const LINE_ROOM: f32 = 9.0;
/// The narrowest tall button.
const BIG_MIN: f32 = 50.0;
/// The width the words of a tall button take before they go to a second line.
const BIG_WORDS: f32 = 64.0;
/// The widest name of a text without spaces that is kept on one line.
const ONE_LINE: f32 = 92.0;
/// The room of the name of a group under its buttons.
const CAPTION_H: f32 = SMALL + 5.0;

/// Paints a drawing in a square.
pub fn paint_glyph(painter: &egui::Painter, rect: Rect, glyph: Glyph, ink: Color32) {
    let side = rect.width().min(rect.height());
    let origin = rect.center() - Vec2::splat(side / 2.0);
    let at = |p: &[f32; 2]| Pos2::new(origin.x + p[0] * side, origin.y + p[1] * side);
    let stroke = Stroke::new((side / 12.0).max(1.2), ink);
    for mark in glyph.marks() {
        match mark {
            Mark::Line(points) => {
                painter.add(Shape::line(points.iter().map(at).collect(), stroke));
            }
            Mark::Fill(points) => {
                painter.add(Shape::convex_polygon(
                    points.iter().map(at).collect(),
                    ink,
                    Stroke::NONE,
                ));
            }
            Mark::Ring(c, r) => {
                painter.circle_stroke(at(c), r * side, stroke);
            }
            Mark::Dot(c, r) => {
                painter.circle_filled(at(c), r * side, ink);
            }
        }
    }
}

/// The colour of a drawing in the colours in use.
pub fn tint_colour(tint: Tint, v: &egui::Visuals) -> Color32 {
    use eh3d_dock::controls::Tint as Shared;
    let shared = match tint {
        Tint::Plain => Shared::Plain,
        Tint::Accent => Shared::Accent,
        Tint::Amber => Shared::Amber,
        Tint::Green => Shared::Green,
        Tint::Blue => Shared::Blue,
        Tint::Violet => Shared::Violet,
        Tint::Red => Shared::Red,
    };
    shared.colour(v)
}

/// The words of a tall button, centred, on at most two lines; a word of a language with spaces is never broken.
fn two_lines(ui: &Ui, words: &str) -> Arc<egui::Galley> {
    let font = FontId::proportional(SMALL);
    let wide = |text: &str| {
        ui.painter()
            .layout_no_wrap(text.to_string(), font.clone(), Color32::PLACEHOLDER)
            .size()
            .x
    };
    let single = wide(words);
    let longest = words.split_whitespace().map(wide).fold(0.0_f32, f32::max);
    // Chinese and Japanese may be broken anywhere, so a short name of theirs is kept on one line
    let anywhere = words.chars().any(|c| c >= '\u{2E80}');
    let mut width = if single <= BIG_WORDS || (anywhere && single <= ONE_LINE) {
        single
    } else if anywhere {
        BIG_WORDS.max(single / 2.0 + SMALL)
    } else {
        longest.max(BIG_WORDS).max(single / 2.0)
    };
    loop {
        let mut job = egui::text::LayoutJob::simple(
            words.to_string(),
            font.clone(),
            Color32::PLACEHOLDER,
            width + 1.0,
        );
        job.halign = Align::Center;
        let galley = ui.painter().layout_job(job);
        if galley.rows.len() <= 2 || width >= single {
            return galley;
        }
        width += 6.0;
    }
}

fn big_width(galley: &egui::Galley, list: bool) -> f32 {
    let extra = if list { 8.0 } else { 0.0 };
    (galley.size().x + 10.0 + extra).max(BIG_MIN)
}

fn short_width(ui: &Ui, words: &str, list: bool) -> f32 {
    let text = ui
        .painter()
        .layout_no_wrap(
            words.to_string(),
            FontId::proportional(SMALL),
            Color32::PLACEHOLDER,
        )
        .size()
        .x;
    text + 34.0 + if list { 8.0 } else { 0.0 }
}

/// How a button looks apart from its words.
#[derive(Clone, Copy)]
struct Face {
    glyph: Glyph,
    tint: Tint,
    primary: bool,
    on: bool,
    list: bool,
}

impl Face {
    fn of(item: &Item) -> Face {
        Face {
            glyph: item.glyph,
            tint: item.tint,
            primary: item.primary,
            on: item.on,
            list: !item.menu.is_empty(),
        }
    }
}

/// The ground of a button as the pointer finds it; gives the colour of the drawing, the colour of the words, how far they are moved and how much the drawing grows.
fn ground(ui: &Ui, rect: Rect, response: &Response, face: Face) -> (Color32, Color32, Vec2, f32) {
    let enabled = ui.is_enabled();
    let hovered = enabled && response.hovered();
    let down = enabled && response.is_pointer_button_down_on();
    let t = ui
        .ctx()
        .animate_bool_with_time(response.id.with("hover"), hovered, 0.12);
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let v = ui.visuals();
    let accent = v.hyperlink_color;
    let fill = if down {
        accent.gamma_multiply(0.45)
    } else if face.primary {
        accent.gamma_multiply(0.28 + 0.14 * t)
    } else if face.on {
        accent.gamma_multiply(0.20)
    } else {
        accent.gamma_multiply(0.16 * t)
    };
    let outline = if down {
        Stroke::new(2.0, accent)
    } else if face.on || face.primary || response.has_focus() {
        Stroke::new(1.0 + 0.5 * t, accent)
    } else {
        Stroke::new(1.0, accent.gamma_multiply(t))
    };
    let shown = if down { rect.shrink(1.0) } else { rect };
    ui.painter().rect(
        shown,
        CornerRadius::same(6),
        fill,
        outline,
        StrokeKind::Inside,
    );
    let (ink, text) = if enabled {
        (tint_colour(face.tint, v), v.strong_text_color())
    } else {
        let faint = v.strong_text_color().gamma_multiply(0.4);
        (faint, faint)
    };
    let shift = if down {
        Vec2::new(0.0, 1.5)
    } else {
        Vec2::new(0.0, -t)
    };
    (ink, text, shift, if down { -1.0 } else { 2.0 * t })
}

/// The little triangle of a button that opens a list.
fn list_mark(ui: &Ui, at: Pos2, ink: Color32) {
    ui.painter().add(Shape::convex_polygon(
        vec![
            at + Vec2::new(-3.5, -2.0),
            at + Vec2::new(3.5, -2.0),
            at + Vec2::new(0.0, 2.5),
        ],
        ink,
        Stroke::NONE,
    ));
}

fn tall(ui: &mut Ui, face: Face, words: &str, width: f32) -> Response {
    let galley = two_lines(ui, words);
    let size = Vec2::new(width.max(big_width(&galley, face.list)), BUTTON_H);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let (ink, text, shift, grow) = ground(ui, rect, &response, face);
    let side = 24.0 + grow;
    let icon = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.top() + 17.0) + shift,
        Vec2::splat(side),
    );
    paint_glyph(ui.painter(), icon, face.glyph, ink);
    // two lines start under the drawing; one line sits in the middle of their room
    let lines = galley.rows.len().max(1) as f32;
    let top = rect.top() + 31.0 + (2.0 - lines).max(0.0) * 6.0;
    ui.painter()
        .galley(Pos2::new(rect.center().x, top) + shift, galley, text);
    if face.list {
        list_mark(ui, Pos2::new(rect.right() - 8.0, rect.top() + 10.0), text);
    }
    response
}

fn short(ui: &mut Ui, face: Face, words: &str, width: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, SHORT_H), Sense::click());
    let (ink, text, shift, grow) = ground(ui, rect, &response, face);
    let icon = Rect::from_center_size(
        Pos2::new(rect.left() + 15.0, rect.center().y) + shift,
        Vec2::splat(16.0 + grow),
    );
    paint_glyph(ui.painter(), icon, face.glyph, ink);
    let galley = ui.painter().layout_no_wrap(
        words.to_string(),
        FontId::proportional(SMALL),
        Color32::PLACEHOLDER,
    );
    let at = Pos2::new(rect.left() + 28.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(at + shift, galley, text);
    if face.list {
        list_mark(ui, Pos2::new(rect.right() - 7.0, rect.center().y), text);
    }
    response
}

fn named(ui: &Ui, response: &Response, words: &str) {
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, words));
}

/// A button of a panel: a drawing with its words beside it, framed so that it reads as a button away from the ribbon. Says whether it was pressed.
pub fn panel_button(ui: &mut Ui, glyph: Glyph, tint: Tint, words: &str) -> bool {
    framed_button(ui, glyph, tint, words).clicked()
}

/// A button of a panel whose longer words are shown under the pointer.
pub fn panel_button_hint(ui: &mut Ui, glyph: Glyph, tint: Tint, words: &str, hint: &str) -> bool {
    framed_button(ui, glyph, tint, words)
        .on_hover_text(hint)
        .clicked()
}

fn framed_button(ui: &mut Ui, glyph: Glyph, tint: Tint, words: &str) -> Response {
    let width = short_width(ui, words, false) + 6.0;
    let face = Face {
        glyph,
        tint,
        primary: false,
        on: true,
        list: false,
    };
    let response = short(ui, face, words, width);
    named(ui, &response, words);
    response
}

/// One button of the ribbon; gives what was asked for. `held` keeps its list unfolded, for a picture of the window.
fn button(ui: &mut Ui, item: &Item, lang: Lang, width: f32, held: bool) -> Option<Act> {
    let words = item.label.get(lang);
    let response = match item.size {
        Size::Big => tall(ui, Face::of(item), words, 0.0),
        Size::Small => short(ui, Face::of(item), words, width),
    };
    named(ui, &response, words);
    let response = match item.hint {
        Some(hint) if hint.get(lang) != words => response.on_hover_text(hint.get(lang)),
        _ => response,
    };
    if item.menu.is_empty() {
        return item.act.filter(|_| response.clicked());
    }
    let mut chosen = None;
    let popup = egui::Popup::menu(&response);
    let popup = if held { popup.open(true) } else { popup };
    popup.show(|ui| {
        ui.set_min_width(220.0);
        for (label, act) in &item.menu {
            if ui.button(label.get(lang)).clicked() {
                chosen = Some(*act);
                ui.close();
            }
        }
    });
    chosen
}

/// The columns of a group: a tall button alone, short ones two by two.
fn columns(items: &[Item]) -> Vec<&[Item]> {
    let mut out = Vec::new();
    let mut from = 0;
    while from < items.len() {
        let pair = items[from].size == Size::Small
            && items.get(from + 1).is_some_and(|i| i.size == Size::Small);
        let len = if pair { 2 } else { 1 };
        out.push(&items[from..from + len]);
        from += len;
    }
    out
}

fn column_width(ui: &Ui, column: &[Item], lang: Lang) -> f32 {
    column
        .iter()
        .map(|i| match i.size {
            Size::Big => big_width(&two_lines(ui, i.label.get(lang)), !i.menu.is_empty()),
            Size::Small => short_width(ui, i.label.get(lang), !i.menu.is_empty()),
        })
        .fold(0.0, f32::max)
}

/// The width the name of a group takes.
fn caption_width(ui: &Ui, caption: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(
            caption.to_string(),
            FontId::proportional(SMALL),
            Color32::PLACEHOLDER,
        )
        .size()
        .x
}

/// The room of a group of this width: its buttons, its name under them and the line after it, all in one piece so that the line never goes to a row by itself. `add` draws the buttons.
fn framed(
    ui: &mut Ui,
    caption: egui::RichText,
    name: f32,
    content: f32,
    add: impl FnOnce(&mut Ui),
) {
    let inner = Vec2::new(content.max(name + 4.0), BUTTON_H + CAPTION_H);
    let size = inner + Vec2::new(LINE_ROOM, 0.0);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Min), |ui| {
        ui.set_min_size(size);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ui.allocate_ui_with_layout(inner, Layout::top_down(Align::Min), |ui| {
            ui.set_min_size(inner);
            ui.spacing_mut().item_spacing = Vec2::new(GAP, 1.0);
            ui.allocate_ui_with_layout(
                Vec2::new(inner.x, BUTTON_H),
                Layout::left_to_right(Align::Min),
                |ui| {
                    ui.set_min_height(BUTTON_H);
                    ui.add_space(((inner.x - content) / 2.0).max(0.0));
                    add(ui);
                },
            );
            ui.vertical_centered(|ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                ui.label(caption);
            });
        });
        let (line, _) = ui.allocate_exact_size(Vec2::new(LINE_ROOM, inner.y), Sense::hover());
        ui.painter().vline(
            line.center().x,
            line.shrink(5.0).y_range(),
            ui.visuals().widgets.noninteractive.bg_stroke,
        );
    });
}

fn group(ui: &mut Ui, group: &Group, lang: Lang, held: Option<Glyph>) -> Option<Act> {
    let columns = columns(&group.items);
    let widths: Vec<f32> = columns.iter().map(|c| column_width(ui, c, lang)).collect();
    let content = widths.iter().sum::<f32>() + GAP * widths.len().saturating_sub(1) as f32;
    let caption = group.caption.get(lang);
    let name = caption_width(ui, caption);
    let mut chosen = None;
    framed(
        ui,
        egui::RichText::new(caption).small().weak(),
        name,
        content,
        |ui| {
            for (column, width) in columns.iter().zip(&widths) {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(GAP, GAP);
                    for item in *column {
                        let held = held == Some(item.glyph);
                        chosen = button(ui, item, lang, *width, held).or(chosen);
                    }
                });
            }
        },
    );
    chosen
}

/// What the ribbon of a frame gave: the room it kept for the emergency stop and what was asked for.
pub struct Shown {
    pub stop_slot: Rect,
    pub chosen: Option<Act>,
}

/// The ribbon under the menu bar. The first thing in it is the room of the emergency stop (`stop_width` wide, with the state of the machine under it in `state_colour`), so that no
/// width of the window pushes it out; the window draws the button over it, above everything.
pub fn show(
    ui: &mut Ui,
    groups: &[Group],
    lang: Lang,
    stop_width: f32,
    state: &str,
    state_colour: Color32,
    held: Option<Glyph>,
) -> Shown {
    let mut stop_slot = Rect::NOTHING;
    let mut chosen = None;
    let frame = egui::Frame::NONE
        .fill(ui.visuals().widgets.noninteractive.bg_fill)
        .inner_margin(egui::Margin::symmetric(8, 4));
    egui::Panel::top("ribbon").frame(frame).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(0.0, 4.0);
            let name = caption_width(ui, state);
            let caption = egui::RichText::new(state)
                .small()
                .strong()
                .color(state_colour);
            framed(ui, caption, name, stop_width, |ui| {
                stop_slot = ui
                    .allocate_exact_size(Vec2::new(stop_width, BUTTON_H), Sense::hover())
                    .0;
            });
            for g in groups {
                chosen = group(ui, g, lang, held).or(chosen);
            }
        });
    });
    Shown { stop_slot, chosen }
}

#[cfg(test)]
mod tests {
    use super::super::ribbon::{groups, Facts, View};
    use super::*;

    /// Draws with no window and gives every text painted with its place and the part of the screen it could use.
    fn painted(width: f32, f: &Facts, lang: Lang) -> Vec<(String, Rect, Rect)> {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 700.0));
        let input = || egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let draw = |ui: &mut Ui| {
            show(ui, &groups(f), lang, 150.0, "State", Color32::WHITE, None);
        };
        for _ in 0..3 {
            ctx.run_ui(input(), draw).textures_delta.clear();
        }
        let mut out = ctx.run_ui(input(), draw);
        let texts = out
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                Shape::Text(t) => Some((
                    t.galley.text().to_string(),
                    c.shape.visual_bounding_rect(),
                    c.clip_rect.intersect(screen),
                )),
                _ => None,
            })
            .collect();
        out.textures_delta.clear();
        texts
    }

    /// Every button of every view is drawn with its words, whole, from the smallest width of the window up, in every language.
    #[test]
    fn every_button_has_its_words_whole_at_every_width_in_every_language() {
        for view in View::ALL {
            let facts = Facts {
                view,
                has_program: true,
                has_suite: true,
                idle: true,
                can_start: true,
                can_send: true,
                started: true,
                can_undo: true,
                has_line: true,
                has_bookmarks: true,
                alarm: true,
                guard_stopped: true,
                has_map: true,
                view_moved: true,
                ..Facts::default()
            };
            for lang in Lang::ALL {
                for width in [1000.0, 1333.0, 1500.0, 1920.0] {
                    let texts = painted(width, &facts, lang);
                    for g in groups(&facts) {
                        for item in &g.items {
                            let words = item.label.get(lang);
                            let found: Vec<_> = texts.iter().filter(|t| t.0 == words).collect();
                            assert!(
                                !found.is_empty(),
                                "{view:?} {lang:?} {width}: {words} is not drawn"
                            );
                            for (_, place, room) in found {
                                assert!(
                                    room.expand(1.0).contains_rect(*place),
                                    "{view:?} {lang:?} {width}: {words} is cut: {place:?} in {room:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    /// A long word with an accent is not cut in two, and no name takes a third line.
    #[test]
    fn a_word_is_never_broken_in_two() {
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput::default(), |ui| {
            for word in [
                "Werkzeugtabelle",
                "Desbloquear",
                "Impostazioni",
                "R\u{fc}ckg\u{e4}ngig",
            ] {
                assert_eq!(two_lines(ui, word).rows.len(), 1, "{word}");
            }
            for view in View::ALL {
                let f = Facts {
                    view,
                    has_program: true,
                    idle: true,
                    ..Facts::default()
                };
                for g in groups(&f) {
                    for item in g.items.iter().filter(|i| i.size == Size::Big) {
                        for lang in Lang::ALL {
                            let words = item.label.get(lang);
                            let galley = two_lines(ui, words);
                            assert!(galley.rows.len() <= 2, "{words}");
                            // every line ends where a word ends
                            if !words.chars().any(|c| c >= '\u{2E80}') {
                                let mut rows = String::new();
                                for row in &galley.rows {
                                    let text: String = row.glyphs.iter().map(|g| g.chr).collect();
                                    rows.push_str(text.trim());
                                    rows.push(' ');
                                }
                                let split: Vec<&str> = rows.split_whitespace().collect();
                                let whole: Vec<&str> = words.split_whitespace().collect();
                                assert!(
                                    split.len() >= whole.len()
                                        && whole
                                            .iter()
                                            .all(|w| rows.contains(w) || w.contains('-')),
                                    "{words}: {rows}"
                                );
                            }
                        }
                    }
                }
            }
        })
        .textures_delta
        .clear();
    }

    #[test]
    fn short_buttons_go_two_by_two_and_tall_ones_alone() {
        let facts = Facts::default();
        for g in groups(&facts) {
            let cols = columns(&g.items);
            assert_eq!(cols.iter().map(|c| c.len()).sum::<usize>(), g.items.len());
            for c in cols {
                assert!(c.len() == 1 || c.iter().all(|i| i.size == Size::Small));
                assert!(c.len() <= 2);
            }
        }
    }
}
