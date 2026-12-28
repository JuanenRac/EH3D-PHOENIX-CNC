// =============================================================================
// EH3D-PHOENIX-CNC - src/gui/userkeys.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The keys changed by the person in the settings file: `key.<name> = <shortcut>`, or `none` for no key. A line that would take the key of another action or of the frame of panels,
//! that could be typed into a box of text, that a box of text uses to copy or undo, or that would move the key of the stop is refused, the usual key stays and the log says why.

use super::keys::{Binding, Shortcut, BINDINGS};
use eframe::egui;
use eh3d_dock::shortcuts::{DockKeys, Shortcut as Keys};
use std::borrow::Cow;

/// What every line of a key starts with.
pub(super) const PREFIX: &str = "key.";
/// With Ctrl alone, these letters belong to the boxes of text.
const OF_TEXT: [&str; 6] = ["A", "C", "V", "X", "Y", "Z"];

/// Why a line was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Why {
    Unknown,
    Unreadable,
    Alone,
    Reserved,
    Fixed,
    Taken,
}

/// The name of an action in the settings file.
pub(super) fn name_of(s: Shortcut) -> &'static str {
    match s {
        Shortcut::Open => "open",
        Shortcut::Save => "save",
        Shortcut::Edit => "edit",
        Shortcut::Settings => "settings",
        Shortcut::Start => "start",
        Shortcut::Pause => "pause",
        Shortcut::Stop => "stop",
        Shortcut::Quit => "quit",
        Shortcut::Help => "help",
        Shortcut::ResetView => "reset_view",
        Shortcut::ToggleView => "toggle_view",
        Shortcut::ViewTop => "view_top",
        Shortcut::ViewFront => "view_front",
        Shortcut::ViewSide => "view_side",
        Shortcut::ViewIso => "view_iso",
        Shortcut::BookmarkToggle => "bookmark_toggle",
        Shortcut::BookmarkNext => "bookmark_next",
        Shortcut::BookmarkPrev => "bookmark_prev",
    }
}

/// What the log says of a refused line, in the language with that two-letter code.
pub(super) fn message(line: &str, why: Why, code: &str) -> String {
    let at = match code {
        "es" => 1,
        "it" => 2,
        "de" => 3,
        "fr" => 4,
        "pt" => 5,
        "zh" => 6,
        "ja" => 7,
        _ => 0,
    };
    let head = [
        "Key not changed",
        "Tecla no cambiada",
        "Tasto non cambiato",
        "Taste nicht geändert",
        "Touche non modifiée",
        "Tecla não alterada",
        "按键未更改",
        "キーは変更されていません",
    ][at];
    let why = match why {
        Why::Unknown => [
            "no action has that name",
            "ninguna acción tiene ese nombre",
            "nessuna azione ha quel nome",
            "keine Aktion hat diesen Namen",
            "aucune action ne porte ce nom",
            "nenhuma ação tem esse nome",
            "没有该名称的操作",
            "その名前の操作はありません",
        ],
        Why::Unreadable => [
            "this is not a shortcut",
            "esto no es un atajo",
            "non è una scorciatoia",
            "das ist kein Tastenkürzel",
            "ce n’est pas un raccourci",
            "isto não é um atalho",
            "这不是快捷键",
            "ショートカットではありません",
        ],
        Why::Alone => [
            "it needs Ctrl or Alt, or a function key",
            "necesita Ctrl o Alt, o una tecla de función",
            "serve Ctrl o Alt, o un tasto funzione",
            "es braucht Strg oder Alt oder eine Funktionstaste",
            "il faut Ctrl ou Alt, ou une touche de fonction",
            "precisa de Ctrl ou Alt, ou de uma tecla de função",
            "需要 Ctrl 或 Alt，或使用功能键",
            "Ctrl か Alt、またはファンクションキーが必要です",
        ],
        Why::Reserved => [
            "the program uses that key itself",
            "el programa usa esa tecla",
            "il programma usa già quel tasto",
            "das Programm verwendet diese Taste selbst",
            "le programme utilise déjà cette touche",
            "o programa já usa essa tecla",
            "程序自身使用该键",
            "そのキーはプログラムが使用しています",
        ],
        Why::Fixed => [
            "the key of the stop cannot be changed",
            "la tecla de la parada no se puede cambiar",
            "il tasto dell’arresto non si può cambiare",
            "die Taste für den Stopp lässt sich nicht ändern",
            "la touche de l’arrêt ne peut pas être modifiée",
            "a tecla da paragem não pode ser alterada",
            "停止键不能更改",
            "停止のキーは変更できません",
        ],
        Why::Taken => [
            "another action already has that shortcut",
            "otra acción ya tiene ese atajo",
            "un’altra azione ha già quella scorciatoia",
            "eine andere Aktion hat dieses Kürzel bereits",
            "une autre action a déjà ce raccourci",
            "outra ação já tem esse atalho",
            "另一个操作已使用该快捷键",
            "別の操作がそのショートカットを使っています",
        ],
    }[at];
    format!("{head} ({line}): {why}")
}

type Key = (egui::Modifiers, egui::Key);

fn egui_key(s: &Keys) -> Option<Key> {
    let modifiers = egui::Modifiers {
        alt: s.alt,
        shift: s.shift,
        command: s.ctrl,
        ..egui::Modifiers::NONE
    };
    egui::Key::from_name(&s.key).map(|k| (modifiers, k))
}

fn read_value(value: &str) -> Result<Option<(Key, String)>, Why> {
    if value.eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    let s = Keys::parse(value).map_err(|_| Why::Unreadable)?;
    if s.key == "Escape" || (s.ctrl && !s.alt && !s.shift && OF_TEXT.contains(&s.key.as_str())) {
        return Err(Why::Reserved);
    }
    let function = s.key.len() > 1 && s.key.starts_with('F');
    if !s.has_modifier() && !function {
        return Err(Why::Alone);
    }
    let key = egui_key(&s).ok_or(Why::Unreadable)?;
    Ok(Some((key, s.to_string())))
}

struct Wanted {
    at: usize,
    key: Option<(Key, String)>,
    line: String,
}

/// The table of the keys with the lines of the settings put on it, and the lines that were refused. `lines` are the `key.` pairs of the settings file and `dock` its `dock.`
/// pairs. A key with more modifiers comes first, so that Ctrl+Shift+K is never taken for Ctrl+K.
pub(super) fn bound(
    lines: &[(String, String)],
    dock: &[(String, String)],
) -> (Vec<Binding>, Vec<(String, Why)>) {
    let mut table: Vec<Binding> = BINDINGS.to_vec();
    let mut refused = Vec::new();
    let mut wanted: Vec<Wanted> = Vec::new();
    for (name, value) in lines {
        let line: String = format!("{name} = {value}").chars().take(80).collect();
        let action = name.strip_prefix(PREFIX).unwrap_or(name);
        let Some(at) = table.iter().position(|b| name_of(b.shortcut) == action) else {
            refused.push((line, Why::Unknown));
            continue;
        };
        if table[at].shortcut == Shortcut::Stop {
            refused.push((line, Why::Fixed));
            continue;
        }
        match read_value(value.trim()) {
            Ok(key) => {
                wanted.retain(|w| w.at != at);
                wanted.push(Wanted { at, key, line });
            }
            Err(why) => refused.push((line, why)),
        }
    }
    let frame: Vec<Key> = DockKeys::from_pairs(dock)
        .0
        .named()
        .iter()
        .filter_map(|(_, s)| egui_key(s))
        .collect();
    // a refused line gives its action the usual key again, which may clash with another line: so this goes on until nothing clashes
    loop {
        let now = |i: usize| match wanted.iter().find(|w| w.at == i) {
            Some(w) => w.key.as_ref().map(|(k, _)| *k),
            None => Some((table[i].modifiers, table[i].key)),
        };
        let clash = wanted.iter().rposition(|w| {
            w.key.as_ref().is_some_and(|(k, _)| {
                frame.contains(k) || (0..table.len()).any(|i| i != w.at && now(i) == Some(*k))
            })
        });
        let Some(position) = clash else {
            break;
        };
        refused.push((wanted.remove(position).line, Why::Taken));
    }
    let mut off = Vec::new();
    for w in wanted {
        match w.key {
            Some(((modifiers, key), label)) => {
                table[w.at].modifiers = modifiers;
                table[w.at].key = key;
                table[w.at].label = Cow::Owned(label);
            }
            None => off.push(table[w.at].shortcut),
        }
    }
    table.retain(|b| !off.contains(&b.shortcut));
    table.sort_by_key(|b| {
        std::cmp::Reverse(
            u8::from(b.modifiers.alt) + u8::from(b.modifiers.shift) + u8::from(b.modifiers.command),
        )
    });
    (table, refused)
}

#[cfg(test)]
mod tests {
    use super::super::App;
    use super::*;

    fn pairs(lines: &[(&str, &str)]) -> Vec<(String, String)> {
        lines
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn label(table: &[Binding], s: Shortcut) -> Option<&str> {
        table
            .iter()
            .find(|b| b.shortcut == s)
            .map(|b| b.label.as_ref())
    }

    #[test]
    fn the_keys_can_be_changed_but_never_the_one_of_the_stop() {
        let (table, refused) = bound(
            &pairs(&[
                ("key.start", "F9"),
                ("key.open", "Ctrl+Shift+S"),
                ("key.help", "none"),
            ]),
            &[],
        );
        assert!(refused.is_empty(), "{refused:?}");
        assert_eq!(label(&table, Shortcut::Start), Some("F9"));
        assert_eq!(label(&table, Shortcut::Help), None);
        // the key with more modifiers comes before the one it contains
        let at = |s| table.iter().position(|b| b.shortcut == s);
        assert!(at(Shortcut::Open) < at(Shortcut::Save));
        let (table, refused) = bound(
            &pairs(&[
                ("key.stop", "F9"),
                ("key.start", "Ctrl+S"),
                ("key.pause", "P"),
                ("key.edit", "Ctrl+C"),
                ("key.quit", "Banana"),
                ("key.nothing", "Ctrl+K"),
                ("key.settings", "Ctrl+M"),
            ]),
            &[],
        );
        assert_eq!(refused.len(), 7, "{refused:?}");
        for why in [
            Why::Fixed,
            Why::Taken,
            Why::Alone,
            Why::Reserved,
            Why::Unreadable,
            Why::Unknown,
        ] {
            assert!(refused.iter().any(|r| r.1 == why), "{why:?}");
        }
        assert_eq!(label(&table, Shortcut::Stop), Some("Esc"));
        assert_eq!(label(&table, Shortcut::Start), Some("F5"));
        assert_eq!(table.len(), BINDINGS.len());
    }

    #[test]
    fn a_changed_key_does_what_the_usual_one_did() {
        let mut a = App::isolated();
        a.settings.key_lines = pairs(&[("key.help", "F9")]);
        let ctx = egui::Context::default();
        for (key, opens) in [(egui::Key::F1, false), (egui::Key::F9, true)] {
            let mut input = egui::RawInput::default();
            input.events.push(egui::Event::Key {
                key,
                physical_key: Some(key),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
            ctx.run_pass(input, |ctx| a.keys(ctx))
                .textures_delta
                .clear();
            assert_eq!(a.win.is_some(), opens, "{key:?}");
        }
    }

    #[test]
    fn a_refused_line_is_told_in_the_eight_languages() {
        let mut said: Vec<String> = ["en", "es", "it", "de", "fr", "pt", "zh", "ja"]
            .iter()
            .map(|c| message("key.stop = F9", Why::Fixed, c))
            .collect();
        assert!(said.iter().all(|s| s.contains("key.stop = F9")));
        said.sort();
        said.dedup();
        assert_eq!(said.len(), 8);
    }
}
