// =============================================================================
// EH3D-PHOENIX-CNC - src/gui/keepout.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The keep-out boxes in the window: the places of the table where the tool must not go (a clamp, a vise). A small editor lists the boxes of
//! the settings, takes one more (a name and the two corners in mm of the machine) and takes one out; a program with a move that enters a
//! box is refused at the start unless the settings say `keepout_reject = no`. A program that works in another coordinate system (`G55` to
//! `G59`) cannot be tested from there on: it starts only when the operator confirms it. The test of the path is `boxes`; the boxes are
//! written in the settings file with the other values of the tools.

use super::*;
use crate::boxes::{hits_placed, KeepOut};
use crate::heightmap::num;
use crate::plan::Followed;
use crate::words::Msg;

/// The most boxes the settings keep (the same limit as the reading of the file).
const MAX_BOXES: usize = 64;

/// What the test of the keep-out boxes says of the loaded program.
#[derive(Debug, PartialEq)]
pub(super) enum KeepCheck {
    /// Nothing keeps it from starting.
    Clear,
    /// It is not started, for this reason.
    Refused(String),
    /// It could not be tested as a whole: it starts only when the operator says so.
    Unchecked(String),
}

/// What is being written in the editor.
#[derive(Default)]
pub(super) struct KeepState {
    pub name: String,
    /// The two corners: x0 y0 z0 x1 y1 z1.
    pub nums: [String; 6],
    /// The last box written was not valid.
    pub bad: bool,
}

impl App {
    /// Adds a box (a name that is there already is replaced). Says whether the box was valid and there was room; the settings are saved.
    pub(super) fn add_keepout(&mut self, name: &str, nums: &[String; 6]) -> bool {
        let text = format!(
            "{} {}",
            name.trim(),
            nums.iter()
                .map(|n| n.trim().replace(',', "."))
                .collect::<Vec<_>>()
                .join(" ")
        );
        let Some(b) = KeepOut::parse(&text) else {
            return false;
        };
        let boxes = &mut self.settings.tuning.keepouts;
        boxes.retain(|k| k.name != b.name);
        if boxes.len() >= MAX_BOXES {
            return false;
        }
        boxes.push(b);
        self.save_settings();
        true
    }

    /// Takes the box in place `i` out.
    pub(super) fn remove_keepout(&mut self, i: usize) -> bool {
        if i < self.settings.tuning.keepouts.len() {
            self.settings.tuning.keepouts.remove(i);
            self.save_settings();
            true
        } else {
            false
        }
    }

    /// Gives the session the boxes that the way back to a resumed program is tested against (none when the settings do not refuse).
    pub(super) fn hand_boxes(&mut self) {
        let t = &self.settings.tuning;
        self.session.return_boxes = if t.keepout_reject {
            t.keepouts.clone()
        } else {
            Vec::new()
        };
        self.session.return_margin = t.keepout_margin;
    }

    /// Whether the moves back to line `next`, from where the tool is, go through a box. The reason is put in the log.
    pub(super) fn return_refused(&mut self, next: usize) -> bool {
        self.hand_boxes();
        let safe_z = self.settings.resume_safe_z_mm;
        let Some(why) = self.session.return_refusal(next, safe_z) else {
            return false;
        };
        self.session.log.push(why);
        true
    }

    /// The reason the start is refused when a move of the program enters a box (and the settings say to refuse), with the first line it
    /// happens at, or the warning of a program that can only be started unchecked.
    pub(super) fn keepout_check(&self) -> KeepCheck {
        use KeepCheck::{Clear, Refused, Unchecked};
        let t = &self.settings.tuning;
        if !t.keepout_reject {
            return Clear;
        }
        // a box that could not be read is not a box that is not there
        if let Some(line) = t.bad_keepouts.first() {
            return Refused(self.ws(Msg::KeepBadLine, std::slice::from_ref(line)));
        }
        if t.keepouts.is_empty() {
            return Clear;
        }
        let offset = self.work_offset();
        let followed = Followed::of(&self.session.program);
        // a place that cannot be worked out cannot be tested: the start is refused, never let through untested
        if let Some(line) = followed.unplaced() {
            return Refused(self.ws(Msg::KeepUnplaced, &[(line + 1).to_string()]));
        }
        // from a change of coordinate system on, the numbers of the path say nothing about the places of the machine: only what
        // comes before it is tested
        let other = followed.other_system();
        // past the limit of points the arcs cannot be tested along their curve: the start is refused too
        let curves = match crate::gcode::arc_curves_capped(
            &followed.lines,
            crate::report::KEEPOUT_STEP_MM,
            t.arc_points_max,
        ) {
            Ok(c) => c,
            Err(e) => return Refused(e.text(self.settings.lang.code())),
        };
        let path = hits_placed(
            &followed.path,
            &curves,
            offset,
            &t.keepouts,
            t.keepout_margin,
            &followed.places,
        );
        if let Some(first) = path.into_iter().find(|h| other.is_none_or(|o| h.line < o)) {
            return Refused(self.ws(
                Msg::KeepRefused,
                &[(followed.original(first.line) + 1).to_string(), first.name],
            ));
        }
        let other = other.map(|o| followed.original(o));
        // then the moves of the tool changes, when the changer is on
        let change = crate::atc::collisions(
            &self.session.program,
            &t.atc,
            offset,
            &t.keepouts,
            t.keepout_margin,
        )
        .into_iter()
        .find(|c| other.is_none_or(|o| c.line < o));
        if let Some(change) = change {
            return Refused(self.ws(
                Msg::AtcBoxRefused,
                &[
                    (change.line + 1).to_string(),
                    change.tool.to_string(),
                    change.name,
                ],
            ));
        }
        match other {
            Some(line) => Unchecked(self.ws(Msg::KeepUnchecked, &[(line + 1).to_string()])),
            None => Clear,
        }
    }

    pub(super) fn keepout_window(
        &mut self,
        ctx: &egui::Context,
        mut st: Box<KeepState>,
    ) -> Option<Win> {
        let mut close = false;
        let mut add = false;
        let mut remove: Option<usize> = None;
        let boxes = self.settings.tuning.keepouts.clone();
        let mut name = std::mem::take(&mut st.name);
        let mut nums = std::mem::take(&mut st.nums);
        let bad = st.bad;
        self.window(self.w(Msg::KeepTitle))
            .default_width(620.0)
            .show(ctx, |ui| {
                ui.label(self.ws(Msg::KeepHelp, &[num(self.settings.tuning.keepout_margin)]));
                ui.separator();
                if boxes.is_empty() {
                    ui.label(self.w(Msg::KeepNone));
                }
                egui::ScrollArea::vertical()
                    .id_salt("keepboxes")
                    .max_height(200.0)
                    .show(ui, |ui| {
                        for (i, b) in boxes.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{:<14} {} {} {}  ->  {} {} {}",
                                        b.name,
                                        num(b.min[0]),
                                        num(b.min[1]),
                                        num(b.min[2]),
                                        num(b.max[0]),
                                        num(b.max[1]),
                                        num(b.max[2])
                                    ))
                                    .monospace(),
                                );
                                if ui.small_button(self.w(Msg::KeepRemove)).clicked() {
                                    remove = Some(i);
                                }
                            });
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(self.w(Msg::KeepName));
                    super::clipmenu::text_box(
                        ui,
                        egui::TextEdit::singleline(&mut name).desired_width(90.0),
                    );
                    for (k, label) in ["x0", "y0", "z0", "x1", "y1", "z1"].into_iter().enumerate() {
                        ui.label(label);
                        super::clipmenu::text_box(
                            ui,
                            egui::TextEdit::singleline(&mut nums[k]).desired_width(52.0),
                        );
                    }
                });
                if bad {
                    ui.colored_label(col(self.theme.danger), self.w(Msg::KeepBad));
                }
                ui.horizontal(|ui| {
                    if ui.button(self.w(Msg::KeepAdd)).clicked() {
                        add = true;
                    }
                    if ui.button(self.t(Text::Close)).clicked() {
                        close = true;
                    }
                });
            });
        if let Some(i) = remove {
            self.remove_keepout(i);
        }
        if add {
            if self.add_keepout(&name, &nums) {
                name.clear();
                nums = Default::default();
                st.bad = false;
            } else {
                st.bad = true;
            }
        }
        st.name = name;
        st.nums = nums;
        (!close).then_some(Win::KeepOut(st))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        App::isolated()
    }

    fn nums(v: [&str; 6]) -> [String; 6] {
        v.map(String::from)
    }

    #[test]
    fn a_box_is_added_replaced_saved_and_taken_out() {
        let mut a = app();
        assert!(a.add_keepout("clamp", &nums(["10", "0", "-10", "20", "20", "10"])));
        // a decimal comma is read, the corners may come in any order
        assert!(a.add_keepout("vise", &nums(["50,5", "0", "0", "40", "10", "5"])));
        assert_eq!(a.settings.tuning.keepouts.len(), 2);
        assert_eq!(a.settings.tuning.keepouts[1].min[0], 40.0);
        assert_eq!(a.settings.tuning.keepouts[1].max[0], 50.5);
        // the same name replaces the box
        assert!(a.add_keepout("clamp", &nums(["0", "0", "0", "1", "1", "1"])));
        assert_eq!(a.settings.tuning.keepouts.len(), 2);
        assert_eq!(a.settings.tuning.keepouts[1].name, "clamp");
        // the file has them, with the other values of the settings
        let text = std::fs::read_to_string(&a.settings_path).unwrap();
        assert!(text.contains("keepout = vise") && text.contains("keepout = clamp"));
        assert!(text.contains("lang = en"));
        assert!(a.remove_keepout(0));
        assert!(!a.remove_keepout(5));
        assert_eq!(a.settings.tuning.keepouts.len(), 1);
        let _ = std::fs::remove_file(&a.settings_path);
    }

    #[test]
    fn a_box_that_is_not_valid_is_refused_and_changes_nothing() {
        let mut a = app();
        assert!(!a.add_keepout("", &nums(["0", "0", "0", "1", "1", "1"])));
        assert!(!a.add_keepout("bad name!", &nums(["0", "0", "0", "1", "1", "1"])));
        assert!(!a.add_keepout("a", &nums(["0", "0", "0", "1", "1", ""])));
        assert!(!a.add_keepout("a", &nums(["0", "0", "0", "1", "1", "x"])));
        // a box with no volume
        assert!(!a.add_keepout("flat", &nums(["0", "0", "0", "1", "1", "0"])));
        assert!(a.settings.tuning.keepouts.is_empty());
    }

    #[test]
    fn there_is_room_for_sixty_four_boxes() {
        let mut a = app();
        for i in 0..64 {
            assert!(a.add_keepout(&format!("b{i}"), &nums(["0", "0", "0", "1", "1", "1"])));
        }
        assert!(!a.add_keepout("one_more", &nums(["0", "0", "0", "1", "1", "1"])));
        assert_eq!(a.settings.tuning.keepouts.len(), 64);
        let _ = std::fs::remove_file(&a.settings_path);
    }

    fn with_a_clamp() -> App {
        let mut a = app();
        a.add_keepout("clamp", &nums(["10", "0", "-10", "20", "20", "10"]));
        a.session
            .load("G21 G90\nM3 S10000\nG0 Y5\nG1 X15 F100\nM30");
        a.path_toolpath = gcode::toolpath(&a.session.program);
        a
    }

    #[test]
    fn a_program_that_enters_a_box_is_refused_with_its_line_and_the_box() {
        let mut a = with_a_clamp();
        let why = refusal(&a).unwrap();
        assert!(why.contains('4') && why.contains("clamp"), "{why}");
        assert!(a.start_refused());
        assert!(a.session.log.iter().any(|l| l.contains("clamp")));
        // with the summary off the start is refused all the same
        a.settings.confirm_start = false;
        a.request_start();
        assert!(!a.session.running);
        let _ = std::fs::remove_file(&a.settings_path);
    }

    fn refusal(a: &App) -> Option<String> {
        match a.keepout_check() {
            KeepCheck::Refused(why) => Some(why),
            _ => None,
        }
    }

    /// What the test says of `program` with the clamp set.
    fn checked(program: &str) -> KeepCheck {
        let mut a = with_a_clamp();
        a.session.load(program);
        a.path_toolpath = gcode::toolpath(&a.session.program);
        let said = a.keepout_check();
        let _ = std::fs::remove_file(&a.settings_path);
        said
    }

    /// The reason to refuse `program` with the clamp set.
    fn refused_for(program: &str) -> Option<String> {
        match checked(program) {
            KeepCheck::Refused(why) => Some(why),
            _ => None,
        }
    }

    /// Clear of the clamp as its numbers read, in a system whose zero is somewhere else.
    const OTHER_SYSTEM: &str = "G21 G90\nG0 Y50\nG55\nG0 X30 Y50\nM30";

    fn in_another_system() -> App {
        let mut a = with_a_clamp();
        a.session.load(OTHER_SYSTEM);
        a.path_toolpath = gcode::toolpath(&a.session.program);
        a
    }

    #[test]
    fn another_work_coordinate_system_is_warned_about_with_its_line() {
        for code in ["G55", "G56", "G57", "G58", "G59", "G59.1"] {
            match checked(&format!("G21 G90\nG0 Y50\n{code}\nG0 X30 Y50\nM30")) {
                KeepCheck::Unchecked(why) => assert!(why.contains('3'), "{why}"),
                other => panic!("{code}: {other:?}"),
            }
        }
        assert_eq!(checked("G21 G90\nG54\nG0 Y50\nM30"), KeepCheck::Clear);
    }

    #[test]
    fn what_comes_before_the_other_system_is_still_refused_and_so_are_the_other_changes_of_zero() {
        assert!(refused_for("G21 G90\nG0 Y5\nG1 X15 F100\nG55\nM30").is_some());
        assert!(refused_for("G21 G90\nG55\nG10 L20 P1 X0\nG0 X30\nM30").is_some());
        assert!(refused_for("G21 G90\nG55\nG52 X5\nG0 X30\nM30").is_some());
    }

    #[test]
    fn with_no_boxes_or_the_refusal_off_nothing_is_asked() {
        let mut a = in_another_system();
        a.settings.tuning.keepout_reject = false;
        assert_eq!(a.keepout_check(), KeepCheck::Clear);
        a.settings.tuning.keepout_reject = true;
        a.settings.tuning.keepouts.clear();
        assert_eq!(a.keepout_check(), KeepCheck::Clear);
        let _ = std::fs::remove_file(&a.settings_path);
    }

    #[test]
    fn a_program_that_cannot_be_tested_does_not_start_without_the_confirmation() {
        let mut a = in_another_system();
        assert!(a.start_refused());
        assert!(a
            .session
            .log
            .iter()
            .any(|l| l.contains("--unchecked-zones")));
        a.settings.confirm_start = false;
        a.request_start();
        assert!(!a.session.running, "no start without a yes");
        assert!(matches!(a.win, Some(Win::Summary(_))), "the window asks");
        // the box of the window is not ticked for the operator
        let Some(Win::Summary(p)) = &a.win else {
            unreachable!()
        };
        assert!(!p.unchecked_ok);
        let _ = std::fs::remove_file(&a.settings_path);
    }

    #[test]
    fn a_confirmed_program_starts_and_goes_on_after_a_pause_but_asks_again_next_time() {
        let mut a = in_another_system();
        a.confirm_unchecked();
        assert!(a.session.running);
        assert!(a.session.log.iter().any(|l| l.contains("G55")));
        a.session.paused = true;
        a.request_start();
        assert!(!a.session.paused, "the pause goes on without asking again");
        a.program_stop();
        a.request_start();
        assert!(!a.session.running);
        assert!(matches!(a.win, Some(Win::Summary(_))));
        let _ = std::fs::remove_file(&a.settings_path);
    }

    #[test]
    fn a_run_of_the_queue_does_not_take_the_yes_of_the_run_before() {
        let mut a = in_another_system();
        a.settings.confirm_start = false;
        a.confirm_unchecked();
        // the run ends and the next one is asked for before anything else happens
        a.session.running = false;
        a.request_start();
        assert!(!a.session.running);
        assert!(matches!(a.win, Some(Win::Summary(_))));
        let _ = std::fs::remove_file(&a.settings_path);
    }

    #[test]
    fn the_command_line_starts_it_only_with_its_option() {
        for allowed in [false, true] {
            let mut a = in_another_system();
            a.start_as_asked(allowed);
            assert_eq!(a.session.running, allowed, "{allowed}");
            let _ = std::fs::remove_file(&a.settings_path);
        }
    }

    #[test]
    fn a_move_written_with_a_parameter_is_tested_against_the_boxes() {
        assert!(refused_for("G21 G90\n#1=15\nG0 Y5\nG1 X#1 F100\nM30").is_some());
    }

    #[test]
    fn the_holes_of_a_canned_cycle_pass_over_a_box_at_their_clearance() {
        // two holes, one on each side of the clamp, joined at Z15 above its top at Z10
        assert_eq!(
            refused_for("G21 G90\nG0 X0 Y5 Z15\nG81 X0 Y5 Z-2 R15 F100\nX30\nG80\nM30"),
            None
        );
    }

    #[test]
    fn a_machine_move_that_cannot_be_placed_stops_the_start_when_boxes_are_set() {
        assert!(refused_for("G21 G90\nG53 G0 X15\nM30").is_some());
    }

    #[test]
    fn a_box_of_the_settings_that_cannot_be_read_stops_the_start() {
        let mut a = app();
        a.settings.tuning = crate::tuning::Tuning::parse("keepout = vise 0 0 0 10 10\n");
        a.session.load("G21 G90\nG0 X1\nM30");
        assert!(refusal(&a).is_some());
    }

    #[test]
    fn the_refusal_can_be_turned_off_and_a_program_clear_of_the_boxes_starts() {
        let mut a = with_a_clamp();
        a.settings.tuning.keepout_reject = false;
        assert_eq!(refusal(&a), None);
        a.settings.tuning.keepout_reject = true;
        a.session
            .load("G21 G90\nM3 S10000\nG0 Y50\nG1 X15 F100\nM30");
        a.path_toolpath = gcode::toolpath(&a.session.program);
        assert_eq!(refusal(&a), None);
        assert!(!a.start_refused());
        let _ = std::fs::remove_file(&a.settings_path);
    }

    #[test]
    fn the_editor_opens_by_its_name() {
        let mut a = app();
        a.open_window("keepout");
        assert!(matches!(a.win, Some(Win::KeepOut(_))));
    }

    #[test]
    fn a_tool_change_that_goes_through_a_box_refuses_the_start_while_the_changer_is_on() {
        let mut a = app();
        a.settings.tuning.atc = crate::atc::AtcCfg {
            enabled: true,
            safe_z: 10.0,
            rack: [100.0, 50.0, -5.0],
            pitch: [30.0, 0.0],
            ..Default::default()
        };
        a.add_keepout("post", &nums(["125", "45", "-8", "135", "55", "5"]));
        a.session
            .load("G21 G90\nM3 S10000\nG0 X0 Y0 Z10\nT1 M6\nG0 X0 Y0 Z10\nT2 M6\nM30");
        a.path_toolpath = gcode::toolpath(&a.session.program);
        let why = refusal(&a).unwrap();
        assert!(why.contains("T2") && why.contains("post"), "{why}");
        assert!(a.start_refused());
        // with the changer off the program itself is clear of the box and starts
        a.settings.tuning.atc.enabled = false;
        assert_eq!(refusal(&a), None);
        assert!(!a.start_refused());
        // with the refusal turned off the changer is only said, not refused
        a.settings.tuning.atc.enabled = true;
        a.settings.tuning.keepout_reject = false;
        assert_eq!(refusal(&a), None);
        let _ = std::fs::remove_file(&a.settings_path);
    }
}
