// =============================================================================
// EH3D-PHOENIX-CNC - src/drillarray.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The wizard of the drill array: a grid of holes of one depth, made as a program (`--drill-array`). The numbers are the keys `array_*` of the
//! motion file and the wizard is off until `drill_array = on` is written there. It makes text and nothing else: it moves nothing, it starts
//! no program, and what it makes is checked by the same checks as any program. The holes are taken row by row, the direction turning at each row, so
//! the tool does not travel back across the grid; it goes up to the safe height between two holes, and no hole is deeper than the depth asked for.
//! The count of holes is bounded before anything is made, and a number that cannot be used makes nothing instead of a guess.

use crate::motioncfg::ArrayCfg;
use crate::words::{say, Msg};

/// Why nothing was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fail {
    /// The wizard is switched off in the motion file.
    Off,
    /// A number is not usable (not a finite number, or outside what a hole can be).
    Numbers,
    /// The grid has more holes than `max_holes`.
    TooMany { holes: u64, max: u64 },
}

impl Fail {
    /// The words for the failure, in the language.
    pub fn text(&self, lang: &str) -> String {
        match *self {
            Fail::Off => say::<&str>(lang, Msg::ArrayOff, &[]),
            Fail::Numbers => say::<&str>(lang, Msg::ArrayNumbers, &[]),
            Fail::TooMany { holes, max } => say(
                lang,
                Msg::ArrayTooMany,
                &[holes.to_string(), max.to_string()],
            ),
        }
    }
}

/// A number the way G-code takes it: at most three decimals, no trailing zeros, and no minus sign in front of a zero.
fn num(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".to_string()
    } else {
        s.to_string()
    }
}

/// Whether every number of the configuration can be used for a hole.
fn usable(c: &ArrayCfg) -> bool {
    let finite = [
        c.pitch_x_mm,
        c.pitch_y_mm,
        c.start_x_mm,
        c.start_y_mm,
        c.depth_mm,
        c.safe_z_mm,
        c.feed_mm_min,
        c.rpm,
    ]
    .iter()
    .all(|v| v.is_finite());
    finite
        && c.columns >= 1
        && c.rows >= 1
        && c.max_holes >= 1
        && c.pitch_x_mm > 0.0
        && c.pitch_y_mm > 0.0
        && c.depth_mm > 0.0
        && c.depth_mm <= 1000.0
        && c.safe_z_mm > 0.0
        && c.safe_z_mm <= 1000.0
        && c.feed_mm_min > 0.0
        && c.rpm >= 0.0
}

/// How many holes the grid has.
pub fn holes(c: &ArrayCfg) -> u64 {
    u64::from(c.columns) * u64::from(c.rows)
}

/// The program of the grid, line by line. Nothing is made when the wizard is off, when a number cannot be used or when the grid has more holes than
/// the limit. The first hole is at the start position and the grid grows towards +X and +Y.
pub fn make(c: &ArrayCfg) -> Result<Vec<String>, Fail> {
    if !c.enabled {
        return Err(Fail::Off);
    }
    if !usable(c) {
        return Err(Fail::Numbers);
    }
    let total = holes(c);
    if total > u64::from(c.max_holes) {
        return Err(Fail::TooMany {
            holes: total,
            max: u64::from(c.max_holes),
        });
    }
    let safe = num(c.safe_z_mm);
    let mut out = vec![
        format!("(drill array {} x {}, {} holes)", c.columns, c.rows, total),
        "G21".to_string(),
        "G90 G17".to_string(),
        format!("G0 Z{safe}"),
    ];
    let spindle = c.rpm > 0.0;
    if spindle {
        out.push(format!("M3 S{}", num(c.rpm)));
    }
    for row in 0..c.rows {
        let y = num(c.start_y_mm + f64::from(row) * c.pitch_y_mm);
        for step in 0..c.columns {
            let col = if row.is_multiple_of(2) {
                step
            } else {
                c.columns - 1 - step
            };
            let x = num(c.start_x_mm + f64::from(col) * c.pitch_x_mm);
            out.push(format!("G0 X{x} Y{y}"));
            out.push(format!("G1 Z-{} F{}", num(c.depth_mm), num(c.feed_mm_min)));
            out.push(format!("G0 Z{safe}"));
        }
    }
    if spindle {
        out.push("M5".to_string());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::LANGS;

    fn on() -> ArrayCfg {
        ArrayCfg {
            enabled: true,
            ..ArrayCfg::default()
        }
    }

    /// The value after a letter in a line, when there is one.
    fn word(line: &str, letter: char) -> Option<f64> {
        line.split_whitespace().find_map(|w| {
            let mut ch = w.chars();
            (ch.next() == Some(letter))
                .then(|| ch.as_str().parse::<f64>().ok())
                .flatten()
        })
    }

    #[test]
    fn the_wizard_is_off_until_the_file_switches_it_on() {
        assert!(!ArrayCfg::default().enabled);
        assert_eq!(make(&ArrayCfg::default()), Err(Fail::Off));
        assert!(make(&on()).is_ok());
        assert_ne!(
            Fail::Off.text("en"),
            Fail::Numbers.text("en"),
            "each failure says its own words"
        );
    }

    #[test]
    fn a_grid_of_four_by_three_goes_row_by_row_turning_at_each_row() {
        let p = make(&on()).unwrap();
        // the header, the units, the distances, the safe height, then three lines for each of the twelve holes
        assert_eq!(p.len(), 4 + 12 * 3);
        assert_eq!(p[0], "(drill array 4 x 3, 12 holes)");
        assert_eq!(&p[1..4], ["G21", "G90 G17", "G0 Z5"]);
        let at: Vec<&str> = p
            .iter()
            .map(String::as_str)
            .filter(|l| l.starts_with("G0 X"))
            .collect();
        assert_eq!(at[0], "G0 X0 Y0");
        assert_eq!(at[3], "G0 X30 Y0");
        assert_eq!(
            at[4], "G0 X30 Y10",
            "the next row starts where the last one ended"
        );
        assert_eq!(at[7], "G0 X0 Y10");
        assert_eq!(at[8], "G0 X0 Y20");
        assert_eq!(at[11], "G0 X30 Y20");
        assert!(p.iter().any(|l| l == "G1 Z-2 F100"));
        assert!(
            !p.iter().any(|l| l.starts_with("M3") || l == "M5"),
            "no spindle unless a speed is given"
        );
    }

    #[test]
    fn the_spindle_is_started_and_stopped_only_when_a_speed_is_given() {
        let p = make(&ArrayCfg {
            rpm: 9000.0,
            ..on()
        })
        .unwrap();
        assert_eq!(p[4], "M3 S9000");
        assert_eq!(p.last().map(String::as_str), Some("M5"));
        assert_eq!(p.len(), 4 + 12 * 3 + 2);
    }

    #[test]
    fn the_start_and_the_pitch_move_the_grid_and_the_numbers_are_written_plainly() {
        let p = make(&ArrayCfg {
            columns: 2,
            rows: 2,
            pitch_x_mm: 2.54,
            pitch_y_mm: 0.1,
            start_x_mm: -1.25,
            start_y_mm: 10.0,
            depth_mm: 1.6,
            feed_mm_min: 120.5,
            ..on()
        })
        .unwrap();
        let at: Vec<&str> = p
            .iter()
            .map(String::as_str)
            .filter(|l| l.starts_with("G0 X"))
            .collect();
        assert_eq!(
            at,
            [
                "G0 X-1.25 Y10",
                "G0 X1.29 Y10",
                "G0 X1.29 Y10.1",
                "G0 X-1.25 Y10.1"
            ]
        );
        assert!(p.iter().any(|l| l == "G1 Z-1.6 F120.5"));
        // no minus sign in front of a zero, no trailing zeros
        assert_eq!(num(-0.0004), "0");
        assert_eq!(num(5.0), "5");
        assert_eq!(num(0.0), "0");
        assert_eq!(num(-2.5), "-2.5");
        assert_eq!(num(100.0), "100");
    }

    #[test]
    fn a_grid_with_more_holes_than_the_limit_makes_nothing_and_the_count_cannot_overflow() {
        let c = ArrayCfg {
            columns: 60,
            rows: 50,
            max_holes: 2500,
            ..on()
        };
        assert_eq!(holes(&c), 3000);
        assert_eq!(
            make(&c),
            Err(Fail::TooMany {
                holes: 3000,
                max: 2500
            })
        );
        assert!(
            make(&ArrayCfg { columns: 50, ..c }).is_ok(),
            "2500 holes is the limit and it is allowed"
        );
        let huge = ArrayCfg {
            columns: u32::MAX,
            rows: u32::MAX,
            ..on()
        };
        assert_eq!(holes(&huge), u64::from(u32::MAX) * u64::from(u32::MAX));
        assert!(matches!(make(&huge), Err(Fail::TooMany { .. })));
    }

    #[test]
    fn a_number_that_cannot_be_used_makes_nothing() {
        let bad = [
            ArrayCfg { columns: 0, ..on() },
            ArrayCfg { rows: 0, ..on() },
            ArrayCfg {
                max_holes: 0,
                ..on()
            },
            ArrayCfg {
                pitch_x_mm: 0.0,
                ..on()
            },
            ArrayCfg {
                pitch_y_mm: -1.0,
                ..on()
            },
            ArrayCfg {
                pitch_x_mm: f64::NAN,
                ..on()
            },
            ArrayCfg {
                start_x_mm: f64::INFINITY,
                ..on()
            },
            ArrayCfg {
                start_y_mm: f64::NEG_INFINITY,
                ..on()
            },
            ArrayCfg {
                depth_mm: 0.0,
                ..on()
            },
            ArrayCfg {
                depth_mm: -2.0,
                ..on()
            },
            ArrayCfg {
                depth_mm: 1000.5,
                ..on()
            },
            ArrayCfg {
                safe_z_mm: 0.0,
                ..on()
            },
            ArrayCfg {
                safe_z_mm: f64::NAN,
                ..on()
            },
            ArrayCfg {
                feed_mm_min: 0.0,
                ..on()
            },
            ArrayCfg { rpm: -1.0, ..on() },
            ArrayCfg {
                rpm: f64::NAN,
                ..on()
            },
        ];
        for c in bad {
            assert_eq!(make(&c), Err(Fail::Numbers), "{c:?}");
        }
        // a failure of the numbers is said before the count of holes, whatever the count is
        assert_eq!(
            make(&ArrayCfg {
                columns: u32::MAX,
                rows: u32::MAX,
                depth_mm: 0.0,
                ..on()
            }),
            Err(Fail::Numbers)
        );
    }

    #[test]
    fn the_failures_are_told_in_the_eight_languages_with_no_hole_left() {
        let all = [
            Fail::Off,
            Fail::Numbers,
            Fail::TooMany {
                holes: 3000,
                max: 2500,
            },
        ];
        for f in all {
            for l in LANGS {
                let t = f.text(l);
                assert!(!t.is_empty() && !t.contains('{'), "{f:?} {l}: {t}");
            }
            assert_ne!(f.text("es"), f.text("en"), "{f:?}");
            assert_ne!(f.text("ja"), f.text("en"), "{f:?}");
        }
        let t = Fail::TooMany {
            holes: 3000,
            max: 2500,
        }
        .text("de");
        assert!(t.contains("3000") && t.contains("2500"), "{t}");
    }

    #[test]
    fn what_it_makes_is_taken_by_the_guard_and_never_goes_deeper_than_asked_from_a_fixed_seed() {
        let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = move || {
            seed ^= seed >> 12;
            seed ^= seed << 25;
            seed ^= seed >> 27;
            seed.wrapping_mul(0x2545_F491_4F6C_DD1D)
        };
        for _ in 0..500 {
            let c = ArrayCfg {
                enabled: true,
                columns: (next() % 12) as u32 + 1,
                rows: (next() % 12) as u32 + 1,
                pitch_x_mm: (next() % 4000) as f64 / 100.0 + 0.01,
                pitch_y_mm: (next() % 4000) as f64 / 100.0 + 0.01,
                start_x_mm: (next() % 20001) as f64 / 100.0 - 100.0,
                start_y_mm: (next() % 20001) as f64 / 100.0 - 100.0,
                depth_mm: (next() % 5000) as f64 / 100.0 + 0.01,
                safe_z_mm: (next() % 5000) as f64 / 100.0 + 0.1,
                feed_mm_min: (next() % 3000) as f64 + 1.0,
                rpm: if next().is_multiple_of(2) {
                    0.0
                } else {
                    (next() % 30000) as f64 + 1.0
                },
                max_holes: 2500,
            };
            let p = make(&c).unwrap();
            let n = holes(&c) as usize;
            let spindle = usize::from(c.rpm > 0.0) * 2;
            assert_eq!(p.len(), 4 + 3 * n + spindle, "{c:?}");
            let xs: Vec<f64> = p
                .iter()
                .filter_map(|l| l.starts_with("G0 X").then(|| word(l, 'X')).flatten())
                .collect();
            assert_eq!(xs.len(), n);
            let last_x = c.start_x_mm + f64::from(c.columns - 1) * c.pitch_x_mm;
            for x in &xs {
                assert!(
                    *x >= c.start_x_mm - 0.001 && *x <= last_x + 0.001,
                    "{x} {c:?}"
                );
            }
            for line in &p {
                // every line that moves is one the guard knows as a move, and the plunge goes down by the depth and never more
                if let Some(rest) = line.strip_prefix("G1 Z-") {
                    let z: f64 = rest.split_whitespace().next().unwrap().parse().unwrap();
                    assert!((z - c.depth_mm).abs() < 0.0006, "{line} {c:?}");
                }
                if line.starts_with("G0") || line.starts_with("G1") {
                    assert!(crate::guard::line_motion(line), "{line}");
                }
            }
            // the tool is up between two holes: the line before each hole's XY move is the safe height
            for (i, line) in p.iter().enumerate() {
                if line.starts_with("G0 X") {
                    assert!(
                        p[i - 1].starts_with("G0 Z") || p[i - 1].starts_with("M3"),
                        "{line} after {}",
                        p[i - 1]
                    );
                }
            }
        }
    }
}
