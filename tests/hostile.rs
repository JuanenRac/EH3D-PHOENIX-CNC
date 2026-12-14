// =============================================================================
// EH3D-PHOENIX-CNC - tests/hostile.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Hostile input to every reader of a file, from a fixed seed so a failure comes back the same: the samples of the repository are damaged byte by byte (flipped, cut, doubled,
//! filled with NUL bytes, given numbers of a thousand digits or past the range of an integer) and given to the reader. What is asked: no panic, no loop (a time limit for each
//! input), and, for the drawings, the time limit of the motion file (`import_max_ms`) that stops a slow reading with a code of its own. The same tests with a file at the default
//! limits show that a file at the limit is read in a few seconds. The overflow checks of the release profile are run with
//! `cargo test --profile release-checked --test hostile`.
//!
//! With the environment variable `EH3D_DRILL_SAMPLES` naming a folder of drill files of the owner, those files are read too (and only read: nothing is copied, no name is printed);
//! without it the test does nothing.

#[allow(dead_code)]
mod corpus_helper;

use std::time::{Duration, Instant};

use corpus_helper::{analyse, caught, short_hash};
use eh3d_phoenix_cnc::gcode::{lines_of_bytes, program_lines};
use eh3d_phoenix_cnc::import::{self, Format};
use eh3d_phoenix_cnc::motioncfg::{ImportCfg, PcbCfg};
use eh3d_phoenix_cnc::notes::Fail;

/// The seed of every test: the same inputs on every computer.
const SEED: u64 = 0x5EED_C0DE_2026_0001;

/// The inputs a reader is given in one test.
const ROUNDS: usize = 250;

/// The longest a reader may take for one input.
const LIMIT: Duration = Duration::from_secs(10);

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// What a damaged copy may be given in the middle: numbers that break a sum.
const NUMBERS: [&str; 8] = [
    "99999999999999999999999999999",
    "-9223372036854775808",
    "9223372036854775807",
    "4294967296",
    "1e999",
    "-1e308",
    "0.0000000000000000000000001",
    "nan",
];

/// A damaged copy of `base`, from one to eight damages.
fn damage(rng: &mut Rng, base: &[u8]) -> Vec<u8> {
    let mut out = base.to_vec();
    for _ in 0..=rng.below(8) {
        let at = rng.below(out.len() + 1);
        match rng.below(8) {
            0 if !out.is_empty() => {
                let i = at.min(out.len() - 1);
                out[i] ^= 1 << rng.below(8);
            }
            1 => {
                let n = rng.below(16);
                for _ in 0..n {
                    out.insert(at.min(out.len()), rng.next() as u8);
                }
            }
            2 => out.truncate(at),
            3 if !out.is_empty() => {
                let end = (at + rng.below(64)).min(out.len());
                out.drain(at.min(end)..end);
            }
            4 if !out.is_empty() => {
                let end = (at + rng.below(200)).min(out.len());
                let piece = out[at.min(end)..end].to_vec();
                for _ in 0..=rng.below(20) {
                    out.splice(at.min(out.len())..at.min(out.len()), piece.clone());
                }
            }
            5 => {
                let number = NUMBERS[rng.below(NUMBERS.len())];
                out.splice(at.min(out.len())..at.min(out.len()), number.bytes());
            }
            6 => {
                let n = rng.below(2000);
                out.splice(
                    at.min(out.len())..at.min(out.len()),
                    std::iter::repeat_n(0, n),
                );
            }
            _ => {
                let digits = vec![b'9'; 1 + rng.below(1500)];
                out.splice(at.min(out.len())..at.min(out.len()), digits);
            }
        }
    }
    out
}

/// Runs `read` over the damaged copies of every sample, with the time limit for each.
fn hold(name: &str, samples: &[&str], read: impl Fn(&[u8])) {
    let mut rng = Rng(name
        .bytes()
        .fold(SEED, |h, b| h.rotate_left(5) ^ u64::from(b)));
    for (n, sample) in samples.iter().enumerate() {
        for round in 0..ROUNDS {
            let copy = damage(&mut rng, sample.as_bytes());
            let start = Instant::now();
            let done = caught(|| read(&copy));
            let tag = format!("{name} #{n} round {round} ({})", short_hash(&copy));
            assert!(done.is_some(), "{tag}: Panic");
            assert!(start.elapsed() < LIMIT, "{tag}: Slow");
        }
    }
}

const PROGRAMS: [&str; 3] = [
    "%\n(MACH3 drilling)\nG21 G90 G17 G40 G49 G80\nT1 M6\nS12000 M3\nG0 X0 Y0 Z5\nG81 X10 Y10 Z-5 R2 F100\nX20 Y10\nG80\nG0 Z5\nM5\nM30\n%\n",
    "(linuxcnc)\no100 sub\nG1 X#1 Y#2 F200\no100 endsub\nG21 G90 G17 G54\nT2 M6\nS9000 M3\nG0 Z5\nG41 D2\nG1 X5 Y0 F300\no100 call [10] [10]\nG83 X10 Y10 Z-8 R2 Q2 F120\nG76 P1.5 Z-10 I1 J0.3 K0.4\nG80\nG40\nM5\nM2\n",
    "$H\nG21 G90 G94 G54\nM3 S1000\nG0 X0 Y0\nG2 X10 Y0 I5 J0 F100\nG3 X0 Y0 I-5 J0\nG82 X5 Y5 Z-3 R2 P0.5 F100\nG80\nG42 D1\nG10 L2 P1 X10\nG1 X10 Y0 F200\nG40\nM5\nM30\n",
];

#[test]
fn a_program_with_damage_and_huge_numbers_is_read_and_analysed_without_a_panic() {
    hold("gcode", &PROGRAMS, |bytes| {
        if let Ok(lines) = program_lines(bytes) {
            analyse(&lines);
        }
        let _ = lines_of_bytes(bytes);
    });
}

#[test]
fn every_file_of_settings_and_tools_survives_the_same_damage() {
    hold("tools", &[include_str!("../examples/tools.txt")], |b| {
        let _ = eh3d_phoenix_cnc::tools::ToolTable::parse(&String::from_utf8_lossy(b));
    });
    hold("rack", &[include_str!("../examples/atc.txt")], |b| {
        let _ = eh3d_phoenix_cnc::atc::RackTable::parse(&String::from_utf8_lossy(b));
    });
    hold("motion", &[include_str!("../examples/motion.txt")], |b| {
        let _ = eh3d_phoenix_cnc::motioncfg::MotionCfg::parse(&String::from_utf8_lossy(b));
    });
    hold("post", &[include_str!("../examples/post.txt")], |b| {
        let _ = eh3d_phoenix_cnc::post::Post::parse(&String::from_utf8_lossy(b));
    });
    hold(
        "materials",
        &[include_str!("../examples/materials.txt")],
        |b| {
            let _ = eh3d_phoenix_cnc::materials::parse_library(&String::from_utf8_lossy(b));
        },
    );
    hold(
        "settings",
        &["lang = en\nrapid = 5000\nfeed = 400\ntravel_x = 0,300\n"],
        |b| {
            let _ = eh3d_phoenix_cnc::settings::Settings::parse(&String::from_utf8_lossy(b));
        },
    );
    hold(
        "tuning",
        &["accel = 120\nsim_speed = 2\nqueue_pause = 5\n"],
        |b| {
            let _ = eh3d_phoenix_cnc::tuning::Tuning::parse(&String::from_utf8_lossy(b));
        },
    );
    hold("macros", &["[start]\nG21\nM3 S1000\n[stop]\nM5\n"], |b| {
        let _ = eh3d_phoenix_cnc::macros::Library::parse(&String::from_utf8_lossy(b), 100);
    });
    hold(
        "heightmap",
        &["0,0,0.01\n10,0,0.02\n0,10,-0.01\n10,10,0\n"],
        |b| {
            let _ = eh3d_phoenix_cnc::heightmap::HeightMap::parse(&String::from_utf8_lossy(b));
        },
    );
}

const DRAWINGS: [(Format, &str); 3] = [
    (
        Format::Svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"100mm\" height=\"50mm\" viewBox=\"0 0 100 50\"><g transform=\"translate(5 5) rotate(10)\"><path d=\"M0 0 L10 0 C 12 0 14 5 10 10 A5 5 0 0 1 0 10 Z\"/><rect x=\"1\" y=\"1\" width=\"4\" height=\"4\" rx=\"1\"/><circle cx=\"20\" cy=\"20\" r=\"3\"/></g></svg>\n",
    ),
    (
        Format::Dxf,
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLINE\n10\n0\n20\n0\n11\n10\n21\n0\n0\nLWPOLYLINE\n90\n3\n70\n1\n10\n0\n20\n0\n42\n0.5\n10\n5\n20\n0\n10\n5\n20\n5\n0\nCIRCLE\n10\n3\n20\n3\n40\n2\n0\nENDSEC\n0\nEOF\n",
    ),
    (
        Format::Hpgl,
        "IN;SP1;PU0,0;PD400,0,400,400,0,400,0,0;PU100,100;CI50;AA200,200,90;PU;\n",
    ),
];

#[test]
fn every_drawing_survives_the_same_damage_and_the_cut_of_its_limits() {
    let cfg = ImportCfg::default();
    for (format, text) in DRAWINGS {
        hold(&format!("{format:?}"), &[text], |b| {
            let _ = import::read(format, b, &cfg);
        });
    }
}

#[test]
fn the_files_of_a_board_survive_the_same_damage() {
    let (import_cfg, pcb_cfg) = (ImportCfg::default(), PcbCfg::default());
    let ask = eh3d_phoenix_cnc::pcb::Ask::default();
    hold(
        "gerber",
        &["%FSLAX24Y24*%\n%MOMM*%\n%ADD10C,0.2*%\nD10*\nX0Y0D02*\nX100000Y0D01*\nX100000Y100000D01*\nM02*\n"],
        |b| {
            let _ = eh3d_phoenix_cnc::pcb::import_bytes("a.gtl", b, &import_cfg, &pcb_cfg, &ask);
        },
    );
    hold(
        "excellon",
        &["M48\nMETRIC,TZ\nT1C0.8\n%\nT1\nX1.0Y1.0\nX5.0Y5.0\nM30\n"],
        |b| {
            let _ = eh3d_phoenix_cnc::pcb::import_bytes("a.drl", b, &import_cfg, &pcb_cfg, &ask);
        },
    );
}

#[test]
fn a_time_limit_of_nothing_stops_a_long_drawing_with_the_code_of_the_limit() {
    let mut text = String::from("IN;SP1;\n");
    for i in 0..60_000 {
        text.push_str(&format!(
            "PU{},0;PD{},40,{},80;\n",
            i % 900,
            i % 900,
            i % 900
        ));
    }
    let cfg = ImportCfg {
        max_ms: 0,
        max_points: 10_000_000,
        ..ImportCfg::default()
    };
    let got = import::read(Format::Hpgl, text.as_bytes(), &cfg);
    assert_eq!(got.err(), Some(Fail::TooSlow));
    assert!(Fail::ALL.contains(&Fail::TooSlow));
    for lang in ["en", "es", "de", "fr", "it", "ja", "zh", "pt"] {
        assert!(!Fail::TooSlow.text(lang).is_empty(), "{lang}");
    }
}

#[test]
fn a_file_at_the_default_limits_is_read_inside_the_time_limit_of_the_motion_file() {
    let cfg = ImportCfg::default();
    // about 120 000 points of a plotter: well inside max_points, and the biggest of the three formats to read
    let mut hpgl = String::from("IN;SP1;PU0,0;PD");
    for i in 0..120_000 {
        hpgl.push_str(&format!("{},{},", i % 4000, (i * 7) % 4000));
    }
    hpgl.push_str("0,0;PU;\n");
    let mut dxf = String::from("0\nSECTION\n2\nENTITIES\n");
    for i in 0..40_000 {
        dxf.push_str(&format!(
            "0\nLINE\n10\n{}\n20\n0\n11\n{}\n21\n5\n",
            i % 900,
            i % 900 + 1
        ));
    }
    dxf.push_str("0\nENDSEC\n0\nEOF\n");
    let mut svg = String::from("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"500mm\" height=\"500mm\" viewBox=\"0 0 500 500\">");
    for i in 0..20_000 {
        svg.push_str(&format!(
            "<path d=\"M{} 0 L{} 10 L{} 20 Z\"/>",
            i % 400,
            i % 400 + 5,
            i % 400 + 2
        ));
    }
    svg.push_str("</svg>");
    let budget = Duration::from_millis(cfg.max_ms * 3);
    for (name, format, text) in [
        ("hpgl", Format::Hpgl, &hpgl),
        ("dxf", Format::Dxf, &dxf),
        ("svg", Format::Svg, &svg),
    ] {
        assert!(
            text.len() as u64 <= cfg.max_bytes,
            "{name}: the sample is over the byte limit"
        );
        let start = Instant::now();
        let got = import::read(format, text.as_bytes(), &cfg);
        assert!(
            start.elapsed() < budget,
            "{name}: Slow ({:?})",
            start.elapsed()
        );
        assert!(
            got.is_ok() || matches!(got, Err(Fail::TooSlow | Fail::TooManyPoints)),
            "{name}: {:?}",
            got.err()
        );
    }
}

#[test]
fn a_program_of_the_size_of_the_limit_is_read_and_checked_inside_the_limit() {
    let mut text = String::from("G21 G90 G17\n");
    for i in 0..100_000 {
        text.push_str(&format!("G1 X{} Y{} Z-1 F300\n", i % 300, (i * 3) % 200));
    }
    let start = Instant::now();
    let lines = program_lines(text.as_bytes()).expect("a plain program is read");
    assert_eq!(lines.len(), 100_001);
    let _ = eh3d_phoenix_cnc::gcode::toolpath(&lines);
    let _ = eh3d_phoenix_cnc::lint::lint(&lines, &eh3d_phoenix_cnc::lint::LintCfg::default());
    assert!(
        start.elapsed() < Duration::from_secs(60),
        "Slow ({:?})",
        start.elapsed()
    );
}

#[test]
fn the_drill_files_of_the_owner_are_read_when_the_folder_is_named_and_nothing_otherwise() {
    let Some(folder) = std::env::var_os("EH3D_DRILL_SAMPLES") else {
        return;
    };
    let (import_cfg, pcb_cfg) = (ImportCfg::default(), PcbCfg::default());
    let ask = eh3d_phoenix_cnc::pcb::Ask::default();
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let mut read = 0usize;
    for entry in entries.flatten().take(500) {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() || meta.len() > 4 << 20 {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let start = Instant::now();
        let done = caught(|| {
            eh3d_phoenix_cnc::pcb::import_bytes("a.drl", &bytes, &import_cfg, &pcb_cfg, &ask)
        });
        let tag = format!("sample ({})", short_hash(&bytes));
        assert!(done.is_some(), "{tag}: Panic");
        assert!(start.elapsed() < LIMIT, "{tag}: Slow");
        read += 1;
    }
    println!("drill samples read: {read}");
}
