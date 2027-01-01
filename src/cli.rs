// =============================================================================
// EH3D-PHOENIX-CNC - src/cli.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The command line of the window.

use std::path::PathBuf;

use eh3d_view::texts::Lang;
use eh3d_view::theme::ThemeId;

use crate::view::Preset;
use crate::viewer::ColorBy;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Options {
    pub lang: Option<Lang>,
    pub theme: Option<ThemeId>,
    /// `--theme phoenix`: the colours of the program itself.
    pub phoenix_colours: bool,
    /// The view of the ribbon the window starts in (`--ribbon NAME`, one of [`RIBBON_VIEWS`]).
    pub ribbon: Option<String>,
    /// What is held open at the start (`--show NAME`, one of [`SHOWS`]): for the pictures.
    pub show: Option<String>,
    /// A panel to bring to the front at the start (`--panel NAME`).
    pub panel: Option<String>,
    /// The size of the window in a picture (`--size WIDTHxHEIGHT`).
    pub size: Option<(f32, f32)>,
    /// The G-code file to open (the first one given without an option).
    pub file: Option<PathBuf>,
    /// More files given after the first: with it they make a queue of programs that run one after the other.
    pub more: Vec<PathBuf>,
    /// A picture of the window to save and leave (`--shot FILE`, after `--wait` frames).
    pub shot: Option<PathBuf>,
    pub wait: u32,
    /// Starts the program as soon as the window is open (`--start`): for the pictures of a program in progress. With a real controller
    /// (`--grbl`) it also needs `--start-real`, because the machine would move as the window opens.
    pub start: bool,
    /// Says that `--start` with `--grbl` is meant: a real machine starts the program as soon as the window is open.
    pub start_real: bool,
    /// Says that `--start` goes on when the keep-out boxes cannot be tested (the program uses `G55` to `G59`).
    pub unchecked_zones: bool,
    /// The machine profile whose values the settings take at the start (`--profile NAME`); the name must be one of the profiles saved.
    pub profile: Option<String>,
    /// Where the zero of the machine is from the zero of the program (`--machine-zero X,Y,Z` in mm, or `off`), instead of the
    /// `machine_zero` of the settings.
    pub machine_zero: Option<Option<[f64; 3]>>,
    /// A window to open at the start (`--window NAME`, one of `WINDOWS`): for the pictures.
    pub window: Option<String>,
    /// How the path is seen at the start (`--view plan|3d`); without it the view the settings remember.
    pub view_3d: Option<bool>,
    /// A fixed view the 3D view starts in (`--view top|front|side|iso`): `top` is the plan.
    pub view_preset: Option<Preset>,
    /// How the path is coloured at the start (`--color state|kind|progress|tool|feed`): for the pictures of the viewer.
    pub color: Option<ColorBy>,
    /// The line of the program (from 1, as the program panel counts) whose move is selected at the start (`--select LINE`): for the pictures.
    pub select: Option<usize>,
    /// Drives GRBL on a serial port instead of the simulator (`--grbl PORT[@BAUD]`).
    pub grbl: Option<String>,
    /// The same for grblHAL (`--grblhal PORT[@BAUD]`) and for Marlin (`--marlin PORT[@BAUD]`).
    pub grblhal: Option<String>,
    pub marlin: Option<String>,
    /// Drives Klipper through Moonraker over HTTP (`--klipper HOST[:PORT]`); the other settings are the `klipper.*` keys of the motion file.
    pub klipper: Option<String>,
    /// Drives the dialect of a controller (`grbl`, `grblhal`, `marlin` or `klipper`) on a simulated cable instead of the plain simulator (`--sim NAME`):
    /// no port is opened, nothing is real.
    pub sim: Option<String>,
    /// Tries the dialect against its simulator with a battery of steps and leaves (`--dialect-check NAME`): exit code 0 when every step
    /// passes, 2 when one does not; no window, nothing moves.
    pub dialect_check: Option<String>,
    /// Prints the starting point of a material of the shared database for an operation and a cutter of a diameter, or the points of the
    /// material, and leaves (`--feeds MATERIAL[,OPERATION[,DIAMETER[,CUTTER]]]`); nothing moves.
    pub feeds: Option<String>,
    /// Lists the materials of the shared database that have starting points for a router, of a family or of all, and leaves (`--materials FAMILY|all`).
    pub materials: Option<String>,
    /// Prints the table of tools of the operator as `csv`, `linuxcnc` or `phoenix` and leaves (`--tools-export FORMAT`); no file, nothing moves.
    pub tools_export: Option<crate::toolio::Format>,
    /// Reads a table of tools in any of those formats and prints it in the own format and leaves (`--tools-import FILE`); no program.
    pub tools_import: Option<PathBuf>,
    /// The table that `--tools-import` reads or `--tools-export` writes is in inches (`--tools-units in`).
    pub tools_inches: bool,
    /// With `--import` of a board file: what the layer is cut as (`--layer isolation|profile|drill`; `auto` is what the file says) and
    /// whether it is mirrored about the Y axis (`--mirror`).
    pub layer: Option<String>,
    pub mirror: bool,
    /// Lists the serial ports and leaves (`--ports`).
    pub ports: bool,
    /// Prints the report of the program (statistics, time, what looks wrong) and leaves (`--report FILE`); no window, nothing moves.
    pub report: bool,
    /// With `--report`: also writes the work report as one page of HTML (`--html FILE`); a file that is there is not written over.
    pub html: Option<PathBuf>,
    /// Prints the help of a G-code word, or of every word of a line, and leaves (`--gcode WORD`); no window, nothing moves.
    pub gcode: Option<String>,
    /// Checks a file of macros and leaves (`--macros FILE`): what a macro leaves on, an empty one, one that ends the program (exit code 0
    /// clean, 1 something to read, 2 error); no window, nothing moves.
    pub macros: Option<PathBuf>,
    /// Prints the program in the other unit and leaves (`--convert in|mm`, with the file): `in` or `mm`, as `units::convert` takes it.
    pub convert: Option<String>,
    /// Compares the program with another one and leaves (`--compare FILE2`, with the first file); exit code 0 equal, 1 different, 2 error.
    pub compare: Option<PathBuf>,
    /// Prints the time of the program by kind of move and leaves (`--times`, with the file).
    pub times: bool,
    /// Checks the `H` and `D` words and the length offsets against the table of tools and leaves (`--offsets`, with the file).
    pub offsets: bool,
    /// Checks the format of the program for a kind of controller and leaves (`--format grbl|full|generic`, or the name or the path of a profile file of the
    /// user, with the file).
    pub format: Option<String>,
    /// Checks the tool holder against the material (the `reach` of the tools in the table) and leaves (`--holder`, with the file).
    pub holder: bool,
    /// Prints the wear of the tools pass by pass and leaves (`--life`, with the file).
    pub life: bool,
    /// Prints the program as it would restart from this line (from 1), with the state rebuilt, and leaves (`--restart LINE`, with the file).
    pub restart: Option<usize>,
    /// Prints the settings of a kind of machine and leaves (`--template NAME`), or lists them (`--templates`); no file.
    pub template: Option<String>,
    pub templates: bool,
    /// Prints the program of a grid of holes from the `array_*` keys of the motion file and leaves (`--drill-array`); no file. It makes nothing
    /// unless the motion file says `drill_array = on`.
    pub drill_array: bool,
    /// Prints the program of a rectangular pocket from the `rect_*` keys of the motion file and leaves (`--pocket-rect`); no file. It makes
    /// nothing unless the motion file says `pocket_rect = on`.
    pub pocket_rect: bool,
    /// The same for a round pocket, from the `round_*` keys (`--pocket-round`, `pocket_round = on`).
    pub pocket_round: bool,
    /// Prints the time of the program with the look-ahead of the planner and leaves (`--lookahead`, with the file).
    pub lookahead: bool,
    /// Prints the program with its parameters, expressions, subroutines and loops worked out into plain lines, and leaves (`--flatten`, with the file).
    pub flatten: bool,
    /// Prints what the program takes away from a block of stock (from the `stock_*` keys of the motion file) and where the tool meets material it should not, and leaves (`--stock-sim`, with the file). It does nothing unless the motion file says `stock_sim = on`.
    pub stock_sim: bool,
    /// Probes the simulated part of the `part_probe*` keys of the motion file and leaves (`--part-probe`, no file). Nothing is sent to a machine; it does nothing unless the file says `part_probe = on`.
    pub part_probe: bool,
    /// Prints the program corrected to follow a map of the height of the stock, with a report of how much each move changes on the standard error, and
    /// leaves (`--autolevel MAP`, with the file). It does nothing unless the motion file says `autolevel = on`; nothing is sent to a machine.
    pub autolevel: Option<PathBuf>,
    /// The file is a drawing (HPGL, DXF or SVG) to turn into a program that is printed, and leaves (`--import`, with the file).
    pub import: bool,
    /// The post-processor (its name beside the settings, or the path of its file) the program printed by `--import`, or the program of the
    /// file, goes through, and leaves (`--post NAME`, with the file).
    pub post: Option<String>,
    /// Writes what a tool prints to this file instead of the standard output, and never over a file that is there (`--out FILE`).
    pub out: Option<PathBuf>,
    /// Prints the box the moves of the program fill, and whether it is wider than the travel of the machine, and leaves (`--extents`, with the file).
    pub extents: bool,
    /// Prints the tools the program takes, with what each one cuts, and leaves (`--tool-list`, with the file).
    pub tool_list: bool,
    /// The change of `--shift X,Y,Z`, `--rotate DEG`, `--scale F`, `--mirror-x` and `--mirror-y` (about `--centre X,Y`; `--from X,Y` is where
    /// the tool stands before the program): the changed program is printed (with the file).
    pub shift: Option<[f64; 3]>,
    pub rotate: Option<f64>,
    pub scale: Option<f64>,
    pub mirror_x: bool,
    pub mirror_y: bool,
    pub centre: Option<(f64, f64)>,
    pub from: Option<(f64, f64)>,
    /// Prints the version and leaves (`--version`, `-V`), or the help and leaves (`--help`, `-h`); no window, nothing moves.
    pub version: bool,
    pub help: bool,
}

/// `count` finite numbers separated by commas, as `--shift 10,0,-1` gives them.
fn numbers(name: &str, text: &str, count: usize) -> Result<Vec<f64>, String> {
    let read: Vec<f64> = text
        .split(',')
        .filter_map(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .collect();
    if read.len() == count && text.split(',').count() == count {
        Ok(read)
    } else {
        Err(format!(
            "{name} needs {count} number(s) separated by commas, not '{text}'"
        ))
    }
}

impl Options {
    /// The transformation the options ask for, if they ask for one.
    pub fn transform(&self) -> Option<crate::transform::Transform> {
        let asked = self.shift.is_some()
            || self.rotate.is_some()
            || self.scale.is_some()
            || self.mirror_x
            || self.mirror_y;
        asked.then(|| {
            let d = crate::transform::Transform::default();
            crate::transform::Transform {
                shift: self.shift.unwrap_or(d.shift),
                rotate_deg: self.rotate.unwrap_or(d.rotate_deg),
                scale: self.scale.unwrap_or(d.scale),
                mirror_x: self.mirror_x,
                mirror_y: self.mirror_y,
                centre: self.centre.unwrap_or(d.centre),
                start: self.from.unwrap_or(d.start),
            }
        })
    }

    /// The controller on a real serial port that the options name: its dialect and the `PORT[@BAUD]`.
    pub fn real_link(&self) -> Option<(crate::link::Dialect, &str)> {
        use crate::link::Dialect;
        self.grbl
            .as_deref()
            .map(|p| (Dialect::Grbl, p))
            .or_else(|| self.grblhal.as_deref().map(|p| (Dialect::GrblHal, p)))
            .or_else(|| self.marlin.as_deref().map(|p| (Dialect::Marlin, p)))
    }

    /// Whether the options name a real machine (a serial port or Klipper's address) and not a simulator.
    pub fn is_real(&self) -> bool {
        self.real_link().is_some() || self.klipper.is_some()
    }
}

/// The windows that `--window` opens, in the order of the help.
pub const WINDOWS: [&str; 22] = [
    "settings",
    "settings-checks",
    "settings-probe",
    "settings-queue",
    "settings-atc",
    "settings-materials",
    "open",
    "save",
    "edit",
    "about",
    "summary",
    "keys",
    "check",
    "keepout",
    "stats",
    "macros",
    "transform",
    "bookmarks",
    "probe",
    "probe-grid",
    "resume",
    "machine",
];

/// The views of the ribbon, as `--ribbon` names them.
/// Every option, to suggest the one meant by a mistyped word.
const OPTION_NAMES: [&str; 67] = [
    "--autolevel",
    "--centre",
    "--extents",
    "--from",
    "--mirror-x",
    "--mirror-y",
    "--rotate",
    "--scale",
    "--shift",
    "--tool-list",
    "--color",
    "--compare",
    "--convert",
    "--dialect-check",
    "--drill-array",
    "--feeds",
    "--flatten",
    "--format",
    "--gcode",
    "--grbl",
    "--grblhal",
    "--help",
    "--holder",
    "--html",
    "--import",
    "--klipper",
    "--lang",
    "--layer",
    "--life",
    "--lookahead",
    "--machine-zero",
    "--macros",
    "--marlin",
    "--materials",
    "--mirror",
    "--offsets",
    "--out",
    "--panel",
    "--part-probe",
    "--pocket-rect",
    "--pocket-round",
    "--ports",
    "--post",
    "--profile",
    "--report",
    "--restart",
    "--ribbon",
    "--select",
    "--shot",
    "--show",
    "--sim",
    "--size",
    "--start",
    "--start-real",
    "--stock-sim",
    "--template",
    "--templates",
    "--theme",
    "--times",
    "--tools-export",
    "--tools-import",
    "--tools-units",
    "--unchecked-zones",
    "--version",
    "--view",
    "--wait",
    "--window",
];

/// The option nearest to what was typed, when it is near enough to be a slip of the keyboard (one or two letters, two swapped).
fn nearest_option(typed: &str) -> Option<&'static str> {
    let distance = |a: &[u8], b: &[u8]| {
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, &x) in a.iter().enumerate() {
            let mut diagonal = row[0];
            row[0] = i + 1;
            for (j, &y) in b.iter().enumerate() {
                let next = (diagonal + usize::from(x != y))
                    .min(row[j] + 1)
                    .min(row[j + 1] + 1);
                diagonal = row[j + 1];
                row[j + 1] = next;
            }
        }
        row[b.len()]
    };
    // a word far longer than any option is not a slip, and is not measured
    if typed.len() > 40 {
        return None;
    }
    OPTION_NAMES
        .iter()
        .map(|n| (distance(typed.as_bytes(), n.as_bytes()), *n))
        .min()
        .filter(|&(d, _)| d <= 2)
        .map(|(_, n)| n)
}

/// The tools that read no program: a file given with one of them would be ignored.
const TOOLS_WITHOUT_FILE: [&str; 11] = [
    "--gcode",
    "--macros",
    "--template",
    "--templates",
    "--drill-array",
    "--pocket-rect",
    "--pocket-round",
    "--dialect-check",
    "--feeds",
    "--materials",
    "--tools-export",
];

pub const RIBBON_VIEWS: [&str; 4] = ["prepare", "review", "run", "machine"];

/// What `--show` holds open for a picture: the list of what is not there yet, or one of the lists of the ribbon.
pub const SHOWS: [&str; 7] = [
    "notyet", "examples", "project", "angles", "store", "language", "colours",
];

/// The sides a picture may have, in pixels.
const SIZE_RANGE: std::ops::RangeInclusive<f32> = 480.0..=7680.0;

/// Reads `WIDTHxHEIGHT`.
fn parse_size(text: &str) -> Option<(f32, f32)> {
    let (w, h) = text.split_once(['x', 'X'])?;
    let side = |s: &str| {
        s.trim()
            .parse::<u32>()
            .ok()
            .map(|n| n as f32)
            .filter(|n| SIZE_RANGE.contains(n))
    };
    Some((side(w)?, side(h)?))
}

/// The text of `--help`: every option the command line reads.
pub fn help_text() -> String {
    format!(
        "phoenix-cnc {}\n\
         \n\
         Usage: phoenix-cnc [OPTIONS] [FILE.NC ...]\n\
         \n\
         A G-code file is opened as the program; more files make a queue that runs one after the other. A tool that prints reads the program from the input when FILE is -.\n\
         `phoenix-cnc project --help` lists the commands of a project of the suite (.eh3d), of which this program writes the branch cnc only.\n\
         \n\
         Exit codes of the tools: 0 done, 1 a check was not passed or the work could not be done, 2 wrong use of the command line.\n\
         \n\
         Options:\n\
         \x20 --report FILE      print the statistics, the time and what looks wrong in a program, and leave (exit code 0 clean, 1 something to read or not done, 2 wrong use)\n\
         \x20 --html FILE        with --report, also write the work report as one page of HTML (a file that is there is not written over)\n\
         \x20 --gcode WORD       print the help of a G-code word (G83, M6, F) or of the words of a line, in the language of --lang, and leave (exit code 0 done, 2 wrong use: a word with no help)\n\
         \x20 --macros FILE      check a file of macros (what a macro leaves on, an empty one, one that ends the program), and leave (exit code 0 clean, 1 something to read or not done, 2 wrong use)\n\
         \x20 --convert UNIT     print the program in the other unit (in or mm) and say what was converted, and leave (exit code 0 clean, 1 something to read or not done, 2 wrong use)\n\
         \x20 --compare FILE2    compare the program with another one (lengths, time, tools, reach, depth, findings), and leave (exit code 0 equal, 1 different or not done, 2 wrong use)\n\
         \x20 --times            print the time of the program by kind of move (rapid, cutting, plunges, arcs, dwells, tool changes), and leave; with --marlin, --klipper or --sim of one of them the P of G4 is read in milliseconds (exit code 0 done, 1 not done, 2 wrong use)\n\
         \x20 --offsets          check the H and D words and the length offsets against the table of tools, and leave (exit code 0 clean, 1 something to read or not done, 2 wrong use)\n\
         \x20 --format PROFILE   check the format of the program for a kind of controller (grbl, full, generic, or the name or the path of a profile file of your own), and leave (exit code 0 clean, 1 something to read or not done, 2 wrong use)\n\
         \x20 --holder           check the tool holder against the material with the reach of each tool in the table of tools, and leave (exit code 0 clean, 1 something to read or not done, 2 wrong use)\n\
         \x20 --life             print the wear of the tools pass by pass against the life in the table of tools, and leave (exit code 0 none worn out, 1 one is or not done, 2 wrong use)\n\
         \x20 --restart LINE     print the program as it restarts from that line (from 1), with the state before it rebuilt and a pause before the first move, and leave (exit code 0 done, 1 refused or not done, 2 wrong use)\n\
         \x20 --template NAME    print the settings of a kind of machine (small-mill, router, engraver, pcb-mill) to start from, and leave (exit code 0 done, 2 wrong use)\n\
         \x20 --templates        list the machine templates, and leave (exit code 0 done, 2 wrong use)\n\
         \x20 --tools-export FMT print the table of tools as csv, linuxcnc or phoenix, and leave (exit code 0 done, 1 no table, 2 wrong use)\n\
         \x20 --tools-import FILE read a table of tools (csv with commas, semicolons or tabs, linuxcnc or the own format) and print it in the own format, and leave (exit code 0 clean, 3 some lines left out, 1 none read, 2 wrong use)\n\
         \x20 --tools-units UNIT the unit of the table of --tools-import or of a csv or linuxcnc --tools-export (mm, the default, or in)\n\
         \x20 --drill-array      print the program of a grid of holes from the array_* keys of the motion file (it makes nothing unless the file says drill_array = on), and leave (exit code 0 done, 1 nothing made, 2 wrong use)\n\
         \x20 --pocket-rect      print the program of a rectangular pocket from the rect_* keys of the motion file (it makes nothing unless the file says pocket_rect = on), and leave (exit code 0 done, 1 nothing made, 2 wrong use)\n\
         \x20 --pocket-round     print the program of a round pocket from the round_* keys of the motion file (it makes nothing unless the file says pocket_round = on), and leave (exit code 0 done, 1 nothing made, 2 wrong use)\n\
         \x20 --extents          print the box the moves of the program fill, all of them and the cutting ones (arcs along their curve), and leave (exit code 0 it fits the travel, 1 an axis is wider than the travel or not done, 2 wrong use)\n\
         \x20 --tool-list        print the tools the program takes (T then M6), with the line, the cuts, the lowest Z, the feeds and what the table of tools says, and leave (exit code 0 clean, 1 a tool is not in the table or not done, 2 wrong use)\n\
         \x20 --shift X,Y,Z      print the program moved by these distances (in its own units), and leave (the next five options go with it or alone; exit code 0 done, 1 refused or something to read, 2 wrong use)\n\
         \x20 --rotate DEG       print the program turned counter-clockwise about --centre\n\
         \x20 --scale F          print the program scaled about --centre\n\
         \x20 --mirror-x         print the program with X mirrored about --centre\n\
         \x20 --mirror-y         print the program with Y mirrored about --centre\n\
         \x20 --centre X,Y       the point the turn, the scale and the mirrors are about (0,0 when not given)\n\
         \x20 --from X,Y         where the tool stands before the program, for one whose first move does not say both X and Y (0,0 when not given)\n\
         \x20 --lookahead        print the time of the program with the look-ahead of the planner (corners, acceleration of each axis), and leave (exit code 0 done, 1 not done, 2 wrong use)\n\
         \x20 --flatten          print the program with its parameters (#1, #<name>), expressions, subroutines (o100 sub, call) and loops (if, while, repeat) worked out into plain lines, and leave (exit code 0 clean, 1 refused with the line and the reason, 2 wrong use)\n\
         \x20 --part-probe       find the centre and the size of the simulated part of the part_probe* keys of the motion file (nothing is sent to a machine; it does nothing unless the file says part_probe = on) and leave (exit code 0 found, 1 not found or off)\n\
         \x20 --stock-sim        cut a block of stock (the stock_* keys of the motion file; it simulates nothing unless the file says stock_sim = on) with the path of the program and print what it takes away and where the tool meets material it should not, and leave (exit code 0 clean, 1 dangerous or not simulated, 2 wrong use)\n\
         \x20 --autolevel MAP    print the program corrected to follow a map of the height of the stock (a file that starts with a line heightmap X0 Y0 X1 Y1 NX NY and has a row of heights per line; nothing is made unless the motion file says autolevel = on) and the report of how much each move changes on the error output, and leave (exit code 0 done, 1 refused with the reason, 2 wrong use)\n\
         \x20 --import           read the file as a drawing (HPGL, DXF or SVG) or as a board (Gerber or Excellon) and print the G-code that cuts along it, and leave (exit code 0 clean, 1 something to read or not done, 2 wrong use)\n\
         \x20 --layer KIND       with --import of a board file: cut it as isolation, profile or drill (auto: what the file says)\n\
         \x20 --mirror           with --import of a board file: mirror the layer about the Y axis\n\
         \x20 --dialect-check D  try the dialect D (grbl, grblhal, marlin or klipper) against its simulator with a battery of steps, and leave (exit code 0 every step passed, 1 one did not, 2 wrong use)\n\
         \x20 --feeds SPEC       print the starting point of a material of the shared database (SPEC is MATERIAL[,OPERATION[,DIAMETER[,CUTTER]]]) with its chip load and cutting speed, or the points of the material, and leave (exit code 0 done, 1 not done, 2 wrong use)\n\
         \x20 --materials FAMILY list the materials of the shared database that have starting points for a router (a family or all) and leave (exit code 0 done, 1 not done, 2 wrong use)\n\
         \x20 --post NAME        pass the program (or the one --import makes) through the post-processor NAME (a file beside the settings, or its path), and leave (exit code 0 clean, 1 something to read about the post-processor, its script failed or not done, 2 wrong use)\n\
         \x20 --out FILE         write what the tool prints to FILE and never over a file that is there (exit code 1 if it is)\n\
         \x20 --lang CODE        the language (en, es, de, fr, it, ja, zh, pt and the others of the window)\n\
         \x20 --theme NAME       the colours (phoenix, the ones of the program, or a theme of the suite)\n\
         \x20 --ribbon VIEW      the view of the ribbon at the start (prepare, review, run or machine)\n\
         \x20 --panel NAME       bring a panel to the front at the start (viewer, jog, position, job, files, console and the others)\n\
         \x20 --show NAME        hold a list open at the start (notyet, examples, project, angles, store, language or colours)\n\
         \x20 --size WxH         the size of the window of a picture (from 480 to 7680 pixels a side)\n\
         \x20 --view VIEW        how the path is seen at the start (plan, 3d, top, front, side or iso)\n\
         \x20 --color MODE       how the path is coloured at the start ({})\n\
         \x20 --select LINE      select the move of that line of the program (from 1) at the start\n\
         \x20 --profile NAME     start with the values of a machine profile saved in the settings (travel, spindle, feeds, probe)\n\
         \x20 --machine-zero X,Y,Z  where the zero of the machine is from the zero of the program, in mm (or off), instead of machine_zero of the settings: G53 moves are drawn, timed and checked there; without it they are left out and it is said\n\
         \x20 --window NAME      open a window at the start ({})\n\
         \x20 --shot FILE        save a picture of the window and leave (after --wait frames)\n\
         \x20 --wait FRAMES      the frames --shot waits for\n\
         \x20 --start            start the program as soon as the window is open\n\
         \x20 --start-real       also needed to --start with a real controller (--grbl, --grblhal, --marlin, --klipper)\n\
         \x20 --unchecked-zones  with --start: go on when the keep-out zones cannot be checked (the program uses G55 to G59)\n\
         \x20 --grbl PORT[@BAUD] drive a GRBL controller on a serial port (a build with --features serial)\n\
         \x20 --grblhal PORT[@BAUD] drive a grblHAL controller on a serial port (a build with --features serial)\n\
         \x20 --marlin PORT[@BAUD]  drive a Marlin controller on a serial port (a build with --features serial; 250000 baud when none is given)\n\
         \x20 --klipper HOST[:PORT]  drive Klipper through Moonraker over HTTP (port 7125 when none is given; the local network only, unless klipper.allow_non_local is on in the motion file, where klipper.api_key holds the credential, if there is one)\n\
         \x20 --sim NAME         drive the dialect NAME (grbl, grblhal, marlin or klipper) on a simulated cable instead of the plain simulator; nothing is real\n\
         \x20 --ports            list the serial ports and leave\n\
         \x20 --version, -V      print the version and leave\n\
         \x20 --help, -h         print this text and leave\n",
        env!("CARGO_PKG_VERSION"),
        ColorBy::ALL.map(ColorBy::key).join(", "),
        WINDOWS.join(", ")
    )
}

impl Options {
    /// The tools of the command line that were asked for, by the name of their option. `--post` with `--import` is one tool: the drawing is
    /// written by the post-processor.
    fn tools_asked(&self) -> Vec<&'static str> {
        [
            (self.report, "--report"),
            (self.gcode.is_some(), "--gcode"),
            (self.macros.is_some(), "--macros"),
            (self.convert.is_some(), "--convert"),
            (self.compare.is_some(), "--compare"),
            (self.times, "--times"),
            (self.offsets, "--offsets"),
            (self.format.is_some(), "--format"),
            (self.holder, "--holder"),
            (self.life, "--life"),
            (self.restart.is_some(), "--restart"),
            (self.lookahead, "--lookahead"),
            (self.flatten, "--flatten"),
            (self.stock_sim, "--stock-sim"),
            (self.part_probe, "--part-probe"),
            (self.autolevel.is_some(), "--autolevel"),
            (self.import, "--import"),
            (self.post.is_some() && !self.import, "--post"),
            (self.template.is_some(), "--template"),
            (self.templates, "--templates"),
            (self.drill_array, "--drill-array"),
            (self.pocket_rect, "--pocket-rect"),
            (self.pocket_round, "--pocket-round"),
            (self.dialect_check.is_some(), "--dialect-check"),
            (self.feeds.is_some(), "--feeds"),
            (self.materials.is_some(), "--materials"),
            (self.tools_export.is_some(), "--tools-export"),
            (self.tools_import.is_some(), "--tools-import"),
            (self.extents, "--extents"),
            (self.tool_list, "--tool-list"),
            (self.transform().is_some(), "a transformation"),
        ]
        .into_iter()
        .filter_map(|(asked, name)| asked.then_some(name))
        .collect()
    }

    pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Options, String> {
        let mut o = Options {
            wait: 6,
            ..Default::default()
        };
        let mut it = args.into_iter();
        let mut units_given = false;
        while let Some(a) = it.next() {
            let mut value = |name: &str| it.next().ok_or(format!("{name} needs a value"));
            match a.as_str() {
                "--lang" => {
                    let v = value("--lang")?;
                    o.lang = Some(Lang::from_code(&v).ok_or(format!("unknown language '{v}'"))?);
                }
                "--theme" => {
                    let v = value("--theme")?;
                    o.phoenix_colours = v.eq_ignore_ascii_case(crate::settings::PHOENIX_THEME);
                    o.theme = Some(if o.phoenix_colours {
                        ThemeId::Forge
                    } else {
                        ThemeId::from_key(&v).ok_or(format!("unknown theme '{v}'"))?
                    });
                }
                "--shot" => o.shot = Some(PathBuf::from(value("--shot")?)),
                "--ribbon" => {
                    let v = value("--ribbon")?.to_ascii_lowercase();
                    if !RIBBON_VIEWS.contains(&v.as_str()) {
                        return Err(format!(
                            "unknown view of the ribbon '{v}' ({})",
                            RIBBON_VIEWS.join(", ")
                        ));
                    }
                    o.ribbon = Some(v);
                }
                "--show" => {
                    let v = value("--show")?;
                    if !SHOWS.contains(&v.as_str()) {
                        return Err(format!("--show is one of {}, not '{v}'", SHOWS.join(", ")));
                    }
                    o.show = Some(v);
                }
                "--panel" => {
                    let v = value("--panel")?;
                    if !crate::panels::id::ALL.contains(&v.as_str()) {
                        return Err(format!(
                            "unknown panel '{v}' ({})",
                            crate::panels::id::ALL.join(", ")
                        ));
                    }
                    o.panel = Some(v);
                }
                "--size" => {
                    let v = value("--size")?;
                    o.size = Some(parse_size(&v).ok_or(format!(
                        "--size needs WIDTHxHEIGHT from 480 to 7680, not '{v}'"
                    ))?);
                }
                "--wait" => {
                    let v = value("--wait")?;
                    o.wait = v
                        .parse()
                        .map_err(|_| format!("--wait needs a number, not '{v}'"))?;
                }
                "--start" => o.start = true,
                "--start-real" => o.start_real = true,
                "--unchecked-zones" => o.unchecked_zones = true,
                "--window" => o.window = Some(value("--window")?),
                "--profile" => {
                    let v = value("--profile")?;
                    if crate::profiles::clean_name(&v).is_none() {
                        return Err("--profile needs the name of a machine profile".to_string());
                    }
                    o.profile = Some(v);
                }
                "--machine-zero" => {
                    let v = value("--machine-zero")?;
                    o.machine_zero = Some(crate::gcode::parse_machine_zero(&v).ok_or(format!(
                        "--machine-zero needs X,Y,Z in mm or off, not '{v}'"
                    ))?);
                }
                "--view" => {
                    let v = value("--view")?;
                    o.view_3d = Some(match v.as_str() {
                        "plan" | "2d" => false,
                        "3d" => true,
                        other => match Preset::from_key(other) {
                            Some(p) => {
                                o.view_preset = Some(p);
                                p != Preset::Top
                            }
                            None => {
                                return Err(format!(
                                    "unknown view '{v}' (plan, 3d, top, front, side or iso)"
                                ))
                            }
                        },
                    });
                }
                "--color" => {
                    let v = value("--color")?;
                    o.color = Some(ColorBy::from_key(&v).ok_or(format!(
                        "unknown colouring '{v}' ({})",
                        ColorBy::ALL.map(ColorBy::key).join(", ")
                    ))?);
                }
                "--select" => {
                    let v = value("--select")?;
                    o.select = match v.parse::<usize>() {
                        Ok(n) if n >= 1 => Some(n),
                        _ => return Err(format!("--select needs a line number from 1, not '{v}'")),
                    };
                }
                "--grbl" => o.grbl = Some(value("--grbl")?),
                "--grblhal" => o.grblhal = Some(value("--grblhal")?),
                "--marlin" => o.marlin = Some(value("--marlin")?),
                "--klipper" => {
                    let v = value("--klipper")?;
                    crate::link::parse_endpoint(&v).map_err(|e| format!("--klipper: {e}"))?;
                    o.klipper = Some(v);
                }
                "--sim" => {
                    let v = value("--sim")?;
                    let d = crate::link::Dialect::from_key(&v).ok_or(format!(
                        "unknown dialect '{v}' ({})",
                        crate::link::Dialect::ALL.map(|d| d.key()).join(", ")
                    ))?;
                    o.sim = Some(d.key().to_string());
                }
                "--dialect-check" => {
                    let v = value("--dialect-check")?;
                    let d = crate::link::Dialect::from_key(&v).ok_or(format!(
                        "unknown dialect '{v}' ({})",
                        crate::link::Dialect::ALL.map(|d| d.key()).join(", ")
                    ))?;
                    o.dialect_check = Some(d.key().to_string());
                }
                "--layer" => {
                    let v = value("--layer")?;
                    let k = v.trim().to_ascii_lowercase();
                    if k != "auto" && crate::pcb::Kind::from_key(&k).is_none() {
                        return Err(format!(
                            "unknown layer '{v}' (auto, isolation, profile or drill)"
                        ));
                    }
                    o.layer = Some(k);
                }
                "--mirror" => o.mirror = true,
                "--ports" => o.ports = true,
                "--report" => o.report = true,
                "--html" => o.html = Some(PathBuf::from(value("--html")?)),
                "--gcode" => {
                    let v = value("--gcode")?;
                    if v.trim().is_empty() {
                        return Err("--gcode needs a G-code word such as G83".to_string());
                    }
                    o.gcode = Some(v);
                }
                "--macros" => o.macros = Some(PathBuf::from(value("--macros")?)),
                "--convert" => {
                    let v = value("--convert")?;
                    o.convert = Some(
                        match v.trim().to_ascii_lowercase().as_str() {
                            "in" | "inch" | "inches" | "g20" => "in",
                            "mm" | "metric" | "millimetres" | "millimeters" | "g21" => "mm",
                            _ => return Err(format!("--convert needs in or mm, not '{v}'")),
                        }
                        .to_string(),
                    );
                }
                "--compare" => o.compare = Some(PathBuf::from(value("--compare")?)),
                "--times" => o.times = true,
                "--offsets" => o.offsets = true,
                "--format" => {
                    let v = value("--format")?;
                    if v.trim().is_empty() {
                        return Err(format!(
                            "--format needs a profile ({}) or the name or the path of a profile file",
                            crate::postcheck::NAMES.join(", ")
                        ));
                    }
                    // one of the three of the program is kept in lower case; anything else is the name or the path of a file of the user, read when it is used
                    o.format = Some(if crate::postcheck::Profile::named(&v).is_some() {
                        v.trim().to_ascii_lowercase()
                    } else {
                        v.trim().to_string()
                    });
                }
                "--lookahead" => o.lookahead = true,
                "--flatten" => o.flatten = true,
                "--stock-sim" => o.stock_sim = true,
                "--part-probe" => o.part_probe = true,
                "--autolevel" => o.autolevel = Some(PathBuf::from(value("--autolevel")?)),
                "--import" => o.import = true,
                "--post" => {
                    let v = value("--post")?;
                    if v.trim().is_empty() {
                        return Err("--post needs the name of a post-processor".to_string());
                    }
                    o.post = Some(v.trim().to_string());
                }
                "--holder" => o.holder = true,
                "--life" => o.life = true,
                "--restart" => {
                    let v = value("--restart")?;
                    o.restart = match v.trim().parse::<usize>() {
                        Ok(n) if n >= 1 => Some(n),
                        _ => {
                            return Err(format!("--restart needs a line number from 1, not '{v}'"))
                        }
                    };
                }
                "--template" => {
                    let v = value("--template")?;
                    if crate::templates::find(&v).is_none() {
                        return Err(format!(
                            "unknown template '{v}' ({})",
                            crate::templates::names().join(", ")
                        ));
                    }
                    o.template = Some(v.trim().to_ascii_lowercase());
                }
                "--feeds" => {
                    let v = value("--feeds")?;
                    if let Err(bad) = crate::sharedmat::parse_request(&v) {
                        return Err(format!(
                            "--feeds needs MATERIAL[,OPERATION[,DIAMETER[,CUTTER]]], not '{bad}'"
                        ));
                    }
                    o.feeds = Some(v.trim().to_string());
                }
                "--materials" => {
                    let v = value("--materials")?;
                    if v.trim().is_empty() {
                        return Err("--materials needs a family or all".to_string());
                    }
                    o.materials = Some(v.trim().to_ascii_lowercase());
                }
                "--tools-export" => {
                    let v = value("--tools-export")?;
                    o.tools_export = Some(crate::toolio::Format::parse(&v).ok_or_else(|| {
                        format!(
                            "--tools-export needs one of {}, not '{v}'",
                            crate::toolio::FORMATS.join(", ")
                        )
                    })?);
                }
                "--tools-import" => o.tools_import = Some(PathBuf::from(value("--tools-import")?)),
                "--tools-units" => {
                    let v = value("--tools-units")?;
                    o.tools_inches = match v.trim().to_ascii_lowercase().as_str() {
                        "mm" => false,
                        "in" => true,
                        _ => return Err(format!("--tools-units needs mm or in, not '{v}'")),
                    };
                    units_given = true;
                }
                "--templates" => o.templates = true,
                "--extents" => o.extents = true,
                "--tool-list" => o.tool_list = true,
                "--shift" => {
                    let v = numbers("--shift", &value("--shift")?, 3)?;
                    o.shift = Some([v[0], v[1], v[2]]);
                }
                "--rotate" => o.rotate = Some(numbers("--rotate", &value("--rotate")?, 1)?[0]),
                "--scale" => o.scale = Some(numbers("--scale", &value("--scale")?, 1)?[0]),
                "--mirror-x" => o.mirror_x = true,
                "--mirror-y" => o.mirror_y = true,
                "--centre" => {
                    let v = numbers("--centre", &value("--centre")?, 2)?;
                    o.centre = Some((v[0], v[1]));
                }
                "--from" => {
                    let v = numbers("--from", &value("--from")?, 2)?;
                    o.from = Some((v[0], v[1]));
                }
                "--drill-array" => o.drill_array = true,
                "--pocket-rect" => o.pocket_rect = true,
                "--pocket-round" => o.pocket_round = true,
                "--out" => o.out = Some(PathBuf::from(value("--out")?)),
                "--version" | "-V" => o.version = true,
                "--help" | "-h" => o.help = true,
                // a word with a dash in front is a mistyped option, unless there is a file of that name
                other
                    if !other.starts_with('-')
                        || other.len() == 1
                        || std::path::Path::new(other).is_file() =>
                {
                    if o.file.is_none() {
                        o.file = Some(PathBuf::from(other));
                    } else {
                        o.more.push(PathBuf::from(other));
                    }
                }
                other => {
                    return Err(match nearest_option(other) {
                        Some(n) => format!("unknown option '{other}', did you mean {n}?"),
                        None => format!("unknown option '{other}'"),
                    })
                }
            }
        }
        // the version and the help are answered whatever else was given
        if o.version || o.help {
            return Ok(o);
        }
        if o.report && o.file.is_none() {
            return Err("--report needs a G-code file".to_string());
        }
        let tools = o.tools_asked();
        if let [first, second, ..] = tools[..] {
            return Err(format!(
                "{first} and {second} cannot be given together: one tool at a time"
            ));
        }
        if let Some(&tool) = tools.first() {
            // the file the tool reads is the first one; anything after it would be left out without a word
            let extra = if TOOLS_WITHOUT_FILE.contains(&tool) {
                o.file.as_ref()
            } else {
                o.more.first()
            };
            if let Some(extra) = extra {
                return Err(format!(
                    "{tool} does not read '{}': give it one file at a time",
                    extra.display()
                ));
            }
        }
        for (asked, name) in [
            (o.convert.is_some(), "--convert"),
            (o.compare.is_some(), "--compare"),
            (o.times, "--times"),
            (o.offsets, "--offsets"),
            (o.format.is_some(), "--format"),
            (o.holder, "--holder"),
            (o.life, "--life"),
            (o.restart.is_some(), "--restart"),
            (o.lookahead, "--lookahead"),
            (o.flatten, "--flatten"),
            (o.stock_sim, "--stock-sim"),
            (o.autolevel.is_some(), "--autolevel"),
            (o.import, "--import"),
            (o.post.is_some(), "--post"),
            (o.extents, "--extents"),
            (o.tool_list, "--tool-list"),
            (
                o.transform().is_some(),
                "--shift, --rotate, --scale, --mirror-x and --mirror-y",
            ),
        ] {
            if asked && o.file.is_none() {
                return Err(format!("{name} needs a G-code file"));
            }
        }
        if o.out.is_some() && !crate::cli_tools::wanted(&o) {
            return Err(
                "--out only goes with a tool that prints (--convert, --compare, --times, --offsets, --format, --holder, --life, --restart, --lookahead, --flatten, --stock-sim, --part-probe, --autolevel, --import, --post, --template, --templates, --drill-array, --pocket-rect, --pocket-round, --feeds, --materials, --tools-export, --tools-import, --extents, --tool-list, --shift, --rotate, --scale, --mirror-x, --mirror-y)"
                    .to_string(),
            );
        }
        if units_given && o.tools_export.is_none() && o.tools_import.is_none() {
            return Err(
                "--tools-units only goes with --tools-export or --tools-import".to_string(),
            );
        }
        if o.tools_inches && o.tools_export == Some(crate::toolio::Format::Phoenix) {
            return Err(
                "--tools-units in does not go with the phoenix format, which is in mm".to_string(),
            );
        }
        if (o.centre.is_some() || o.from.is_some()) && o.transform().is_none() {
            return Err(
                "--centre and --from only go with --shift, --rotate, --scale or a mirror"
                    .to_string(),
            );
        }
        // `-` is the program that comes from the input, which only a tool that prints can take
        let dash = |p: &PathBuf| p.as_os_str() == "-";
        let file_dash = o.file.as_ref().is_some_and(dash);
        let other_dash = o.compare.as_ref().is_some_and(dash);
        if file_dash || other_dash || o.more.iter().any(dash) {
            if o.import || tools.is_empty() {
                return Err(
                    "'-' (the program from the input) only goes with a tool that reads a program and prints"
                        .to_string(),
                );
            }
            if file_dash && other_dash {
                return Err("the input can be read for one program only".to_string());
            }
        }
        if o.html.is_some() && !o.report {
            return Err("--html only goes with --report".to_string());
        }
        if o.select.is_some() && o.file.is_none() {
            return Err("--select needs a G-code file".to_string());
        }
        if o.start_real && !o.start {
            return Err("--start-real only goes with --start".to_string());
        }
        if o.unchecked_zones && !o.start {
            return Err("--unchecked-zones only goes with --start".to_string());
        }
        let real = [
            o.grbl.is_some(),
            o.grblhal.is_some(),
            o.marlin.is_some(),
            o.klipper.is_some(),
        ];
        if real.iter().filter(|r| **r).count() > 1 {
            return Err(
                "only one of --grbl, --grblhal, --marlin and --klipper can be given".to_string(),
            );
        }
        if o.sim.is_some() && real.iter().any(|r| *r) {
            return Err("--sim is a simulated cable: it does not go with a real port".to_string());
        }
        if o.start && o.is_real() && !o.start_real {
            return Err(
                "--start with a real controller (--grbl, --grblhal, --marlin or --klipper) would move a real machine as soon as the window opens: add --start-real if that is what is wanted"
                    .to_string(),
            );
        }
        if (o.layer.is_some() || o.mirror) && !o.import {
            return Err("--layer and --mirror only go with --import".to_string());
        }
        Ok(o)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Result<Options, String> {
        Options::parse(s.split_whitespace().map(String::from))
    }

    #[test]
    fn two_tools_at_once_are_a_wrong_use_and_not_one_of_them_left_out() {
        for line in [
            "--times --offsets job.nc",
            "--report --convert in job.nc",
            "--templates --drill-array",
            "--tools-export csv --life job.nc",
        ] {
            let why = parse(line).unwrap_err();
            assert!(why.contains("one tool at a time"), "{line}: {why}");
        }
        assert!(parse("--import --post mine drawing.dxf").is_ok());
        assert!(parse("--report --html out.html job.nc").is_ok());
    }

    #[test]
    fn a_file_that_a_tool_would_not_read_is_a_wrong_use() {
        for line in [
            "--times a.nc b.nc",
            "--report a.nc b.nc",
            "--compare b.nc a.nc c.nc",
            "--templates a.nc",
            "--feeds wood/mdf a.nc",
        ] {
            let why = parse(line).unwrap_err();
            assert!(why.contains("one file at a time"), "{line}: {why}");
        }
        // with no tool the files are the queue of the window
        assert_eq!(parse("a.nc b.nc").unwrap().more.len(), 1);
        assert!(parse("--compare b.nc a.nc").is_ok());
        assert!(parse("--tools-import table.csv").is_ok());
    }

    #[test]
    fn the_help_gives_the_exit_codes_the_tools_return() {
        let help = help_text();
        // 2 is only ever a wrong use of the command line
        for (at, _) in help.match_indices(", 2 ") {
            assert!(
                help[at..].starts_with(", 2 wrong use"),
                "{}",
                &help[at..at + 30]
            );
        }
        assert!(help.contains("1 refused with the reason"));
        // every tool says how it ends
        let o = Options::default();
        assert!(o.tools_asked().is_empty());
        for tool in [
            "--report",
            "--gcode",
            "--macros",
            "--convert",
            "--compare",
            "--times",
            "--offsets",
            "--format",
            "--holder",
            "--life",
            "--restart",
            "--lookahead",
            "--flatten",
            "--stock-sim",
            "--autolevel",
            "--import",
            "--post",
            "--template",
            "--templates",
            "--drill-array",
            "--pocket-rect",
            "--pocket-round",
            "--dialect-check",
            "--feeds",
            "--materials",
            "--tools-export",
            "--tools-import",
            "--extents",
            "--tool-list",
            "--shift",
        ] {
            let line = help
                .lines()
                .find(|l| l.trim_start().split(' ').next() == Some(tool))
                .unwrap_or_else(|| panic!("{tool} is not in the help"));
            assert!(line.contains("exit code"), "{line}");
        }
    }

    #[test]
    fn a_mistyped_option_is_answered_with_the_nearest_one() {
        for (typed, meant) in [
            ("--reprot", "--report"),
            ("--time", "--times"),
            ("--tool-export", "--tools-export"),
            ("--verson", "--version"),
        ] {
            let why = parse(typed).unwrap_err();
            assert!(
                why.ends_with(&format!("did you mean {meant}?")),
                "{typed}: {why}"
            );
        }
        assert_eq!(
            parse("--zzzzzzzzzz").unwrap_err(),
            "unknown option '--zzzzzzzzzz'"
        );
    }

    #[test]
    fn every_option_of_the_help_can_be_suggested() {
        for word in help_text().split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')) {
            if word.len() > 3 && word.starts_with("--") && word != "--features" {
                assert!(OPTION_NAMES.contains(&word), "{word}");
            }
        }
    }

    #[test]
    fn the_options_are_read() {
        let o = parse("--lang de --theme neon --shot a.png --wait 9 --start job.nc").unwrap();
        assert_eq!(o.lang, Some(Lang::De));
        assert_eq!(o.theme, Some(ThemeId::Neon));
        assert_eq!((o.wait, o.start), (9, true));
        assert_eq!(
            parse("--window about").unwrap().window.as_deref(),
            Some("about")
        );
        assert_eq!(o.file, Some(PathBuf::from("job.nc")));
        assert_eq!(o.shot, Some(PathBuf::from("a.png")));
        assert_eq!(parse("").unwrap().wait, 6);
        let g = parse("--grbl COM3@250000 --ports").unwrap();
        assert_eq!((g.grbl.as_deref(), g.ports), (Some("COM3@250000"), true));
        assert!(parse("--grbl").is_err());
        assert_eq!(parse("--view 3d").unwrap().view_3d, Some(true));
        assert_eq!(parse("--view plan").unwrap().view_3d, Some(false));
        assert_eq!(parse("").unwrap().view_3d, None);
        assert!(parse("--view sideways").is_err());
        // the fixed views: the one from above is the plan, the others are 3D
        let f = parse("--view front").unwrap();
        assert_eq!(
            (f.view_3d, f.view_preset),
            (Some(true), Some(Preset::Front))
        );
        let t = parse("--view Top").unwrap();
        assert_eq!((t.view_3d, t.view_preset), (Some(false), Some(Preset::Top)));
        assert_eq!(parse("--view iso").unwrap().view_preset, Some(Preset::Iso));
        assert_eq!(parse("--view 3d").unwrap().view_preset, None);
        assert!(help_text().contains("front"));
    }

    #[test]
    fn the_options_of_the_pictures_of_the_ribbon_are_read() {
        let o = parse("--theme phoenix --ribbon Machine --show notyet --panel jog --size 1000x600")
            .unwrap();
        assert!(o.phoenix_colours);
        assert_eq!(o.theme, Some(ThemeId::Forge));
        assert_eq!(o.ribbon.as_deref(), Some("machine"));
        assert_eq!(o.show.as_deref(), Some("notyet"));
        assert_eq!(o.panel.as_deref(), Some("jog"));
        assert_eq!(o.size, Some((1000.0, 600.0)));
        assert!(!parse("--theme forge").unwrap().phoenix_colours);
        for bad in [
            "--ribbon tools",
            "--show everything",
            "--panel nothing",
            "--size 10x10",
            "--size 1000",
            "--ribbon",
            "--size",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        for option in ["--ribbon", "--show", "--panel", "--size"] {
            assert!(help_text().contains(option), "{option}");
        }
    }

    #[test]
    fn a_real_controller_does_not_start_a_program_by_itself_unless_it_is_said_twice() {
        // the simulator starts as before
        assert!(parse("--start job.nc").unwrap().start);
        // a real machine needs the second word
        assert!(parse("--grbl COM3 --start job.nc").is_err());
        assert!(parse("--start --grbl COM3").is_err());
        let o = parse("--grbl COM3 --start --start-real job.nc").unwrap();
        assert!(o.start && o.start_real && o.grbl.is_some());
        // the second word alone says nothing, and without a controller it changes nothing
        assert!(parse("--start-real").is_err());
        assert!(parse("--unchecked-zones job.nc").is_err());
        assert!(
            parse("--start --unchecked-zones job.nc")
                .unwrap()
                .unchecked_zones
        );
        assert!(!parse("--start job.nc").unwrap().unchecked_zones);
        assert!(!parse("--grbl COM3 job.nc").unwrap().start);
        assert!(parse("--start --start-real").unwrap().start_real);
    }

    #[test]
    fn several_files_make_a_queue_in_the_order_given() {
        let o = parse("a.nc b.nc c.nc").unwrap();
        assert_eq!(o.file, Some(PathBuf::from("a.nc")));
        assert_eq!(o.more, vec![PathBuf::from("b.nc"), PathBuf::from("c.nc")]);
        assert!(parse("a.nc").unwrap().more.is_empty());
    }

    #[test]
    fn the_report_needs_a_file() {
        assert!(parse("--report").is_err());
        let o = parse("--report job.nc --lang es").unwrap();
        assert!(o.report);
        assert_eq!(o.file, Some(PathBuf::from("job.nc")));
        assert!(!parse("job.nc").unwrap().report);
    }

    #[test]
    fn the_version_and_the_help_are_asked_for_and_win_over_the_rest() {
        assert!(parse("--version").unwrap().version);
        assert!(parse("-V").unwrap().version);
        assert!(parse("--help").unwrap().help);
        assert!(parse("-h").unwrap().help);
        // nothing else is needed or checked
        assert!(parse("--report --version").unwrap().version);
        assert!(parse("--grbl COM3 --start --help").unwrap().help);
        assert!(!parse("job.nc").unwrap().version && !parse("job.nc").unwrap().help);
    }

    #[test]
    fn the_help_names_every_option_the_command_line_reads() {
        let h = help_text();
        assert!(h.starts_with(&format!("phoenix-cnc {}", env!("CARGO_PKG_VERSION"))));
        for option in [
            "--report",
            "--html",
            "--gcode",
            "--macros",
            "--convert",
            "--compare",
            "--times",
            "--offsets",
            "--format",
            "--holder",
            "--life",
            "--restart",
            "--template",
            "--templates",
            "--out",
            "--lang",
            "--theme",
            "--view",
            "--window",
            "--profile",
            "--color",
            "--select",
            "--shot",
            "--wait",
            "--start",
            "--start-real",
            "--grbl",
            "--ports",
            "--version",
            "--help",
        ] {
            assert!(h.contains(option), "{option} is not in the help");
        }
        // every window that --window opens is listed
        for name in WINDOWS {
            assert!(h.contains(name), "{name} is not in the help");
        }
    }

    #[test]
    fn no_window_is_named_twice() {
        let mut seen = std::collections::HashSet::new();
        for name in WINDOWS {
            assert!(seen.insert(name), "{name} twice");
        }
    }

    #[test]
    fn the_export_and_the_import_of_the_table_of_tools_are_read() {
        use crate::toolio::Format;
        assert_eq!(
            parse("--tools-export CSV").unwrap().tools_export,
            Some(Format::Csv)
        );
        assert_eq!(
            parse("--tools-export linuxcnc --out t.tbl")
                .unwrap()
                .tools_export,
            Some(Format::LinuxCnc)
        );
        assert!(parse("--tools-export excel").is_err());
        assert!(parse("--tools-export").is_err());
        assert_eq!(
            parse("--tools-import t.csv").unwrap().tools_import,
            Some(PathBuf::from("t.csv"))
        );
        assert!(parse("--tools-import").is_err());
        assert!(crate::cli_tools::wanted(
            &parse("--tools-import t.csv").unwrap()
        ));
        assert!(crate::cli_tools::wanted(
            &parse("--tools-export csv").unwrap()
        ));
        assert!(help_text().contains("--tools-export") && help_text().contains("--tools-import"));
    }

    #[test]
    fn the_html_report_goes_with_the_report() {
        let o = parse("--report --html out.html job.nc").unwrap();
        assert_eq!(o.html, Some(PathBuf::from("out.html")));
        assert!(o.report);
        assert!(parse("--html out.html job.nc").is_err());
        assert!(parse("--report job.nc --html").is_err());
        assert_eq!(parse("--report job.nc").unwrap().html, None);
    }

    #[test]
    fn the_colouring_and_the_selected_line_are_read_for_the_pictures() {
        let o = parse("--color Tool --select 4 job.nc --shot a.png").unwrap();
        assert_eq!((o.color, o.select), (Some(ColorBy::Tool), Some(4)));
        assert_eq!(parse("job.nc").unwrap().color, None);
        assert_eq!(parse("job.nc").unwrap().select, None);
        for c in ColorBy::ALL {
            let o = parse(&format!("--color {}", c.key())).unwrap();
            assert_eq!(o.color, Some(c));
        }
        // a colouring that does not exist, a line that is not a number from 1, and a line with no program to select in
        assert!(parse("--color rainbow").is_err());
        assert!(parse("--color").is_err());
        assert!(parse("--select 0 job.nc").is_err());
        assert!(parse("--select two job.nc").is_err());
        assert!(parse("--select -3 job.nc").is_err());
        assert!(parse("--select 4").is_err());
        // every colouring is in the help
        let h = help_text();
        for c in ColorBy::ALL {
            assert!(h.contains(c.key()), "{} is not in the help", c.key());
        }
    }

    #[test]
    fn a_machine_profile_is_asked_for_by_name() {
        assert_eq!(
            parse("--profile Mill").unwrap().profile.as_deref(),
            Some("Mill")
        );
        assert_eq!(parse("job.nc").unwrap().profile, None);
        // it goes with the report as well as with the window
        let o = parse("--report job.nc --profile Mill").unwrap();
        assert!(o.report && o.profile.is_some());
        // a name with nothing in it, or none, is refused
        assert!(parse("--profile").is_err());
        assert!(parse("--profile |").is_err());
        assert!(help_text().contains("--profile"));
    }

    #[test]
    fn the_conversion_the_comparison_the_times_the_offsets_and_the_format_are_asked_for_with_their_own_options(
    ) {
        let c = parse("--convert IN job.nc").unwrap();
        assert_eq!(c.convert.as_deref(), Some("in"));
        assert_eq!(
            parse("--convert g21 job.nc").unwrap().convert.as_deref(),
            Some("mm")
        );
        assert_eq!(
            parse("--convert inches job.nc").unwrap().convert.as_deref(),
            Some("in")
        );
        assert!(parse("--convert cm job.nc").is_err());
        assert!(parse("--convert").is_err());
        let k = parse("--compare other.nc job.nc").unwrap();
        assert_eq!(k.compare, Some(PathBuf::from("other.nc")));
        assert_eq!(k.file, Some(PathBuf::from("job.nc")));
        assert!(parse("--times job.nc").unwrap().times);
        assert!(parse("--offsets job.nc").unwrap().offsets);
        let f = parse("--format GRBL job.nc").unwrap();
        assert_eq!(f.format.as_deref(), Some("grbl"));
        // a name that is none of the three is the name or the path of a profile file of the user, looked for when it is used
        assert_eq!(
            parse("--format nosuchprofile job.nc")
                .unwrap()
                .format
                .as_deref(),
            Some("nosuchprofile")
        );
        // each one needs the program to read
        for args in [
            "--convert in",
            "--compare other.nc",
            "--times",
            "--offsets",
            "--format grbl",
        ] {
            let why = parse(args).unwrap_err();
            assert!(why.ends_with("needs a G-code file"), "{args}: {why}");
        }
        // none of them is asked for by a plain file
        let plain = parse("job.nc").unwrap();
        assert!(plain.convert.is_none() && plain.compare.is_none() && plain.format.is_none());
        assert!(!plain.times && !plain.offsets);
        let h = help_text();
        for word in [
            "--convert UNIT",
            "--compare FILE2",
            "--times",
            "--offsets",
            "--format PROFILE",
        ] {
            assert!(h.contains(word), "{word}");
        }
    }

    #[test]
    fn the_help_of_a_word_and_the_check_of_the_macros_are_asked_for_with_their_own_options() {
        let g = parse("--gcode G83 --lang es").unwrap();
        assert_eq!(g.gcode.as_deref(), Some("G83"));
        assert_eq!(g.lang, Some(Lang::Es));
        assert_eq!(parse("job.nc").unwrap().gcode, None);
        assert!(parse("--gcode").is_err());
        let m = parse("--macros my.txt").unwrap();
        assert_eq!(m.macros, Some(PathBuf::from("my.txt")));
        assert_eq!(parse("job.nc").unwrap().macros, None);
        assert!(parse("--macros").is_err());
        // the help answers first
        assert!(parse("--gcode G1 --help").unwrap().help);
        let h = help_text();
        assert!(h.contains("--gcode WORD") && h.contains("--macros FILE"));
    }

    #[test]
    fn what_is_wrong_is_said() {
        assert!(parse("--lang xx").is_err());
        assert!(parse("--theme pink").is_err());
        assert!(parse("--wait many").is_err());
        assert!(parse("--bogus").is_err());
        assert!(parse("--shot").is_err());
    }

    #[test]
    fn the_holder_the_life_the_restart_and_the_templates_are_asked_for_with_their_own_options() {
        assert!(parse("--holder job.nc").unwrap().holder);
        assert!(parse("--life job.nc").unwrap().life);
        assert_eq!(parse("--restart 12 job.nc").unwrap().restart, Some(12));
        assert_eq!(parse("--restart  1 job.nc").unwrap().restart, Some(1));
        for bad in [
            "--restart 0 job.nc",
            "--restart -3 job.nc",
            "--restart two job.nc",
            "--restart",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        // the first three need the program, the templates do not
        for args in ["--holder", "--life", "--restart 4"] {
            assert!(
                parse(args).unwrap_err().ends_with("needs a G-code file"),
                "{args}"
            );
        }
        assert_eq!(
            parse("--template ROUTER").unwrap().template.as_deref(),
            Some("router")
        );
        let why = parse("--template lathe").unwrap_err();
        assert!(
            why.contains("small-mill, router, engraver, pcb-mill"),
            "{why}"
        );
        assert!(parse("--templates").unwrap().templates);
        // the drill array needs no file (its numbers are in the motion file), goes with --out and is in the help
        assert!(parse("--drill-array").unwrap().drill_array);
        assert!(parse("--drill-array --out grid.nc").unwrap().drill_array);
        assert!(!parse("job.nc").unwrap().drill_array);
        // the two pockets are the same: no file, --out goes with them, and they are in the help
        assert!(parse("--pocket-rect").unwrap().pocket_rect);
        assert!(parse("--pocket-round --out p.nc").unwrap().pocket_round);
        assert!(!parse("--pocket-rect").unwrap().pocket_round);
        assert!(!parse("job.nc").unwrap().pocket_rect);
        assert!(help_text().contains("--pocket-rect") && help_text().contains("--pocket-round"));
        assert!(help_text().contains("--drill-array"));
        assert!(
            parse("--out grid.nc").is_err(),
            "--out needs a tool that prints"
        );
        let plain = parse("job.nc").unwrap();
        assert!(!plain.holder && !plain.life && plain.restart.is_none());
        assert!(plain.template.is_none() && !plain.templates && plain.out.is_none());
    }

    #[test]
    fn a_format_profile_of_the_user_is_given_by_name_or_by_path() {
        let by_path = parse("--format shop/my-profile.txt job.nc").unwrap();
        assert_eq!(by_path.format.as_deref(), Some("shop/my-profile.txt"));
        // the case of a name that is not one of the three is kept
        assert_eq!(
            parse("--format Shop job.nc").unwrap().format.as_deref(),
            Some("Shop")
        );
        assert_eq!(
            parse("--format FULL job.nc").unwrap().format.as_deref(),
            Some("full")
        );
        assert!(Options::parse([
            "--format".to_string(),
            "  ".to_string(),
            "job.nc".to_string()
        ])
        .is_err());
    }

    #[test]
    fn the_output_file_goes_with_a_tool_that_prints_and_with_nothing_else() {
        assert_eq!(
            parse("--convert in --out new.nc job.nc").unwrap().out,
            Some(PathBuf::from("new.nc"))
        );
        assert!(parse("--times --out t.txt job.nc").unwrap().out.is_some());
        assert!(parse("--templates --out t.txt").unwrap().out.is_some());
        assert!(parse("--restart 3 --out r.nc job.nc")
            .unwrap()
            .out
            .is_some());
        for bad in [
            "--out new.nc job.nc",
            "--out new.nc",
            "--report job.nc --out x.txt",
        ] {
            let why = parse(bad).unwrap_err();
            assert!(
                why.starts_with("--out only goes with a tool"),
                "{bad}: {why}"
            );
        }
        assert!(parse("--convert in --out").is_err());
        let h = help_text();
        for word in [
            "--holder",
            "--life",
            "--restart LINE",
            "--template NAME",
            "--templates",
            "--out FILE",
        ] {
            assert!(h.contains(word), "{word}");
        }
        // the help lines still start where they did
        assert!(h.lines().filter(|l| l.starts_with("  --")).count() >= 28);
    }

    #[test]
    fn klipper_is_named_by_its_address_and_the_wrong_ones_are_refused() {
        let o = parse("--klipper 192.168.0.50:7126").unwrap();
        assert_eq!(o.klipper.as_deref(), Some("192.168.0.50:7126"));
        assert!(o.is_real() && o.real_link().is_none());
        assert!(!parse("--sim klipper").unwrap().is_real());
        assert_eq!(
            parse("--sim klipper").unwrap().sim.as_deref(),
            Some("klipper")
        );
        for bad in [
            "--klipper",
            "--klipper a:0",
            "--klipper :80",
            "--klipper a:99999",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert!(parse("--klipper A --marlin B")
            .unwrap_err()
            .contains("only one"));
        assert!(parse("--sim marlin --klipper A")
            .unwrap_err()
            .contains("simulated"));
        assert!(parse("--klipper A --start job.nc")
            .unwrap_err()
            .contains("--start-real"));
        assert_eq!(
            parse("--dialect-check klipper")
                .unwrap()
                .dialect_check
                .as_deref(),
            Some("klipper")
        );
        assert!(help_text().contains("--klipper HOST[:PORT]"));
    }

    #[test]
    fn the_dialects_and_the_board_options_are_read_and_the_wrong_ones_are_named() {
        let o = parse("--grblhal COM4@250000 --ports").unwrap();
        assert_eq!(o.grblhal.as_deref(), Some("COM4@250000"));
        assert_eq!(
            o.real_link().map(|(d, p)| (d.key(), p)),
            Some(("grblhal", "COM4@250000"))
        );
        let m = parse("--marlin /dev/ttyACM0").unwrap();
        assert_eq!(m.real_link().map(|(d, _)| d.key()), Some("marlin"));
        assert_eq!(
            parse("--grbl A").unwrap().real_link().map(|(d, _)| d.key()),
            Some("grbl")
        );
        assert!(parse("--grbl A --marlin B")
            .unwrap_err()
            .contains("only one"));
        assert!(parse("--sim marlin --grblhal A")
            .unwrap_err()
            .contains("simulated"));
        assert_eq!(
            parse("--sim GrblHal").unwrap().sim.as_deref(),
            Some("grblhal")
        );
        assert!(parse("--sim smoothie")
            .unwrap_err()
            .contains("unknown dialect"));
        assert!(
            parse("--sim").is_err() && parse("--marlin").is_err() && parse("--grblhal").is_err()
        );
        assert!(parse("--dialect-check nothing").is_err());
        let c = parse("--dialect-check marlin").unwrap();
        assert_eq!(c.dialect_check.as_deref(), Some("marlin"));
        assert!(crate::cli_tools::wanted(&c));
        // a real machine does not start by itself, whichever dialect it speaks; a simulated one may
        assert!(parse("--marlin COM3 --start job.nc").is_err());
        assert!(parse("--grblhal COM3 --start job.nc").is_err());
        assert!(parse("--marlin COM3 --start --start-real job.nc").is_ok());
        assert!(parse("--klipper 192.168.0.50 --start job.nc").is_err());
        assert!(parse("--klipper 192.168.0.50 --start --start-real job.nc").is_ok());
        assert!(parse("--sim marlin --start job.nc").is_ok());
        let b = parse("--import --layer Drill --mirror board.drl").unwrap();
        assert_eq!(b.layer.as_deref(), Some("drill"));
        assert!(b.mirror);
        assert!(parse("--layer drill board.drl")
            .unwrap_err()
            .contains("--import"));
        assert!(parse("--import --layer copper a.gbr")
            .unwrap_err()
            .contains("unknown layer"));
        assert!(parse("--mirror a.gbr").is_err());
        assert!(parse("--import --layer auto a.gbr").is_ok());
        let h = help_text();
        for w in [
            "--grblhal",
            "--marlin",
            "--sim NAME",
            "--dialect-check",
            "--layer KIND",
            "--mirror",
        ] {
            assert!(h.contains(w), "{w}");
        }
    }

    #[test]
    fn a_mistyped_option_with_one_dash_is_not_taken_for_a_file() {
        assert!(parse("-import board.gbr").is_err());
        assert!(parse("-x").is_err());
        assert!(parse("part.nc").is_ok());
    }
}
