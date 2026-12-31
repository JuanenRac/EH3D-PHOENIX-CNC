// =============================================================================
// EH3D-PHOENIX-CNC - src/tuning.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The values of the program tools (the checker, the keep-out boxes, the repeat and pause rules of the queue, the session log, the macros and
//! the statistics) that the operator may tune in the settings file. The lines are the same `key = value` lines of the settings file, so
//! they can live in that file: what is not known is left alone and what is not valid keeps its default. The example text is the defaults.

use crate::atc::AtcCfg;
use crate::boxes::KeepOut;
use crate::settings::switch;

/// The largest value of `program_max_mib`.
pub const PROGRAM_MAX_MIB_TOP: u64 = 4096;

#[derive(Debug, Clone, PartialEq)]
pub struct Tuning {
    /// The second checker of the program (`progcheck`): on by default. The limits of feed and speed and the floor of the rapid moves
    /// are those of `lint` in the settings (`lint_max_feed`, `lint_max_rpm`, `lint_rapid_floor`).
    pub progcheck: bool,
    /// The boxes the tool must not enter and how much bigger they are tested (`keepout`, `keepout_margin`).
    pub keepouts: Vec<KeepOut>,
    pub keepout_margin: f64,
    /// The `keepout` lines of the settings that are not a box, as written: while there is one, no program is started (with `keepout_reject`).
    pub bad_keepouts: Vec<String>,
    /// A program with a move that enters a box cannot be started (`keepout_reject`); off: it is only said.
    pub keepout_reject: bool,
    /// The most a program may be repeated in the queue, whether the operator confirms between two runs, and the wait in seconds when
    /// they do not (`queue_repeat_max`, `queue_confirm_between`, `queue_pause`).
    pub repeat_max: u32,
    pub confirm_between: bool,
    pub pause_s: f64,
    /// The queue of programs is kept in a file between runs (`queue_remember`); what it holds never starts by itself.
    pub queue_remember: bool,
    /// The speed of the simulation of a program, as a multiple of real time (`sim_speed`).
    pub sim_speed: f64,
    /// The most entries the session log keeps (`log_max_entries`).
    pub log_max: usize,
    /// Every macro asks before it runs (`macros_confirm`) and the most lines of one (`macros_max_lines`).
    pub macros_confirm: bool,
    pub macro_max_lines: usize,
    /// The time a tool change adds to the estimate, in seconds (`tool_change_time`).
    pub tool_change_s: f64,
    /// The largest program file the window opens, in MiB (`program_max_mib`, 1 to 4096): a bigger file is refused with a message before it
    /// is read, so a file of several gigabytes (or the wrong file) never fills the memory or hangs the window.
    pub program_max_mib: u64,
    /// The most points all the arcs of a program are cut into when their curves are worked out (`arc_points_max`, 10 000 to
    /// 500 000 000, 20 000 000 by default): a program past it is refused with a message where its arcs are tested along their curve
    /// (the keep-out boxes), so a file of millions of big arcs never fills the memory.
    pub arc_points_max: usize,
    /// The acceleration of the machine in mm/s2 for the time estimate (`accel`): every move speeds up and slows down, so it takes longer
    /// than its length over its feed. 0 (the default) is no acceleration: the plain time.
    pub accel_mm_s2: f64,
    /// Where the zero of the machine is from the zero of the program, in mm (`machine_zero = X Y Z`): a `G53` move is drawn, timed and
    /// checked in its place with it. `None` (`off`, the default) is not known: those moves are left out and it is said.
    pub machine_zero: Option<[f64; 3]>,
    /// Starting a program from one of its lines asks for a tick that says the tool, the spindle and the zero were checked
    /// (`startline_confirm`).
    pub startline_confirm: bool,
    /// The bookmarks file next to a program is read when the program is opened (`bookmarks_load`), and a bookmarks file that is there is
    /// replaced only after a question (`bookmarks_confirm_replace`).
    pub bookmarks_load: bool,
    pub bookmarks_confirm_replace: bool,
    /// The editor colours the words of the G-code (`editor_colours`); it changes only how the text is drawn.
    pub editor_colours: bool,
    /// How long the stop asked on closing the window is waited for, in seconds (`leave_stop_wait`, 1 to 600).
    pub leave_wait_s: f64,
    /// The automatic tool changer worked out in simulation (`atc`): off unless the line says `on`.
    pub atc: AtcCfg,
    /// The table of tools (name, diameter, length, flutes), from its file next to the settings; empty when there is no file.
    pub tools: crate::tools::ToolTable,
    /// The name of the material in use (`material` of the settings), for the estimate of what a program uses up of each tool; empty
    /// when none is chosen. It is not written with the tuning: the settings keep it as `material`.
    pub material: String,
}

impl Default for Tuning {
    fn default() -> Self {
        Tuning {
            progcheck: true,
            keepouts: Vec::new(),
            keepout_margin: 1.0,
            bad_keepouts: Vec::new(),
            keepout_reject: true,
            repeat_max: 100,
            confirm_between: true,
            pause_s: 0.0,
            queue_remember: true,
            sim_speed: 10.0,
            log_max: 5_000,
            macros_confirm: true,
            macro_max_lines: 200,
            tool_change_s: 30.0,
            program_max_mib: 256,
            arc_points_max: crate::gcode::ARC_POINTS_MAX,
            accel_mm_s2: 0.0,
            machine_zero: None,
            startline_confirm: true,
            bookmarks_load: true,
            bookmarks_confirm_replace: true,
            editor_colours: true,
            leave_wait_s: 10.0,
            atc: AtcCfg::default(),
            tools: crate::tools::ToolTable::default(),
            material: String::new(),
        }
    }
}

fn yes_no(b: bool) -> &'static str {
    if b {
        "yes"
    } else {
        "no"
    }
}

impl Tuning {
    /// Reads the `key = value` lines; a line that starts with `#` or `;`, a key that is not known and a value that is not valid are
    /// left out and the default stays.
    pub fn parse(text: &str) -> Tuning {
        let mut t = Tuning::default();
        for line in text.trim_start_matches('\u{feff}').lines() {
            let line = line.trim();
            if line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
            let num = |v: &str| {
                v.replace(',', ".")
                    .parse::<f64>()
                    .ok()
                    .filter(|x| x.is_finite())
            };
            match k.as_str() {
                "progcheck" => t.progcheck = switch(v, t.progcheck),
                "keepout" => {
                    if KeepOut::parse(v).is_none() && t.bad_keepouts.len() < 64 {
                        // kept as written: it is said at the start of a program and saved back, so that it can be put right
                        t.bad_keepouts.push(v.to_string());
                    }
                    if let Some(b) = KeepOut::parse(v) {
                        // a name that comes again replaces the earlier box; there are never more than 64
                        t.keepouts.retain(|k| k.name != b.name);
                        if t.keepouts.len() < 64 {
                            t.keepouts.push(b);
                        }
                    }
                }
                "keepout_margin" => {
                    t.keepout_margin = num(v)
                        .filter(|x| (0.0..=100.0).contains(x))
                        .unwrap_or(t.keepout_margin)
                }
                "keepout_reject" => t.keepout_reject = switch(v, t.keepout_reject),
                "queue_remember" => t.queue_remember = switch(v, t.queue_remember),
                "sim_speed" => {
                    t.sim_speed = num(v)
                        .filter(|x| (0.1..=10_000.0).contains(x))
                        .unwrap_or(t.sim_speed)
                }
                "queue_repeat_max" => {
                    t.repeat_max = v
                        .parse::<u32>()
                        .ok()
                        .filter(|x| (1..=10_000).contains(x))
                        .unwrap_or(t.repeat_max)
                }
                "queue_confirm_between" => t.confirm_between = switch(v, t.confirm_between),
                "queue_pause" => {
                    t.pause_s = num(v)
                        .filter(|x| (0.0..=86_400.0).contains(x))
                        .unwrap_or(t.pause_s)
                }
                "log_max_entries" => {
                    t.log_max = v
                        .parse::<usize>()
                        .ok()
                        .filter(|x| (10..=1_000_000).contains(x))
                        .unwrap_or(t.log_max)
                }
                "macros_confirm" => t.macros_confirm = switch(v, t.macros_confirm),
                "macros_max_lines" => {
                    t.macro_max_lines = v
                        .parse::<usize>()
                        .ok()
                        .filter(|x| (1..=10_000).contains(x))
                        .unwrap_or(t.macro_max_lines)
                }
                "accel" => {
                    t.accel_mm_s2 = num(v)
                        .filter(|x| (0.0..=100_000.0).contains(x))
                        .unwrap_or(t.accel_mm_s2)
                }
                "machine_zero" => {
                    if let Some(zero) = crate::gcode::parse_machine_zero(v) {
                        t.machine_zero = zero;
                    }
                }
                "startline_confirm" => t.startline_confirm = switch(v, t.startline_confirm),
                "bookmarks_load" => t.bookmarks_load = switch(v, t.bookmarks_load),
                "editor_colours" => t.editor_colours = switch(v, t.editor_colours),
                "leave_stop_wait" => {
                    t.leave_wait_s = num(v)
                        .filter(|x| (1.0..=600.0).contains(x))
                        .unwrap_or(t.leave_wait_s)
                }
                "bookmarks_confirm_replace" => {
                    t.bookmarks_confirm_replace = switch(v, t.bookmarks_confirm_replace)
                }
                "atc" => {
                    if let Some(c) = AtcCfg::parse(v) {
                        t.atc = c;
                    }
                }
                "tool_change_time" => {
                    t.tool_change_s = num(v)
                        .filter(|x| (0.0..=3600.0).contains(x))
                        .unwrap_or(t.tool_change_s)
                }
                "program_max_mib" => {
                    t.program_max_mib = v
                        .parse::<u64>()
                        .ok()
                        .filter(|x| (1..=PROGRAM_MAX_MIB_TOP).contains(x))
                        .unwrap_or(t.program_max_mib)
                }
                "arc_points_max" => {
                    let (lo, hi) = crate::gcode::ARC_POINTS_RANGE;
                    t.arc_points_max = v
                        .parse::<usize>()
                        .ok()
                        .filter(|x| (lo..=hi).contains(x))
                        .unwrap_or(t.arc_points_max)
                }
                _ => {}
            }
        }
        t
    }

    /// The seconds a tool change adds to the estimate: the time of a change of the tool changer when it is on (see `atc`), or
    /// `tool_change_time` when it is not.
    pub fn change_seconds(&self, rapid_mm_min: f64) -> f64 {
        if self.atc.enabled {
            crate::atc::typical_seconds(&self.atc, rapid_mm_min)
        } else {
            self.tool_change_s
        }
    }

    /// The lines of the settings file for these values. The text of `Tuning::default()` is the example shipped with the program.
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        let mut put = |k: &str, v: String| s.push_str(&format!("{k} = {v}\n"));
        put("progcheck", yes_no(self.progcheck).to_string());
        put("keepout_margin", self.keepout_margin.to_string());
        put("keepout_reject", yes_no(self.keepout_reject).to_string());
        put("queue_remember", yes_no(self.queue_remember).to_string());
        put("sim_speed", self.sim_speed.to_string());
        put("queue_repeat_max", self.repeat_max.to_string());
        put(
            "queue_confirm_between",
            yes_no(self.confirm_between).to_string(),
        );
        put("queue_pause", self.pause_s.to_string());
        put("log_max_entries", self.log_max.to_string());
        put("macros_confirm", yes_no(self.macros_confirm).to_string());
        put("macros_max_lines", self.macro_max_lines.to_string());
        put("tool_change_time", self.tool_change_s.to_string());
        put("program_max_mib", self.program_max_mib.to_string());
        put("arc_points_max", self.arc_points_max.to_string());
        put("accel", self.accel_mm_s2.to_string());
        put(
            "machine_zero",
            self.machine_zero.map_or_else(
                || "off".to_string(),
                |z| format!("{} {} {}", z[0], z[1], z[2]),
            ),
        );
        put(
            "startline_confirm",
            yes_no(self.startline_confirm).to_string(),
        );
        put("bookmarks_load", yes_no(self.bookmarks_load).to_string());
        put("editor_colours", yes_no(self.editor_colours).to_string());
        put("leave_stop_wait", self.leave_wait_s.to_string());
        put(
            "bookmarks_confirm_replace",
            yes_no(self.bookmarks_confirm_replace).to_string(),
        );
        if self.atc != AtcCfg::default() {
            put("atc", self.atc.to_line());
        }
        for b in &self.keepouts {
            s.push_str(&b.to_setting());
            s.push('\n');
        }
        for line in &self.bad_keepouts {
            s.push_str(&format!("keepout = {line}\n"));
        }
        s
    }

    /// The example of the settings file: the defaults, with a keep-out box shown as a comment.
    pub fn example() -> String {
        let mut s = Tuning::default().to_text();
        s.push_str("# keepout = clamp 0 0 -5 20 20 40\n");
        s.push_str("# atc = on | safe=5 | rack=0,0,-5 | pitch=20,0 | lock=3,0.5 | blow=4,1\n");
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_example_is_the_defaults() {
        assert_eq!(Tuning::parse(&Tuning::example()), Tuning::default());
        assert_eq!(Tuning::parse(""), Tuning::default());
    }

    #[test]
    fn the_largest_program_has_a_default_and_a_range() {
        assert_eq!(Tuning::default().program_max_mib, 256);
        assert_eq!(Tuning::parse("program_max_mib = 32\n").program_max_mib, 32);
        assert_eq!(
            Tuning::parse("program_max_mib = 4096\n").program_max_mib,
            4096
        );
        for bad in ["0", "4097", "-1", "big", "1.5"] {
            assert_eq!(
                Tuning::parse(&format!("program_max_mib = {bad}\n")).program_max_mib,
                256,
                "{bad}"
            );
        }
        let t = Tuning {
            program_max_mib: 64,
            ..Tuning::default()
        };
        assert_eq!(Tuning::parse(&t.to_text()), t);
    }

    #[test]
    fn the_limit_of_the_points_of_the_arcs_is_a_setting_inside_its_range() {
        assert_eq!(Tuning::default().arc_points_max, 20_000_000);
        assert_eq!(
            Tuning::parse("arc_points_max = 50000\n").arc_points_max,
            50_000
        );
        for bad in ["9999", "500000001", "-1", "many"] {
            assert_eq!(
                Tuning::parse(&format!("arc_points_max = {bad}\n")).arc_points_max,
                20_000_000,
                "{bad}"
            );
        }
        let t = Tuning {
            arc_points_max: 123_456,
            ..Tuning::default()
        };
        assert_eq!(Tuning::parse(&t.to_text()), t);
    }

    #[test]
    fn the_acceleration_is_off_until_the_line_gives_one_inside_its_range() {
        assert_eq!(Tuning::default().accel_mm_s2, 0.0);
        assert_eq!(Tuning::parse("accel = 250").accel_mm_s2, 250.0);
        assert_eq!(Tuning::parse("accel = 12,5").accel_mm_s2, 12.5);
        assert_eq!(Tuning::parse("ACCEL = 100000").accel_mm_s2, 100_000.0);
        // a value that is not valid keeps the default, or the value before it
        for bad in ["-1", "100001", "fast", "NaN", "inf", ""] {
            assert_eq!(
                Tuning::parse(&format!("accel = {bad}")).accel_mm_s2,
                0.0,
                "{bad}"
            );
        }
        assert_eq!(Tuning::parse("accel = 300\naccel = -4").accel_mm_s2, 300.0);
        // written back and read again, and it is in the example
        let t = Tuning::parse("accel = 150");
        assert!(t.to_text().lines().any(|l| l == "accel = 150"));
        assert_eq!(Tuning::parse(&t.to_text()), t);
        assert!(Tuning::example().lines().any(|l| l == "accel = 0"));
    }

    #[test]
    fn the_tool_changer_is_off_until_its_line_says_on_and_then_sets_the_time_of_a_change() {
        let d = Tuning::default();
        assert!(!d.atc.enabled);
        assert_eq!(d.change_seconds(6000.0), d.tool_change_s);
        let t = Tuning::parse("tool_change_time = 7\natc = on | rack=0,0,-5 | blow=4,2\n");
        assert!(t.atc.enabled && t.atc.blow_s == 2.0);
        assert_eq!(
            t.change_seconds(6000.0),
            crate::atc::typical_seconds(&t.atc, 6000.0)
        );
        // the sequence takes its own time (two moves of 10 mm, the blow of 2 s, two waits of the lock...), not the 7 s of the setting
        assert!(t.change_seconds(6000.0) > 3.0 && t.change_seconds(6000.0) != 7.0);
        // written back and read again
        assert_eq!(Tuning::parse(&t.to_text()), t);
        // an off line is kept, a line that is not valid changes nothing, and the default is not written
        let off = Tuning::parse("atc = off | rack=1,2,3\n");
        assert!(!off.atc.enabled && off.atc.rack == [1.0, 2.0, 3.0]);
        assert_eq!(Tuning::parse("atc = on | safe=x\n").atc, AtcCfg::default());
        assert!(!Tuning::default().to_text().contains("atc"));
        assert_eq!(off.change_seconds(6000.0), off.tool_change_s);
        // the example shows the line as a comment
        assert!(Tuning::example().contains("# atc = on"));
    }

    #[test]
    fn the_defaults_are_the_cautious_ones() {
        let d = Tuning::default();
        assert!(d.progcheck && d.confirm_between && d.macros_confirm);
        // starting from a line asks for the tick
        assert!(d.startline_confirm);
        assert!(!Tuning::parse("startline_confirm = no").startline_confirm);
        // the bookmarks file is read when a program is opened and is never replaced without a question
        assert!(d.bookmarks_load && d.bookmarks_confirm_replace);
        let t = Tuning::parse("bookmarks_load = no\nbookmarks_confirm_replace = off\n");
        assert!(!t.bookmarks_load && !t.bookmarks_confirm_replace);
        assert_eq!(Tuning::parse(&t.to_text()), t);
        // a program that enters a box does not start, and the queue kept in the file waits for the operator
        assert!(d.keepout_reject && d.queue_remember);
        assert_eq!(d.sim_speed, 10.0);
        assert_eq!(d.repeat_max, 100);
        assert_eq!(d.pause_s, 0.0);
        assert!(d.keepouts.is_empty());
    }

    #[test]
    fn values_are_read_and_a_wrong_one_keeps_the_default() {
        let t = Tuning::parse(
            "queue_repeat_max = 0\n\
             queue_pause = 90\nlog_max_entries = 5\nmacros_max_lines = 50\ntool_change_time = 1e9\nPROGCHECK = no\n",
        );
        assert_eq!(t.repeat_max, 100);
        assert_eq!(t.pause_s, 90.0);
        assert_eq!(t.log_max, 5_000);
        assert_eq!(t.macro_max_lines, 50);
        assert_eq!(t.tool_change_s, 30.0);
        assert!(!t.progcheck);
    }

    #[test]
    fn the_refusal_the_memory_of_the_queue_and_the_speed_of_the_simulation_are_read() {
        let t = Tuning::parse("keepout_reject = no\nqueue_remember = off\nsim_speed = 250\n");
        assert!(!t.keepout_reject && !t.queue_remember);
        assert_eq!(t.sim_speed, 250.0);
        // out of the range keeps the default
        assert_eq!(Tuning::parse("sim_speed = 0\n").sim_speed, 10.0);
        assert_eq!(Tuning::parse("sim_speed = 1e9\n").sim_speed, 10.0);
        assert_eq!(Tuning::parse(&t.to_text()), t);
    }

    #[test]
    fn nan_and_infinite_values_are_refused() {
        let t = Tuning::parse("queue_pause = inf\nkeepout_margin = -1\n");
        assert_eq!(t, Tuning::default());
    }

    #[test]
    fn comments_and_unknown_keys_are_ignored_and_a_bom_is_skipped() {
        let t = Tuning::parse(
            "\u{feff}# progcheck = no\n; queue_pause = 1\nwhatever = 3\nqueue_pause = 9000\n",
        );
        assert_eq!(t.pause_s, 9000.0);
        assert!(t.progcheck);
    }

    #[test]
    fn boxes_are_read_replaced_and_written_back() {
        let t = Tuning::parse("keepout = a 0 0 0 1 1 1\nkeepout = b 5 5 5 6 6 6\nkeepout = a 0 0 0 2 2 2\nkeepout = bad 1 1\n");
        assert_eq!(t.keepouts.len(), 2);
        assert_eq!(t.keepouts[1].name, "a");
        assert_eq!(t.keepouts[1].max, [2.0, 2.0, 2.0]);
        assert_eq!(Tuning::parse(&t.to_text()), t);
    }

    #[test]
    fn there_are_never_more_than_sixty_four_boxes() {
        let mut text = String::new();
        for i in 0..80 {
            text.push_str(&format!("keepout = b{i} 0 0 0 1 1 1\n"));
        }
        assert_eq!(Tuning::parse(&text).keepouts.len(), 64);
    }

    #[test]
    fn switches_accept_the_usual_words() {
        for (w, expect) in [
            ("yes", true),
            ("On", true),
            ("TRUE", true),
            ("1", true),
            ("no", false),
            ("off", false),
            ("0", false),
            // neither: the value there was
            ("", true),
        ] {
            assert_eq!(
                Tuning::parse(&format!("queue_confirm_between = {w}")).confirm_between,
                expect,
                "{w}"
            );
        }
    }

    #[test]
    fn the_colours_of_the_editor_are_on_and_can_be_switched_off() {
        assert!(Tuning::default().editor_colours);
        let t = Tuning::parse("editor_colours = no\n");
        assert!(!t.editor_colours);
        assert_eq!(Tuning::parse(&t.to_text()), t);
    }

    #[test]
    fn every_value_that_is_not_the_default_is_written_and_read_back() {
        let text = "progcheck = no\nkeepout_margin = 2.5\nkeepout_reject = no\nqueue_remember = no\nsim_speed = 25\nqueue_repeat_max = 12\nqueue_confirm_between = no\nqueue_pause = 8\nlog_max_entries = 300\nmacros_confirm = no\nmacros_max_lines = 40\ntool_change_time = 11\naccel = 175\nstartline_confirm = no\nbookmarks_load = no\nbookmarks_confirm_replace = no\nkeepout = clamp 0 0 -5 20 20 40\n";
        let t = Tuning::parse(text);
        assert!(!t.progcheck && !t.keepout_reject && !t.queue_remember && !t.macros_confirm);
        assert!(!t.confirm_between && !t.startline_confirm && !t.bookmarks_load);
        assert!(!t.bookmarks_confirm_replace);
        assert_eq!(
            (t.keepout_margin, t.sim_speed, t.repeat_max, t.pause_s),
            (2.5, 25.0, 12, 8.0)
        );
        assert_eq!(
            (t.log_max, t.macro_max_lines, t.tool_change_s, t.accel_mm_s2),
            (300, 40, 11.0, 175.0)
        );
        assert_eq!(t.keepouts.len(), 1);
        assert_ne!(t, Tuning::default());
        assert_eq!(Tuning::parse(&t.to_text()), t);
    }

    #[test]
    fn a_comment_a_line_with_no_equal_sign_and_a_key_in_capitals_are_read_as_they_should() {
        let t = Tuning::parse(
            "\u{feff}# accel = 9\n; accel = 8\nACCEL = 7\njust some words\n  sim_speed   =   3  \n",
        );
        assert_eq!((t.accel_mm_s2, t.sim_speed), (7.0, 3.0));
        // an unknown key changes nothing
        assert_eq!(Tuning::parse("colour = red\n"), Tuning::default());
    }
}
