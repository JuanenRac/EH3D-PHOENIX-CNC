// =============================================================================
// EH3D-PHOENIX-CNC - tests/machine_zero.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The `G53` moves (coordinates of the machine) with and without the zero of the machine (`machine_zero`): where they are put, what is
//! counted, checked and said, and the limits of the setting.

use eh3d_phoenix_cnc::gcode::{
    self, machine_places_with, parse_machine_zero, toolpath_with, Segment, MACHINE_ZERO_LIMIT,
};
use eh3d_phoenix_cnc::{boxes, cli::Options, report, tuning::Tuning, words};

fn lines(text: &str) -> Vec<String> {
    text.lines().map(str::to_string).collect()
}

fn ends(path: &[Segment]) -> Vec<(f64, f64, f64)> {
    path.iter().map(|s| s.to).collect()
}

const ZERO: Option<[f64; 3]> = Some([200.0, 150.0, 40.0]);

#[test]
fn with_the_zero_a_machine_move_is_put_where_the_machine_goes() {
    let p = lines("G0 Z5\nG1 X10 F100\nG53 G0 Z-1\nG53 G0 X0 Y0\nG0 X5");
    let path = toolpath_with(&p, ZERO);
    assert_eq!(
        ends(&path),
        [
            (0.0, 0.0, 5.0),
            (10.0, 0.0, 5.0),
            (10.0, 0.0, 39.0),
            (200.0, 150.0, 39.0),
            (5.0, 150.0, 39.0),
        ]
    );
    let places = machine_places_with(&p, ZERO);
    assert!(places.unplaced.is_empty() && places.left_out == 0);
    assert_eq!(places.at(2), [None, None, Some(-1.0)]);
    assert_eq!(places.at(3), [Some(0.0), Some(0.0), Some(-1.0)]);
    // an axis the program names again is its own once more
    assert_eq!(places.at(4), [None, Some(0.0), Some(-1.0)]);
    assert_eq!(places.at(1), [None; 3]);
}

#[test]
fn inches_relative_distances_and_a_shifted_zero_are_followed() {
    // the words of the line are inches, the zero is in mm
    let path = toolpath_with(&lines("G20\nG53 G0 X1"), ZERO);
    assert!((path[0].to.0 - 225.4).abs() < 1e-9);
    // with relative distances the move is the same in both coordinates
    let path = toolpath_with(&lines("G91\nG53 G0 X1"), ZERO);
    assert_eq!(path[0].to, (1.0, 0.0, 0.0));
    let path = toolpath_with(&lines("G91\nG53 G0 X1"), None);
    assert_eq!(path.len(), 1);
    // `G92` renames where the tool stands: the machine move follows, and `G92.1` takes it back
    let path = toolpath_with(&lines("G0 X10\nG92 X0\nG53 G0 X0\nG92.1\nG53 G0 X1"), ZERO);
    assert_eq!(path[1].to.0, 190.0);
    assert_eq!(path[2].to.0, 201.0);
}

#[test]
fn without_the_zero_nothing_unknown_is_drawn_until_the_program_places_the_axes_again() {
    let p = lines("G0 Z5\nG1 X10 F100\nG53 G0 Z0\nG0 X20 Y20\nG0 Z5\nG1 Z-1\nM30");
    let path = toolpath_with(&p, None);
    assert_eq!(path.iter().map(|s| s.line).collect::<Vec<_>>(), [0, 1, 5]);
    // the move after the gap starts where the program put the tool, not where it was before the `G53`
    assert_eq!(path[2].from, (20.0, 20.0, 5.0));
    let places = machine_places_with(&p, None);
    assert_eq!((places.unplaced, places.left_out), (vec![2], 2));
    // a program that never says those axes again
    let p = lines("G1 X10 F100\nG53 G0 X0 Y0\nG1 Z-1");
    assert_eq!(toolpath_with(&p, None).len(), 1);
    // a program with no `G53` is untouched by all this
    let p = lines("G0 Z5\nG1 X10 F100\nG2 X20 I5");
    assert_eq!(toolpath_with(&p, None), toolpath_with(&p, ZERO));
}

#[test]
fn a_zero_the_program_moves_itself_is_not_trusted() {
    for change in ["G10 L2 P1 X5", "G10 L20 P1 Z0", "G52 X10", "G92.3"] {
        let p = lines(&format!("G0 X1\n{change}\nG53 G0 Z0"));
        assert_eq!(machine_places_with(&p, ZERO).unplaced, [2], "{change}");
    }
    // the radius of a tool written with `G10 L1` is not a zero
    let p = lines("G10 L1 P1 R3\nG53 G0 Z0");
    assert!(machine_places_with(&p, ZERO).unplaced.is_empty());
}

#[test]
fn the_setting_takes_three_numbers_within_the_limit_or_off() {
    for (text, want) in [
        ("off", Some(None)),
        ("  ", Some(None)),
        ("OFF", Some(None)),
        ("1 -2 3.5", Some(Some([1.0, -2.0, 3.5]))),
        ("1,-2,3.5", Some(Some([1.0, -2.0, 3.5]))),
        ("1, -2, 3", Some(Some([1.0, -2.0, 3.0]))),
        ("1,5 2 3", Some(Some([1.5, 2.0, 3.0]))),
        (
            "100000 -100000 0",
            Some(Some([MACHINE_ZERO_LIMIT, -MACHINE_ZERO_LIMIT, 0.0])),
        ),
        ("1 2", None),
        ("1 2 3 4", None),
        ("100000.1 0 0", None),
        ("nan 0 0", None),
        ("inf 0 0", None),
        ("a b c", None),
    ] {
        assert_eq!(parse_machine_zero(text), want, "{text:?}");
    }
    assert_eq!(Tuning::default().machine_zero, None);
    let t = Tuning::parse("machine_zero = 200 150 -40,5");
    assert_eq!(t.machine_zero, Some([200.0, 150.0, -40.5]));
    assert_eq!(Tuning::parse(&t.to_text()), t);
    // a wrong value is left out, as for the other keys
    let t = Tuning::parse("machine_zero = 1 2 3\nmachine_zero = 1 2");
    assert_eq!(t.machine_zero, Some([1.0, 2.0, 3.0]));
    assert!(Tuning::default().to_text().contains("machine_zero = off\n"));
}

#[test]
fn the_command_line_takes_the_zero_or_off() {
    let parse = |v: &str| Options::parse(["--machine-zero", v].map(String::from));
    assert_eq!(
        parse("1,2,3").unwrap().machine_zero,
        Some(Some([1.0, 2.0, 3.0]))
    );
    assert_eq!(parse("off").unwrap().machine_zero, Some(None));
    assert!(parse("1,2").is_err());
    assert_eq!(Options::parse([]).unwrap().machine_zero, None);
}

#[test]
fn the_travel_is_checked_at_the_place_the_machine_goes() {
    let p = lines("G53 G0 X500\nG53 G0 X-1");
    let places = machine_places_with(&p, ZERO);
    let path = toolpath_with(&p, ZERO);
    // whatever the offset of the work, the machine coordinates are those of the line
    let out = boxes::travel_excess_placed(&path, [-1000.0, 0.0, 0.0], [(0.0, 600.0); 3], &places);
    assert_eq!(out.len(), 1);
    assert_eq!((out[0].line, out[0].axis), (1, 'X'));
}

/// The one test that sets the zero of the whole program: what is said and counted with and without it.
#[test]
fn the_report_and_the_times_say_what_they_leave_out_and_count_it_when_they_know() {
    let p = lines("G21 G90\nM3 S1000\nG0 Z5\nG1 X10 F100\nG53 G0 Z0\nG0 X20\nG1 Y5\nM30");
    let cfg = |lang: &str| report::Cfg {
        travel: [(-1000.0, 1000.0); 3],
        offset: [0.0; 3],
        rapid_mm_min: 1000.0,
        default_feed: 100.0,
        lang: lang.to_string(),
    };
    let build = |lang: &str| report::build(&p, &Tuning::default(), &Default::default(), &cfg(lang));
    gcode::set_machine_zero(None);
    for lang in words::LANGS {
        let (line, text) = report::machine_warning(&p, lang).unwrap();
        assert_eq!(line, 4, "{lang}");
        assert!(
            text.contains("G53") && !text.contains('{'),
            "{lang}: {text}"
        );
        let r = build(lang);
        assert!(r.problems > 0 && r.text.starts_with(&text), "{lang}");
    }
    let without = gcode::toolpath(&p).len();

    gcode::set_machine_zero(ZERO);
    assert_eq!(report::machine_warning(&p, "en"), None);
    assert!(!build("en").text.contains("machine_zero"));
    assert!(gcode::toolpath(&p).len() > without);
    assert_eq!(gcode::end_position(&p), Some((20.0, 5.0, 40.0)));

    // a value out of the limit is not taken
    gcode::set_machine_zero(Some([f64::NAN, 0.0, 0.0]));
    assert_eq!(gcode::machine_zero(), None);
    gcode::set_machine_zero(None);
}
