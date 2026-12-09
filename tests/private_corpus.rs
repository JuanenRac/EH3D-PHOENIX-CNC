// =============================================================================
// EH3D-PHOENIX-CNC - tests/private_corpus.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Tests with a private folder of sample files: programs of other mills (LinuxCNC and others), files of settings of other controllers and the damaged copies made from them. They are marked
//! `#[ignore]` and do nothing when the environment variable `EH3D_CORPUS` is missing, so the CI never runs them; run them on a computer that has the folder:
//!
//! ```text
//! EH3D_CORPUS=<the folder> cargo test --test private_corpus -- --ignored --nocapture
//! ```
//!
//! The samples are never copied into the repository, and a failure never names a file: it shows the variant, a stable code and a short hash of the bytes. What is asked of a reader is the
//! same as in `corpus_variants.rs`: no panic, no loop (ten seconds a file), a program in UTF-16 refused with the same code and a UTF-8 byte order mark that is not part of the first line.
//! With the folder named, a test that reads no sample, or meets a file it cannot read, fails; with `EH3D_CORPUS_REQUIRED` set, a missing folder fails too.

#[allow(dead_code)]
mod corpus_helper;

use std::path::Path;
use std::time::Instant;

use corpus_helper::{
    analyse, caught, files_in, label, mutate, program_fault, require_samples, root_or_skip,
    Variant, ALL, TIME_LIMIT,
};
use eh3d_phoenix_cnc::cli::Options;
use eh3d_phoenix_cnc::cli_tools::run_in;
use eh3d_phoenix_cnc::gcode::{program_lines, REFUSED_UTF16};
use eh3d_phoenix_cnc::import::{self, Format};
use eh3d_phoenix_cnc::motioncfg::ImportCfg;
use eh3d_phoenix_cnc::settings::Settings;

/// The largest file that is analysed or damaged in memory (the ten copies of a large file would take the memory of the computer for nothing).
const MAX_ANALYSED_BYTES: usize = 8 << 20;

/// The most originals that are damaged in memory.
const MAX_ORIGINALS: usize = 60;

/// What the programs of the folder are named by: the folders and the extensions of the programs of a mill.
const PROGRAM_EXTENSIONS: [&str; 3] = ["ngc", "nc", "gcode"];

/// The variant a damaged copy of the folder of the damaged files is, by the end of its name (`<name>__<variant>`).
fn variant_of(path: &Path) -> Option<Variant> {
    let stem = path.file_stem()?.to_str()?;
    let (_, tail) = stem.rsplit_once("__")?;
    ALL.into_iter().find(|variant| variant.name() == tail)
}

/// What a walk of the folder saw, to print without a name.
#[derive(Default)]
struct Count {
    read: usize,
    refused: usize,
    skipped: usize,
    unreadable: usize,
}

#[test]
#[ignore = "needs EH3D_CORPUS"]
fn the_programs_of_other_mills_hold_the_ten_damaged_copies() {
    let Some(root) = root_or_skip("the_programs_of_other_mills_hold_the_ten_damaged_copies") else {
        return;
    };
    let mut count = Count::default();
    let mut originals = 0;
    for ext in PROGRAM_EXTENSIONS {
        for file in files_in(&root, "cnc", ext) {
            if originals >= MAX_ORIGINALS {
                break;
            }
            let Ok(bytes) = std::fs::read(file) else {
                count.unreadable += 1;
                continue;
            };
            if bytes.len() > MAX_ANALYSED_BYTES {
                count.skipped += 1;
                continue;
            }
            originals += 1;
            // the copies are asked to keep the lines of the original only when the original is UTF-8 with no mark: a file in a code page is read byte by byte, and a copy of it with
            // a mark or in CR LF is the same bytes in another coding, so only the rest is asked of it
            let exact =
                std::str::from_utf8(&bytes).is_ok() && !bytes.starts_with(&[0xEF, 0xBB, 0xBF]);
            let Ok(original) = program_lines(&bytes) else {
                count.refused += 1;
                continue;
            };
            let tag = label(Variant::Empty, "original", &bytes);
            let start = Instant::now();
            assert!(
                caught(|| analyse(&original)).is_some(),
                "{tag}: Panic in an analysis"
            );
            assert!(start.elapsed() < TIME_LIMIT, "{tag}: Slow");
            count.read += 1;
            for variant in ALL {
                let copy = mutate(&bytes, variant);
                let tag = label(variant, "copy", &copy);
                let start = Instant::now();
                let got = caught(|| program_lines(&copy)).unwrap_or_else(|| panic!("{tag}: Panic"));
                // a copy that is not UTF-8 any more is read byte by byte, so only a sample in ASCII keeps its lines in it
                let adds = matches!(variant, Variant::Latin1 | Variant::TrailingGarbage);
                if exact && (bytes.is_ascii() || !adds) {
                    if let Some(fault) = program_fault(variant, &original, &got) {
                        panic!("{tag}: {fault}");
                    }
                } else if matches!(variant, Variant::Utf16Le | Variant::Utf16Be) {
                    assert!(
                        matches!(got, Err(REFUSED_UTF16)),
                        "{tag}: not refused as UTF-16"
                    );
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
    println!(
        "programs: {} read with their ten copies, {} refused, {} skipped, 0 panics",
        count.read, count.refused, count.skipped
    );
    require_samples(
        "the_programs_of_other_mills_hold_the_ten_damaged_copies",
        count.read + count.refused,
        count.unreadable,
    );
}

#[test]
#[ignore = "needs EH3D_CORPUS"]
fn the_damaged_programs_of_the_folder_are_read_or_refused_as_their_variant_says() {
    let Some(root) = root_or_skip(
        "the_damaged_programs_of_the_folder_are_read_or_refused_as_their_variant_says",
    ) else {
        return;
    };
    let settings = Settings::default();
    let mut count = Count::default();
    for ext in PROGRAM_EXTENSIONS {
        for file in files_in(&root, &format!("rechazo_generados/{ext}"), ext) {
            let Ok(bytes) = std::fs::read(&file) else {
                count.unreadable += 1;
                continue;
            };
            let Some(variant) = variant_of(&file) else {
                count.skipped += 1;
                continue;
            };
            let tag = label(variant, ext, &bytes);
            let start = Instant::now();
            let got = caught(|| program_lines(&bytes)).unwrap_or_else(|| panic!("{tag}: Panic"));
            match (variant, &got) {
                (Variant::Utf16Le | Variant::Utf16Be, Err(REFUSED_UTF16)) => count.refused += 1,
                (Variant::Utf16Le | Variant::Utf16Be, _) => panic!("{tag}: not refused as UTF-16"),
                (_, Err(code)) => panic!("{tag}: refused with {code}"),
                (Variant::Empty, Ok(lines)) => {
                    assert!(lines.is_empty(), "{tag}: an empty file has lines");
                    count.read += 1;
                }
                (Variant::BomUtf8, Ok(lines)) => {
                    assert!(
                        lines
                            .first()
                            .is_none_or(|first| !first.starts_with('\u{ef}')),
                        "{tag}: the mark is part of the first line"
                    );
                    count.read += 1;
                }
                (_, Ok(_)) => count.read += 1,
            }
            if let Ok(lines) = &got {
                if bytes.len() <= MAX_ANALYSED_BYTES {
                    assert!(
                        caught(|| analyse(lines)).is_some(),
                        "{tag}: Panic in an analysis"
                    );
                }
            }
            // the command line, on the file where it is: only the code of the exit and the time are looked at
            if bytes.len() <= MAX_ANALYSED_BYTES {
                let args = ["--times".to_string(), file.to_string_lossy().to_string()];
                let options = Options::parse(args).unwrap_or_else(|_| panic!("{tag}: options"));
                let done = caught(|| run_in(&options, &settings))
                    .unwrap_or_else(|| panic!("{tag}: Panic in the command line"));
                assert!(
                    (0..=2).contains(&done.code),
                    "{tag}: exit code {}",
                    done.code
                );
                if matches!(variant, Variant::Utf16Le | Variant::Utf16Be) {
                    assert_eq!(done.code, 2, "{tag}: the command line reads UTF-16");
                }
            }
            assert!(start.elapsed() < TIME_LIMIT, "{tag}: Slow");
        }
    }
    println!(
        "damaged programs: {} read, {} refused as UTF-16, {} skipped, 0 panics",
        count.read, count.refused, count.skipped
    );
    require_samples(
        "the_damaged_programs_of_the_folder_are_read_or_refused_as_their_variant_says",
        count.read + count.refused,
        count.unreadable,
    );
}

#[test]
#[ignore = "needs EH3D_CORPUS"]
fn the_files_of_settings_of_other_controllers_never_panic_and_a_mark_changes_nothing() {
    let Some(root) = root_or_skip(
        "the_files_of_settings_of_other_controllers_never_panic_and_a_mark_changes_nothing",
    ) else {
        return;
    };
    let mut count = Count::default();
    let folders = ["cnc", "rechazo_generados/cfg"];
    for folder in folders {
        for file in files_in(&root, folder, "cfg") {
            let Ok(bytes) = std::fs::read(&file) else {
                count.unreadable += 1;
                continue;
            };
            if bytes.len() > MAX_ANALYSED_BYTES {
                count.skipped += 1;
                continue;
            }
            let variant = variant_of(&file).unwrap_or(Variant::Empty);
            let tag = label(variant, "cfg", &bytes);
            let text = String::from_utf8_lossy(&bytes).to_string();
            let start = Instant::now();
            let read = caught(|| {
                let marked = format!("\u{feff}{text}");
                // each reader of a file of the operator gives the same for a text and for the text with the mark of UTF-8 in front
                assert_eq!(
                    eh3d_phoenix_cnc::motioncfg::MotionCfg::parse(&text),
                    eh3d_phoenix_cnc::motioncfg::MotionCfg::parse(&marked)
                );
                let _ = Settings::parse(&text);
                let _ = eh3d_phoenix_cnc::tuning::Tuning::parse(&text);
                let _ = eh3d_phoenix_cnc::tools::ToolTable::parse(&text);
                let _ = eh3d_phoenix_cnc::atc::RackTable::parse(&text);
                let _ = eh3d_phoenix_cnc::post::Post::parse(&text);
                let _ = eh3d_phoenix_cnc::macros::Library::parse(&text, 100);
                let _ = eh3d_phoenix_cnc::materials::parse_library(&text);
            });
            assert!(
                read.is_some(),
                "{tag}: Panic or a mark that changes what is read"
            );
            assert!(start.elapsed() < TIME_LIMIT, "{tag}: Slow");
            count.read += 1;
        }
    }
    println!(
        "settings: {} read, {} skipped, 0 panics",
        count.read, count.skipped
    );
    require_samples(
        "the_files_of_settings_of_other_controllers_never_panic_and_a_mark_changes_nothing",
        count.read + count.refused,
        count.unreadable,
    );
}

#[test]
#[ignore = "needs EH3D_CORPUS"]
fn the_damaged_drawings_of_the_folder_never_panic() {
    let Some(root) = root_or_skip("the_damaged_drawings_of_the_folder_never_panic") else {
        return;
    };
    let cfg = ImportCfg::default();
    let mut count = Count::default();
    for (ext, format) in [("dxf", Format::Dxf), ("svg", Format::Svg)] {
        for file in files_in(&root, &format!("rechazo_generados/{ext}"), ext) {
            let Ok(bytes) = std::fs::read(&file) else {
                count.unreadable += 1;
                continue;
            };
            let variant = variant_of(&file).unwrap_or(Variant::Empty);
            let tag = label(variant, ext, &bytes);
            let start = Instant::now();
            let read = caught(|| import::read(format, &bytes, &cfg))
                .unwrap_or_else(|| panic!("{tag}: Panic"));
            assert!(start.elapsed() < TIME_LIMIT, "{tag}: Slow");
            if read.is_ok() {
                count.read += 1;
            } else {
                count.refused += 1;
            }
        }
    }
    println!(
        "drawings: {} read, {} refused, {} skipped, 0 panics",
        count.read, count.refused, count.skipped
    );
    require_samples(
        "the_damaged_drawings_of_the_folder_never_panic",
        count.read + count.refused,
        count.unreadable,
    );
}
