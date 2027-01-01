// =============================================================================
// EH3D-PHOENIX-CNC - src/cli_tools.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The tools of the command line that read a program and print a text, with no window: `--convert` (millimetres and inches), `--times` (the time by kind
//! of move), `--offsets` (the `H` and the `D` against the table of tools), `--format` (the format a controller takes, one of the three of the program or a
//! profile file of the user), `--compare` (two programs), `--holder` (the tool holder against the material), `--life` (the wear of the tools pass by pass),
//! `--restart` (the program as it restarts from a line) and `--template` / `--templates` (the settings of a kind of machine). The work is in `units`,
//! `timesplit`, `offsets`, `postcheck`, `compare`, `holder`, `life`, `restart` and `templates`; this module reads the files, picks the language and the
//! settings, and makes the text and the exit code (0 clean, 1 something to read or the work not done, 2 wrong use), so the binary only prints what it is given. With `--out` what
//! a tool prints goes to a new file instead, and never over one that is there. Nothing is sent to a machine.

use std::io::Write;
use std::path::Path;

use crate::cli::Options;
use crate::params::Effective;
use crate::progcheck::{Finding, Level};
use crate::settings::Settings;
use crate::sim::Rates;
use crate::words::{say, Msg};

/// The most a program may be for these tools, in bytes.
pub const MAX_BYTES: u64 = 64 * 1024 * 1024;

/// What a tool prints and how it ends.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Outcome {
    /// What goes to the standard output.
    pub out: String,
    /// What goes to the standard error.
    pub err: String,
    /// The exit code of the suite: 0 clean, 1 a check was not passed (something to read) or the work could not be done, 2 the command line was used wrongly.
    pub code: i32,
}

impl Outcome {
    /// The work could not be done (a file that cannot be read, a refusal of the tool): exit code 1, and the reason.
    fn failed(why: String) -> Outcome {
        Outcome {
            out: String::new(),
            err: format!("phoenix-cnc: {why}\n"),
            code: 1,
        }
    }

    /// The command line was used wrongly (a name that does not exist, something it needs that is missing): exit code 2, and the reason.
    fn usage(why: String) -> Outcome {
        Outcome {
            code: 2,
            ..Outcome::failed(why)
        }
    }
}

/// Whether the options ask for one of these tools.
pub fn wanted(o: &Options) -> bool {
    o.convert.is_some()
        || o.compare.is_some()
        || o.times
        || o.offsets
        || o.format.is_some()
        || o.holder
        || o.life
        || o.restart.is_some()
        || o.lookahead
        || o.flatten
        || o.stock_sim
        || o.part_probe
        || o.autolevel.is_some()
        || o.import
        || o.post.is_some()
        || o.template.is_some()
        || o.templates
        || o.drill_array
        || o.pocket_rect
        || o.pocket_round
        || o.dialect_check.is_some()
        || o.feeds.is_some()
        || o.materials.is_some()
        || o.tools_export.is_some()
        || o.tools_import.is_some()
        || o.extents
        || o.tool_list
        || o.transform().is_some()
}

/// The lines of a program file: every byte is a character, so a file in any code page is read (as the report reads it).
pub fn read_lines(path: &Path) -> Result<Vec<String>, String> {
    read_lines_within(path, MAX_BYTES)
}

/// As [`read_lines`] with the limit of the caller: a file over it, a folder or a device is refused and not read into memory.
pub fn read_lines_within(path: &Path, limit: u64) -> Result<Vec<String>, String> {
    let read = if path.as_os_str() == "-" {
        read_input(std::io::stdin().lock(), limit)
    } else {
        crate::gcode::read_program_file(path, limit)
    };
    let bytes = read.map_err(|e| {
        if e.kind() == std::io::ErrorKind::InvalidData {
            format!("{} is too big", path.display())
        } else {
            format!("{}: {e}", path.display())
        }
    })?;
    crate::gcode::program_lines(&bytes).map_err(|code| {
        format!(
            "{}: not read ({code}: the file is text in UTF-16)",
            path.display()
        )
    })
}

/// The whole of an input of at most `limit` bytes; more is refused without being kept.
fn read_input(input: impl std::io::Read, limit: u64) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    input
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "too big",
        ));
    }
    Ok(bytes)
}

fn texts(findings: &[Finding], lang: &str) -> String {
    findings
        .iter()
        .map(|f| format!("{}\n", f.text(lang)))
        .collect()
}

fn to_read(findings: &[Finding]) -> bool {
    findings.iter().any(|f| f.level >= Level::Warning)
}

fn rates(s: &Settings) -> Rates {
    Rates {
        rapid: s.rapid_mm_min,
        default_feed: s.feed_mm_min,
    }
}

/// `--convert`: the program in the other unit on the standard output, what it has to say on the standard error.
pub fn convert(lines: &[String], to_inches: bool, lang: &str) -> Outcome {
    let c = crate::units::convert(lines, to_inches);
    let unit = if to_inches { "G20 (in)" } else { "G21 (mm)" };
    let mut err = texts(&c.findings, lang);
    err.push_str(&say(
        lang,
        Msg::UnitsSummary,
        &[
            c.numbers.to_string(),
            c.changed_lines.to_string(),
            unit.to_string(),
        ],
    ));
    err.push('\n');
    let mut out = c.lines.join("\n");
    out.push('\n');
    Outcome {
        out,
        err,
        code: i32::from(to_read(&c.findings)),
    }
}

/// `--times`: the time of the program by kind of move.
pub fn times(lines: &[String], s: &Settings, lang: &str) -> Outcome {
    times_for(lines, s, lang, false)
}

/// Whether the controller named in the options reads the `P` of `G4` in milliseconds (Marlin and Klipper).
fn dwell_in_ms(o: &Options) -> bool {
    let simulated = o.sim.as_deref().and_then(crate::link::Dialect::from_key);
    o.marlin.is_some()
        || o.klipper.is_some()
        || simulated.is_some_and(|d| {
            matches!(
                d,
                crate::link::Dialect::Marlin | crate::link::Dialect::Klipper
            )
        })
}

fn times_for(lines: &[String], s: &Settings, lang: &str, p_in_ms: bool) -> Outcome {
    let eff = Effective::of(lines);
    let change_s = s.tuning.change_seconds(s.rapid_mm_min);
    let accel = s.tuning.accel_mm_s2;
    let split = crate::timesplit::split_for(eff.lines(), rates(s), change_s, accel, p_in_ms);
    let mut out = split.lines(lang).join("\n");
    out.push('\n');
    Outcome {
        out,
        err: eff.remark_text(lang),
        code: 0,
    }
}

/// `--offsets`: the `H` and `D` words and the length offsets against the table of tools of the settings.
pub fn offsets(lines: &[String], s: &Settings, lang: &str) -> Outcome {
    let eff = Effective::of(lines);
    let found = eff.map_findings(crate::offsets::check(eff.lines(), &s.tuning.tools));
    Outcome {
        out: texts(&found, lang),
        err: eff.remark_text(lang),
        code: i32::from(to_read(&found)),
    }
}

/// `--format`: the format of the program for a family of controllers.
pub fn format_check(lines: &[String], profile: &str, lang: &str) -> Outcome {
    format_check_in(lines, profile, lang, None)
}

/// As `format_check`, where the profile may also be a file of the user: found by its name next to the settings file `settings`, or by its path.
pub fn format_check_in(
    lines: &[String],
    profile: &str,
    lang: &str,
    settings: Option<&Path>,
) -> Outcome {
    use crate::postcheck::{resolve, Found};
    match resolve(profile, settings) {
        Found::Profile(p) => {
            let found = crate::postcheck::check(lines, &p);
            Outcome {
                out: texts(&found, lang),
                err: String::new(),
                code: i32::from(to_read(&found)),
            }
        }
        Found::NotFound => Outcome::usage(say(lang, Msg::FmtUnknownProfile, &[profile.trim()])),
        Found::Invalid(findings) => Outcome {
            out: String::new(),
            err: texts(&findings, lang),
            code: 1,
        },
    }
}

/// `--holder`: the tool holder against the material.
pub fn holder(lines: &[String], s: &Settings, lang: &str) -> Outcome {
    let eff = Effective::of(lines);
    let found = eff.map_findings(crate::holder::check(eff.lines(), &s.tuning.tools));
    Outcome {
        out: texts(&found, lang),
        err: eff.remark_text(lang),
        code: i32::from(to_read(&found)),
    }
}

/// `--life`: the wear of the tools pass by pass. The material of the settings sets how fast it uses a tool up (the wood of the table when it is not known).
pub fn life(lines: &[String], s: &Settings, lang: &str) -> Outcome {
    let factor = crate::consumption::factor(&s.material).unwrap_or(1.0);
    let eff = Effective::of(lines);
    let wear = crate::life::passes(
        eff.lines(),
        &s.tuning.tools,
        rates(s),
        s.tuning.accel_mm_s2,
        factor,
    );
    let mut out = crate::life::lines(&wear, lang).join("\n");
    out.push('\n');
    Outcome {
        out,
        err: eff.remark_text(lang),
        code: i32::from(!wear.worn_out.is_empty()),
    }
}

/// `--restart`: the program as it restarts from a line, with the state before it rebuilt; what was read goes to the other stream.
pub fn restart(lines: &[String], line: usize, lang: &str) -> Outcome {
    match crate::restart::plan(lines, line) {
        Ok(plan) => {
            let mut out = plan.program.join("\n");
            out.push('\n');
            let mut err = crate::restart::remarks(&plan, lang).join("\n");
            err.push('\n');
            Outcome { out, err, code: 0 }
        }
        Err(why) => Outcome::failed(why.text(lang)),
    }
}

/// The lines of the problems of a text file of the motion layer, in the language, with the name of the file in front.
fn problems_text(file: &str, problems: &[crate::problem::Problem], lang: &str) -> String {
    problems
        .iter()
        .map(|p| format!("{file}: {}\n", p.text(lang)))
        .collect()
}

/// `--flatten`: the program with its parameters, expressions, subroutines and loops worked out into plain lines. A program that cannot be
/// worked out prints nothing, says the line and the reason, and gives the exit code 1.
pub fn flatten(lines: &[String], lang: &str) -> Outcome {
    match crate::params::flatten(lines) {
        Ok(f) => {
            let mut out = f.lines.join("\n");
            out.push('\n');
            Outcome {
                out,
                err: String::new(),
                code: 0,
            }
        }
        Err(why) => Outcome {
            out: String::new(),
            err: format!("phoenix-cnc: {}\n", why.text(lang)),
            code: 1,
        },
    }
}

/// `--stock-sim`: what the program takes away from a block of stock, and where the tool meets material it should not (a rapid move through material, a cut
/// below the bottom of the block). It simulates nothing (exit code 1, and the reason) while the motion file does not say `stock_sim = on`; the exit code is 1
/// when a finding is dangerous and 0 otherwise.
pub fn stock_sim(
    lines: &[String],
    s: &Settings,
    cfg: &crate::motioncfg::MotionCfg,
    lang: &str,
) -> Outcome {
    let eff = Effective::of(lines);
    let path = crate::cycles::toolpath_expanded(eff.lines());
    match crate::stocksim::simulate(&path, eff.lines(), &s.tuning.tools, &cfg.stock) {
        Ok(r) => {
            let found = eff.map_findings(r.findings);
            let mut out = String::new();
            for f in &found {
                out.push_str(&f.text(lang));
                out.push('\n');
            }
            let danger = found
                .iter()
                .any(|f| f.level == crate::progcheck::Level::Danger);
            Outcome {
                out,
                err: eff.remark_text(lang),
                code: i32::from(danger),
            }
        }
        Err(why) => Outcome {
            out: String::new(),
            err: format!("phoenix-cnc: {}\n{}", why.text(lang), eff.remark_text(lang)),
            code: 1,
        },
    }
}

/// `--part-probe`: the centre and the size of the simulated part of the `part_probe*` keys of the motion file. No controller is opened. The
/// exit code is 1 while the file does not say `part_probe = on`, when nothing is found and when the motion file cannot be read.
pub fn part_probe(settings_file: Option<&Path>, lang: &str) -> Outcome {
    let (cfg, problems) = settings_file
        .map(crate::motioncfg::motion_path)
        .map(|p| crate::motioncfg::MotionCfg::read(&p))
        .unwrap_or_default();
    let name = settings_file.map_or_else(String::new, |f| {
        crate::motioncfg::motion_path(f)
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().to_string())
    });
    let said = if problems.is_empty() {
        String::new()
    } else {
        problems_text(&name, &problems, lang)
    };
    // a line of the file that cannot be used may be a size of the part: nothing is probed on a guess
    if !problems.is_empty() {
        return Outcome {
            out: String::new(),
            err: said,
            code: 1,
        };
    }
    match crate::partprobe::report(&cfg.part_probe, lang) {
        Ok(out) => Outcome {
            out,
            err: String::new(),
            code: 0,
        },
        Err(why) => Outcome {
            out: String::new(),
            err: format!("phoenix-cnc: {}\n", why.text(lang)),
            code: 1,
        },
    }
}

/// `--autolevel MAP`: the program corrected to follow the map of the height of the stock goes to the standard output, and the report of how much each move
/// changes (with the lines of the program that was written) to the standard error. It makes nothing (exit code 1, and the reason) while the motion file does not
/// say `autolevel = on`, when the map cannot be read or moves a Z more than `autolevel_max_reach`, and when the program has something that cannot be corrected
/// without guessing. Nothing is sent to a machine.
pub fn autolevel(
    lines: &[String],
    map_file: &Path,
    cfg: &crate::motioncfg::MotionCfg,
    lang: &str,
) -> Outcome {
    use crate::autolevel::{level, read_map, Fail, MAX_MAP_BYTES};
    let refused = |why: Fail, eff: &Effective| Outcome {
        out: String::new(),
        err: format!("phoenix-cnc: {}\n{}", why.text(lang), eff.remark_text(lang)),
        code: 1,
    };
    let eff = Effective::of(lines);
    if !cfg.autolevel.enabled {
        return refused(Fail::Off, &eff);
    }
    let big = std::fs::metadata(map_file).is_ok_and(|m| m.len() > MAX_MAP_BYTES as u64);
    let bytes = if big {
        None
    } else {
        std::fs::read(map_file).ok()
    };
    let map = match bytes {
        Some(b) => read_map(&b),
        None if big => Err(Fail::Map(format!(
            "{}: more than {MAX_MAP_BYTES} bytes",
            map_file.display()
        ))),
        None => Err(Fail::Map(format!("{}: not read", map_file.display()))),
    };
    let map = match map {
        Ok(m) => m,
        Err(why) => return refused(why, &eff),
    };
    match level(&map, eff.lines(), &cfg.autolevel) {
        Ok(done) => {
            let mut out = done.lines.join("\n");
            out.push('\n');
            Outcome {
                out,
                err: format!(
                    "{}{}",
                    done.report(lang, &|l| eff.origin(l)),
                    eff.remark_text(lang)
                ),
                code: 0,
            }
        }
        Err(Fail::Refused(mut r)) => {
            // the line of the program that was written, not of the flat one
            r.line = r.line.map(|l| eff.origin(l.saturating_sub(1)) + 1);
            refused(Fail::Refused(r), &eff)
        }
        Err(why) => refused(why, &eff),
    }
}

/// `--lookahead`: the time of the program with the look-ahead of the planner, next to the time of the same moves stopping at each one.
pub fn lookahead(
    lines: &[String],
    s: &Settings,
    cfg: &crate::motioncfg::MotionCfg,
    lang: &str,
) -> Outcome {
    use crate::notes::Label;
    let change_s = s.tuning.change_seconds(s.rapid_mm_min);
    let mut planner = cfg.planner.clone();
    if s.tuning.accel_mm_s2 > 0.0
        && planner.accel_mm_s2 == crate::motioncfg::PlannerCfg::default().accel_mm_s2
    {
        // the acceleration of the settings is used for the three axes when the motion file says nothing of its own
        planner.accel_mm_s2 = [s.tuning.accel_mm_s2; 3];
    }
    let eff = Effective::of(lines);
    let p = crate::lookahead::plan_lines(eff.lines(), rates(s), &planner, change_s);
    let line = |label: Label, v: String| format!("{}: {v}\n", label.text(lang));
    let mut out = String::new();
    out.push_str(&line(
        Label::Time,
        format!("{} ({:.1} s)", crate::sim::hms(p.total_s), p.total_s),
    ));
    out.push_str(&line(
        Label::TimeStopToStop,
        format!(
            "{} ({:.1} s)",
            crate::sim::hms(p.stop_to_stop_s),
            p.stop_to_stop_s
        ),
    ));
    out.push_str(&line(Label::Blocks, p.blocks.len().to_string()));
    out.push_str(&line(Label::Stops, p.stops.to_string()));
    out.push_str(&line(Label::Length, format!("{:.1}", p.length_mm)));
    if planner.arcs {
        out.push_str(&line(Label::ArcsRebuilt, p.arcs_rebuilt.to_string()));
    }
    Outcome {
        out,
        err: eff.remark_text(lang),
        code: 0,
    }
}

/// The post-processor the options name: a file given by its path, or one beside the settings by its name. `None` for no `--post`; an error
/// text when it is not there.
fn post_of(
    o: &Options,
    settings_file: Option<&Path>,
    lang: &str,
) -> Result<Option<(crate::post::Post, String)>, Outcome> {
    let Some(name) = o.post.as_deref() else {
        return Ok(None);
    };
    let direct = Path::new(name);
    let path = if direct.is_file() {
        Some(direct.to_path_buf())
    } else {
        settings_file.and_then(|f| crate::post::post_path(f, name))
    };
    match path.as_deref().and_then(crate::post::read) {
        // a file that is text in UTF-16 (or has a zero byte) is refused, not run as a post-processor that does nothing
        Some((_, problems))
            if problems.iter().any(|p| {
                p.line == 0
                    && matches!(
                        p.why,
                        crate::problem::Why::Utf16 | crate::problem::Why::Unreadable
                    )
            }) =>
        {
            Err(Outcome::failed(
                problems_text(name, &problems, lang).trim_end().to_string(),
            ))
        }
        Some((post, problems)) => Ok(Some((post, problems_text(name, &problems, lang)))),
        None => Err(Outcome::failed(
            crate::notes::Label::NoPost.text(lang).to_string(),
        )),
    }
}

/// What the post-processor does to a program: the lines it gives and what is to be said (its problems and a script that is not run). A
/// script that failed is an error: no program comes out, what is said is the reason.
fn post_apply(
    post: &(crate::post::Post, String),
    cfg: &crate::motioncfg::MotionCfg,
    lines: &[String],
    lang: &str,
) -> Result<(Vec<String>, String), Outcome> {
    let mut said = post.1.clone();
    let engine = crate::postscript::engine();
    let env = crate::workflow::script_env(cfg, lang);
    match post.0.apply_checked(engine.as_deref(), lines, &env) {
        Ok((out, notes)) => {
            for note in notes {
                said.push_str(&format!("{note}\n"));
            }
            Ok((out, said))
        }
        Err(why) => Err(Outcome {
            out: String::new(),
            err: format!("{said}phoenix-cnc: {why}\n"),
            code: 1,
        }),
    }
}

fn joined(lines: &[String]) -> String {
    let mut s = lines.join("\n");
    s.push('\n');
    s
}

/// `--import`: a drawing as the program that cuts along it, moved to the zero of the work; what the readers did not understand is said on the
/// standard error and makes the exit code 1.
pub fn import(
    path: &Path,
    cfg: &crate::motioncfg::MotionCfg,
    post: Option<&(crate::post::Post, String)>,
    lang: &str,
) -> Outcome {
    import_with(path, cfg, post, lang, &crate::pcb::Ask::default())
}

/// What `--feeds` and `--materials` say, as the outcome of a tool.
fn said(s: crate::sharedmat::Said) -> Outcome {
    Outcome {
        out: s.out,
        err: s.err,
        code: s.code,
    }
}

/// `--dialect-check`: the dialect against its simulator, on the cable of the motion file; exit code 0 when every step passed and 1 when one
/// did not (the check was not passed).
pub fn dialect_check(name: &str, settings_file: Option<&Path>, lang: &str) -> Outcome {
    let Some(d) = crate::link::Dialect::from_key(name) else {
        return Outcome::usage(format!("unknown dialect '{name}'"));
    };
    let motion = settings_file
        .map(crate::motioncfg::motion_path)
        .map(|p| crate::motioncfg::MotionCfg::read(&p));
    // a motion file in UTF-16 is refused, not read as a file that says nothing
    if let Some((_, problems)) = &motion {
        if let Some(p) = problems
            .iter()
            .find(|p| p.line == 0 && p.why == crate::problem::Why::Utf16)
        {
            return Outcome::failed(p.text(lang));
        }
    }
    let wire = motion.map(|(cfg, _)| cfg.wire).unwrap_or_default();
    let report = crate::dialcheck::run(d, &wire);
    Outcome {
        out: report.text(lang),
        err: String::new(),
        code: if report.passed() { 0 } else { 1 },
    }
}

/// `--drill-array`: the program of a grid of holes, from the `array_*` keys of the motion file. It makes nothing (exit code 1, and the reason) while
/// the file does not say `drill_array = on`, and the lines of the file that could not be used are named before the reason.
pub fn drill_array(settings_file: Option<&Path>, lang: &str) -> Outcome {
    wizard(crate::wizard::Kind::Drill, settings_file, lang)
}

/// `--pocket-rect` and `--pocket-round` (and `--drill-array`): the program of a wizard, from its keys of the motion file, the same one that the
/// panel of the wizards shows. It makes nothing (exit code 1, and the reason) while the file does not switch the wizard on.
pub fn wizard(kind: crate::wizard::Kind, settings_file: Option<&Path>, lang: &str) -> Outcome {
    let (cfg, problems) = settings_file
        .map(crate::motioncfg::motion_path)
        .map(|p| crate::motioncfg::MotionCfg::read(&p))
        .unwrap_or_default();
    let name = settings_file.map_or_else(String::new, |f| {
        crate::motioncfg::motion_path(f)
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().to_string())
    });
    let said = problems_text(&name, &problems, lang);
    let made = crate::wizard::make(kind, &cfg, lang);
    match made.error {
        // a line that cannot be used may be a size of the piece: no program is made with the usual value in its place
        None if !problems.is_empty() => Outcome {
            out: String::new(),
            err: said,
            code: 1,
        },
        None => {
            let mut out = made.lines.join("\n");
            out.push('\n');
            Outcome {
                out,
                err: said,
                code: 0,
            }
        }
        Some(why) => Outcome {
            out: String::new(),
            err: format!("{said}phoenix-cnc: {why}\n"),
            code: 1,
        },
    }
}

/// `--import` of a board file (Gerber or Excellon): the layer as the program that cuts it, and what was said about it.
fn board(
    path: &Path,
    cfg: &crate::motioncfg::MotionCfg,
    post: Option<&(crate::post::Post, String)>,
    lang: &str,
    ask: &crate::pcb::Ask,
) -> Outcome {
    use crate::notes::Label;
    let job = match crate::pcb::import_file(path, &cfg.import, &cfg.pcb, ask) {
        Ok(j) => j,
        Err(why) => return Outcome::failed(why.text(lang).to_string()),
    };
    let mut lines = job.lines.clone();
    let mut err = String::new();
    for n in &job.notes {
        err.push_str(&format!("{}\n", n.text(lang)));
    }
    let mut post_said = false;
    if let Some(p) = post {
        let (l, said) = match post_apply(p, cfg, &lines, lang) {
            Ok(done) => done,
            Err(failed) => return failed,
        };
        lines = l;
        post_said = !said.is_empty();
        err.push_str(&said);
    }
    err.push_str(&format!(
        "{}: {}\n",
        Label::Layer.text(lang),
        job.kind.key()
    ));
    if job.kind == crate::pcb::Kind::Drill {
        err.push_str(&format!(
            "{}: {}\n{}: {}\n",
            Label::Holes.text(lang),
            job.cuts,
            Label::DrillSizes.text(lang),
            job.tools
        ));
    } else {
        err.push_str(&format!("{}: {}\n", Label::Paths.text(lang), job.cuts));
    }
    err.push_str(&format!("{}: {}\n", Label::Lines.text(lang), lines.len()));
    Outcome {
        out: joined(&lines),
        err,
        code: i32::from(!job.notes.is_empty() || post_said),
    }
}

/// As [`import`], asked which layer a board file is cut as and whether it is mirrored (`--layer` and `--mirror`).
pub fn import_with(
    path: &Path,
    cfg: &crate::motioncfg::MotionCfg,
    post: Option<&(crate::post::Post, String)>,
    lang: &str,
    ask: &crate::pcb::Ask,
) -> Outcome {
    use crate::notes::Label;
    if crate::pcb::detect_path(path).is_some() {
        return board(path, cfg, post, lang, ask);
    }
    if ask.kind.is_some() || ask.mirror {
        return Outcome::usage(say(lang, Msg::LayerOnlyBoard, &[] as &[&str]));
    }
    let mut drawing = match crate::import::read_file(path, &cfg.import) {
        Ok(d) => d,
        Err(why) => return Outcome::failed(why.text(lang).to_string()),
    };
    crate::import::to_origin(&mut drawing);
    let mut lines = crate::import::to_gcode(&drawing, &cfg.import);
    let mut err = String::new();
    for n in &drawing.notes {
        err.push_str(&format!("{}\n", n.text(lang)));
    }
    if let Some(said) = drawing.left_out_text(lang) {
        err.push_str(&format!("{said}\n"));
    }
    let mut post_said = false;
    if let Some(p) = post {
        let (l, said) = match post_apply(p, cfg, &lines, lang) {
            Ok(done) => done,
            Err(failed) => return failed,
        };
        lines = l;
        post_said = !said.is_empty();
        err.push_str(&said);
    }
    err.push_str(&format!(
        "{}: {}\n{}: {}\n",
        Label::Paths.text(lang),
        drawing.paths.len(),
        Label::Lines.text(lang),
        lines.len()
    ));
    Outcome {
        out: joined(&lines),
        err,
        code: i32::from(!drawing.notes.is_empty() || post_said),
    }
}

/// `--post` on a program: the program as the post-processor writes it.
pub fn post_program(
    post: &(crate::post::Post, String),
    cfg: &crate::motioncfg::MotionCfg,
    lines: &[String],
    lang: &str,
) -> Outcome {
    match post_apply(post, cfg, lines, lang) {
        // something said about the post-processor (a rule it does not have, a script that is not run) is something to read
        Ok((out, said)) => Outcome {
            out: joined(&out),
            code: i32::from(!said.is_empty()),
            err: said,
        },
        Err(failed) => failed,
    }
}

/// The smallest and the largest value of each axis over some points.
fn bounds(points: &[(f64, f64, f64)]) -> Option<[(f64, f64); 3]> {
    let first = points.first()?;
    let mut out = [(first.0, first.0), (first.1, first.1), (first.2, first.2)];
    for p in points {
        for (axis, v) in out.iter_mut().zip([p.0, p.1, p.2]) {
            *axis = (axis.0.min(v), axis.1.max(v));
        }
    }
    Some(out)
}

/// `--extents`: the box the moves of the program fill, all of them and the cutting ones, with the arcs along their curve and the canned
/// cycles as their holes, in mm from the zero of the program. The exit code is 1 when an axis is wider than the travel of the machine: such
/// a program fits nowhere, wherever its zero is set. Where the zero is in the machine is not known here (`--report` checks against the zero).
pub fn extents(lines: &[String], s: &Settings, lang: &str) -> Outcome {
    let eff = Effective::of(lines);
    let expanded;
    let walked: &[String] = if crate::cycles::has_cycles(eff.lines()) {
        expanded = crate::cycles::expand(eff.lines()).lines;
        &expanded
    } else {
        eff.lines()
    };
    let path = crate::gcode::toolpath(walked);
    let curves =
        match crate::gcode::arc_curves_within_capped(walked, 0.001, s.tuning.arc_points_max) {
            Ok(c) => c,
            Err(e) => return Outcome::failed(e.text(lang)),
        };
    let (mut all, mut cuts, mut chords) = (Vec::new(), Vec::new(), 0usize);
    for seg in &path {
        let curve = curves.iter().find(|(l, _)| seg.arc && *l == seg.line);
        chords += usize::from(seg.arc && curve.is_none());
        let points: Vec<_> = curve.map_or_else(|| vec![seg.to], |(_, p)| p.clone());
        all.extend_from_slice(&points);
        if !seg.rapid {
            cuts.push(seg.from);
            cuts.extend_from_slice(&points);
        }
    }
    let none = &[] as &[&str];
    let Some(whole) = bounds(&all) else {
        return Outcome {
            out: format!("{}\n", say(lang, Msg::ExtentsNone, none)),
            err: eff.remark_text(lang),
            code: 0,
        };
    };
    let six = |b: [(f64, f64); 3]| {
        b.iter()
            .flat_map(|(lo, hi)| [format!("{lo:.2}"), format!("{hi:.2}")])
            .collect::<Vec<_>>()
    };
    let mut out = say(lang, Msg::ExtentsAll, &six(whole));
    out.push('\n');
    if let Some(b) = bounds(&cuts) {
        out.push_str(&say(lang, Msg::ExtentsCuts, &six(b)));
        out.push('\n');
    }
    let size = whole.map(|(lo, hi)| hi - lo);
    out.push_str(&say(
        lang,
        Msg::ExtentsSize,
        &size.map(|v| format!("{v:.2}")),
    ));
    out.push('\n');
    if chords > 0 {
        out.push_str(&say(lang, Msg::ExtentsChords, &[chords.to_string()]));
        out.push('\n');
    }
    let mut code = 0;
    for (i, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        let travel = s.travel[i].1 - s.travel[i].0;
        if size[i] > travel + 1e-9 {
            code = 1;
            out.push_str(&say(
                lang,
                Msg::ExtentsTooBig,
                &[
                    axis.to_string(),
                    format!("{:.2}", size[i]),
                    format!("{travel:.2}"),
                ],
            ));
            out.push('\n');
        }
    }
    Outcome {
        out,
        err: eff.remark_text(lang),
        code,
    }
}

/// `--tool-list`: the tools the program takes, in the order they are first taken: the line, the cutting moves, the lowest Z and the feeds of
/// those cuts, and what the table of tools says. A tool that a table with tools does not have makes the exit code 1.
pub fn tool_list(lines: &[String], s: &Settings, lang: &str) -> Outcome {
    let eff = Effective::of(lines);
    let in_force = crate::stats::tool_by_line(eff.lines());
    // (tool, line it is first taken at)
    let mut tools: Vec<(u32, usize)> = Vec::new();
    for line in crate::stats::change_lines(eff.lines()) {
        if let Some(t) = in_force.get(line).copied().flatten() {
            if !tools.iter().any(|&(n, _)| n == t) {
                tools.push((t, line));
            }
        }
    }
    let path = crate::cycles::toolpath_expanded(eff.lines());
    let none = &[] as &[&str];
    let mut out = String::new();
    let mut code = 0;
    if tools.is_empty() {
        out = format!("{}\n", say(lang, Msg::ToolListNone, none));
    }
    for &(tool, line) in &tools {
        let cuts: Vec<_> = path
            .iter()
            .filter(|p| !p.rapid && in_force.get(p.line).copied().flatten() == Some(tool))
            .collect();
        out.push_str(&say(
            lang,
            Msg::ToolListEntry,
            &[
                tool.to_string(),
                (eff.origin(line) + 1).to_string(),
                cuts.len().to_string(),
            ],
        ));
        out.push('\n');
        if !cuts.is_empty() {
            let low = cuts
                .iter()
                .fold(f64::MAX, |a, p| a.min(p.from.2).min(p.to.2));
            let feeds: Vec<f64> = cuts
                .iter()
                .map(|p| if p.feed > 0.0 { p.feed } else { s.feed_mm_min })
                .collect();
            let slow = feeds.iter().copied().fold(f64::MAX, f64::min);
            let fast = feeds.iter().copied().fold(0.0, f64::max);
            out.push_str("  ");
            out.push_str(&say(
                lang,
                Msg::ToolListDepth,
                &[
                    format!("{low:.3}"),
                    format!("{slow:.0}"),
                    format!("{fast:.0}"),
                ],
            ));
            out.push('\n');
        }
        match s.tuning.tools.find(tool) {
            Some(t) => {
                let name = if t.name.is_empty() { "-" } else { &t.name };
                out.push_str("  ");
                out.push_str(&say(
                    lang,
                    Msg::ToolListName,
                    &[name.to_string(), format!("{}", t.diameter_mm)],
                ));
                out.push('\n');
            }
            None if !s.tuning.tools.tools.is_empty() => {
                code = 1;
                out.push_str("  ");
                out.push_str(&say(lang, Msg::ToolListMissing, none));
                out.push('\n');
            }
            None => {}
        }
    }
    Outcome {
        out,
        err: eff.remark_text(lang),
        code,
    }
}

/// `--shift`, `--rotate`, `--scale` and the mirrors: the program changed, as the Transform window changes it. A program that cannot be changed
/// right is refused (exit code 1, the line and the reason) and nothing is printed. A first move that names only one of X and Y takes the
/// other from `--from` (0,0), which is said and makes the exit code 1.
pub fn transform(lines: &[String], t: &crate::transform::Transform, lang: &str) -> Outcome {
    match t.apply(lines) {
        Err(why) => Outcome::failed(why.text(lang)),
        Ok(changed) => {
            let mut out = changed.join("\n");
            out.push('\n');
            let start = crate::transform::needs_start(lines).filter(|_| !t.is_identity());
            let err = start.map_or_else(String::new, |line| {
                let said = say(
                    lang,
                    Msg::TfStartCli,
                    &[
                        line.to_string(),
                        t.start.0.to_string(),
                        t.start.1.to_string(),
                    ],
                );
                format!("{said}\n")
            });
            Outcome {
                out,
                code: i32::from(start.is_some()),
                err,
            }
        }
    }
}

/// `--template` and `--templates`: the settings of a kind of machine, or the list of them.
pub fn template(name: Option<&str>, lang: &str) -> Outcome {
    match name {
        None => {
            let mut out = crate::templates::list(lang).join("\n");
            out.push('\n');
            Outcome {
                out,
                err: String::new(),
                code: 0,
            }
        }
        Some(n) => match crate::templates::find(n) {
            Some(t) => Outcome {
                out: t.settings_text(),
                err: String::new(),
                code: 0,
            },
            None => Outcome::usage(crate::templates::unknown(n, lang)),
        },
    }
}

/// What the tool printed, written to the file `--out` names instead of the standard output. The file is made new: one that is there is never written over
/// (not even the program that was read), and the tool ends with 2 and says so.
pub fn deliver(o: &Options, r: Outcome, lang: &str) -> Outcome {
    let Some(path) = o.out.as_ref() else {
        return r;
    };
    // a tool that failed and printed nothing leaves no empty file behind, which would refuse the next run
    if r.out.is_empty() && r.code != 0 {
        return r;
    }
    let shown = path.display().to_string();
    let wrote = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut f| f.write_all(r.out.as_bytes()));
    let (said, code) = match wrote {
        Ok(()) => (say(lang, Msg::OutWritten, &[shown]), r.code),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            (say(lang, Msg::OutExists, &[shown]), 1)
        }
        Err(e) => (say(lang, Msg::OutError, &[shown, e.to_string()]), 1),
    };
    Outcome {
        out: String::new(),
        err: format!("{}{said}\n", r.err),
        code,
    }
}

/// `--compare`: where two programs differ.
pub fn compare(
    a: &[String],
    b: &[String],
    names: (&str, &str),
    s: &Settings,
    lang: &str,
) -> Outcome {
    let change_s = s.tuning.change_seconds(s.rapid_mm_min);
    let accel = s.tuning.accel_mm_s2;
    let fa = crate::compare::facts(a, rates(s), change_s, accel, &s.tuning);
    let fb = crate::compare::facts(b, rates(s), change_s, accel, &s.tuning);
    let (text, differ) = crate::compare::compare(&fa, &fb, names, lang);
    let mut out = text.join("\n");
    out.push('\n');
    Outcome {
        out,
        err: String::new(),
        code: i32::from(differ > 0),
    }
}

/// Runs the tool the options ask for with these settings (they are read from the settings file by `run`).
pub fn run_in(o: &Options, s: &Settings) -> Outcome {
    run_with(o, s, None)
}

/// As `run_in`, knowing where the settings file is: the profiles of the user named in `--format` are looked for next to it.
pub fn run_with(o: &Options, s: &Settings, settings_file: Option<&Path>) -> Outcome {
    let lang = o.lang.unwrap_or(s.lang).code();
    let r = run_tool(o, s, settings_file, lang);
    deliver(o, r, lang)
}

/// `--tools-export`: the table of tools of the operator written in a format. With no table (no file, or no tool in it) nothing is printed and the
/// tool ends with 1.
pub fn tools_export(
    format: crate::toolio::Format,
    inches: bool,
    settings_file: Option<&Path>,
    lang: &str,
) -> Outcome {
    let (table, shown) = match settings_file {
        Some(f) => (
            crate::tools::load(f),
            crate::tools::table_path(f).display().to_string(),
        ),
        None => (crate::tools::ToolTable::default(), String::new()),
    };
    if table.tools.is_empty() {
        return Outcome::failed(say(lang, Msg::ToolsIoNoTable, &[shown]));
    }
    let lost = crate::toolio::lost_in_linuxcnc(&table);
    let err = if format == crate::toolio::Format::LinuxCnc && lost > 0 {
        format!("{}\n", say(lang, Msg::ToolsIoLossy, &[lost.to_string()]))
    } else {
        String::new()
    };
    Outcome {
        out: match format {
            crate::toolio::Format::Csv => crate::toolio::csv_text_in(&table, inches),
            crate::toolio::Format::LinuxCnc => crate::toolio::linuxcnc_text_in(&table, inches),
            crate::toolio::Format::Phoenix => crate::toolio::phoenix_text(&table),
        },
        err,
        code: 0,
    }
}

/// `--tools-import`: a table of tools read from a file of any of the formats and printed in the own format. The lines left out are named on the
/// error output with their numbers; with some of them left out it ends with 3, with no tool read at all with 1.
pub fn tools_import(path: &Path, inches: bool, lang: &str) -> Outcome {
    let table = crate::toolio::import_file_in(path, inches);
    let mut err = String::new();
    for i in &table.issues {
        let why = say(lang, i.error.msg(), &[] as &[&str]);
        let said = if i.line == 0 {
            say(lang, Msg::ToolsIssueFile, &[why])
        } else {
            say(lang, Msg::ToolsIssue, &[i.line.to_string(), why])
        };
        err.push_str(&said);
        err.push('\n');
    }
    if table.tools.is_empty() {
        err.push_str(&say(lang, Msg::ToolsIoNothing, &[] as &[&str]));
        err.push('\n');
        return Outcome {
            out: String::new(),
            err,
            code: 1,
        };
    }
    let (tools, left) = (table.tools.len(), table.issues.len());
    if left > 0 {
        err.push_str(&say(
            lang,
            Msg::ToolsIoSummary,
            &[tools.to_string(), left.to_string()],
        ));
        err.push('\n');
    }
    Outcome {
        out: crate::toolio::phoenix_text(&table),
        err,
        code: if left > 0 { 3 } else { 0 },
    }
}

fn run_tool(o: &Options, s: &Settings, settings_file: Option<&Path>, lang: &str) -> Outcome {
    if let Some(format) = o.tools_export {
        return tools_export(format, o.tools_inches, settings_file, lang);
    }
    if let Some(path) = o.tools_import.as_deref() {
        return tools_import(path, o.tools_inches, lang);
    }
    if let Some(name) = o.dialect_check.as_deref() {
        return dialect_check(name, settings_file, lang);
    }
    if let Some(spec) = o.feeds.as_deref() {
        return said(crate::sharedmat::feeds(spec, lang));
    }
    if let Some(family) = o.materials.as_deref() {
        return said(crate::sharedmat::materials(family, lang));
    }
    if o.drill_array {
        return drill_array(settings_file, lang);
    }
    if o.pocket_rect {
        return wizard(crate::wizard::Kind::Rect, settings_file, lang);
    }
    if o.pocket_round {
        return wizard(crate::wizard::Kind::Round, settings_file, lang);
    }
    if o.part_probe {
        return part_probe(settings_file, lang);
    }
    if o.templates {
        return template(None, lang);
    }
    if let Some(name) = o.template.as_deref() {
        return template(Some(name), lang);
    }
    let Some(path) = o.file.as_ref() else {
        return Outcome::usage("this needs a G-code file".to_string());
    };
    let (cfg, cfg_problems) = settings_file
        .map(crate::motioncfg::motion_path)
        .map(|p| crate::motioncfg::MotionCfg::read(&p))
        .unwrap_or_default();
    // a motion file in UTF-16 is refused (exit code 1), not run as one that says nothing
    if cfg_problems
        .iter()
        .any(|p| p.line == 0 && p.why == crate::problem::Why::Utf16)
    {
        if let Some(f) = settings_file {
            return Outcome::failed(crate::problem::refusal(
                &crate::motioncfg::motion_path(f),
                crate::gcode::REFUSED_UTF16,
                lang,
            ));
        }
    }
    // the tools that write a program for the machine make none while a line of the motion file cannot be used
    if !cfg_problems.is_empty() && (o.import || o.autolevel.is_some()) {
        let name = settings_file.map_or_else(String::new, |f| {
            crate::motioncfg::motion_path(f)
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().to_string())
        });
        return Outcome {
            out: String::new(),
            err: problems_text(&name, &cfg_problems, lang),
            code: 1,
        };
    }
    let mut r = run_on_file(o, s, settings_file, lang, path, &cfg);
    if !cfg_problems.is_empty() {
        let name = settings_file.map_or_else(String::new, |f| {
            crate::motioncfg::motion_path(f)
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().to_string())
        });
        r.err = format!("{}{}", problems_text(&name, &cfg_problems, lang), r.err);
    }
    r
}

/// The tools that read the path say when it is not the whole program (`G53` moves with no zero of the machine, see `machine_zero`) and
/// do not end clean.
fn say_machine_moves_left_out(o: &Options, r: &mut Outcome, lines: &[String], lang: &str) {
    let reads_path = o.extents
        || o.tool_list
        || o.compare.is_some()
        || o.times
        || o.offsets
        || o.holder
        || o.life
        || o.lookahead
        || o.stock_sim;
    // a wrong use of the command line has nothing to say about the path
    if !reads_path || r.code == 2 {
        return;
    }
    // the second program of a comparison counts too (the input, `-`, has been read already and cannot be read again)
    let warning = crate::report::machine_warning(lines, lang).or_else(|| {
        o.compare
            .as_deref()
            .filter(|p| p.as_os_str() != "-")
            .and_then(|p| read_lines(p).ok())
            .and_then(|l| crate::report::machine_warning(&l, lang))
    });
    if let Some((_, text)) = warning {
        r.err = format!("{text}\n{}", r.err);
        r.code = r.code.max(1);
    }
}

fn run_on_file(
    o: &Options,
    s: &Settings,
    settings_file: Option<&Path>,
    lang: &str,
    path: &Path,
    cfg: &crate::motioncfg::MotionCfg,
) -> Outcome {
    let post = match post_of(o, settings_file, lang) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if o.import {
        let ask = crate::pcb::Ask {
            kind: o.layer.as_deref().and_then(crate::pcb::Kind::from_key),
            mirror: o.mirror,
        };
        return import_with(path, cfg, post.as_ref(), lang, &ask);
    }
    let lines = match read_lines(path) {
        Ok(l) => l,
        Err(why) => return Outcome::failed(why),
    };
    let mut r = run_on_lines(o, s, settings_file, lang, path, &lines, cfg, post.as_ref());
    say_machine_moves_left_out(o, &mut r, &lines, lang);
    r
}

/// The tools that take the program that was read.
#[allow(clippy::too_many_arguments)]
fn run_on_lines(
    o: &Options,
    s: &Settings,
    settings_file: Option<&Path>,
    lang: &str,
    path: &Path,
    lines: &[String],
    cfg: &crate::motioncfg::MotionCfg,
    post: Option<&(crate::post::Post, String)>,
) -> Outcome {
    if let Some(t) = o.transform() {
        return transform(lines, &t, lang);
    }
    if o.extents {
        return extents(lines, s, lang);
    }
    if o.tool_list {
        return tool_list(lines, s, lang);
    }
    if let Some(unit) = o.convert.as_deref() {
        return convert(lines, unit == "in", lang);
    }
    if let Some(second) = o.compare.as_ref() {
        let other = match read_lines(second) {
            Ok(l) => l,
            Err(why) => return Outcome::failed(why),
        };
        let name = |p: &Path| {
            p.file_name().map_or_else(
                || p.display().to_string(),
                |n| n.to_string_lossy().to_string(),
            )
        };
        return compare(lines, &other, (&name(path), &name(second)), s, lang);
    }
    if o.times {
        return times_for(lines, s, lang, dwell_in_ms(o));
    }
    if o.offsets {
        return offsets(lines, s, lang);
    }
    if o.holder {
        return holder(lines, s, lang);
    }
    if o.life {
        return life(lines, s, lang);
    }
    if let Some(line) = o.restart {
        return restart(lines, line, lang);
    }
    if o.lookahead {
        return lookahead(lines, s, cfg, lang);
    }
    if o.flatten {
        return flatten(lines, lang);
    }
    if o.stock_sim {
        return stock_sim(lines, s, cfg, lang);
    }
    if let Some(map) = o.autolevel.as_ref() {
        return autolevel(lines, map, cfg, lang);
    }
    if let Some(p) = post {
        return post_program(p, cfg, lines, lang);
    }
    match o.format.as_deref() {
        Some(profile) => format_check_in(lines, profile, lang, settings_file),
        None => Outcome::usage("nothing to do".to_string()),
    }
}

/// Runs the tool the options ask for with the settings of the settings file, prints what it makes and gives the exit code.
pub fn run(o: &Options) -> i32 {
    let mut s = match Settings::read(&crate::settings::settings_path()) {
        Ok(s) => s,
        Err(code) => {
            let said = crate::problem::refusal(&crate::settings::settings_path(), code, "en");
            eprintln!("phoenix-cnc: {said}");
            return 1;
        }
    };
    if let Some(name) = o.profile.as_ref() {
        if !s.use_profile(name) {
            eprintln!("phoenix-cnc: no machine profile is named '{name}'");
            return 2;
        }
    }
    s.resolve_tool_table(crate::tools::load(&crate::settings::settings_path()));
    let r = run_with(o, &s, Some(&crate::settings::settings_path()));
    print!("{}", r.out);
    eprint!("{}", r.err);
    r.code
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_string).collect()
    }

    fn options(args: &[&str]) -> Options {
        Options::parse(args.iter().map(|a| a.to_string())).unwrap()
    }

    /// A file of its own in the temporary folder, removed when the test is over.
    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str, text: &str) -> Temp {
            let path = std::env::temp_dir().join(format!("cnc11_{}_{name}", std::process::id()));
            std::fs::write(&path, text).unwrap();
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

    #[test]
    fn a_tool_that_fails_leaves_no_empty_file_behind() {
        let out = std::env::temp_dir().join(format!("cnc11_{}_noout.nc", std::process::id()));
        let _ = std::fs::remove_file(&out);
        let bad = Temp::new("noout_in.nc", "G1 X#9 F600\n");
        let arg = out.to_string_lossy().to_string();
        let r = run_in(
            &options(&["--flatten", "--out", &arg, &bad.arg()]),
            &Settings::default(),
        );
        assert_eq!(r.code, 1, "{}", r.err);
        assert!(!out.exists(), "an empty file was made");
    }

    #[test]
    fn a_layer_asked_of_a_drawing_is_a_wrong_use() {
        let drawing = Temp::new("layer.hpgl", "IN;PU0,0;PD400,0;PU;");
        for extra in [&["--mirror"][..], &["--layer", "drill"][..]] {
            let mut args = vec!["--import"];
            args.extend_from_slice(extra);
            let file = drawing.arg();
            args.push(&file);
            let r = run_in(&options(&args), &Settings::default());
            assert_eq!(r.code, 2, "{}", r.err);
            assert!(r.out.is_empty() && r.err.contains("Gerber"), "{}", r.err);
        }
        let plain = run_in(
            &options(&["--import", &drawing.arg()]),
            &Settings::default(),
        );
        assert!(!plain.out.is_empty(), "{}", plain.err);
    }

    #[test]
    fn a_file_too_big_or_not_a_file_is_refused_before_it_is_read() {
        let file = Temp::new("big.nc", "G1 X1\nG1 X2\n");
        let path = std::path::PathBuf::from(file.arg());
        assert_eq!(read_lines_within(&path, 100).unwrap().len(), 2);
        let why = read_lines_within(&path, 4).unwrap_err();
        assert!(why.ends_with("is too big"), "{why}");
        let why = read_lines(&std::env::temp_dir()).unwrap_err();
        assert!(why.contains("not a regular file"), "{why}");
    }

    #[test]
    fn extents_follow_the_curve_of_an_arc_and_name_the_axis_that_does_not_fit() {
        let s = Settings {
            travel: [(0.0, 300.0), (0.0, 200.0), (-50.0, 0.0)],
            ..Settings::default()
        };
        // a half circle of radius 10 above the line from 0 to 20: its chord has no height
        let r = extents(
            &lines("G21 G90\nG0 X0 Y0 Z5\nG1 Z-1 F100\nG2 X20 Y0 I10 J0"),
            &s,
            "en",
        );
        assert_eq!(r.code, 0, "{}", r.out);
        assert!(r.out.contains("Y 0.00 to 10.00"), "{}", r.out);
        assert!(
            r.out.contains("Size of all moves: 20.00 x 10.00 x 6.00 mm"),
            "{}",
            r.out
        );
        let wide = extents(&lines("G0 X-200\nG1 X200 F100"), &s, "es");
        assert_eq!(wide.code, 1);
        assert!(
            wide.out.contains("Eje X: el programa abarca 400.00 mm"),
            "{}",
            wide.out
        );
        let empty = extents(&lines("M3 S100"), &s, "en");
        assert_eq!(
            (empty.out.as_str(), empty.code),
            ("The program has no move\n", 0)
        );
    }

    #[test]
    fn the_tool_list_says_what_each_tool_cuts_and_which_the_table_lacks() {
        let mut s = Settings::default();
        s.tuning.tools = crate::tools::ToolTable::parse("tool = 1 | name=flat | diameter=3\n");
        let r = tool_list(
            &lines("T1 M6\nG1 Z-2 F100\nG1 X5 F300\nT7 M6\nG1 Z-1 F200\nT1 M6\nG1 Z-3"),
            &s,
            "en",
        );
        assert_eq!(r.code, 1);
        assert!(
            r.out
                .contains("Tool 1: first taken at line 1, 3 cutting moves"),
            "{}",
            r.out
        );
        assert!(
            r.out.contains("lowest Z -3.000 mm, feed 100 to 300 mm/min"),
            "{}",
            r.out
        );
        assert!(r.out.contains("flat, diameter 3 mm"), "{}", r.out);
        assert!(r.out.contains("Tool 7: first taken at line 4"), "{}", r.out);
        assert_eq!(r.out.matches("not in the table").count(), 1);
        let none = tool_list(&lines("G1 X5 F100"), &s, "en");
        assert_eq!(none.code, 0);
        assert!(
            none.out.starts_with("The program takes no tool"),
            "{}",
            none.out
        );
    }

    #[test]
    fn a_transformation_on_the_command_line_prints_the_changed_program_or_refuses_it() {
        let file = Temp::new("tf.nc", "G21 G90\nG1 X10 Y0 F100\n");
        let arg = file.arg();
        let r = run_in(
            &options(&["--shift", "5,1,0", "--rotate", "90", &arg]),
            &Settings::default(),
        );
        assert_eq!(r.code, 0, "{}", r.err);
        assert_eq!(r.out, "G21 G90\nG1 X5 Y11 F100\n");
        let bad = Temp::new("tf_bad.nc", "G91\nG1 X1\n");
        let refused = run_in(&options(&["--mirror-x", &bad.arg()]), &Settings::default());
        assert_eq!(refused.code, 1);
        assert!(
            refused.out.is_empty() && refused.err.contains("G91"),
            "{}",
            refused.err
        );
        let one = transform(
            &lines("G1 X10 F100"),
            &options(&["--shift", "0,2,0", "a.nc"]).transform().unwrap(),
            "en",
        );
        assert_eq!(one.code, 1);
        assert!(one.err.contains("--from X,Y"), "{}", one.err);
        for bad in [
            &["--shift", "1,2", "a.nc"][..],
            &["--scale", "big", "a.nc"],
            &["--centre", "1,1", "a.nc"],
            &["--rotate", "5"],
            &["--extents", "--shift", "1,1,1", "a.nc"],
        ] {
            assert!(
                Options::parse(bad.iter().map(|a| a.to_string())).is_err(),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_program_from_the_input_is_bounded_and_only_goes_with_a_tool() {
        assert_eq!(read_input(&b"G1 X1"[..], 5).unwrap(), b"G1 X1");
        assert!(read_input(&b"G1 X12"[..], 5).is_err());
        assert!(Options::parse(["--times", "-"].map(String::from)).is_ok());
        assert!(Options::parse(["--compare", "-", "a.nc"].map(String::from)).is_ok());
        for bad in [&["-"][..], &["--import", "-"], &["--compare", "-", "-"]] {
            assert!(
                Options::parse(bad.iter().map(|a| a.to_string())).is_err(),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn convert_prints_the_program_and_says_what_it_did_on_the_other_stream() {
        let r = convert(&lines("G21\nG1 X25.4 F254"), true, "en");
        assert_eq!(r.out, "G20\nG1 X1 F10\n");
        assert_eq!(r.err, "2 numbers in 2 lines were converted to G20 (in)\n");
        assert_eq!(r.code, 0);
        // a unit change halfway is a warning and so a 1
        let w = convert(&lines("G21\nG1 X1\nG20\nG1 X1"), false, "es");
        assert_eq!(w.code, 1);
        assert!(w.err.contains("Línea 3: G20 cambia la unidad"), "{}", w.err);
    }

    #[test]
    fn times_prints_the_split_and_never_fails() {
        let s = Settings::default();
        let r = times(&lines("G21 G90\nG0 X30\nG1 X90 F600"), &s, "en");
        assert_eq!(r.code, 0);
        assert!(r.out.starts_with("Time by kind of move\n"));
        assert!(r.out.contains("Rapid moves:") && r.out.contains("Cutting:"));
        assert!(r.out.lines().last().unwrap().starts_with("Total: "));
        assert!(r.err.is_empty());
    }

    #[test]
    fn offsets_reads_the_table_of_the_settings() {
        let mut s = Settings::default();
        let program = lines("T2 M6\nG43 H7\nG1 Z-1 F100");
        let r = offsets(&program, &s, "en");
        assert_eq!(r.code, 1);
        assert!(r.out.contains("Line 2: G43 asks for H7"), "{}", r.out);
        // a program that asks for what the table has is quiet
        s.tuning.tools =
            crate::tools::ToolTable::parse("tool = 2 | diameter=3\ntool = 7 | diameter=3\n");
        let quiet = offsets(&lines("T7 M6\nG43 H7\nG1 Z-1 F100"), &s, "en");
        assert_eq!((quiet.out.as_str(), quiet.code), ("", 0));
    }

    #[test]
    fn the_tools_read_the_flat_program_and_say_so_or_say_why_they_could_not() {
        let s = Settings::default();
        let looped = lines("#1 = 10\no1 repeat [3]\nG1 X#1 F600\nG1 X0\no1 endrepeat\nM30");
        let plain = lines("G1 X10 F600\nG1 X0\nG1 X10 F600\nG1 X0\nG1 X10 F600\nG1 X0\nM30");
        let (a, b) = (times(&looped, &s, "en"), times(&plain, &s, "en"));
        assert_eq!((a.out.as_str(), a.code), (b.out.as_str(), 0));
        assert!(
            a.err.starts_with("The parameters, expressions"),
            "{}",
            a.err
        );
        assert!(b.err.is_empty());
        // a program that cannot be worked out is read as written, with the reason on the standard error
        let bad = times(&lines("G1 X#9 F600"), &s, "en");
        assert_eq!(bad.code, 0);
        assert!(bad.err.starts_with("Line 1: the parameter"), "{}", bad.err);
        // what a tool finds is said with the line of the program, not of the flat one
        let r = offsets(&lines("#1 = 7\nT2 M6\nG43 H#1\nG1 Z-1 F100"), &s, "en");
        assert_eq!(r.code, 1);
        assert!(r.out.contains("Line 3: G43 asks for H7"), "{}", r.out);
        assert!(
            r.err.starts_with("The parameters, expressions"),
            "{}",
            r.err
        );
        for out in [
            life(&looped, &s, "en"),
            holder(&looped, &s, "en"),
            lookahead(&looped, &s, &crate::motioncfg::MotionCfg::default(), "en"),
            stock_sim(&looped, &s, &crate::motioncfg::MotionCfg::default(), "en"),
        ] {
            assert!(out.err.contains("made from the 6 lines"), "{}", out.err);
        }
    }

    #[test]
    fn format_check_names_the_profile_that_does_not_exist_and_reads_the_others() {
        let r = format_check(&lines("G90\nG41 G1 X5 F100\nM30"), "grbl", "en");
        assert_eq!(r.code, 1);
        assert!(
            r.out.contains("Line 2: G41 is not in the list of grbl"),
            "{}",
            r.out
        );
        let ok = format_check(&lines("G90\nG1 X5 F100\nM30"), "GRBL", "en");
        assert_eq!((ok.out.as_str(), ok.code), ("", 0));
        let bad = format_check(&lines("G90"), "nosuchprofile", "en");
        assert_eq!(bad.code, 2);
        assert!(
            bad.err
                .contains("No format profile is named 'nosuchprofile'"),
            "{}",
            bad.err
        );
        // only information is not something to read
        let info = format_check(&lines("G90\nG1 X5 F100"), "grbl", "en");
        assert!(info.out.contains("does not end with M2 or M30"));
        assert_eq!(info.code, 0);
    }

    #[test]
    fn compare_exits_1_when_the_programs_differ_and_0_when_they_do_not() {
        let s = Settings::default();
        let a = lines("G21 G90\nG1 X10 F600");
        let same = compare(&a, &a, ("a.nc", "b.nc"), &s, "en");
        assert_eq!(same.code, 0);
        assert!(same.out.starts_with("Comparison of a.nc and b.nc\n"));
        let other = compare(
            &a,
            &lines("G21 G90\nG1 X99 F600"),
            ("a.nc", "b.nc"),
            &s,
            "en",
        );
        assert_eq!(other.code, 1);
        assert!(
            other.out.contains("Cutting length: 10.0 mm -> 99.0 mm"),
            "{}",
            other.out
        );
    }

    #[test]
    fn the_options_pick_the_tool_and_the_files_are_read() {
        let a = Temp::new("a.nc", "G21\nG1 X25.4 F254\n");
        let b = Temp::new("b.nc", "G21\nG1 X50.8 F254\n");
        let s = Settings::default();
        let o = options(&["--convert", "in", &a.arg()]);
        assert!(wanted(&o));
        let r = run_in(&o, &s);
        assert_eq!((r.out.as_str(), r.code), ("G20\nG1 X1 F10\n", 0));
        let o = options(&["--times", &a.arg()]);
        assert!(run_in(&o, &s).out.contains("Cutting"));
        let o = options(&["--compare", &b.arg(), &a.arg()]);
        let r = run_in(&o, &s);
        assert_eq!(r.code, 1);
        assert!(r.out.contains("25.4 mm -> 50.8 mm"), "{}", r.out);
        let o = options(&["--format", "full", &a.arg()]);
        assert_eq!(run_in(&o, &s).code, 0);
        // a file that is not there is an error and says which
        let o = options(&["--offsets", "cnc11_no_such_file.nc"]);
        let r = run_in(&o, &s);
        assert_eq!(r.code, 1);
        assert!(r.err.contains("cnc11_no_such_file.nc"), "{}", r.err);
        // no tool asked for
        assert!(!wanted(&options(&[&a.arg()])));
    }

    #[test]
    fn a_file_in_a_code_page_is_read_byte_by_byte() {
        let t = Temp::new("cp.nc", "G21\n(caf\u{e9})\nG1 X1\n");
        let bytes = std::fs::read(&t.0).unwrap();
        // the file holds UTF-8; each of its bytes becomes a character
        let l = read_lines(&t.0).unwrap();
        assert_eq!(l.len(), 3);
        assert_eq!(
            l[1].chars().count(),
            bytes.split(|&b| b == b'\n').nth(1).unwrap().len()
        );
    }

    #[test]
    fn a_missing_file_option_or_name_is_an_error_not_a_panic() {
        let s = Settings::default();
        let o = Options {
            times: true,
            ..Options::default()
        };
        assert_eq!(run_in(&o, &s).code, 2);
        let nothing = Options {
            file: Some(PathBuf::from("cnc11_none.nc")),
            ..Options::default()
        };
        assert_eq!(run_in(&nothing, &s).code, 1);
    }

    /// A path in the temporary folder that nothing is at, removed when the test is over whatever was written there.
    struct Spot(PathBuf);

    impl Spot {
        fn new(name: &str) -> Spot {
            let path = std::env::temp_dir()
                .join(format!("phoenix-cnc-tools-{}-{name}", std::process::id()));
            let _ = std::fs::remove_file(&path);
            Spot(path)
        }

        fn arg(&self) -> String {
            self.0.to_string_lossy().to_string()
        }
    }

    impl Drop for Spot {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn what_a_tool_prints_goes_to_a_new_file_and_never_over_one_that_is_there() {
        let input = Temp::new("out-in.nc", "G21\nG1 X25.4 F254\n");
        let out = Spot::new("out.nc");
        let s = Settings::default();
        let o = options(&["--convert", "in", "--out", &out.arg(), &input.arg()]);
        let r = run_in(&o, &s);
        assert_eq!((r.out.as_str(), r.code), ("", 0));
        assert!(
            r.err.contains("2 numbers in 2 lines were converted"),
            "{}",
            r.err
        );
        assert!(
            r.err.ends_with(&format!("{} was written\n", out.arg())),
            "{}",
            r.err
        );
        assert_eq!(std::fs::read_to_string(&out.0).unwrap(), "G20\nG1 X1 F10\n");
        // the same file again is refused and keeps what it had
        let again = run_in(&o, &s);
        assert_eq!(again.code, 1);
        assert!(
            again
                .err
                .contains("is there already and is not written over"),
            "{}",
            again.err
        );
        assert_eq!(std::fs::read_to_string(&out.0).unwrap(), "G20\nG1 X1 F10\n");
        // the program that was read is not written over either
        let same = options(&["--convert", "in", "--out", &input.arg(), &input.arg()]);
        assert_eq!(run_in(&same, &s).code, 1);
        assert_eq!(
            std::fs::read_to_string(&input.0).unwrap(),
            "G21\nG1 X25.4 F254\n"
        );
        // the refusal is told in the language asked for
        let es = run_in(
            &options(&[
                "--convert",
                "in",
                "--out",
                &out.arg(),
                "--lang",
                "es",
                &input.arg(),
            ]),
            &s,
        );
        assert!(
            es.err.contains("ya existe y no se sobrescribe"),
            "{}",
            es.err
        );
        // a place that cannot be written is an error that says so
        let nowhere = std::env::temp_dir()
            .join("phoenix-cnc-no-such-folder")
            .join("x.nc");
        let bad = run_in(
            &options(&["--times", "--out", &nowhere.to_string_lossy(), &input.arg()]),
            &s,
        );
        assert_eq!(bad.code, 1);
        assert!(bad.err.contains("could not be written"), "{}", bad.err);
    }

    #[test]
    fn the_exit_code_of_the_tool_is_kept_when_its_text_goes_to_a_file() {
        let input = Temp::new("out-code.nc", "G21\nG1 X1\nG20\nG1 X1\n");
        let out = Spot::new("out-code.txt");
        let o = options(&["--convert", "mm", "--out", &out.arg(), &input.arg()]);
        assert_eq!(run_in(&o, &Settings::default()).code, 1);
        assert!(out.0.is_file());
    }

    #[test]
    fn a_format_profile_of_the_user_is_found_by_its_path_or_by_its_name_beside_the_settings() {
        let program = Temp::new("fmt.nc", "G90\nG41 G1 X5 F100\nM30\n");
        let mine = Temp::new("mine.txt", "base = grbl\nallow_g = 41\n");
        let s = Settings::default();
        // GRBL does not list G41; the profile of the user does
        let grbl = run_in(&options(&["--format", "grbl", &program.arg()]), &s);
        assert_eq!(grbl.code, 1);
        let user = run_in(&options(&["--format", &mine.arg(), &program.arg()]), &s);
        assert_eq!((user.out.as_str(), user.code), ("", 0), "{}", user.err);
        // by name, next to the settings file
        let settings = std::env::temp_dir().join(format!("cnc-fmt-{}.cfg", std::process::id()));
        let beside = crate::postcheck::profile_path(&settings, "shop").unwrap();
        std::fs::write(&beside, "base = grbl\nallow_g = 41\n").unwrap();
        let named = run_with(
            &options(&["--format", "shop", &program.arg()]),
            &s,
            Some(&settings),
        );
        let _ = std::fs::remove_file(&beside);
        assert_eq!((named.out.as_str(), named.code), ("", 0), "{}", named.err);
        // without the settings file the name is not known
        let lost = run_in(&options(&["--format", "shop", &program.arg()]), &s);
        assert_eq!(lost.code, 2);
        assert!(lost.err.contains("no file has that name"), "{}", lost.err);
        // a file with lines that cannot be used is named line by line
        let broken = Temp::new(
            "broken.txt",
            "base = grbl\nflavour = sweet\nmax_line = lots\n",
        );
        let b = run_in(&options(&["--format", &broken.arg(), &program.arg()]), &s);
        assert_eq!(b.code, 1);
        assert!(
            b.err.contains("Line 2 of the profile: 'flavour'"),
            "{}",
            b.err
        );
        assert!(
            b.err
                .contains("Line 3 of the profile: the value of 'max_line'"),
            "{}",
            b.err
        );
    }

    #[test]
    fn the_holder_the_life_the_restart_and_the_templates_run_from_the_options() {
        let program = Temp::new(
            "tools4.nc",
            "T1 M6\nG21 G90\nM3 S9000\nG0 Z5\nG1 Z-6 F600\nG1 X60\nG0 Z5\nG0 X0\nG1 Z-1 F600\nG1 X60\nM30\n",
        );
        let mut s = Settings::default();
        s.tuning.tools =
            crate::tools::ToolTable::parse("tool = 1 | diameter=3 | reach=5 | life=0.15\n");
        // the holder
        let h = run_in(&options(&["--holder", &program.arg()]), &s);
        assert_eq!(h.code, 1);
        assert!(
            h.out
                .contains("Line 5: tool 1 cuts 6.00 mm below the surface"),
            "{}",
            h.out
        );
        // the life: the tool wears out in the second pass
        let l = run_in(&options(&["--life", &program.arg()]), &s);
        assert_eq!(l.code, 1);
        assert!(
            l.out.starts_with("Wear of the tools by pass\n"),
            "{}",
            l.out
        );
        assert!(l.out.contains("Tool 1 is worn out in pass"), "{}", l.out);
        s.tuning.tools = crate::tools::ToolTable::parse("tool = 1 | diameter=3 | life=100\n");
        let calm = run_in(&options(&["--life", &program.arg()]), &s);
        assert_eq!(calm.code, 0);
        // the restart
        let r = run_in(&options(&["--restart", "8", &program.arg()]), &s);
        assert_eq!(r.code, 0);
        assert!(
            r.out
                .starts_with("(restart at line 8 of the program)\nG21\nG90\n"),
            "{}",
            r.out
        );
        assert!(
            r.out
                .contains("M0 (restart: check the machine, then resume)\nG0\nG0 X0\n"),
            "{}",
            r.out
        );
        assert!(
            r.err
                .starts_with("Restart at line 8: the 7 lines before it were read"),
            "{}",
            r.err
        );
        let past = run_in(&options(&["--restart", "99", &program.arg()]), &s);
        assert_eq!(past.code, 1);
        assert!(past.err.contains("there is no line 99"), "{}", past.err);
        // the templates need no program
        let t = run_in(&options(&["--template", "router"]), &s);
        assert_eq!(
            (t.code, t.out.as_str()),
            (
                0,
                crate::templates::find("router")
                    .unwrap()
                    .settings_text()
                    .as_str()
            )
        );
        let list = run_in(&options(&["--templates", "--lang", "de"]), &s);
        assert!(list.out.starts_with("Maschinenvorlagen"), "{}", list.out);
        assert_eq!(list.out.lines().count(), 5);
        // and can go to a file
        let out = Spot::new("template.cfg");
        let w = run_in(
            &options(&["--template", "pcb-mill", "--out", &out.arg()]),
            &s,
        );
        assert_eq!(w.code, 0);
        assert!(std::fs::read_to_string(&out.0)
            .unwrap()
            .starts_with("# phoenix-cnc template pcb-mill\n"));
        assert_eq!(
            run_in(
                &options(&["--template", "pcb-mill", "--out", &out.arg()]),
                &s
            )
            .code,
            1
        );
    }

    #[test]
    fn programs_from_a_fixed_seed_go_through_every_tool_without_a_panic_or_a_hole_in_any_language()
    {
        let pieces = [
            "T1 M6",
            "T2 M6",
            "G20",
            "G21",
            "G90",
            "G91",
            "G17",
            "G18",
            "G54",
            "G55",
            "M3 S9000",
            "M5",
            "M8",
            "G0 X5 Y5",
            "G0 Z5",
            "G1 Z-3 F200",
            "G1 X10 Y12 F400",
            "G2 X20 Y0 R12 F300",
            "G81 X3 Y3 Z-4 R1 F100",
            "G80",
            "G41 D1",
            "G40",
            "G43 H1",
            "G92 X1",
            "G4 P1",
            "M30",
            "(a comment)",
            "",
            "G1 X-2.123456789 F80",
            "G83 X1 Y1 Z-9 R1 Q2 F100",
        ];
        let mut seed = 31u64;
        let mut next = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize
        };
        let mut s = Settings::default();
        s.tuning.tools = crate::tools::ToolTable::parse(
            "tool = 1 | diameter=3 | reach=4 | life=0.2\ntool = 2 | diameter=6 | reach=8 | life=5 | used=4.9\n",
        );
        let mut texts = 0;
        for _ in 0..250 {
            let n = 1 + next() % 25;
            let p: Vec<String> = (0..n)
                .map(|_| pieces[next() % pieces.len()].to_string())
                .collect();
            let line = 1 + next() % p.len();
            for lang in crate::words::LANGS {
                let all = [
                    holder(&p, &s, lang),
                    life(&p, &s, lang),
                    restart(&p, line, lang),
                    format_check(&p, "full", lang),
                    convert(&p, true, lang),
                    template(Some("engraver"), lang),
                ];
                for r in all {
                    assert!((0..=2).contains(&r.code), "{p:?}");
                    assert!(
                        !r.out.contains('{') && !r.err.contains('{'),
                        "{lang} {p:?}\n{}\n{}",
                        r.out,
                        r.err
                    );
                    texts += 1;
                }
            }
        }
        assert_eq!(texts, 250 * 8 * 6);
    }

    #[test]
    fn lookahead_prints_the_two_times_and_the_motion_file_changes_them() {
        let program = Temp::new("la.nc", "G21 G90\nG1 X10 F600\nG1 X20\nG1 X30\nG1 X40\n");
        let s = Settings::default();
        let r = run_in(&options(&["--lookahead", &program.arg()]), &s);
        assert_eq!(r.code, 0, "{}", r.err);
        let lines: Vec<&str> = r.out.lines().collect();
        assert!(lines[0].starts_with("Time with look-ahead: "), "{}", r.out);
        assert!(lines[1].starts_with("Time stopping at every move: "));
        assert!(r.out.contains("Moves: 4") && r.out.contains("Full stops: 1"));
        // in Portuguese of Portugal
        let pt = run_in(
            &options(&["--lookahead", "--lang", "pt", &program.arg()]),
            &s,
        );
        assert!(pt.out.starts_with("Tempo com antecipação: "), "{}", pt.out);
        // a motion file beside the settings: its lines that are wrong are told in the language and the rest is read
        let dir = std::env::temp_dir().join(format!("cnc_clitools_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = dir.join("phoenix-cnc.txt");
        std::fs::write(
            dir.join("phoenix-cnc-motion.txt"),
            "accel_x = 400\nbogus = 1\njog_stale_ms = 5\n",
        )
        .unwrap();
        let es = run_with(
            &options(&["--lookahead", "--lang", "es", &program.arg()]),
            &s,
            Some(&settings),
        );
        assert_eq!(es.code, 0);
        assert!(
            es.err
                .contains("phoenix-cnc-motion.txt: 2: clave desconocida"),
            "{}",
            es.err
        );
        assert!(es.err.contains("3: fuera de rango"), "{}", es.err);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_prints_the_program_of_a_drawing_and_says_what_it_did_not_read() {
        let svg = Temp::new(
            "imp.svg",
            r#"<svg width="20mm" height="20mm" viewBox="0 0 20 20"><rect x="5" y="5" width="10" height="10"/><text>x</text></svg>"#,
        );
        let s = Settings::default();
        let r = run_in(&options(&["--import", &svg.arg()]), &s);
        assert_eq!(r.code, 1, "{}", r.err);
        assert!(
            r.out.starts_with("G21 G90 G17\n") && r.out.contains("G1 Z-0.5 F100"),
            "{}",
            r.out
        );
        assert!(r
            .err
            .contains("Some commands or elements of the file are not read."));
        assert!(r.err.contains("Paths read: 1"));
        // the program can be read back by the path of the program
        let lines: Vec<String> = r.out.lines().map(str::to_string).collect();
        assert!(crate::gcode::toolpath(&lines).len() > 4);
        // a file that is not a drawing is an error in the language, and a missing one too
        let junk = Temp::new("imp.txt", "hello");
        let e = run_in(&options(&["--import", "--lang", "de", &junk.arg()]), &s);
        assert_eq!(e.code, 1);
        assert!(
            e.err.contains("Das Format der Datei ist nicht bekannt."),
            "{}",
            e.err
        );
        assert_eq!(
            run_in(&options(&["--import", "cnc_no_such_drawing.svg"]), &s).code,
            1
        );
    }

    #[test]
    fn tools_units_goes_with_a_table_and_not_with_the_own_format() {
        for bad in [
            &["--tools-units", "in", "a.nc"][..],
            &["--tools-units", "cm", "--tools-import", "t.csv"][..],
            &["--tools-units", "in", "--tools-export", "phoenix"][..],
        ] {
            assert!(
                Options::parse(bad.iter().map(|a| a.to_string())).is_err(),
                "{bad:?}"
            );
        }
        assert!(options(&["--tools-units", "IN", "--tools-import", "t.csv"]).tools_inches);
        let table = Temp::new("inch.tbl", "T1 Z0 D0.25\n");
        let r = run_in(
            &options(&["--tools-import", &table.arg(), "--tools-units", "in"]),
            &Settings::default(),
        );
        assert_eq!(
            (r.code, r.out.as_str()),
            (0, "tool = 1 | diameter=6.35\n"),
            "{}",
            r.err
        );
    }

    #[test]
    fn post_runs_a_post_processor_on_a_program_or_on_an_import() {
        let program = Temp::new("post.nc", "G0 X1\nT1 M6\nG1 X2 F100 (cut)\n");
        let post = Temp::new(
            "post-rules.txt",
            "header = G21\nreplace = G0 -> G00\ndrop = M6\nscript = tidy\n",
        );
        let s = Settings::default();
        let r = run_in(&options(&["--post", &post.arg(), &program.arg()]), &s);
        // a script that is not run is something to read
        assert_eq!(r.code, 1, "{}", r.err);
        assert_eq!(r.out, "G21\nG00 X1\nT1\nG1 X2 F100 (cut)\n");
        // the script is not run and the program says so (the switch is off)
        assert!(r.err.contains("Scripts are switched off"), "{}", r.err);
        // with an import
        let svg = Temp::new(
            "post.svg",
            r#"<svg width="10mm" height="10mm" viewBox="0 0 10 10"><line x1="0" y1="0" x2="10" y2="0"/></svg>"#,
        );
        let i = run_in(
            &options(&["--import", "--post", &post.arg(), &svg.arg()]),
            &s,
        );
        assert!(i.out.starts_with("G21\n"), "{}", i.out);
        // a post-processor that is not there
        let none = run_in(&options(&["--post", "nothere", &program.arg()]), &s);
        assert_eq!(none.code, 1);
        assert!(none
            .err
            .contains("There is no post-processor with that name."));
        // by its name, beside the settings
        let dir = std::env::temp_dir().join(format!("cnc_clipost_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("phoenix-cnc-post-mine.txt"), "footer = M30\n").unwrap();
        let byname = run_with(
            &options(&["--post", "mine", &program.arg()]),
            &s,
            Some(&dir.join("phoenix-cnc.txt")),
        );
        assert!(byname.out.ends_with("M30\n"), "{}", byname.out);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "scripts")]
    #[test]
    fn a_script_that_fails_prints_no_program_and_ends_with_1() {
        let dir = std::env::temp_dir().join(format!("cnc_clifail_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("phoenix-cnc-motion.txt"), "post_scripts = on\n").unwrap();
        std::fs::write(dir.join("phoenix-cnc-post-bad.txt"), "script = bad.lua\n").unwrap();
        std::fs::write(dir.join("bad.lua"), "error('no')\n").unwrap();
        let program = Temp::new("postfail.nc", "G0 X1\n");
        let r = run_with(
            &options(&["--post", "bad", &program.arg()]),
            &Settings::default(),
            Some(&dir.join("phoenix-cnc.txt")),
        );
        assert_eq!((r.code, r.out.as_str()), (1, ""), "{}", r.err);
        assert!(r.err.contains("stopped with an error"), "{}", r.err);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_new_options_need_a_file_and_are_tools_that_print() {
        for args in [["--lookahead"], ["--import"]] {
            assert!(Options::parse(args.iter().map(|a| a.to_string())).is_err());
        }
        assert!(Options::parse(["--post".to_string(), "x".to_string()]).is_err());
        assert!(Options::parse(["--post".to_string()]).is_err());
        assert!(
            Options::parse(["--post".to_string(), " ".to_string(), "a.nc".to_string()]).is_err()
        );
        let o = options(&["--lookahead", "a.nc"]);
        assert!(wanted(&o));
        assert!(wanted(&options(&["--import", "a.svg"])));
        assert!(wanted(&options(&["--post", "x", "a.nc"])));
        let help = crate::cli::help_text();
        for w in ["--lookahead", "--import", "--post NAME"] {
            assert!(help.contains(w), "{w}");
        }
    }

    #[test]
    fn flatten_prints_the_program_worked_out_and_refuses_what_it_cannot_work_out() {
        let s = Settings::default();
        let ok = Temp::new(
            "flat.nc",
            "#1 = 4\no1 sub\nG1 X#1 F100\no1 endsub\no1 call [2]\no1 call [3]\nM30\n",
        );
        let o = options(&["--flatten", &ok.arg()]);
        assert!(o.flatten && wanted(&o));
        let r = run_in(&o, &s);
        assert_eq!(
            (r.code, r.out.as_str()),
            (0, "G1 X2 F100\nG1 X3 F100\nM30\n")
        );
        assert!(r.err.is_empty(), "{}", r.err);
        // a program with nothing to work out is printed as it is
        let plain = Temp::new("plain.nc", "G21 G90\nG1 X1 F100\n");
        assert_eq!(
            run_in(&options(&["--flatten", &plain.arg()]), &s).out,
            "G21 G90\nG1 X1 F100\n"
        );
        // a parameter that was never given a value: nothing is printed, the line and the reason are told in the language
        let bad = Temp::new("flatbad.nc", "G21\nG1 X#7 F100\n");
        let e = run_in(&options(&["--flatten", "--lang", "es", &bad.arg()]), &s);
        assert_eq!(e.code, 1);
        assert!(e.out.is_empty(), "{}", e.out);
        assert!(
            e.err.contains("Línea 2:") && e.err.contains("#7"),
            "{}",
            e.err
        );
        // it needs a file and is in the help
        assert!(Options::parse(["--flatten".to_string()]).is_err());
        assert!(crate::cli::help_text().contains("--flatten"));
    }

    #[test]
    fn the_part_probe_runs_only_when_the_motion_file_switches_it_on() {
        let dir = std::env::temp_dir().join(format!("eh3d-cnc-partprobe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = dir.join("phoenix-cnc.cfg");
        let motion = dir.join("phoenix-cnc-motion.txt");
        let o = Options::parse(["--part-probe".to_string()]).unwrap();
        assert!(o.part_probe && wanted(&o));
        let off = part_probe(Some(&settings), "en");
        assert!(off.out.is_empty() && off.err.contains("part_probe = on") && off.code == 1);
        std::fs::write(&motion, "part_probe = on\n").unwrap();
        let on = part_probe(Some(&settings), "es");
        assert_eq!((on.code, on.err.as_str()), (0, ""));
        assert!(
            on.out.contains("G38.2") && on.out.contains("pieza simulada"),
            "{}",
            on.out
        );
        // a line that cannot be used may be a size: nothing is probed
        std::fs::write(&motion, "part_probe = on\npart_probe_width = wide\n").unwrap();
        let bad = part_probe(Some(&settings), "en");
        assert!(bad.out.is_empty() && bad.code == 1, "{}", bad.err);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stock_sim_runs_only_when_the_motion_file_switches_it_on_and_says_what_is_wrong() {
        let s = Settings::default();
        let program = Temp::new("stock.nc", "G0 Z5\nG0 X5 Y5\nG1 Z-1 F100\nG1 X15\nG0 Z5\n");
        let o = options(&["--stock-sim", &program.arg()]);
        assert!(o.stock_sim && wanted(&o));
        // no motion file: the simulation is off, nothing is simulated and the reason is told
        let r = run_in(&o, &s);
        assert_eq!((r.code, r.out.as_str()), (1, ""), "{}", r.err);
        assert!(r.err.contains("stock_sim = on"), "{}", r.err);
        let dir = std::env::temp_dir().join(format!("cnc_stocksim_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = dir.join("phoenix-cnc.txt");
        std::fs::write(
            dir.join("phoenix-cnc-motion.txt"),
            "stock_sim = on\nstock_x = 20\nstock_y = 20\nstock_z = 5\nstock_tool = 2\n",
        )
        .unwrap();
        let on = run_with(&o, &s, Some(&settings));
        assert_eq!(on.code, 0, "{}{}", on.out, on.err);
        assert!(
            on.out.starts_with("Stock: the program takes away 24 mm"),
            "{}",
            on.out
        );
        // a rapid move into the block: exit code 1 and the line in the language
        let bad = Temp::new("stockbad.nc", "G0 Z5\nG0 X5 Y5\nG0 Z-1\n");
        let es = run_with(
            &options(&["--stock-sim", "--lang", "es", &bad.arg()]),
            &s,
            Some(&settings),
        );
        assert_eq!(es.code, 1, "{}", es.err);
        assert!(es.out.contains("Línea 3:"), "{}", es.out);
        assert!(Options::parse(["--stock-sim".to_string()]).is_err());
        assert!(crate::cli::help_text().contains("--stock-sim"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn autolevel_runs_only_when_the_motion_file_switches_it_on_and_prints_the_program_and_the_report(
    ) {
        let s = Settings::default();
        let program = Temp::new(
            "autolevel.nc",
            "G21 G90\nG0 Z5\nG0 X0 Y0\nG1 Z-1 F100\nG1 X10 F100\nM30\n",
        );
        let map = Temp::new("autolevel.map", "heightmap 0 0 10 10 2 2\n0 0.2\n0 0.2\n");
        let o = options(&["--autolevel", &map.arg(), &program.arg()]);
        assert!(o.autolevel.is_some() && wanted(&o));
        // no motion file: the autolevel is off, nothing is made and the reason is told
        let r = run_in(&o, &s);
        assert_eq!((r.code, r.out.as_str()), (1, ""), "{}", r.err);
        assert!(r.err.contains("autolevel = on"), "{}", r.err);
        let dir = std::env::temp_dir().join(format!("cnc_autolevel_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = dir.join("phoenix-cnc.txt");
        std::fs::write(
            dir.join("phoenix-cnc-motion.txt"),
            "autolevel = on\nautolevel_segment = 2\n",
        )
        .unwrap();
        // on: the corrected program goes to the output, the report to the error output
        let on = run_with(&o, &s, Some(&settings));
        assert_eq!(on.code, 0, "{}{}", on.out, on.err);
        assert!(on.out.contains("Z-0.8"), "{}", on.out);
        assert!(on.out.lines().count() > 6, "{}", on.out);
        assert!(
            on.err.starts_with("Autolevel: 6 lines became"),
            "{}",
            on.err
        );
        assert!(on.err.contains("Line 5:"), "{}", on.err);
        let es = run_with(
            &options(&["--autolevel", &map.arg(), "--lang", "es", &program.arg()]),
            &s,
            Some(&settings),
        );
        assert!(es.err.starts_with("Autonivelado:"), "{}", es.err);
        // a map that moves a Z more than the limit, a map that is not there and a program with an arc make nothing
        std::fs::write(
            dir.join("phoenix-cnc-motion.txt"),
            "autolevel = on\nautolevel_max_reach = 0.1\n",
        )
        .unwrap();
        let far = run_with(&o, &s, Some(&settings));
        assert_eq!((far.code, far.out.as_str()), (1, ""), "{}", far.err);
        assert!(far.err.contains("autolevel_max_reach"), "{}", far.err);
        std::fs::write(dir.join("phoenix-cnc-motion.txt"), "autolevel = on\n").unwrap();
        let gone = run_with(
            &options(&["--autolevel", "cnc_no_such_map.txt", &program.arg()]),
            &s,
            Some(&settings),
        );
        assert_eq!((gone.code, gone.out.as_str()), (1, ""), "{}", gone.err);
        let arc = Temp::new("autolevelarc.nc", "G0 X0 Y0\nG1 Z0 F1\nG2 X5 Y5 I1 J1\n");
        let curved = run_with(
            &options(&["--autolevel", &map.arg(), &arc.arg()]),
            &s,
            Some(&settings),
        );
        assert_eq!(
            (curved.code, curved.out.as_str()),
            (1, ""),
            "{}",
            curved.err
        );
        assert!(curved.err.contains("3"), "{}", curved.err);
        assert!(Options::parse(["--autolevel".to_string()]).is_err());
        assert!(Options::parse(["--autolevel".to_string(), "m.txt".to_string()]).is_err());
        assert!(crate::cli::help_text().contains("--autolevel"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    const BOARD_COPPER: &str = "%FSLAX34Y34*%\n%MOMM*%\n%TF.FileFunction,Copper,L1,Top*%\n%ADD10C,0.500*%\nD10*\nX0Y0D02*\nX100000Y0D01*\nM02*\n";
    const BOARD_DRILL: &str =
        "M48\nMETRIC,TZ\nT1C0.800\nT2C1.000\n%\nT1\nX5.0Y5.0\nX10.0Y5.0\nT2\nX20.0Y10.0\nM30\n";

    #[test]
    fn the_dialect_check_passes_for_every_dialect_and_says_so_in_the_language() {
        let s = Settings::default();
        for d in ["grbl", "grblhal", "marlin"] {
            let r = run_in(&options(&["--dialect-check", d]), &s);
            assert_eq!(r.code, 0, "{d}: {}{}", r.out, r.err);
            assert!(r.out.contains("Dialect check passed"), "{}", r.out);
            assert_eq!(r.out.lines().filter(|l| l.starts_with("ok ")).count(), 4);
        }
        let es = run_in(&options(&["--dialect-check", "marlin", "--lang", "es"]), &s);
        assert!(
            es.out.contains("Prueba del dialecto superada"),
            "{}",
            es.out
        );
        // a name that is no dialect is an error of the program
        let r = dialect_check("nothing", None, "en");
        assert_eq!(r.code, 2);
        assert!(r.err.contains("unknown dialect"));
    }

    #[test]
    fn a_board_is_imported_as_isolation_profile_or_drill_and_the_failures_are_told() {
        let s = Settings::default();
        let copper = Temp::new("top.gbr", BOARD_COPPER);
        let r = run_in(&options(&["--import", &copper.arg()]), &s);
        assert_eq!(r.code, 0, "{}", r.err);
        assert!(r.out.starts_with("G21 G90 G17\n"));
        assert!(
            r.err.contains("Layer: isolation") && r.err.contains("Paths read:"),
            "{}",
            r.err
        );
        // the program written is read back by the path of the program
        let lines: Vec<String> = r.out.lines().map(str::to_string).collect();
        assert!(crate::gcode::toolpath(&lines).len() > 4);
        // the operator says what to cut: the same strokes as a profile (open, so it says so)
        let p = run_in(
            &options(&["--import", "--layer", "profile", &copper.arg()]),
            &s,
        );
        assert_eq!(p.code, 1, "{}", p.err);
        assert!(
            p.err.contains("Layer: profile") && p.err.contains("outline is not closed"),
            "{}",
            p.err
        );
        let m = run_in(&options(&["--import", "--mirror", &copper.arg()]), &s);
        assert_eq!(m.code, 1);
        assert!(m.err.contains("mirrored"), "{}", m.err);
        let drill = Temp::new("holes.drl", BOARD_DRILL);
        // drilling asks for the speed of the spindle
        let none = run_in(&options(&["--import", &drill.arg()]), &s);
        assert!(
            none.code == 1 && none.err.contains("pcb_rpm"),
            "{}",
            none.err
        );
        let dir = std::env::temp_dir().join(format!("eh3d-cnc-drill-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("phoenix-cnc.cfg");
        std::fs::write(dir.join("phoenix-cnc-motion.txt"), "pcb_rpm = 10000\n").unwrap();
        let d = run_with(&options(&["--import", &drill.arg()]), &s, Some(&cfg));
        assert_eq!(d.code, 0, "{}", d.err);
        assert!(
            d.err.contains("Holes and slots: 3") && d.err.contains("Drill sizes: 2"),
            "{}",
            d.err
        );
        assert!(d.out.contains("M0 (change to drill 0.8 mm)"));
        // a layer that is not cut, in German, and a layer that is not a drill file
        let mask = Temp::new(
            "mask.gts",
            &BOARD_COPPER.replace("Copper,L1,Top", "Soldermask,Top"),
        );
        let w = run_in(&options(&["--import", "--lang", "de", &mask.arg()]), &s);
        assert_eq!(w.code, 1);
        assert!(w.err.contains("keine Lage"), "{}", w.err);
        let wrong = run_in(
            &options(&["--import", "--layer", "drill", &copper.arg()]),
            &s,
        );
        assert_eq!(wrong.code, 1, "{}", wrong.err);
        // the post-processor works on a board too
        let post = Temp::new("board-post.txt", "header = (board)\nreplace = G0 -> G00\n");
        let with = run_with(
            &options(&["--import", "--post", &post.arg(), &drill.arg()]),
            &s,
            Some(&cfg),
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            with.out.starts_with("(board)\n") && with.out.contains("G00 X5 Y5"),
            "{}",
            with.out
        );
    }

    #[test]
    fn the_pockets_make_nothing_until_the_motion_file_switches_each_on_and_say_why_in_the_language()
    {
        let s = Settings::default();
        let rect = options(&["--pocket-rect"]);
        let round = options(&["--pocket-round"]);
        assert!(rect.pocket_rect && wanted(&rect) && round.pocket_round && wanted(&round));
        // no settings file at all: the defaults, which are off
        let r = run_in(&rect, &s);
        assert_eq!((r.code, r.out.as_str()), (1, ""), "{}", r.err);
        assert!(r.err.contains("pocket_rect = on"), "{}", r.err);
        let r = run_in(&round, &s);
        assert_eq!((r.code, r.out.as_str()), (1, ""), "{}", r.err);
        assert!(r.err.contains("pocket_round = on"), "{}", r.err);
        let dir = std::env::temp_dir().join(format!("cnc_pockets_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = dir.join("phoenix-cnc.txt");
        let motion = dir.join("phoenix-cnc-motion.txt");
        // one on does not switch the other on
        std::fs::write(&motion, "pocket_rect = on\n").unwrap();
        let on = run_with(&rect, &s, Some(&settings));
        assert_eq!(on.code, 0, "{}", on.err);
        assert!(on.err.is_empty(), "{}", on.err);
        assert_eq!(
            on.out.lines().next(),
            Some("(rectangular pocket 40 x 25 at 0, 0, depth 3)")
        );
        let other = run_with(&round, &s, Some(&settings));
        assert_eq!((other.code, other.out.as_str()), (1, ""));
        // the numbers of the file, in the language of the window
        std::fs::write(
            &motion,
            "pocket_round = on\nround_diameter = 20\nround_tool = 4\nround_stepover = 2\nround_depth = 1\nround_step = 1\nround_x = 5\n",
        )
        .unwrap();
        let on = run_with(&round, &s, Some(&settings));
        assert_eq!(on.code, 0, "{}", on.err);
        assert_eq!(
            on.out.lines().next(),
            Some("(round pocket diameter 20 at 5, 0, depth 1)")
        );
        assert!(on.out.contains("G3 X13 Y0 I-8 J0 F600\n"), "{}", on.out);
        // a tool that does not fit makes nothing and the reason is said in German
        std::fs::write(
            &motion,
            "pocket_rect = on\nrect_tool = 30\nrect_width = 20\nrect_height = 20\nrect_depth = 0\n",
        )
        .unwrap();
        let big = run_with(
            &options(&["--pocket-rect", "--lang", "de"]),
            &s,
            Some(&settings),
        );
        assert_eq!(big.code, 1);
        assert!(big.out.is_empty());
        assert!(
            big.err.contains("phoenix-cnc-motion.txt: 5:")
                && big.err.contains("Werkzeug passt nicht"),
            "{}",
            big.err
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_drill_array_makes_nothing_until_the_motion_file_switches_it_on() {
        let s = Settings::default();
        let o = options(&["--drill-array"]);
        assert!(o.drill_array && wanted(&o));
        // no settings file at all: the defaults, which are off
        let r = run_in(&o, &s);
        assert_eq!((r.code, r.out.as_str()), (1, ""), "{}", r.err);
        assert!(r.err.contains("drill_array = on"), "{}", r.err);
        let dir = std::env::temp_dir().join(format!("cnc_drillarray_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = dir.join("phoenix-cnc.txt");
        let motion = dir.join("phoenix-cnc-motion.txt");
        // the file says off (as the model does): nothing, and the reason is in the language
        std::fs::write(&motion, "drill_array = off\n").unwrap();
        let off = run_with(
            &options(&["--drill-array", "--lang", "es"]),
            &s,
            Some(&settings),
        );
        assert_eq!(off.code, 1);
        assert!(
            off.out.is_empty() && off.err.contains("apagada"),
            "{}",
            off.err
        );
        // on: the program, with the numbers of the file
        std::fs::write(
            &motion,
            "drill_array = on\narray_columns = 2\narray_rows = 2\narray_pitch_x = 5\narray_pitch_y = 4\narray_depth = 1.5\n",
        )
        .unwrap();
        let on = run_with(&options(&["--drill-array"]), &s, Some(&settings));
        assert_eq!(on.code, 0, "{}", on.err);
        assert!(on.err.is_empty(), "{}", on.err);
        assert_eq!(on.out.lines().next(), Some("(drill array 2 x 2, 4 holes)"));
        assert!(on.out.contains("G0 X5 Y0\n") && on.out.contains("G0 X5 Y4\n"));
        assert!(on.out.contains("G1 Z-1.5 F100\n"));
        // a grid over the limit makes nothing, and a line of the file that cannot be used is named first
        std::fs::write(
            &motion,
            "drill_array = on\narray_columns = 20\narray_rows = 20\narray_max_holes = 100\narray_depth = 0\n",
        )
        .unwrap();
        let many = run_with(
            &options(&["--drill-array", "--lang", "de"]),
            &s,
            Some(&settings),
        );
        assert_eq!(many.code, 1);
        assert!(many.out.is_empty());
        assert!(
            many.err.contains("phoenix-cnc-motion.txt: 5:") && many.err.contains("400 Löcher"),
            "{}",
            many.err
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_table_of_tools_is_exported_and_imported_from_the_command_line() {
        let s = Settings::default();
        let dir = std::env::temp_dir().join(format!("cnc_toolio_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = dir.join("phoenix-cnc.txt");
        // no table: nothing is printed and the tool ends with 1, with the reason in the language
        let none = run_with(&options(&["--tools-export", "csv"]), &s, Some(&settings));
        assert_eq!((none.code, none.out.as_str()), (1, ""));
        assert!(none.err.contains("phoenix-cnc-tools.txt"), "{}", none.err);
        let none_es = run_with(
            &options(&["--tools-export", "csv", "--lang", "es"]),
            &s,
            Some(&settings),
        );
        assert!(none_es.err.contains("no hay tabla"), "{}", none_es.err);
        std::fs::write(
            dir.join("phoenix-cnc-tools.txt"),
            "tool = 1 | name=V bit | diameter=0.2 | flutes=1\ntool = 2 | name=Mill | diameter=2 | length=-3\n",
        )
        .unwrap();
        let csv = run_with(&options(&["--tools-export", "csv"]), &s, Some(&settings));
        assert_eq!(csv.code, 0, "{}", csv.err);
        assert!(csv.out.contains("1,V bit,0.2,0,1,0,0,0\n"), "{}", csv.out);
        // the line of LinuxCNC says that the flutes are not kept
        let lc = run_with(
            &options(&["--tools-export", "linuxcnc"]),
            &s,
            Some(&settings),
        );
        assert_eq!(lc.code, 0);
        assert_eq!(lc.out, "T1 P1 Z0 D0.2 ;V bit\nT2 P2 Z-3 D2 ;Mill\n");
        assert!(lc.err.contains("1 tools hold"), "{}", lc.err);
        // the file that goes out is read back by the import, and goes to a new file with --out
        let written = dir.join("table.csv");
        std::fs::write(&written, &csv.out).unwrap();
        let back = run_with(
            &options(&["--tools-import", &written.to_string_lossy()]),
            &s,
            None,
        );
        assert_eq!(back.code, 0, "{}", back.err);
        assert_eq!(
            back.out,
            std::fs::read_to_string(dir.join("phoenix-cnc-tools.txt")).unwrap()
        );
        let out = dir.join("saved.txt");
        let to_file = run_with(
            &options(&["--tools-export", "phoenix", "--out", &out.to_string_lossy()]),
            &s,
            Some(&settings),
        );
        assert_eq!(to_file.code, 0, "{}", to_file.err);
        assert_eq!(std::fs::read_to_string(&out).unwrap(), back.out);
        let again = run_with(
            &options(&["--tools-export", "phoenix", "--out", &out.to_string_lossy()]),
            &s,
            Some(&settings),
        );
        assert_eq!(again.code, 1, "a file that is there is never written over");
        // lines left out: exit code 3 with the line and the reason; nothing read: 1; not a file: 1
        let part = dir.join("part.tbl");
        std::fs::write(&part, "T1 P1 D3\nT0 P1 D3\n").unwrap();
        let some = run_with(
            &options(&["--tools-import", &part.to_string_lossy(), "--lang", "de"]),
            &s,
            None,
        );
        assert_eq!(some.code, 3, "{}", some.err);
        assert_eq!(some.out, "tool = 1 | diameter=3\n");
        assert!(
            some.err.contains("Zeile 2 der Werkzeugtabelle")
                && some
                    .err
                    .contains("1 Werkzeuge gelesen, 1 Zeilen ausgelassen"),
            "{}",
            some.err
        );
        let nothing = dir.join("none.tbl");
        std::fs::write(&nothing, "T1 P1 D0\n").unwrap();
        let r = run_with(
            &options(&["--tools-import", &nothing.to_string_lossy()]),
            &s,
            None,
        );
        assert_eq!((r.code, r.out.as_str()), (1, ""), "{}", r.err);
        let missing = run_with(
            &options(&["--tools-import", &dir.join("nowhere").to_string_lossy()]),
            &s,
            None,
        );
        assert_eq!(missing.code, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_wizard_and_an_import_make_nothing_while_a_line_of_the_motion_file_cannot_be_used() {
        let s = Settings::default();
        let dir = std::env::temp_dir().join(format!("cnc_bad_motion_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = dir.join("phoenix-cnc.txt");
        std::fs::write(
            dir.join("phoenix-cnc-motion.txt"),
            "pocket_rect = on\nrect_depth = deep\n",
        )
        .unwrap();
        let r = run_with(&options(&["--pocket-rect"]), &s, Some(&settings));
        assert_eq!((r.code, r.out.as_str()), (1, ""), "{}", r.err);
        let drawing = Temp::new("drawing.plt", "IN;PU0,0;PD400,0;PU;");
        let r = run_with(&options(&["--import", &drawing.arg()]), &s, Some(&settings));
        assert_eq!((r.code, r.out.as_str()), (1, ""), "{}", r.err);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
