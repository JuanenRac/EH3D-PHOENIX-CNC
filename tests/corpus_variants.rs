//! The ten damaged copies of a small file, given to every reader of a file of the program: the programs of a mill (Mach3, LinuxCNC and GRBL dialects, with canned drilling cycles, cutter
//! compensation, subroutines and a tool change), the files of settings and of tools, the drawings and the boards, and the command line. A copy is empty, cut in half, cut to ten bytes,
//! filled with NUL bytes, followed by garbage, given a UTF-8 byte order mark, written with CR LF, written as UTF-16 of either order or in Latin-1. What is asked of a reader: no panic, no loop
//! (ten seconds a copy), a refusal with a code that is always the same for a program in UTF-16, and the same program read for a byte order mark or CR LF. Every sample is in the test: no file,
//! no private data. The same ten copies of the private samples are held to the same rules in `private_corpus.rs`.

#[allow(dead_code)]
mod corpus_helper;

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use corpus_helper::{
    analyse, caught, label, mutate, program_fault, short_hash, Variant, ALL, TIME_LIMIT,
};
use eh3d_phoenix_cnc::cli::Options;
use eh3d_phoenix_cnc::cli_tools::run_in;
use eh3d_phoenix_cnc::gcode::{lines_of_bytes, program_lines, read_preview, REFUSED_UTF16};
use eh3d_phoenix_cnc::import::{self, Format};
use eh3d_phoenix_cnc::motioncfg::{ImportCfg, PcbCfg};
use eh3d_phoenix_cnc::settings::Settings;

/// A program of a Mach3 mill: a drilling cycle (G81), a tool change and the percent signs of a file for a controller.
const MACH3: &str = "%\n(MACH3 drilling)\nG21 G90 G17 G40 G49 G80\nT1 M6\nS12000 M3\nG0 X0 Y0 Z5\nG81 X10 Y10 Z-5 R2 F100\nX20 Y10\nG80\nG0 Z5\nM5\nM30\n%\n";

/// A program of LinuxCNC: a subroutine, a parameter, cutter compensation and a peck drilling cycle (G83).
const LINUXCNC: &str = "(linuxcnc with a subroutine)\no100 sub\nG1 X#1 Y#2 F200\no100 endsub\nG21 G90 G17 G54\nT2 M6\nS9000 M3\nG0 Z5\nG41 D2\nG1 X5 Y0 F300\no100 call [10] [10]\nG83 X10 Y10 Z-8 R2 Q2 F120\nG80\nG40\nM5\nM2\n";

/// A program of GRBL: a line for the controller, a dwell drilling cycle (G82) and cutter compensation on the other side.
const GRBL: &str = "$H\nG21 G90 G94 G54\nM3 S1000\nG0 X0 Y0\nG82 X5 Y5 Z-3 R2 P0.5 F100\nG80\nG42 D1\nG1 X10 Y0 F200\nG40\nM5\nM30\n";

/// The three programs and their names for a message.
fn programs() -> [(&'static str, &'static str); 3] {
    [("mach3", MACH3), ("linuxcnc", LINUXCNC), ("grbl", GRBL)]
}

/// A file of its own in the temporary folder, removed when the test is over.
struct Temp(PathBuf);

impl Temp {
    fn new(bytes: &[u8]) -> Temp {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "phoenix-cnc-corpus-{}-{}.nc",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::write(&path, bytes).unwrap();
        Temp(path)
    }

    fn arg(&self) -> String {
        self.0.to_string_lossy().to_string()
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn lines(text: &str) -> Vec<String> {
    text.lines().map(str::to_string).collect()
}

#[test]
fn every_program_of_a_mill_holds_the_ten_damaged_copies() {
    for (name, text) in programs() {
        let original = lines(text);
        for variant in ALL {
            let copy = mutate(text.as_bytes(), variant);
            let tag = label(variant, name, &copy);
            let start = Instant::now();
            let got = caught(|| program_lines(&copy)).unwrap_or_else(|| panic!("{tag}: Panic"));
            if let Some(fault) = program_fault(variant, &original, &got) {
                panic!("{tag}: {fault}");
            }
            if let Ok(read) = &got {
                assert!(
                    caught(|| analyse(read)).is_some(),
                    "{tag}: Panic in an analysis"
                );
            }
            assert!(start.elapsed() < TIME_LIMIT, "{tag}: Slow");
        }
    }
}

#[test]
fn a_program_in_utf16_is_refused_with_a_stable_code_and_never_read_as_an_empty_one() {
    for (name, text) in programs() {
        for variant in [Variant::Utf16Le, Variant::Utf16Be] {
            let copy = mutate(text.as_bytes(), variant);
            let tag = label(variant, name, &copy);
            assert_eq!(program_lines(&copy), Err(REFUSED_UTF16), "{tag}");
        }
    }
    assert_eq!(REFUSED_UTF16, "utf16");
}

#[test]
fn the_mark_of_a_utf8_file_is_not_a_character_of_the_first_line() {
    for (name, text) in programs() {
        let copy = mutate(text.as_bytes(), Variant::BomUtf8);
        let tag = label(Variant::BomUtf8, name, &copy);
        let read = lines_of_bytes(&copy);
        assert_eq!(read, lines(text), "{tag}");
        assert!(!read[0].starts_with('\u{ef}'), "{tag}");
        // a mark in the middle of the file is not one: it stays where it is
        let mut inside = text.as_bytes().to_vec();
        inside.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        assert_eq!(
            lines_of_bytes(&inside).last().map(String::len),
            Some(6),
            "{tag}"
        );
    }
}

#[test]
fn a_program_in_latin1_is_read_byte_by_byte_as_the_program_always_did() {
    for (name, text) in programs() {
        let copy = mutate(text.as_bytes(), Variant::Latin1);
        let tag = label(Variant::Latin1, name, &copy);
        let read = program_lines(&copy).unwrap_or_else(|code| panic!("{tag}: {code}"));
        assert!(read.last().is_some_and(|l| l.contains('\u{e9}')), "{tag}");
    }
}

#[test]
fn the_command_line_holds_the_ten_damaged_copies_of_a_program() {
    let tools: [&[&str]; 7] = [
        &["--times"],
        &["--convert", "in"],
        &["--format", "generic"],
        &["--offsets"],
        &["--holder"],
        &["--life"],
        &["--lookahead"],
    ];
    let settings = Settings::default();
    for (name, text) in programs() {
        for variant in ALL {
            let copy = mutate(text.as_bytes(), variant);
            let tag = label(variant, name, &copy);
            let file = Temp::new(&copy);
            for tool in tools {
                let mut args: Vec<String> = tool.iter().map(|a| a.to_string()).collect();
                args.push(file.arg());
                let options = Options::parse(args).unwrap_or_else(|e| panic!("{tag}: {e}"));
                let start = Instant::now();
                let done = caught(|| run_in(&options, &settings))
                    .unwrap_or_else(|| panic!("{tag}: Panic in {}", tool[0]));
                assert!(
                    (0..=2).contains(&done.code),
                    "{tag}: exit code {} in {}",
                    done.code,
                    tool[0]
                );
                assert!(start.elapsed() < TIME_LIMIT, "{tag}: Slow in {}", tool[0]);
                if matches!(variant, Variant::Utf16Le | Variant::Utf16Be) {
                    assert_eq!(done.code, 2, "{tag}: {} reads a program in UTF-16", tool[0]);
                    assert!(done.err.contains(REFUSED_UTF16), "{tag}: {}", tool[0]);
                }
            }
        }
    }
}

#[test]
fn a_mark_or_cr_lf_changes_nothing_of_what_the_command_line_prints() {
    let settings = Settings::default();
    for (name, text) in programs() {
        let run = |bytes: &[u8]| {
            let file = Temp::new(bytes);
            let path = file.arg();
            let options =
                Options::parse(["--convert", "in", path.as_str()].map(String::from)).unwrap();
            run_in(&options, &settings)
        };
        let plain = run(text.as_bytes());
        for variant in [Variant::BomUtf8, Variant::Crlf] {
            let copy = mutate(text.as_bytes(), variant);
            let tag = label(variant, name, &copy);
            let same = run(&copy);
            assert_eq!(
                (same.out, same.code),
                (plain.out.clone(), plain.code),
                "{tag}"
            );
        }
    }
}

#[test]
fn the_preview_of_a_program_holds_the_ten_damaged_copies() {
    for (name, text) in programs() {
        let plain = {
            let file = Temp::new(text.as_bytes());
            read_preview(&file.0)
                .expect("a preview of the sample")
                .moves
        };
        for variant in ALL {
            let copy = mutate(text.as_bytes(), variant);
            let tag = label(variant, name, &copy);
            let file = Temp::new(&copy);
            let start = Instant::now();
            let preview =
                caught(|| read_preview(&file.0)).unwrap_or_else(|| panic!("{tag}: Panic"));
            assert!(start.elapsed() < TIME_LIMIT, "{tag}: Slow");
            match variant {
                Variant::Utf16Le | Variant::Utf16Be => assert!(preview.is_none(), "{tag}"),
                Variant::BomUtf8 | Variant::Crlf => {
                    assert_eq!(preview.map(|p| p.moves), Some(plain), "{tag}");
                }
                Variant::Empty => assert_eq!(preview.map(|p| p.moves), Some(0), "{tag}"),
                _ => assert!(preview.is_some(), "{tag}"),
            }
        }
    }
}

/// The files of settings and of tools of the program, from the examples of the repository: what reads each one from the text of a file (the programs read a file as text with the lossy decoding).
type Reader = (&'static str, &'static str, fn(&str, &str) -> bool);

/// A reader with its name and its sample, the function a plain closure becomes where it is given.
fn reader(name: &'static str, sample: &'static str, same: fn(&str, &str) -> bool) -> Reader {
    (name, sample, same)
}

/// Whether two texts are read as the same thing by a reader of a file of the operator.
fn readers() -> Vec<Reader> {
    vec![
        reader("tools", include_str!("../examples/tools.txt"), |a, b| {
            eh3d_phoenix_cnc::tools::ToolTable::parse(a)
                == eh3d_phoenix_cnc::tools::ToolTable::parse(b)
        }),
        reader("rack", include_str!("../examples/atc.txt"), |a, b| {
            eh3d_phoenix_cnc::atc::RackTable::parse(a) == eh3d_phoenix_cnc::atc::RackTable::parse(b)
        }),
        reader("motion", include_str!("../examples/motion.txt"), |a, b| {
            eh3d_phoenix_cnc::motioncfg::MotionCfg::parse(a)
                == eh3d_phoenix_cnc::motioncfg::MotionCfg::parse(b)
        }),
        reader("post", include_str!("../examples/post.txt"), |a, b| {
            eh3d_phoenix_cnc::post::Post::parse(a) == eh3d_phoenix_cnc::post::Post::parse(b)
        }),
        reader(
            "materials",
            include_str!("../examples/materials.txt"),
            |a, b| {
                eh3d_phoenix_cnc::materials::parse_library(a)
                    == eh3d_phoenix_cnc::materials::parse_library(b)
            },
        ),
        reader(
            "settings",
            "lang = en\nrapid = 5000\nfeed = 400\n",
            |a, b| Settings::parse(a) == Settings::parse(b),
        ),
        reader(
            "tuning",
            "accel = 120\nsim_speed = 2\nqueue_pause = 5\n",
            |a, b| {
                eh3d_phoenix_cnc::tuning::Tuning::parse(a)
                    == eh3d_phoenix_cnc::tuning::Tuning::parse(b)
            },
        ),
        reader("macros", "[start]\nG21\nM3 S1000\n[stop]\nM5\n", |a, b| {
            eh3d_phoenix_cnc::macros::Library::parse(a, 100)
                == eh3d_phoenix_cnc::macros::Library::parse(b, 100)
        }),
        reader("format", "MAX_LINE = 33\nPercent = No\n", |a, b| {
            let (x, y) = (
                eh3d_phoenix_cnc::postcheck::Profile::from_text(a, "x"),
                eh3d_phoenix_cnc::postcheck::Profile::from_text(b, "x"),
            );
            x.is_ok() == y.is_ok()
        }),
    ]
}

#[test]
fn every_file_of_settings_holds_the_ten_damaged_copies_and_a_mark_changes_nothing() {
    for (name, text, same) in readers() {
        for variant in ALL {
            let copy = mutate(text.as_bytes(), variant);
            let tag = label(variant, name, &copy);
            let decoded = String::from_utf8_lossy(&copy).to_string();
            let start = Instant::now();
            let whole =
                caught(|| same(&decoded, &decoded)).unwrap_or_else(|| panic!("{tag}: Panic"));
            assert!(whole, "{tag}: a file is not read the same twice");
            assert!(start.elapsed() < TIME_LIMIT, "{tag}: Slow");
            if variant == Variant::BomUtf8 {
                assert!(
                    same(&decoded, text),
                    "{tag}: the mark of UTF-8 changes what is read"
                );
            }
        }
    }
}

/// A drawing in each of the formats of the importers.
fn drawings() -> [(&'static str, Format, &'static str); 3] {
    [
        (
            "svg",
            Format::Svg,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"100mm\" height=\"50mm\" viewBox=\"0 0 100 50\"><path d=\"M0 0 L10 0 L10 10 Z\"/></svg>\n",
        ),
        (
            "dxf",
            Format::Dxf,
            "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLINE\n10\n0\n20\n0\n11\n10\n21\n0\n0\nENDSEC\n0\nEOF\n",
        ),
        (
            "hpgl",
            Format::Hpgl,
            "IN;SP1;PU0,0;PD400,0,400,400,0,400,0,0;PU;\n",
        ),
    ]
}

#[test]
fn every_drawing_holds_the_ten_damaged_copies() {
    let cfg = ImportCfg::default();
    for (name, format, text) in drawings() {
        let plain = import::read(format, text.as_bytes(), &cfg).expect("the sample is read");
        assert!(!plain.paths.is_empty(), "{name}");
        for variant in ALL {
            let copy = mutate(text.as_bytes(), variant);
            let tag = label(variant, name, &copy);
            let start = Instant::now();
            let read = caught(|| import::read(format, &copy, &cfg))
                .unwrap_or_else(|| panic!("{tag}: Panic"));
            assert!(start.elapsed() < TIME_LIMIT, "{tag}: Slow");
            match (variant, read) {
                (Variant::BomUtf8 | Variant::Crlf, Ok(drawing)) => {
                    assert_eq!(drawing.paths.len(), plain.paths.len(), "{tag}");
                }
                (Variant::BomUtf8 | Variant::Crlf, Err(_)) => panic!("{tag}: a drawing is refused"),
                (Variant::Utf16Le | Variant::Utf16Be, Ok(drawing)) if format != Format::Hpgl => {
                    assert!(
                        drawing.paths.is_empty(),
                        "{tag}: a drawing in UTF-16 gives paths"
                    );
                }
                _ => {}
            }
        }
    }
}

#[test]
fn a_mark_does_not_hide_the_format_of_a_drawing_that_is_known_by_how_it_starts() {
    for (name, format, text) in drawings() {
        let copy = mutate(text.as_bytes(), Variant::BomUtf8);
        let tag = label(Variant::BomUtf8, name, &copy);
        assert_eq!(
            Format::detect("drawing", &copy),
            Format::detect("drawing", text.as_bytes()),
            "{tag}"
        );
        if format != Format::Hpgl {
            assert_eq!(Format::detect("drawing", &copy), Some(format), "{tag}");
        }
    }
}

#[test]
fn the_files_of_a_board_hold_the_ten_damaged_copies() {
    let boards: [(&str, &str, &str); 2] = [
        (
            "gerber",
            "a.gtl",
            "%FSLAX24Y24*%\n%MOMM*%\n%ADD10C,0.2*%\nD10*\nX0Y0D02*\nX100000Y0D01*\nX100000Y100000D01*\nM02*\n",
        ),
        (
            "excellon",
            "a.drl",
            "M48\nMETRIC,TZ\nT1C0.8\n%\nT1\nX1.0Y1.0\nX5.0Y5.0\nM30\n",
        ),
    ];
    let (import_cfg, pcb_cfg) = (ImportCfg::default(), PcbCfg::default());
    let ask = eh3d_phoenix_cnc::pcb::Ask::default();
    for (name, file, text) in boards {
        for variant in ALL {
            let copy = mutate(text.as_bytes(), variant);
            let tag = label(variant, name, &copy);
            let start = Instant::now();
            let done = caught(|| {
                eh3d_phoenix_cnc::pcb::import_bytes(file, &copy, &import_cfg, &pcb_cfg, &ask)
            });
            assert!(done.is_some(), "{tag}: Panic");
            assert!(start.elapsed() < TIME_LIMIT, "{tag}: Slow");
        }
    }
}

#[test]
fn a_failure_is_told_with_the_variant_a_code_and_a_hash_and_never_a_name() {
    let copy = mutate(MACH3.as_bytes(), Variant::Utf16Le);
    let said = label(Variant::Utf16Le, "mach3", &copy);
    assert!(said.starts_with("utf16le: mach3 ("), "{said}");
    assert_eq!(said.len(), "utf16le: mach3 (".len() + 8 + 1, "{said}");
    assert_ne!(short_hash(&copy), short_hash(MACH3.as_bytes()));
}
