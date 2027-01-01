// =============================================================================
// EH3D-PHOENIX-CNC - src/pockets.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The wizards of the pockets: a rectangular one (`--pocket-rect`) and a round one (`--pocket-round`), each made as a program. The numbers are the keys
//! `rect_*` and `round_*` of the motion file and each wizard is off until `pocket_rect = on` or `pocket_round = on` is written there. They make
//! text and nothing else: they move nothing, they start no program, and what they make is checked by the same checks as any program.
//!
//! The floor is cleared in rings from the outside in, the first ring at the wall minus the radius of the tool, so the centre of the tool never goes
//! beyond the pocket; the rings are a stepover apart (never more than the tool) and the last one is shrunk to the middle, so no island is left.
//! The depth is reached in passes of at most `step` and the tool goes up to the safe height between two passes. The number of rings (summed over the
//! passes) is bounded before anything is made, and a number that cannot be used, or a tool that does not fit, makes nothing instead of a guess.

use crate::motioncfg::{RectCfg, RoundCfg};
use crate::words::{say, Msg};

/// Which pocket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Rect,
    Round,
}

/// Why nothing was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fail {
    /// The wizard is switched off in the motion file.
    Off(Shape),
    /// A number is not usable (not a finite number, or outside what a pocket can be).
    Numbers,
    /// The tool is as wide as the pocket or wider, or the stepover is more than the tool.
    ToolTooBig,
    /// The pocket needs more rings than `max_ops`.
    TooMany { ops: u64, max: u64 },
}

impl Fail {
    /// The words for the failure, in the language.
    pub fn text(&self, lang: &str) -> String {
        match *self {
            Fail::Off(Shape::Rect) => say::<&str>(lang, Msg::PocketRectOff, &[]),
            Fail::Off(Shape::Round) => say::<&str>(lang, Msg::PocketRoundOff, &[]),
            Fail::Numbers => say::<&str>(lang, Msg::PocketNumbers, &[]),
            Fail::ToolTooBig => say::<&str>(lang, Msg::PocketToolTooBig, &[]),
            Fail::TooMany { ops, max } => say(
                lang,
                Msg::PocketTooMany,
                &[ops.to_string(), max.to_string()],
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

/// The numbers the two pockets share.
#[derive(Debug, Clone, Copy)]
struct Common {
    depth: f64,
    step: f64,
    tool: f64,
    stepover: f64,
    safe: f64,
    feed: f64,
    plunge: f64,
    rpm: f64,
    max_ops: u32,
}

fn pos_ok(v: f64) -> bool {
    v.is_finite() && v.abs() <= 100_000.0
}

fn size_ok(v: f64) -> bool {
    v.is_finite() && v > 0.0 && v <= 100_000.0
}

fn common_ok(c: &Common) -> bool {
    [
        c.depth, c.step, c.tool, c.stepover, c.safe, c.feed, c.plunge, c.rpm,
    ]
    .iter()
    .all(|v| v.is_finite())
        && c.depth > 0.0
        && c.depth <= 1000.0
        && c.step > 0.0
        && c.tool > 0.0
        && c.stepover > 0.0
        && c.safe > 0.0
        && c.safe <= 1000.0
        && c.feed > 0.0
        && c.plunge > 0.0
        && c.rpm >= 0.0
        && c.max_ops >= 1
}

/// How many passes reach the depth: each takes at most `step`, the last takes what is left.
fn passes(c: &Common) -> f64 {
    ((c.depth / c.step) - 1e-9).ceil().max(1.0)
}

/// How many rings one pass makes when the centre of the tool can go `reach` mm in from the middle line of the narrowest side.
fn rings(reach: f64, c: &Common) -> f64 {
    ((reach / c.stepover) - 1e-9).ceil().max(0.0) + 1.0
}

/// Whether the count of rings is inside the limit; the count is made in floating point so it cannot overflow.
fn within(rings: f64, c: &Common) -> Result<u64, Fail> {
    let total = rings * passes(c);
    let max = u64::from(c.max_ops);
    if total > f64::from(c.max_ops) {
        return Err(Fail::TooMany {
            ops: total as u64,
            max,
        });
    }
    Ok(total as u64)
}

/// The depth of the pass `p` (from 0): `step` more each time and never more than the depth.
fn pass_depth(p: u64, c: &Common) -> f64 {
    ((p + 1) as f64 * c.step).min(c.depth)
}

fn header(what: &str, c: &Common) -> Vec<String> {
    let mut out = vec![
        format!("({what}, depth {})", num(c.depth)),
        "G21".to_string(),
        // the plane of the arcs is said: a G18 left from before would turn the circle of a round pocket
        "G90 G17".to_string(),
        format!("G0 Z{}", num(c.safe)),
    ];
    if c.rpm > 0.0 {
        out.push(format!("M3 S{}", num(c.rpm)));
    }
    out
}

/// Where the tool is in the plane, so a move to the same place is not written.
struct Cursor {
    at: Option<(String, String)>,
}

impl Cursor {
    fn go(&mut self, out: &mut Vec<String>, x: f64, y: f64, feed: f64) {
        let here = (num(x), num(y));
        if self.at.as_ref() == Some(&here) {
            return;
        }
        out.push(format!("G1 X{} Y{} F{}", here.0, here.1, num(feed)));
        self.at = Some(here);
    }
}

/// The program of the rectangular pocket. Nothing is made when the wizard is off, when a number cannot be used, when the tool does not fit or
/// when the rings are more than the limit.
pub fn make_rect(c: &RectCfg) -> Result<Vec<String>, Fail> {
    if !c.enabled {
        return Err(Fail::Off(Shape::Rect));
    }
    let k = Common {
        depth: c.depth_mm,
        step: c.step_mm,
        tool: c.tool_mm,
        stepover: c.stepover_mm,
        safe: c.safe_z_mm,
        feed: c.feed_mm_min,
        plunge: c.plunge_mm_min,
        rpm: c.rpm,
        max_ops: c.max_ops,
    };
    if !(pos_ok(c.x_mm)
        && pos_ok(c.y_mm)
        && size_ok(c.width_mm)
        && size_ok(c.height_mm)
        && common_ok(&k))
    {
        return Err(Fail::Numbers);
    }
    let narrow = c.width_mm.min(c.height_mm);
    if c.tool_mm >= narrow || c.stepover_mm > c.tool_mm {
        return Err(Fail::ToolTooBig);
    }
    let r = c.tool_mm / 2.0;
    let n_rings = rings(narrow / 2.0 - r, &k);
    within(n_rings, &k)?;
    let (cx, cy) = (c.x_mm + c.width_mm / 2.0, c.y_mm + c.height_mm / 2.0);
    let half = |side: f64, ring: u64| (side / 2.0 - r - ring as f64 * k.stepover).max(0.0);
    let mut out = header(
        &format!(
            "rectangular pocket {} x {} at {}, {}",
            num(c.width_mm),
            num(c.height_mm),
            num(c.x_mm),
            num(c.y_mm)
        ),
        &k,
    );
    for pass in 0..passes(&k) as u64 {
        let mut cur = Cursor { at: None };
        let (hx, hy) = (half(c.width_mm, 0), half(c.height_mm, 0));
        out.push(format!("G0 X{} Y{}", num(cx - hx), num(cy - hy)));
        out.push(format!(
            "G1 Z-{} F{}",
            num(pass_depth(pass, &k)),
            num(k.plunge)
        ));
        cur.at = Some((num(cx - hx), num(cy - hy)));
        for ring in 0..n_rings as u64 {
            let (hx, hy) = (half(c.width_mm, ring), half(c.height_mm, ring));
            cur.go(&mut out, cx - hx, cy - hy, k.feed);
            cur.go(&mut out, cx + hx, cy - hy, k.feed);
            cur.go(&mut out, cx + hx, cy + hy, k.feed);
            cur.go(&mut out, cx - hx, cy + hy, k.feed);
            cur.go(&mut out, cx - hx, cy - hy, k.feed);
        }
        out.push(format!("G0 Z{}", num(k.safe)));
    }
    if k.rpm > 0.0 {
        out.push("M5".to_string());
    }
    Ok(out)
}

/// The program of the round pocket, with the same refusals as the rectangular one. Each ring is a full circle with the centre of the pocket as its
/// centre, counter-clockwise, starting on the +X side.
pub fn make_round(c: &RoundCfg) -> Result<Vec<String>, Fail> {
    if !c.enabled {
        return Err(Fail::Off(Shape::Round));
    }
    let k = Common {
        depth: c.depth_mm,
        step: c.step_mm,
        tool: c.tool_mm,
        stepover: c.stepover_mm,
        safe: c.safe_z_mm,
        feed: c.feed_mm_min,
        plunge: c.plunge_mm_min,
        rpm: c.rpm,
        max_ops: c.max_ops,
    };
    if !(pos_ok(c.x_mm) && pos_ok(c.y_mm) && size_ok(c.diameter_mm) && common_ok(&k)) {
        return Err(Fail::Numbers);
    }
    if c.tool_mm >= c.diameter_mm || c.stepover_mm > c.tool_mm {
        return Err(Fail::ToolTooBig);
    }
    let r = c.tool_mm / 2.0;
    let reach = c.diameter_mm / 2.0 - r;
    let n_rings = rings(reach, &k);
    within(n_rings, &k)?;
    let radius = |ring: u64| (reach - ring as f64 * k.stepover).max(0.0);
    let mut out = header(
        &format!(
            "round pocket diameter {} at {}, {}",
            num(c.diameter_mm),
            num(c.x_mm),
            num(c.y_mm)
        ),
        &k,
    );
    for pass in 0..passes(&k) as u64 {
        let mut cur = Cursor { at: None };
        out.push(format!("G0 X{} Y{}", num(c.x_mm + radius(0)), num(c.y_mm)));
        out.push(format!(
            "G1 Z-{} F{}",
            num(pass_depth(pass, &k)),
            num(k.plunge)
        ));
        cur.at = Some((num(c.x_mm + radius(0)), num(c.y_mm)));
        for ring in 0..n_rings as u64 {
            let rho = radius(ring);
            cur.go(&mut out, c.x_mm + rho, c.y_mm, k.feed);
            if num(rho) != "0" {
                out.push(format!(
                    "G3 X{} Y{} I{} J0 F{}",
                    num(c.x_mm + rho),
                    num(c.y_mm),
                    num(-rho),
                    num(k.feed)
                ));
            }
        }
        out.push(format!("G0 Z{}", num(k.safe)));
    }
    if k.rpm > 0.0 {
        out.push("M5".to_string());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::LANGS;

    fn rect() -> RectCfg {
        RectCfg {
            enabled: true,
            ..RectCfg::default()
        }
    }

    fn round() -> RoundCfg {
        RoundCfg {
            enabled: true,
            ..RoundCfg::default()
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

    fn xy(p: &[String]) -> Vec<(f64, f64)> {
        p.iter()
            .filter_map(|l| Some((word(l, 'X')?, word(l, 'Y')?)))
            .collect()
    }

    #[test]
    fn both_wizards_are_off_until_the_file_switches_them_on() {
        assert!(!RectCfg::default().enabled && !RoundCfg::default().enabled);
        assert_eq!(make_rect(&RectCfg::default()), Err(Fail::Off(Shape::Rect)));
        assert_eq!(
            make_round(&RoundCfg::default()),
            Err(Fail::Off(Shape::Round))
        );
        assert!(make_rect(&rect()).is_ok() && make_round(&round()).is_ok());
        assert_ne!(
            Fail::Off(Shape::Rect).text("en"),
            Fail::Off(Shape::Round).text("en")
        );
    }

    #[test]
    fn the_rectangular_pocket_goes_ring_by_ring_inside_the_walls_and_pass_by_pass_to_the_depth() {
        // 40 x 25, tool 6, stepover 3, depth 3 in passes of 1: rings at 3 mm from the walls, then 6 and 9 and 12, and the middle line
        let p = make_rect(&rect()).unwrap();
        assert_eq!(p[0], "(rectangular pocket 40 x 25 at 0, 0, depth 3)");
        assert_eq!(&p[1..4], ["G21", "G90 G17", "G0 Z5"]);
        assert_eq!(make_round(&round()).unwrap()[2], "G90 G17");
        let plunges: Vec<&str> = p
            .iter()
            .map(String::as_str)
            .filter(|l| l.starts_with("G1 Z"))
            .collect();
        assert_eq!(plunges, ["G1 Z-1 F150", "G1 Z-2 F150", "G1 Z-3 F150"]);
        assert_eq!(
            p[4], "G0 X3 Y3",
            "the first ring starts at the wall plus the radius"
        );
        let first_pass: Vec<(f64, f64)> = xy(&p[4..]).into_iter().take(20).collect();
        assert!(first_pass.contains(&(37.0, 3.0)));
        assert!(first_pass.contains(&(37.0, 22.0)));
        // 5 rings by 3 passes
        assert_eq!(p.iter().filter(|l| l.starts_with("G0 Z5")).count(), 1 + 3);
        // the tool never goes outside the walls minus its radius
        for (x, y) in xy(&p) {
            assert!(
                (3.0..=37.0).contains(&x) && (3.0..=22.0).contains(&y),
                "{x} {y}"
            );
        }
        // and the middle is reached: the last ring is the line along the middle of the long side
        assert!(p.iter().any(|l| l == "G1 X25 Y12.5 F600"));
        assert!(p.iter().any(|l| l == "G1 X15 Y12.5 F600"));
    }

    #[test]
    fn the_spindle_and_the_last_pass_take_what_is_left() {
        let p = make_rect(&RectCfg {
            rpm: 12000.0,
            depth_mm: 2.5,
            step_mm: 1.0,
            ..rect()
        })
        .unwrap();
        assert_eq!(p[4], "M3 S12000");
        assert_eq!(p.last().map(String::as_str), Some("M5"));
        let plunges: Vec<&str> = p
            .iter()
            .map(String::as_str)
            .filter(|l| l.starts_with("G1 Z"))
            .collect();
        assert_eq!(plunges, ["G1 Z-1 F150", "G1 Z-2 F150", "G1 Z-2.5 F150"]);
        // a step bigger than the depth is one pass at the depth
        let one = make_rect(&RectCfg {
            step_mm: 10.0,
            ..rect()
        })
        .unwrap();
        assert_eq!(one.iter().filter(|l| l.starts_with("G1 Z")).count(), 1);
        assert!(one.iter().any(|l| l == "G1 Z-3 F150"));
        // a step that divides the depth in floating point does not make a sliver pass
        let sliver = make_rect(&RectCfg {
            depth_mm: 0.9,
            step_mm: 0.3,
            ..rect()
        })
        .unwrap();
        assert_eq!(sliver.iter().filter(|l| l.starts_with("G1 Z")).count(), 3);
    }

    #[test]
    fn a_pocket_a_hair_wider_than_the_tool_is_one_line_and_never_leaves_an_island() {
        let p = make_rect(&RectCfg {
            width_mm: 6.5,
            height_mm: 30.0,
            depth_mm: 1.0,
            ..rect()
        })
        .unwrap();
        for (x, _) in xy(&p) {
            assert!((3.0..=3.5).contains(&x), "{x}");
        }
        // every ring is a stepover from the last, the last is the middle, so the floor between is within a tool of a path
        let round_one = make_round(&RoundCfg {
            diameter_mm: 6.01,
            depth_mm: 1.0,
            ..round()
        })
        .unwrap();
        assert!(round_one.iter().any(|l| l.starts_with("G3")));
    }

    #[test]
    fn the_round_pocket_is_full_circles_from_the_outside_in_down_to_the_middle() {
        let p = make_round(&RoundCfg {
            x_mm: 10.0,
            y_mm: -5.0,
            depth_mm: 1.0,
            ..round()
        })
        .unwrap();
        assert_eq!(p[0], "(round pocket diameter 30 at 10, -5, depth 1)");
        assert_eq!(
            p[4], "G0 X22 Y-5",
            "the first circle is the radius of the pocket minus the radius of the tool"
        );
        assert!(p.iter().any(|l| l == "G3 X22 Y-5 I-12 J0 F600"));
        assert!(p.iter().any(|l| l == "G3 X19 Y-5 I-9 J0 F600"));
        assert!(
            p.iter().any(|l| l == "G1 X10 Y-5 F600"),
            "the last ring is the middle"
        );
        assert!(
            !p.iter().any(|l| l.starts_with("G3 X10 ")),
            "a circle of no size is not written"
        );
        // 5 rings (12, 9, 6, 3, 0) of one pass
        assert_eq!(p.iter().filter(|l| l.starts_with("G3")).count(), 4);
    }

    #[test]
    fn a_tool_that_does_not_fit_or_a_stepover_wider_than_the_tool_makes_nothing() {
        for c in [
            RectCfg {
                tool_mm: 25.0,
                stepover_mm: 3.0,
                ..rect()
            },
            RectCfg {
                tool_mm: 40.0,
                ..rect()
            },
            RectCfg {
                stepover_mm: 6.5,
                ..rect()
            },
        ] {
            assert_eq!(make_rect(&c), Err(Fail::ToolTooBig), "{c:?}");
        }
        for c in [
            RoundCfg {
                tool_mm: 30.0,
                ..round()
            },
            RoundCfg {
                tool_mm: 31.0,
                ..round()
            },
            RoundCfg {
                stepover_mm: 7.0,
                ..round()
            },
        ] {
            assert_eq!(make_round(&c), Err(Fail::ToolTooBig), "{c:?}");
        }
        // a stepover equal to the tool is allowed
        assert!(make_rect(&RectCfg {
            stepover_mm: 6.0,
            ..rect()
        })
        .is_ok());
    }

    #[test]
    fn a_number_that_cannot_be_used_makes_nothing() {
        let nan = f64::NAN;
        let inf = f64::INFINITY;
        let bad_rect = [
            RectCfg {
                x_mm: nan,
                ..rect()
            },
            RectCfg {
                y_mm: inf,
                ..rect()
            },
            RectCfg {
                x_mm: 100_000.5,
                ..rect()
            },
            RectCfg {
                width_mm: 0.0,
                ..rect()
            },
            RectCfg {
                height_mm: -3.0,
                ..rect()
            },
            RectCfg {
                width_mm: inf,
                ..rect()
            },
            RectCfg {
                depth_mm: 0.0,
                ..rect()
            },
            RectCfg {
                depth_mm: 1000.5,
                ..rect()
            },
            RectCfg {
                step_mm: 0.0,
                ..rect()
            },
            RectCfg {
                step_mm: nan,
                ..rect()
            },
            RectCfg {
                tool_mm: 0.0,
                ..rect()
            },
            RectCfg {
                stepover_mm: -1.0,
                ..rect()
            },
            RectCfg {
                safe_z_mm: 0.0,
                ..rect()
            },
            RectCfg {
                feed_mm_min: 0.0,
                ..rect()
            },
            RectCfg {
                plunge_mm_min: nan,
                ..rect()
            },
            RectCfg {
                rpm: -1.0,
                ..rect()
            },
            RectCfg {
                max_ops: 0,
                ..rect()
            },
        ];
        for c in bad_rect {
            assert_eq!(make_rect(&c), Err(Fail::Numbers), "{c:?}");
        }
        let bad_round = [
            RoundCfg {
                x_mm: nan,
                ..round()
            },
            RoundCfg {
                diameter_mm: 0.0,
                ..round()
            },
            RoundCfg {
                diameter_mm: nan,
                ..round()
            },
            RoundCfg {
                depth_mm: -2.0,
                ..round()
            },
            RoundCfg {
                step_mm: 0.0,
                ..round()
            },
            RoundCfg {
                tool_mm: -6.0,
                ..round()
            },
            RoundCfg {
                stepover_mm: 0.0,
                ..round()
            },
            RoundCfg {
                feed_mm_min: -1.0,
                ..round()
            },
            RoundCfg {
                max_ops: 0,
                ..round()
            },
        ];
        for c in bad_round {
            assert_eq!(make_round(&c), Err(Fail::Numbers), "{c:?}");
        }
        // the numbers are said before the tool and before the count, whatever they are
        assert_eq!(
            make_rect(&RectCfg {
                tool_mm: 1e9,
                depth_mm: 0.0,
                ..rect()
            }),
            Err(Fail::Numbers)
        );
    }

    #[test]
    fn a_pocket_with_more_rings_than_the_limit_makes_nothing_and_the_count_cannot_overflow() {
        // 40 x 25, tool 6, stepover 3: 5 rings by 3 passes is 15
        assert!(make_rect(&RectCfg {
            max_ops: 15,
            ..rect()
        })
        .is_ok());
        assert_eq!(
            make_rect(&RectCfg {
                max_ops: 14,
                ..rect()
            }),
            Err(Fail::TooMany { ops: 15, max: 14 })
        );
        // the round one: 5 rings by 3 passes as well
        assert_eq!(
            make_round(&RoundCfg {
                max_ops: 14,
                ..round()
            }),
            Err(Fail::TooMany { ops: 15, max: 14 })
        );
        // the biggest pocket with the smallest steps does not overflow nor take a minute
        let huge = RectCfg {
            width_mm: 100_000.0,
            height_mm: 100_000.0,
            depth_mm: 1000.0,
            step_mm: 0.01,
            tool_mm: 0.02,
            stepover_mm: 0.01,
            ..rect()
        };
        assert!(matches!(make_rect(&huge), Err(Fail::TooMany { .. })));
        let huge = RoundCfg {
            diameter_mm: 100_000.0,
            depth_mm: 1000.0,
            step_mm: 0.01,
            tool_mm: 0.02,
            stepover_mm: 0.01,
            max_ops: 100_000,
            ..round()
        };
        assert!(matches!(make_round(&huge), Err(Fail::TooMany { .. })));
    }

    #[test]
    fn the_failures_are_told_in_the_eight_languages_with_no_hole_left() {
        let all = [
            Fail::Off(Shape::Rect),
            Fail::Off(Shape::Round),
            Fail::Numbers,
            Fail::ToolTooBig,
            Fail::TooMany { ops: 90, max: 10 },
        ];
        for f in all {
            for l in LANGS {
                let t = f.text(l);
                assert!(!t.is_empty() && !t.contains('{'), "{f:?} {l}: {t}");
            }
            assert_ne!(f.text("es"), f.text("en"), "{f:?}");
            assert_ne!(f.text("ja"), f.text("en"), "{f:?}");
        }
        let t = Fail::TooMany { ops: 90, max: 10 }.text("de");
        assert!(t.contains("90") && t.contains("10"), "{t}");
    }

    /// A small generator with a fixed seed.
    fn seeded(seed: u64) -> impl FnMut() -> u64 {
        let mut s = seed;
        move || {
            s ^= s >> 12;
            s ^= s << 25;
            s ^= s >> 27;
            s.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
    }

    #[test]
    fn what_the_rectangular_pocket_makes_stays_inside_the_walls_and_never_goes_deeper_than_asked_from_a_fixed_seed(
    ) {
        let mut next = seeded(0x1234_5678_9ABC_DEF1);
        let mut made = 0;
        for _ in 0..800 {
            let c = RectCfg {
                enabled: true,
                x_mm: (next() % 20001) as f64 / 100.0 - 100.0,
                y_mm: (next() % 20001) as f64 / 100.0 - 100.0,
                width_mm: (next() % 6000) as f64 / 100.0 + 0.5,
                height_mm: (next() % 6000) as f64 / 100.0 + 0.5,
                depth_mm: (next() % 3000) as f64 / 100.0 + 0.01,
                step_mm: (next() % 500) as f64 / 100.0 + 0.05,
                tool_mm: (next() % 800) as f64 / 100.0 + 0.1,
                stepover_mm: (next() % 800) as f64 / 100.0 + 0.1,
                safe_z_mm: (next() % 3000) as f64 / 100.0 + 0.1,
                feed_mm_min: (next() % 3000) as f64 + 1.0,
                plunge_mm_min: (next() % 500) as f64 + 1.0,
                rpm: if next().is_multiple_of(2) {
                    0.0
                } else {
                    9000.0
                },
                max_ops: 5000,
            };
            let Ok(p) = make_rect(&c) else {
                continue;
            };
            made += 1;
            let r = c.tool_mm / 2.0;
            for (x, y) in xy(&p) {
                assert!(
                    x >= c.x_mm + r - 0.001
                        && x <= c.x_mm + c.width_mm - r + 0.001
                        && y >= c.y_mm + r - 0.001
                        && y <= c.y_mm + c.height_mm - r + 0.001,
                    "{x} {y} {c:?}"
                );
            }
            let mut deepest: f64 = 0.0;
            for line in &p {
                if let Some(rest) = line.strip_prefix("G1 Z-") {
                    let z: f64 = rest.split_whitespace().next().unwrap().parse().unwrap();
                    deepest = deepest.max(z);
                    assert!(z <= c.depth_mm + 0.0006, "{line} {c:?}");
                }
                if line.starts_with("G0") || line.starts_with("G1") {
                    assert!(crate::guard::line_motion(line), "{line}");
                }
            }
            assert!((deepest - c.depth_mm).abs() < 0.0006, "{deepest} {c:?}");
            // every pass starts and ends at the safe height, so no XY move at depth is a travel move
            let ups = p.iter().filter(|l| l.starts_with("G0 Z")).count();
            let downs = p.iter().filter(|l| l.starts_with("G1 Z-")).count();
            assert_eq!(ups, downs + 1, "{c:?}");
        }
        assert!(made > 20, "the fixed seed makes enough pockets: {made}");
    }

    #[test]
    fn what_the_round_pocket_makes_stays_inside_the_circle_and_each_arc_is_a_full_circle_from_a_fixed_seed(
    ) {
        let mut next = seeded(0xDEAD_BEEF_0BAD_F00D);
        let mut made = 0;
        for _ in 0..800 {
            let c = RoundCfg {
                enabled: true,
                x_mm: (next() % 20001) as f64 / 100.0 - 100.0,
                y_mm: (next() % 20001) as f64 / 100.0 - 100.0,
                diameter_mm: (next() % 6000) as f64 / 100.0 + 0.5,
                depth_mm: (next() % 3000) as f64 / 100.0 + 0.01,
                step_mm: (next() % 500) as f64 / 100.0 + 0.05,
                tool_mm: (next() % 800) as f64 / 100.0 + 0.1,
                stepover_mm: (next() % 800) as f64 / 100.0 + 0.1,
                safe_z_mm: (next() % 3000) as f64 / 100.0 + 0.1,
                feed_mm_min: (next() % 3000) as f64 + 1.0,
                plunge_mm_min: (next() % 500) as f64 + 1.0,
                rpm: 0.0,
                max_ops: 5000,
            };
            let Ok(p) = make_round(&c) else {
                continue;
            };
            made += 1;
            let reach = c.diameter_mm / 2.0 - c.tool_mm / 2.0;
            for line in &p {
                if line.starts_with("G3") {
                    let (x, y) = (word(line, 'X').unwrap(), word(line, 'Y').unwrap());
                    let i = word(line, 'I').unwrap();
                    assert!((y - c.y_mm).abs() < 0.0006, "{line}");
                    assert!(
                        ((x - c.x_mm) + i).abs() < 0.0012 && i < 0.0,
                        "a circle round the centre: {line}"
                    );
                    assert!(-i <= reach + 0.001, "{line} {c:?}");
                } else if line.starts_with("G1 X") || line.starts_with("G0 X") {
                    let (x, y) = (word(line, 'X').unwrap(), word(line, 'Y').unwrap());
                    assert!(x >= c.x_mm - 0.001 && x <= c.x_mm + reach + 0.001, "{line}");
                    assert!((y - c.y_mm).abs() < 0.0006, "{line}");
                }
                if let Some(rest) = line.strip_prefix("G1 Z-") {
                    let z: f64 = rest.split_whitespace().next().unwrap().parse().unwrap();
                    assert!(z <= c.depth_mm + 0.0006, "{line}");
                }
                if line.starts_with("G0") || line.starts_with("G1") || line.starts_with("G3") {
                    assert!(crate::guard::line_motion(line), "{line}");
                }
            }
        }
        assert!(made > 20, "the fixed seed makes enough pockets: {made}");
    }
}
