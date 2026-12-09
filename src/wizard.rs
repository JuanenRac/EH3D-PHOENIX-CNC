// =============================================================================
// EH3D-PHOENIX-CNC - src/wizard.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The logic of the panel of the wizards (no window in it): which wizard is chosen, the program it makes from the numbers of the motion file, the
//! text of that program that the panel shows, and when the program may be taken as the program of the window. The three wizards are the drill
//! array (`drill_array`), the rectangular pocket (`pocket_rect`) and the round pocket (`pocket_round`); the switch and every number of each is a key
//! of the motion file, so the panel changes nothing there and the command line (`--drill-array`, `--pocket-rect`, `--pocket-round`) makes the
//! same program. The panel never sends anything to the machine: taking the program is loading it, as opening a file is, and running it is the
//! ordinary run with its own confirmations.

use crate::motioncfg::{ArrayCfg, MotionCfg, RectCfg, RoundCfg};
use crate::{drillarray, pockets};

/// The wizards of the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Drill,
    Rect,
    Round,
}

/// All of them, in the order of the tabs.
pub const ALL: [Kind; 3] = [Kind::Drill, Kind::Rect, Kind::Round];

/// How many lines of the program the panel writes out; the rest is counted and not shown (the program that is loaded is whole).
pub const SHOWN_LINES: usize = 400;

/// What a wizard made, or why it made nothing.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Preview {
    /// The whole program (empty when nothing was made).
    pub lines: Vec<String>,
    /// Why nothing was made, in the language it was asked for.
    pub error: Option<String>,
}

impl Preview {
    /// The first lines, as the text the panel shows, with a last line that says how many more there are.
    pub fn shown(&self, more: impl Fn(usize) -> String) -> String {
        let mut text = self
            .lines
            .iter()
            .take(SHOWN_LINES)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        if self.lines.len() > SHOWN_LINES {
            text.push('\n');
            text.push_str(&more(self.lines.len() - SHOWN_LINES));
        }
        text
    }

    /// The whole program as one text, to load it.
    pub fn program(&self) -> String {
        self.lines.join("\n")
    }
}

/// The program of a wizard from the numbers of the motion file, or the reason it made none.
pub fn make(kind: Kind, cfg: &MotionCfg, lang: &str) -> Preview {
    let made = match kind {
        Kind::Drill => drillarray::make(&cfg.array).map_err(|f| f.text(lang)),
        Kind::Rect => pockets::make_rect(&cfg.rect).map_err(|f| f.text(lang)),
        Kind::Round => pockets::make_round(&cfg.round).map_err(|f| f.text(lang)),
    };
    match made {
        Ok(lines) => Preview { lines, error: None },
        Err(e) => Preview {
            lines: Vec::new(),
            error: Some(e),
        },
    }
}

/// Whether the wizard is switched on in the motion file.
pub fn enabled(kind: Kind, cfg: &MotionCfg) -> bool {
    match kind {
        Kind::Drill => cfg.array.enabled,
        Kind::Rect => cfg.rect.enabled,
        Kind::Round => cfg.round.enabled,
    }
}

/// The numbers of the wizard on one line, as the motion file has them (so the operator sees what to change there).
pub fn summary(kind: Kind, cfg: &MotionCfg) -> String {
    match kind {
        Kind::Drill => {
            let a = &cfg.array;
            format!(
                "array_columns {}  array_rows {}  array_pitch_x {}  array_pitch_y {}  array_x {}  array_y {}  array_depth {}  array_safe_z {}  array_feed {}  array_rpm {}  array_max_holes {}",
                a.columns, a.rows, a.pitch_x_mm, a.pitch_y_mm, a.start_x_mm, a.start_y_mm, a.depth_mm, a.safe_z_mm, a.feed_mm_min, a.rpm, a.max_holes
            )
        }
        Kind::Rect => {
            let r = &cfg.rect;
            format!(
                "rect_x {}  rect_y {}  rect_width {}  rect_height {}  rect_depth {}  rect_step {}  rect_tool {}  rect_stepover {}  rect_safe_z {}  rect_feed {}  rect_plunge {}  rect_rpm {}  rect_max_ops {}",
                r.x_mm, r.y_mm, r.width_mm, r.height_mm, r.depth_mm, r.step_mm, r.tool_mm, r.stepover_mm, r.safe_z_mm, r.feed_mm_min, r.plunge_mm_min, r.rpm, r.max_ops
            )
        }
        Kind::Round => {
            let o = &cfg.round;
            format!(
                "round_x {}  round_y {}  round_diameter {}  round_depth {}  round_step {}  round_tool {}  round_stepover {}  round_safe_z {}  round_feed {}  round_plunge {}  round_rpm {}  round_max_ops {}",
                o.x_mm, o.y_mm, o.diameter_mm, o.depth_mm, o.step_mm, o.tool_mm, o.stepover_mm, o.safe_z_mm, o.feed_mm_min, o.plunge_mm_min, o.rpm, o.max_ops
            )
        }
    }
}

/// Whether the program may be taken as the program of the window: there is one, the operator confirmed after looking at it, and the machine is
/// free (nothing runs and nothing is being sent). Taking it moves nothing.
pub fn can_load(preview: &Preview, confirmed: bool, machine_idle: bool) -> bool {
    confirmed && machine_idle && preview.error.is_none() && !preview.lines.is_empty()
}

/// What decides that the program must be made again: the three groups of numbers and the language.
#[derive(Debug, Clone, PartialEq)]
struct Key {
    kind: Kind,
    array: ArrayCfg,
    rect: RectCfg,
    round: RoundCfg,
    lang: String,
}

/// The program of the chosen wizard, made again only when what it depends on changed (the panel is drawn many times a second and a grid can be
/// thousands of lines).
#[derive(Debug, Default)]
pub struct Cache {
    key: Option<Key>,
    preview: Preview,
    /// How many times the program was made (for the tests).
    pub makes: u32,
}

impl Cache {
    pub fn get(&mut self, kind: Kind, cfg: &MotionCfg, lang: &str) -> &Preview {
        let key = Key {
            kind,
            array: cfg.array,
            rect: cfg.rect,
            round: cfg.round,
            lang: lang.to_string(),
        };
        if self.key.as_ref() != Some(&key) {
            self.preview = make(kind, cfg, lang);
            self.key = Some(key);
            self.makes += 1;
        }
        &self.preview
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_on() -> MotionCfg {
        let mut c = MotionCfg::default();
        c.array.enabled = true;
        c.rect.enabled = true;
        c.round.enabled = true;
        c
    }

    #[test]
    fn nothing_is_made_by_default_and_each_wizard_says_why_in_the_language() {
        let c = MotionCfg::default();
        for k in ALL {
            assert!(!enabled(k, &c), "{k:?}");
            let p = make(k, &c, "es");
            assert!(p.lines.is_empty(), "{k:?}");
            let e = p.error.expect("a reason");
            assert!(e.contains("= on"), "{e}");
            assert_ne!(Some(e), make(k, &c, "en").error, "{k:?} es is not en");
        }
        // a reason is the same words as the command line says
        assert_eq!(
            make(Kind::Rect, &c, "en").error,
            Some(pockets::Fail::Off(pockets::Shape::Rect).text("en"))
        );
    }

    #[test]
    fn the_program_of_the_panel_is_the_program_of_the_command_line() {
        let c = all_on();
        assert_eq!(
            make(Kind::Drill, &c, "en").lines,
            drillarray::make(&c.array).unwrap()
        );
        assert_eq!(
            make(Kind::Rect, &c, "en").lines,
            pockets::make_rect(&c.rect).unwrap()
        );
        assert_eq!(
            make(Kind::Round, &c, "en").lines,
            pockets::make_round(&c.round).unwrap()
        );
        assert_eq!(
            make(Kind::Drill, &c, "en").program(),
            drillarray::make(&c.array).unwrap().join("\n")
        );
    }

    #[test]
    fn a_number_that_is_no_good_is_a_reason_and_no_lines() {
        let mut c = all_on();
        c.rect.tool_mm = 100.0;
        c.round.depth_mm = 0.0;
        c.array.columns = 0;
        for k in ALL {
            let p = make(k, &c, "de");
            assert!(p.lines.is_empty() && p.error.is_some(), "{k:?}");
            assert!(!can_load(&p, true, true), "{k:?}");
        }
    }

    #[test]
    fn the_program_is_taken_only_after_the_operator_confirmed_and_with_the_machine_free() {
        let c = all_on();
        let p = make(Kind::Drill, &c, "en");
        assert!(can_load(&p, true, true));
        assert!(!can_load(&p, false, true), "no confirmation");
        assert!(!can_load(&p, true, false), "the machine is busy");
        assert!(
            !can_load(&Preview::default(), true, true),
            "nothing to take"
        );
    }

    #[test]
    fn the_panel_shows_the_first_lines_and_counts_the_rest() {
        let mut c = all_on();
        c.array.columns = 40;
        c.array.rows = 40;
        let p = make(Kind::Drill, &c, "en");
        assert_eq!(p.lines.len(), 4 + 3 * 1600);
        let text = p.shown(|n| format!("... {n} more"));
        assert_eq!(text.lines().count(), SHOWN_LINES + 1);
        assert!(text.ends_with(&format!("... {} more", p.lines.len() - SHOWN_LINES)));
        assert!(text.starts_with("(drill array 40 x 40, 1600 holes)"));
        // a short program is shown whole, with no closing line
        let small = make(Kind::Rect, &all_on(), "en");
        assert!(small.lines.len() < SHOWN_LINES);
        assert_eq!(small.shown(|_| "x".into()), small.program());
        assert_eq!(Preview::default().shown(|_| "x".into()), "");
    }

    #[test]
    fn the_cache_makes_the_program_again_only_when_a_number_or_the_language_changed() {
        let mut cache = Cache::default();
        let mut c = all_on();
        assert_eq!(cache.get(Kind::Drill, &c, "en").lines.len(), 4 + 12 * 3);
        assert_eq!(cache.makes, 1);
        for _ in 0..50 {
            cache.get(Kind::Drill, &c, "en");
        }
        assert_eq!(cache.makes, 1, "the same numbers make nothing again");
        c.array.columns = 5;
        assert_eq!(cache.get(Kind::Drill, &c, "en").lines.len(), 4 + 15 * 3);
        assert_eq!(cache.makes, 2);
        cache.get(Kind::Rect, &c, "en");
        assert_eq!(cache.makes, 3, "another wizard");
        cache.get(Kind::Rect, &c, "fr");
        assert_eq!(cache.makes, 4, "another language");
        c.rect.depth_mm = 1.0;
        cache.get(Kind::Rect, &c, "fr");
        assert_eq!(cache.makes, 5);
        // a number that has nothing to do with the wizards does not make it again
        c.guard.jog_stale_ms += 1;
        cache.get(Kind::Rect, &c, "fr");
        assert_eq!(cache.makes, 5);
    }

    #[test]
    fn the_summary_names_the_keys_of_the_motion_file_that_the_wizard_reads() {
        let c = MotionCfg::default();
        let text = c.to_text();
        for k in ALL {
            let s = summary(k, &c);
            for key in s.split_whitespace().step_by(2) {
                assert!(
                    text.contains(&format!("{key} = ")),
                    "{key} is not a key of the motion file"
                );
            }
        }
        assert!(summary(Kind::Drill, &c).contains("array_columns 4"));
        assert!(summary(Kind::Round, &c).contains("round_diameter 30"));
    }
}
