// =============================================================================
// EH3D-PHOENIX-CNC - tests/readme.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! What the README and the scripts run.sh / run.bat promise can be checked without opening the window: the three show the same sample, the sample is a file that exists,
//! the arguments of the command are accepted by the command line of the program and every program of examples/ is read into a path.

use eh3d_phoenix_cnc::cli::Options;
use eh3d_phoenix_cnc::gcode::toolpath;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(name: &str) -> String {
    std::fs::read_to_string(root().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn words(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_string).collect()
}

/// The arguments after `--` of every `cargo run` line of the README.
fn of_readme() -> Vec<Vec<String>> {
    read("README.md")
        .lines()
        .filter_map(|l| {
            l.trim()
                .strip_prefix("cargo run --release --features gui -- ")
                .map(words)
        })
        .collect()
}

fn of_run_sh() -> Vec<String> {
    let t = read("run.sh");
    let line = t
        .lines()
        .find(|l| l.contains("cargo run") && l.contains(":-"))
        .expect("run.sh has the sample");
    let sample = line.split(":-").nth(1).unwrap().split('}').next().unwrap();
    words(sample)
}

fn of_run_bat() -> Vec<String> {
    let t = read("run.bat");
    let line = t
        .lines()
        .find(|l| l.contains("cargo run") && !l.contains("%*"))
        .expect("run.bat has the sample");
    words(line.split(" -- ").nth(1).unwrap())
        .iter()
        .map(|w| w.replace('\\', "/"))
        .collect()
}

#[test]
fn the_readme_and_both_scripts_show_the_same_sample() {
    let readme = of_readme();
    assert!(!readme.is_empty(), "the README shows no command");
    assert!(
        readme.contains(&of_run_sh()),
        "run.sh differs from the README"
    );
    assert!(
        readme.contains(&of_run_bat()),
        "run.bat differs from the README"
    );
}

#[test]
fn the_arguments_of_the_readme_are_accepted_and_name_a_file_that_exists() {
    for args in of_readme() {
        let o = Options::parse(args.clone()).unwrap_or_else(|e| panic!("{args:?}: {e}"));
        let file = o.file.unwrap_or_else(|| panic!("{args:?} opens no file"));
        assert!(
            root().join(&file).is_file(),
            "{} is not there",
            file.display()
        );
    }
}

#[test]
fn every_example_is_read_into_a_path() {
    let mut seen = 0;
    for entry in std::fs::read_dir(root().join("examples")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "nc") {
            let text = std::fs::read_to_string(&path).unwrap();
            let lines: Vec<String> = text.lines().map(str::to_string).collect();
            assert!(
                !toolpath(&lines).is_empty(),
                "{} has no moves",
                path.display()
            );
            seen += 1;
        }
    }
    assert!(seen >= 3, "the examples are fewer than the README says");
}

#[test]
fn the_build_script_reports_a_build_that_failed() {
    let script = read("build.bat").replace('\r', "");
    let at = |what: &str| script.find(what).unwrap_or_else(|| panic!("{what}"));
    assert!(at("cargo build") < at("set \"RC=%ERRORLEVEL%\""));
    assert!(script.trim_end().ends_with("exit /b %RC%"));
}

#[test]
fn the_scripts_wait_for_a_key_unless_nopause_is_set() {
    assert!(read("run.sh").contains("NOPAUSE"));
    assert!(read("run.bat").contains("NOPAUSE"));
}

/// The number of tests that the eight READMEs and the status page state is the number of tests written in `src/`, `tests/`.
#[test]
fn the_documents_state_the_number_of_tests_that_exist() {
    fn count(dir: &std::path::Path, marker: &str, total: &mut usize) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for path in entries.flatten().map(|e| e.path()) {
            if path.is_dir() {
                if path.file_name().is_some_and(|n| n != "target") {
                    count(&path, marker, total);
                }
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                *total += text.lines().filter(|l| l.trim() == marker).count();
            }
        }
    }
    // the marker is built here so that this line is not counted
    let marker = format!("#[{}]", "test");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut total = 0;
    for dir in ["src", "tests"] {
        count(&root.join(dir), &marker, &mut total);
    }
    let read = |name: &str| {
        std::fs::read_to_string(root.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
    };
    for name in [
        "README.md",
        "README_spa.md",
        "README_deu.md",
        "README_fra.md",
        "README_ita.md",
        "README_jpn.md",
        "README_zho.md",
        "README_por.md",
    ] {
        let text = read(name);
        assert!(
            text.contains(&format!("| {total} |")),
            "{name} does not say {total} tests in At a glance"
        );
        assert!(
            text.matches(&total.to_string()).count() >= 3,
            "{name} does not say {total} tests in each of its places"
        );
    }
    assert!(
        read("docs/STATUS.md").contains(&format!("* {total} tests ")),
        "docs/STATUS.md does not say {total} tests"
    );
}

fn rust_files(folder: &std::path::Path, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path.file_name().unwrap().to_string_lossy().into_owned());
        }
    }
}

#[test]
fn the_tree_of_every_readme_names_every_source_file() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut names = Vec::new();
    rust_files(&dir.join("src"), &mut names);
    for code in ["", "_spa", "_deu", "_fra", "_ita", "_jpn", "_zho", "_por"] {
        let text = std::fs::read_to_string(dir.join(format!("README{code}.md"))).unwrap();
        for name in &names {
            assert!(text.contains(name.as_str()), "README{code}.md: {name}");
        }
    }
}

#[test]
fn every_readme_says_what_the_stops_do_in_each_family() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for code in ["", "_spa", "_deu", "_fra", "_ita", "_jpn", "_zho", "_por"] {
        let text = std::fs::read_to_string(dir.join(format!("README{code}.md"))).unwrap();
        for (family, order) in [
            ("GRBL, grblHAL", "0x18"),
            ("Marlin", "M410"),
            ("Klipper", "FIRMWARE_RESTART"),
        ] {
            let start = format!("| {family} |");
            assert!(
                text.lines()
                    .any(|l| l.starts_with(&start) && l.contains(order)),
                "README{code}.md: {family}"
            );
        }
    }
}
