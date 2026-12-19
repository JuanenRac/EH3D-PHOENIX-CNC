// =============================================================================
// EH3D-PHOENIX-CNC - tests/exit_codes.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The exit codes of the command line, the same table as the rest of the suite: 0 done, 1 a check that was not passed or work that could not be done
//! (a file that is not there, a refusal of the motion file, a heightmap that is in doubt), 2 a wrong use (an option, a name or a value that does not
//! exist, an argument that is missing). The reason of a 1 is in the message, never in a number of its own.

use eh3d_phoenix_cnc::cli::Options;
use eh3d_phoenix_cnc::cli_tools::run_in;
use eh3d_phoenix_cnc::eh3dcli;
use eh3d_phoenix_cnc::settings::Settings;
use std::path::PathBuf;

fn parse(args: &[&str]) -> Options {
    Options::parse(args.iter().map(|a| a.to_string())).unwrap()
}

fn program(name: &str) -> String {
    let path: PathBuf = [env!("CARGO_TARGET_TMPDIR"), name].iter().collect();
    std::fs::write(&path, "G21\nG1 X1 F100\n").unwrap();
    path.to_string_lossy().into_owned()
}

fn project(words: &[&str]) -> i32 {
    let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
    eh3dcli::run(&words).code
}

#[test]
fn a_request_that_goes_well_ends_with_0() {
    let done = run_in(
        &parse(&["--feeds", "wood/mdf,contour,3"]),
        &Settings::default(),
    );
    assert_eq!(done.code, 0, "{}", done.err);
}

#[test]
fn a_name_that_does_not_exist_is_a_wrong_use() {
    let s = Settings::default();
    let material = run_in(&parse(&["--feeds", "unobtainium"]), &s);
    assert_eq!(material.code, 2, "{}", material.err);
    let file = program("exit_codes_profile.nc");
    let profile = run_in(&parse(&["--format", "no-such-profile", &file]), &s);
    assert_eq!(profile.code, 2, "{}", profile.err);
}

#[test]
fn work_that_cannot_be_done_is_1_and_says_why_in_the_message() {
    let s = Settings::default();
    // a request that cannot be worked out
    let far = run_in(&parse(&["--feeds", "wood/mdf,contour,300"]), &s);
    assert_eq!(far.code, 1, "{}", far.err);
    assert!(!far.err.is_empty());
    // a file that is not there
    let lost = run_in(&parse(&["--offsets", "exit_codes_no_such_file.nc"]), &s);
    assert_eq!(lost.code, 1, "{}", lost.err);
    assert!(
        lost.err.contains("exit_codes_no_such_file.nc"),
        "{}",
        lost.err
    );
}

#[test]
fn a_heightmap_that_is_in_doubt_is_a_check_that_was_not_passed() {
    // without the motion file switching the autolevel on nothing is made and nothing is printed
    let file = program("exit_codes_autolevel.nc");
    let map = program("exit_codes_map.txt");
    let done = run_in(&parse(&["--autolevel", &map, &file]), &Settings::default());
    assert_eq!(done.code, 1, "{}", done.err);
    assert!(done.out.is_empty());
    assert!(done.err.contains("autolevel"), "{}", done.err);
}

#[test]
fn the_project_command_tells_a_wrong_use_from_work_that_failed() {
    assert_eq!(project(&["melt", "a.eh3d"]), 2);
    assert_eq!(project(&["list"]), 2);
    assert_eq!(project(&["save", "exit_codes_never_made.eh3d"]), 2);
    assert_eq!(project(&["open", "exit_codes_no_such_project.eh3d"]), 1);
    assert_eq!(project(&["--help"]), 0);
}
