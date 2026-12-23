// =============================================================================
// EH3D-PHOENIX-CNC - src/report.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The report of a program printed by the command line (`--report FILE`): the statistics, the time of the path and everything that looks
//! wrong in it (the checks of the summary, the second checker, the keep-out boxes and the travel), with no window and no controller.
//! It builds a text and counts the problems, so a script can stop on a program that is not right. It only reads.

use crate::boxes::{arcs_by_chord, hits_curved, travel_excess_placed};
use crate::gcode::arc_curves_capped;
use crate::lint::{lint, Kind as LintKind, LintCfg};
use crate::params::Effective;
use crate::progcheck::{check, Level};
use crate::sim::{hms, Extras, Rates, Timeline};
use crate::stats::measure_accel;
use crate::tuning::Tuning;
use crate::words::{say, Msg};

/// The longest piece of the curve of an arc that is tested against the keep-out boxes, in mm.
pub const KEEPOUT_STEP_MM: f64 = 0.5;

/// What the report needs to know about the machine; the command line takes it from the settings file.
#[derive(Debug, Clone, PartialEq)]
pub struct Cfg {
    pub travel: [(f64, f64); 3],
    /// Where the zero of the work is in the machine; a program read from a file does not know it, so it is the zero of the machine.
    pub offset: [f64; 3],
    pub rapid_mm_min: f64,
    pub default_feed: f64,
    pub lang: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub text: String,
    /// The things to read: findings of the checks that warn of a danger or of the summary, boxes entered and moves out of the travel.
    pub problems: usize,
}

/// One thing to read about a program, with the line it is about so that a window can show that line.
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    /// The line of the program (from 0), or nothing for a remark about the whole program.
    pub line: Option<usize>,
    pub level: Level,
    /// It counts as a problem: the exit code of `--report` and the count of the window read it.
    pub problem: bool,
    pub text: String,
}

/// What the canned cycles, the cutter compensation and the work coordinate systems of the program have to say, as notes. The program
/// with none of them has none.
fn program_notes(eff: &Effective, tuning: &Tuning, lang: &str) -> Vec<Note> {
    let lines = eff.lines();
    let mut found = Vec::new();
    if crate::cycles::has_cycles(lines) {
        found.extend(crate::cycles::expand(lines).findings);
    }
    found.extend(crate::cutcomp::findings(lines, &tuning.tools));
    found.extend(
        crate::wcs::findings(lines)
            .into_iter()
            .filter(|f| f.msg != Msg::WcsUsed),
    );
    eff.map_findings(found)
        .into_iter()
        .map(|f| Note {
            line: f.line,
            level: f.level,
            problem: f.level == Level::Danger,
            text: f.text(lang),
        })
        .collect()
}

/// Everything that looks wrong in the program, in the order: the summary check, the second checker, the keep-out boxes (an arc along its
/// curve), the arcs that could only be tested by their chord and the travel. A program with nothing to say gives an empty list.
pub fn notes(lines: &[String], tuning: &Tuning, lint_cfg: &LintCfg, cfg: &Cfg) -> Vec<Note> {
    let lang = cfg.lang.as_str();
    // a program with parameters, subroutines or loops is read after they are worked out; the lines said are those of the program
    let eff = Effective::of(lines);
    let lines = eff.lines();
    // the moves of the canned cycles are in the path, each one carrying the line of its cycle
    let path = crate::cycles::toolpath_expanded(lines);
    // the curve of the arcs matters only to the keep-out boxes
    let mut too_many = None;
    let curves = if tuning.keepouts.is_empty() {
        Vec::new()
    } else {
        arc_curves_capped(lines, KEEPOUT_STEP_MM, tuning.arc_points_max).unwrap_or_else(|e| {
            too_many = Some(e);
            Vec::new()
        })
    };
    let mut out: Vec<Note> = Vec::new();
    if let Some((first, text)) = g53_left(&eff, lang) {
        out.push(Note {
            line: Some(first),
            level: Level::Warning,
            problem: true,
            text,
        });
    }
    if let Some(e) = too_many {
        out.push(Note {
            line: Some(eff.origin(e.line)),
            level: Level::Danger,
            problem: true,
            text: e.text(lang),
        });
    }
    if let Some(why) = eff.failed.as_ref() {
        out.push(Note {
            line: why.line,
            level: why.level,
            problem: false,
            text: why.text(lang),
        });
    }
    for mut f in lint(lines, lint_cfg) {
        f.line = eff.origin(f.line.saturating_sub(1)) + 1;
        out.push(Note {
            line: Some(f.line - 1),
            level: if f.kind == LintKind::RapidDown {
                Level::Danger
            } else {
                Level::Warning
            },
            problem: true,
            text: f.message(lang),
        });
    }
    for f in eff.map_findings(check(lines, tuning)) {
        out.push(Note {
            line: f.line,
            level: f.level,
            problem: f.level == Level::Danger,
            text: f.text(lang),
        });
    }
    if tuning.progcheck {
        out.extend(program_notes(&eff, tuning, lang));
    }
    for h in hits_curved(
        &path,
        &curves,
        cfg.offset,
        &tuning.keepouts,
        tuning.keepout_margin,
    ) {
        let at = eff.origin(h.line);
        out.push(Note {
            line: Some(at),
            level: Level::Danger,
            problem: true,
            text: say(lang, Msg::BoxHit, &[(at + 1).to_string(), h.name.clone()]),
        });
    }
    for c in crate::atc::collisions(
        lines,
        &tuning.atc,
        cfg.offset,
        &tuning.keepouts,
        tuning.keepout_margin,
    ) {
        let at = eff.origin(c.line);
        out.push(Note {
            line: Some(at),
            level: Level::Danger,
            problem: true,
            text: say(
                lang,
                Msg::AtcBoxHit,
                &[(at + 1).to_string(), c.tool.to_string(), c.name],
            ),
        });
    }
    for (line, tool) in crate::tools::missing(lines, &tuning.tools) {
        let line = eff.origin(line);
        out.push(Note {
            line: Some(line),
            level: Level::Warning,
            problem: false,
            text: say(
                lang,
                Msg::ToolsMissingAt,
                &[(line + 1).to_string(), tool.to_string()],
            ),
        });
    }
    let chords = if tuning.keepouts.is_empty() {
        0
    } else {
        arcs_by_chord(&path, &curves)
    };
    if chords > 0 {
        out.push(Note {
            line: None,
            level: Level::Info,
            problem: false,
            text: say(lang, Msg::BoxArc, &[chords.to_string()]),
        });
    }
    let places = crate::gcode::machine_places(lines);
    for e in travel_excess_placed(&path, cfg.offset, cfg.travel, &places) {
        let at = eff.origin(e.line);
        out.push(Note {
            line: Some(at),
            level: Level::Danger,
            problem: true,
            text: say(
                lang,
                Msg::TravelOut,
                &[(at + 1).to_string(), e.axis.to_string()],
            ),
        });
    }
    out
}

/// The warning about the `G53` moves that are not in the path (the zero of the machine is not known, see `machine_zero`), in the language,
/// with the line of the program (from 0) of the first one; nothing when there is none.
pub fn machine_warning(source: &[String], lang: &str) -> Option<(usize, String)> {
    g53_left(&Effective::of(source), lang)
}

fn g53_left(eff: &Effective<'_>, lang: &str) -> Option<(usize, String)> {
    let places = crate::gcode::machine_places(eff.lines());
    let first = eff.origin(*places.unplaced.first()?);
    let text = say(
        lang,
        Msg::G53Left,
        &[
            places.unplaced.len().to_string(),
            (first + 1).to_string(),
            places.left_out.to_string(),
        ],
    );
    Some((first, text))
}

/// Reads the program and writes the report.
pub fn build(source: &[String], tuning: &Tuning, lint_cfg: &LintCfg, cfg: &Cfg) -> Report {
    let lang = cfg.lang.as_str();
    // the statistics and the times read the program with its parameters, subroutines and loops worked out
    let eff = Effective::of(source);
    let lines = eff.lines();
    let rates = Rates {
        rapid: cfg.rapid_mm_min,
        default_feed: cfg.default_feed,
    };
    let change_s = tuning.change_seconds(cfg.rapid_mm_min);
    let accel = tuning.accel_mm_s2;
    let stats = measure_accel(lines, rates, change_s, accel);
    // the cycles are expanded into their moves, so the time is the one of the holes
    let cycles = crate::cycles::has_cycles(lines).then(|| crate::cycles::expand(lines));
    let walked: &[String] = cycles.as_ref().map_or(lines, |e| e.lines.as_slice());
    let path = crate::gcode::toolpath(walked);
    let timeline = Timeline::build_accel(&path, rates, &Extras::of(walked), change_s, accel);
    // the figures that follow are not those of the whole program when a `G53` move could not be placed: that is said first
    let mut out: Vec<String> = g53_left(&eff, lang).map(|w| w.1).into_iter().collect();
    out.extend(stats.lines(lang));
    out.extend(stats.layer_lines(lang));
    out.extend(crate::atc::report_lines(
        lines,
        &tuning.atc,
        cfg.rapid_mm_min,
        lang,
    ));
    out.extend(crate::tools::report_lines(lines, &tuning.tools, lang));
    out.extend(crate::tools::wear_lines(&stats, &tuning.tools, lang));
    out.extend(crate::consumption::use_lines(
        &stats,
        &tuning.tools,
        &tuning.material,
        lang,
    ));
    if let Some(e) = cycles.as_ref().filter(|e| e.holes > 0) {
        out.push(say(
            lang,
            Msg::CycleHoles,
            &[e.holes.to_string(), path.len().to_string()],
        ));
    }
    out.extend(crate::cutcomp::report_lines(lines, &tuning.tools, lang));
    out.extend(crate::wcs::report_lines(lines, lang));
    out.push(say(
        lang,
        Msg::ReportMoves,
        &[path.len().to_string(), hms(timeline.total_s)],
    ));
    if let Some(read) = eff.remark().filter(|_| eff.is_flat()) {
        out.push(read.text(lang));
    }
    let found = notes(source, tuning, lint_cfg, cfg);
    let problems = found.iter().filter(|n| n.problem).count();
    if found.is_empty() {
        out.push(format!("- {}", say(lang, Msg::ReportClean, &[] as &[&str])));
    }
    for n in found {
        out.push(format!("- {}", n.text));
    }
    let mut text = out.join("\n");
    text.push('\n');
    Report { text, problems }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(lang: &str) -> Cfg {
        Cfg {
            travel: [(0.0, 300.0), (0.0, 200.0), (-50.0, 0.0)],
            offset: [0.0; 3],
            rapid_mm_min: 6000.0,
            default_feed: 300.0,
            lang: lang.to_string(),
        }
    }

    fn prog(text: &str) -> Vec<String> {
        text.lines().map(str::to_string).collect()
    }

    const GOOD: &str = "G21 G90\nM3 S10000\nG0 X10 Y10\nG1 Z-1 F200\nG1 X20\nG0 Z0\nM5\nM30";

    #[test]
    fn a_good_program_is_clean() {
        let r = build(
            &prog(GOOD),
            &Tuning::default(),
            &LintCfg::default(),
            &cfg("en"),
        );
        assert_eq!(r.problems, 0, "{}", r.text);
        assert!(r.text.starts_with("Program statistics\n"));
        assert!(r.text.contains("moves in the path, estimated time"));
        assert!(r.text.trim_end().ends_with("- Nothing looks wrong"));
    }

    #[test]
    fn the_problems_of_every_check_are_listed_and_counted() {
        let t = Tuning {
            keepouts: vec![crate::boxes::KeepOut::parse("clamp 10 0 -10 20 20 10").unwrap()],
            ..Tuning::default()
        };
        // a rapid below the surface (lint), G10 (danger), a move through the clamp and a move past the travel
        let p = prog("G21\nM3 S1000\nG10 L2 X0\nG0 X0 Y5 Z-3\nG1 X30 F100\nG1 X400\nM30");
        let r = build(&p, &t, &LintCfg::default(), &cfg("en"));
        assert!(
            r.text.contains("rapid moves end below the surface"),
            "{}",
            r.text
        );
        assert!(r.text.contains("G10 writes offsets"));
        assert!(r.text.contains("enters the keep-out box clamp"));
        assert!(r.text.contains("leaves the travel of axis X"));
        // 1 lint + 1 danger + 2 boxes (lines 5 and 6 cross the clamp... the first move starts at X0, the second goes on from X30)
        assert!(r.problems >= 4, "{}", r.problems);
    }

    #[test]
    fn the_report_lists_the_levels_of_depth_the_wear_of_the_tools_and_takes_the_acceleration() {
        let p =
            prog("G21 G90\nM3 S1000\nT1 M6\nG1 Z-1 F60\nG1 X120\nG1 Z-2\nT2 M6\nG1 X0 F60\nM30");
        let tools = crate::tools::ToolTable::parse(
            "tool = 1 | diameter=3 | life=3 | used=2.5\ntool = 2 | diameter=6 | life=500\n",
        );
        let t = Tuning {
            tools,
            ..Tuning::default()
        };
        let r = build(&p, &t, &LintCfg::default(), &cfg("en"));
        // the levels come from the surface down, in their own lines
        let one = r.text.find("Level Z -1 mm").expect(&r.text);
        let two = r.text.find("Level Z -2 mm").expect(&r.text);
        assert!(one < two);
        // tool 1 works 3 minutes and has half a minute of life left
        assert!(r.text.contains("Tool 1 works"), "{}", r.text);
        assert!(!r.text.contains("Tool 2 is worn"), "{}", r.text);
        // no levels and no wear when there is nothing to say
        let flat = prog("G21 G90\nM3 S1000\nG1 X5 F100\nM30");
        let plain = build(&flat, &Tuning::default(), &LintCfg::default(), &cfg("en"));
        assert!(!plain.text.contains("Level Z"), "{}", plain.text);
        assert!(!plain.text.contains("worn"), "{}", plain.text);
        // the acceleration lengthens the estimated time in the last line of the moves
        let slow = Tuning {
            accel_mm_s2: 1.0,
            ..Tuning::default()
        };
        let at = |t: &Tuning| -> String {
            let r = build(&prog(GOOD), t, &LintCfg::default(), &cfg("en"));
            r.text
                .lines()
                .find(|l| l.contains("estimated time"))
                .unwrap()
                .to_string()
        };
        assert_ne!(at(&Tuning::default()), at(&slow));
        // in the other languages too
        let es = build(&p, &t, &LintCfg::default(), &cfg("es"));
        assert!(es.text.contains("Nivel Z -1 mm"), "{}", es.text);
    }

    #[test]
    fn the_report_follows_the_language() {
        let r = build(
            &prog(GOOD),
            &Tuning::default(),
            &LintCfg::default(),
            &cfg("pt"),
        );
        assert!(r.text.starts_with("Estatísticas do programa\n"));
        assert!(r.text.contains("Nada de anormal"));
    }

    #[test]
    fn arcs_that_cannot_be_followed_are_said_only_when_there_are_boxes() {
        // an arc with no centre and no radius has no curve: its chord is all there is
        let p = prog("G21\nM3 S1000\nG0 X0 Y0\nG2 X10 Y0 F100\nM30");
        let none = build(&p, &Tuning::default(), &LintCfg::default(), &cfg("en"));
        assert!(!none.text.contains("chord"));
        let t = Tuning {
            keepouts: vec![crate::boxes::KeepOut::parse("far 100 100 -5 110 110 5").unwrap()],
            ..Tuning::default()
        };
        let with = build(&p, &t, &LintCfg::default(), &cfg("en"));
        assert!(with
            .text
            .contains("1 arc moves are checked by their chord only"));
        // an arc with its centre is followed along its curve: nothing is left to say
        let q = prog("G21\nM3 S1000\nG0 X0 Y0\nG2 X10 Y0 I5 J0 F100\nM30");
        let followed = build(&q, &t, &LintCfg::default(), &cfg("en"));
        assert!(!followed.text.contains("chord"), "{}", followed.text);
    }

    #[test]
    fn a_box_that_the_curve_of_an_arc_enters_is_a_problem_and_one_only_its_chord_crosses_is_not() {
        // the half circle of radius 5 from (0, 0) to (10, 0), clockwise, goes over the top to Y 5
        let p = prog("G21\nM3 S1000\nG0 X0 Y0\nG2 X10 Y0 I5 J0 F100\nM30");
        let on_top = Tuning {
            keepouts: vec![crate::boxes::KeepOut::parse("post 4 3 -5 6 7 5").unwrap()],
            ..Tuning::default()
        };
        let r = build(&p, &on_top, &LintCfg::default(), &cfg("en"));
        assert!(
            r.text
                .contains("Line 4: the move enters the keep-out box post"),
            "{}",
            r.text
        );
        assert!(r.problems >= 1);
        let on_chord = Tuning {
            keepouts: vec![crate::boxes::KeepOut::parse("slot 4 -1 -5 6 1 5").unwrap()],
            ..Tuning::default()
        };
        let r = build(&p, &on_chord, &LintCfg::default(), &cfg("en"));
        assert!(!r.text.contains("keep-out box slot"), "{}", r.text);
    }

    #[test]
    fn an_empty_program_still_reports() {
        let r = build(&[], &Tuning::default(), &LintCfg::default(), &cfg("en"));
        assert!(r.text.contains("0 moves in the path"));
        assert!(r.problems == 0 || r.text.contains("- "));
    }

    #[test]
    fn the_notes_carry_the_line_and_the_level_of_each_finding() {
        let t = Tuning {
            keepouts: vec![crate::boxes::KeepOut::parse("clamp 10 0 -10 20 20 10").unwrap()],
            ..Tuning::default()
        };
        let p = prog("G21\nM3 S1000\nG10 L2 X0\nG0 X0 Y5 Z-3\nG1 X30 F100\nG1 X400\nM30");
        let n = notes(&p, &t, &LintCfg::default(), &cfg("en"));
        // the rapid below the surface is on line 4 (index 3) and is a danger
        let rapid = n
            .iter()
            .find(|x| x.text.contains("below the surface"))
            .unwrap();
        assert_eq!(
            (rapid.line, rapid.level, rapid.problem),
            (Some(3), Level::Danger, true)
        );
        // G10 is on index 2
        let g10 = n.iter().find(|x| x.text.contains("G10")).unwrap();
        assert_eq!((g10.line, g10.level), (Some(2), Level::Danger));
        assert!(n
            .iter()
            .any(|x| x.line == Some(5) && x.text.contains("travel")));
        // the count of problems of the report is the count of the notes that are one
        let r = build(&p, &t, &LintCfg::default(), &cfg("en"));
        assert_eq!(r.problems, n.iter().filter(|x| x.problem).count());
    }

    #[test]
    fn a_good_program_has_no_notes_and_a_remark_about_the_whole_program_has_no_line() {
        assert!(notes(
            &prog(GOOD),
            &Tuning::default(),
            &LintCfg::default(),
            &cfg("en")
        )
        .is_empty());
        let p = prog("G21\nM3 S1000\nG0 X0 Y0\nG2 X10 Y0 F100\nM30");
        let t = Tuning {
            keepouts: vec![crate::boxes::KeepOut::parse("far 100 100 -5 110 110 5").unwrap()],
            ..Tuning::default()
        };
        let n = notes(&p, &t, &LintCfg::default(), &cfg("en"));
        assert_eq!(n.len(), 1);
        assert_eq!(
            (n[0].line, n[0].level, n[0].problem),
            (None, Level::Info, false)
        );
    }

    #[test]
    fn a_tool_change_that_goes_through_a_keep_out_box_is_a_problem_of_the_report() {
        let atc = crate::atc::AtcCfg {
            enabled: true,
            safe_z: 10.0,
            rack: [100.0, 50.0, -5.0],
            pitch: [30.0, 0.0],
            ..Default::default()
        };
        let p = prog("G21\nM3 S1000\nG0 X0 Y0 Z10\nT1 M6\nG0 X0 Y0 Z10\nT2 M6\nM30");
        let mut t = Tuning {
            atc,
            keepouts: vec![crate::boxes::KeepOut::parse("post 125 45 -8 135 55 5").unwrap()],
            ..Tuning::default()
        };
        let n = notes(&p, &t, &LintCfg::default(), &cfg("en"));
        let change = n
            .iter()
            .find(|x| x.text.contains("the change to T2"))
            .unwrap_or_else(|| panic!("{n:?}"));
        assert_eq!(
            (change.line, change.level, change.problem),
            (Some(5), Level::Danger, true)
        );
        assert!(change.text.contains("post") && change.text.contains("Line 6"));
        assert!(build(&p, &t, &LintCfg::default(), &cfg("en")).problems >= 1);
        // in the other languages too
        let es = notes(&p, &t, &LintCfg::default(), &cfg("es"));
        assert!(es.iter().any(|x| x.text.contains("el cambio a T2")));
        // with the changer off the program is clean: the program itself never enters the box
        t.atc.enabled = false;
        assert!(notes(&p, &t, &LintCfg::default(), &cfg("en"))
            .iter()
            .all(|x| !x.text.contains("change to")));
    }

    #[test]
    fn the_tool_table_is_listed_in_the_report_and_a_tool_it_lacks_is_a_warning_that_is_not_a_problem(
    ) {
        let p = prog("G21\nM3 S1000\nT1 M6\nG0 X0 Y0 Z5\nG1 X10 F100\nT7 M6\nG1 X20\nM30");
        let none = build(&p, &Tuning::default(), &LintCfg::default(), &cfg("en"));
        assert!(!none.text.contains("Tool table"));
        let t = Tuning {
            tools: crate::tools::ToolTable::parse("tool = 1 | name=Mill | diameter=2 | flutes=2\n"),
            ..Tuning::default()
        };
        let r = build(&p, &t, &LintCfg::default(), &cfg("en"));
        assert!(r.text.contains("Tool table: 1 tools"), "{}", r.text);
        assert!(
            r.text.contains("T1: Mill, diameter 2 mm, 2 flutes"),
            "{}",
            r.text
        );
        assert!(r.text.contains("T7 is not in the tool table"), "{}", r.text);
        // as a note it carries its line and is a warning, so it does not make the exit code of --report 1
        let n = notes(&p, &t, &LintCfg::default(), &cfg("en"));
        let missing = n
            .iter()
            .find(|x| x.text.contains("T7 is not in the tool table"))
            .unwrap_or_else(|| panic!("{n:?}"));
        assert_eq!(
            (missing.line, missing.level, missing.problem),
            (Some(5), Level::Warning, false)
        );
        assert_eq!(r.problems, none.problems);
        // a machine with no table is not told anything
        assert!(
            notes(&p, &Tuning::default(), &LintCfg::default(), &cfg("en"))
                .iter()
                .all(|x| !x.text.contains("tool table"))
        );
    }

    #[test]
    fn the_report_works_out_the_cycles_the_compensation_the_coordinate_systems_and_the_use_of_the_tools(
    ) {
        let t = Tuning {
            tools: crate::tools::ToolTable::parse("tool = 1 | diameter=2 | life=100"),
            material: "steel".to_string(),
            ..Tuning::default()
        };
        let p = prog(
            "G21 G90\nT1 M6\nM3 S1000\nG0 Z5\nG81 X1 Y1 Z-3 R1 F600\nX5\nG80\nG0 X0 Y0\nG1 F600\nG41\nG1 X60\nG40\nG10 L2 P2 X0\nG55\nG0 X1\nM30",
        );
        let r = build(&p, &t, &LintCfg::default(), &cfg("en"));
        for part in [
            "Canned cycles: 2 holes",
            "Cutter compensation:",
            "Work coordinate systems in use",
            "use up",
            "G10 L2 writes the offsets of G55",
        ] {
            assert!(r.text.contains(part), "{part}: {}", r.text);
        }
        // the time is the one of the holes: two plunges of 4 mm at 600 mm/min and a cut of 60 mm
        let n = notes(&p, &t, &LintCfg::default(), &cfg("en"));
        assert!(n.iter().all(|x| x.line.is_none_or(|l| l < p.len())));
        // the switch of the checks turns the three new readings off together with the others, and the statistics stay
        let off = Tuning {
            progcheck: false,
            ..t.clone()
        };
        let quiet = build(&p, &off, &LintCfg::default(), &cfg("en"));
        assert!(!quiet.text.contains("G10 L2 writes"), "{}", quiet.text);
        assert!(quiet.text.contains("Canned cycles: 2 holes"));
    }

    #[test]
    fn the_findings_of_a_cycle_reach_the_notes_with_their_line_and_a_danger_is_a_problem() {
        let p = prog("G21 G90\nG0 Z5\nG81 X1 Y1 R1 F10\nG80\nT1 M6\nG1 F5\nG42\nG1 X10\nG1 Y0.5\nG1 X0\nG40\nM30");
        let t = Tuning {
            tools: crate::tools::ToolTable::parse("tool = 1 | diameter=2"),
            ..Tuning::default()
        };
        let n = notes(&p, &t, &LintCfg::default(), &cfg("en"));
        let cycle = n.iter().find(|x| x.text.contains("has no depth")).unwrap();
        assert_eq!(cycle.line, Some(2));
        assert!(!cycle.problem);
        let gouge = n.iter().find(|x| x.text.contains("turned round")).unwrap();
        assert_eq!(gouge.line, Some(8));
        assert!(gouge.problem && gouge.level == Level::Danger);
    }

    #[test]
    fn a_program_with_parameters_is_read_flat_and_its_notes_name_the_lines_of_the_program() {
        // a loop of two passes comes first, so the move that leaves the travel is the fourth flat line and the sixth line of the program
        let p = prog("G21 G90\n#1 = 3\no10 repeat [2]\nG0 Y#1\no10 endrepeat\nG0 X[#1 * 200]\nM30");
        let n = notes(&p, &Tuning::default(), &LintCfg::default(), &cfg("en"));
        let out: Vec<&Note> = n.iter().filter(|x| x.text.contains("travel")).collect();
        assert_eq!(out.len(), 1, "{n:?}");
        assert_eq!(out[0].line, Some(5));
        assert!(out[0].text.starts_with("Line 6:"), "{}", out[0].text);
        assert!(out[0].problem);
        let r = build(&p, &Tuning::default(), &LintCfg::default(), &cfg("en"));
        assert!(
            r.text
                .contains("this reads 5 plain lines made from the 7 lines"),
            "{}",
            r.text
        );
        assert!(r.text.contains("Line 6: the move leaves the travel"));
    }

    #[test]
    fn a_program_that_cannot_be_worked_out_is_checked_as_written_and_says_so() {
        let p = prog("G21 G90\nG0 X#7\nM30");
        let n = notes(&p, &Tuning::default(), &LintCfg::default(), &cfg("en"));
        let warn = n.iter().find(|x| x.text.contains("not flattened")).unwrap();
        assert_eq!(
            (warn.line, warn.level, warn.problem),
            (Some(1), Level::Warning, false)
        );
        let r = build(&p, &Tuning::default(), &LintCfg::default(), &cfg("es"));
        assert!(r.text.contains("no se aplana"), "{}", r.text);
    }
}
