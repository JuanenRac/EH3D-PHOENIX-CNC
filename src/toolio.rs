// =============================================================================
// EH3D-PHOENIX-CNC - src/toolio.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The table of tools in and out of the files other programs use: a table of comma-separated values (`csv`) and the line format of the public
//! documentation of LinuxCNC (`linuxcnc`: `T1 P1 Z12.5 D3.175 ;name`). `--tools-export FORMAT` prints the table of the operator in one of them
//! (or in the own format of this program, `phoenix`) and `--tools-import FILE` reads a file of either kind, or of this program's own, and prints
//! the table in the own format, ready to be saved as `phoenix-cnc-tools.txt`. Neither writes the table of the operator: what is printed can go to
//! a new file with `--out`. The limits of the table (`tools`) hold for what is read: a line that does not fit is left out and named with its number.
//!
//! The LinuxCNC line has no place for the number of flutes, the reach, the life or the minutes used: they are not written there (the export
//! says how many tools had one) and are not read from it. A name with a comma is written between double quotes in the table of values.

use crate::heightmap::num;
use crate::profiles::clean_name;
use crate::tools::{
    Issue, Tool, ToolError, ToolTable, MAX_DIAMETER_MM, MAX_FILE_BYTES, MAX_FLUTES, MAX_LENGTH_MM,
    MAX_LIFE_MIN, MAX_TOOL, MAX_TOOLS,
};

/// A format the table is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Comma-separated values with a first line of column names.
    Csv,
    /// The tool table of LinuxCNC, one `T` line for each tool.
    LinuxCnc,
    /// The format of `phoenix-cnc-tools.txt`.
    Phoenix,
}

/// The names of the formats, as `--tools-export` takes them.
pub const FORMATS: [&str; 3] = ["csv", "linuxcnc", "phoenix"];

impl Format {
    /// The format with this name (case does not matter).
    pub fn parse(name: &str) -> Option<Format> {
        match name.trim().to_ascii_lowercase().as_str() {
            "csv" => Some(Format::Csv),
            "linuxcnc" => Some(Format::LinuxCnc),
            "phoenix" => Some(Format::Phoenix),
            _ => None,
        }
    }
}

/// The table in the own format of this program (what `ToolTable::parse` reads back).
pub fn phoenix_text(table: &ToolTable) -> String {
    let mut out = String::new();
    for t in &table.tools {
        out.push_str(&format!("tool = {}", t.number));
        if !t.name.is_empty() {
            out.push_str(&format!(" | name={}", t.name));
        }
        out.push_str(&format!(" | diameter={}", num(t.diameter_mm)));
        if t.length_mm != 0.0 {
            out.push_str(&format!(" | length={}", num(t.length_mm)));
        }
        if t.flutes > 0 {
            out.push_str(&format!(" | flutes={}", t.flutes));
        }
        if t.reach_mm > 0.0 {
            out.push_str(&format!(" | reach={}", num(t.reach_mm)));
        }
        if t.life_min > 0.0 {
            out.push_str(&format!(" | life={}", num(t.life_min)));
        }
        if t.used_min > 0.0 {
            out.push_str(&format!(" | used={}", num(t.used_min)));
        }
        out.push('\n');
    }
    out
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// How many mm an inch is.
const MM_PER_INCH: f64 = 25.4;

/// A length of the table (mm) as it is written: in mm, or in inches with the decimals that keep it when it is read back.
fn length_text(mm: f64, inches: bool) -> String {
    if !inches {
        return num(mm);
    }
    let s = format!("{:.6}", mm / MM_PER_INCH);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() {
        "0".to_string()
    } else {
        s.to_string()
    }
}

/// The table as comma-separated values.
pub fn csv_text(table: &ToolTable) -> String {
    csv_text_in(table, false)
}

/// As [`csv_text`], with the lengths in inches when `inches` is set.
pub fn csv_text_in(table: &ToolTable, inches: bool) -> String {
    let mut out = String::from("tool,name,diameter,length,flutes,reach,life,used\n");
    for t in &table.tools {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{}\n",
            t.number,
            csv_field(&t.name),
            length_text(t.diameter_mm, inches),
            length_text(t.length_mm, inches),
            t.flutes,
            length_text(t.reach_mm, inches),
            num(t.life_min),
            num(t.used_min)
        ));
    }
    out
}

/// The table as the lines of the tool table of LinuxCNC (the pocket is the number of the tool, the length is Z and the diameter is D).
pub fn linuxcnc_text(table: &ToolTable) -> String {
    linuxcnc_text_in(table, false)
}

/// As [`linuxcnc_text`], with `Z` and `D` in inches when `inches` is set (for a machine configured in inches).
pub fn linuxcnc_text_in(table: &ToolTable, inches: bool) -> String {
    let mut out = String::new();
    for t in &table.tools {
        out.push_str(&format!(
            "T{} P{} Z{} D{}",
            t.number,
            t.number,
            length_text(t.length_mm, inches),
            length_text(t.diameter_mm, inches)
        ));
        if !t.name.is_empty() {
            out.push_str(&format!(" ;{}", t.name));
        }
        out.push('\n');
    }
    out
}

/// How many tools of the table hold something the LinuxCNC line cannot keep (flutes, reach, life or minutes used).
pub fn lost_in_linuxcnc(table: &ToolTable) -> usize {
    table
        .tools
        .iter()
        .filter(|t| t.flutes > 0 || t.reach_mm > 0.0 || t.life_min > 0.0 || t.used_min > 0.0)
        .count()
}

/// The table written in a format.
pub fn export(table: &ToolTable, format: Format) -> String {
    match format {
        Format::Csv => csv_text(table),
        Format::LinuxCnc => linuxcnc_text(table),
        Format::Phoenix => phoenix_text(table),
    }
}

/// The fields of a tool as text, before they are checked.
#[derive(Default)]
struct Raw<'a> {
    number: &'a str,
    name: &'a str,
    diameter: &'a str,
    length: &'a str,
    flutes: &'a str,
    reach: &'a str,
    life: &'a str,
    used: &'a str,
}

fn number_in(s: &str, low: f64, high: f64) -> Option<f64> {
    s.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && (low..=high).contains(v))
}

/// A field that may be empty (then 0) and otherwise has to be a number inside its limits.
fn optional(s: &str, low: f64, high: f64, error: ToolError) -> Result<f64, ToolError> {
    if s.trim().is_empty() {
        Ok(0.0)
    } else {
        number_in(s, low, high).ok_or(error)
    }
}

/// The tool of these fields; `scale` is the mm one unit of their lengths is (1, or 25.4 for a table in inches).
fn make(raw: &Raw, scale: f64) -> Result<Tool, ToolError> {
    let number = raw
        .number
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|n| (1..=MAX_TOOL).contains(n))
        .ok_or(ToolError::Number)?;
    let name = if raw.name.trim().is_empty() {
        String::new()
    } else {
        clean_name(raw.name).ok_or(ToolError::Name)?
    };
    let (most_diameter, most_length) = (MAX_DIAMETER_MM / scale, MAX_LENGTH_MM / scale);
    let diameter_mm = number_in(raw.diameter, f64::MIN_POSITIVE, most_diameter)
        .ok_or(ToolError::Diameter)?
        * scale;
    let length_mm = optional(raw.length, -most_length, most_length, ToolError::Other)? * scale;
    let flutes = optional(raw.flutes, 0.0, f64::from(MAX_FLUTES), ToolError::Other)?;
    if flutes.fract() != 0.0 {
        return Err(ToolError::Other);
    }
    Ok(Tool {
        number,
        name,
        diameter_mm,
        length_mm,
        flutes: flutes as u32,
        reach_mm: optional(raw.reach, 0.0, most_length, ToolError::Other)? * scale,
        life_min: optional(raw.life, 0.0, MAX_LIFE_MIN, ToolError::Life)?,
        used_min: optional(raw.used, 0.0, MAX_LIFE_MIN, ToolError::Life)?,
    })
}

fn add(table: &mut ToolTable, line: usize, found: Result<Tool, ToolError>) {
    let found = found.and_then(|t| {
        if table.tools.iter().any(|o| o.number == t.number) {
            Err(ToolError::Repeated)
        } else if table.tools.len() >= MAX_TOOLS {
            Err(ToolError::Full)
        } else {
            Ok(t)
        }
    });
    match found {
        Ok(t) => table.tools.push(t),
        Err(error) => table.issues.push(Issue { line, error }),
    }
}

/// What separates the fields of a file of values, told from its first line: a tab, a semicolon (what a spreadsheet writes where the comma is
/// the decimal mark) or a comma.
fn separator_of(text: &str) -> char {
    let first = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with(';'))
        .unwrap_or("");
    let count = |c| first.matches(c).count();
    if count('\t') > 0 {
        '\t'
    } else if count(';') > 0 && count(';') >= count(',') {
        ';'
    } else {
        ','
    }
}

/// The fields of a line of values; a field may be between double quotes (and holds a pair of them as one).
fn split_csv(line: &str, separator: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            c if c == separator && !quoted => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

/// The column of each field, from the names of the first line (`None` when that line is not a line of names).
fn columns(first: &[String]) -> Option<[Option<usize>; 8]> {
    let mut cols = [None; 8];
    let mut any = false;
    for (i, name) in first.iter().enumerate() {
        let slot = match name.trim().to_ascii_lowercase().as_str() {
            "tool" | "number" | "t" | "no" => 0,
            "name" | "comment" => 1,
            "diameter" | "dia" | "d" => 2,
            "length" | "len" | "z" => 3,
            "flutes" => 4,
            "reach" => 5,
            "life" => 6,
            "used" => 7,
            _ => continue,
        };
        if cols[slot].is_none() {
            cols[slot] = Some(i);
            any = true;
        }
    }
    (any && cols[0].is_some()).then_some(cols)
}

fn import_csv(text: &str, table: &mut ToolTable, scale: f64) {
    let separator = separator_of(text);
    let mut cols = [
        Some(0),
        Some(1),
        Some(2),
        Some(3),
        Some(4),
        Some(5),
        Some(6),
        Some(7),
    ];
    let mut first = true;
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let fields = split_csv(line, separator);
        if first {
            first = false;
            if fields[0].trim().parse::<u32>().is_err() {
                match columns(&fields) {
                    Some(c) => {
                        cols = c;
                        continue;
                    }
                    None => {
                        table.issues.push(Issue {
                            line: i + 1,
                            error: ToolError::Syntax,
                        });
                        continue;
                    }
                }
            }
        }
        let at = |slot: usize| {
            cols[slot]
                .and_then(|c| fields.get(c))
                .map_or("", |s| s.as_str())
        };
        // where the fields are not separated by commas, a comma in a number is its decimal mark
        let number = |slot: usize| {
            if separator == ',' {
                at(slot).to_string()
            } else {
                at(slot).replace(',', ".")
            }
        };
        let [diameter, length, reach, life, used] = [2, 3, 5, 6, 7].map(number);
        let raw = Raw {
            number: at(0),
            name: at(1),
            diameter: &diameter,
            length: &length,
            flutes: at(4),
            reach: &reach,
            life: &life,
            used: &used,
        };
        add(table, i + 1, make(&raw, scale));
    }
}

fn import_linuxcnc(text: &str, table: &mut ToolTable, scale: f64) {
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        let (words, comment) = match line.split_once(';') {
            Some((w, c)) => (w, c),
            None => (line, ""),
        };
        let (mut number, mut diameter, mut length) = ("", "", "");
        let mut syntax = false;
        for w in words.split_whitespace() {
            let mut cs = w.chars();
            let letter = cs.next().unwrap_or(' ');
            let value = cs.as_str();
            match letter.to_ascii_uppercase() {
                'T' => number = value,
                'D' => diameter = value,
                'Z' => length = value,
                // the pocket, the offsets of the other axes and the angles of a lathe tool are not kept
                'P' | 'X' | 'Y' | 'A' | 'B' | 'C' | 'U' | 'V' | 'W' | 'I' | 'J' | 'Q' => {}
                _ => syntax = true,
            }
        }
        if syntax || number.is_empty() {
            table.issues.push(Issue {
                line: i + 1,
                error: ToolError::Syntax,
            });
            continue;
        }
        let raw = Raw {
            number,
            name: comment,
            diameter,
            length,
            ..Raw::default()
        };
        add(table, i + 1, make(&raw, scale));
    }
}

/// The table in a file of any of the three formats: the format is told from the first line that has something (`T` and a number: LinuxCNC;
/// `tool =`: the own format; anything else: comma-separated values).
pub fn import(text: &str) -> ToolTable {
    import_in(text, false)
}

/// As [`import`], reading the lengths of values and of LinuxCNC lines as inches when `inches` is set (the own format is always in mm).
pub fn import_in(text: &str, inches: bool) -> ToolTable {
    let scale = if inches { MM_PER_INCH } else { 1.0 };
    let text = text.trim_start_matches('\u{feff}');
    let first = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with(';'))
        .unwrap_or("");
    let lower = first.to_ascii_lowercase();
    let mut table = ToolTable::default();
    if lower.starts_with("tool") && lower[4..].trim_start().starts_with('=') {
        return ToolTable::parse(text);
    }
    let is_t_line = lower.starts_with('t')
        && lower[1..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit());
    if is_t_line {
        import_linuxcnc(text, &mut table, scale);
    } else {
        import_csv(text, &mut table, scale);
    }
    table
}

/// The table in the file at this path: one issue on line 0 when the file is too big, is in UTF-16 or cannot be read.
pub fn import_file(path: &std::path::Path) -> ToolTable {
    import_file_in(path, false)
}

/// As [`import_file`], with the lengths in inches when `inches` is set (see [`import_in`]).
pub fn import_file_in(path: &std::path::Path, inches: bool) -> ToolTable {
    let whole = |error| ToolTable {
        tools: Vec::new(),
        issues: vec![Issue { line: 0, error }],
    };
    match std::fs::metadata(path) {
        Err(_) => whole(ToolError::Unreadable),
        Ok(m) if m.len() > MAX_FILE_BYTES => whole(ToolError::TooBig),
        Ok(_) => match std::fs::read(path) {
            Ok(b) => match crate::gcode::config_text(&b) {
                Ok(text) => import_in(&text, inches),
                Err(code) if code == crate::gcode::REFUSED_UTF16 => whole(ToolError::Utf16),
                Err(_) => whole(ToolError::Unreadable),
            },
            Err(_) => whole(ToolError::Unreadable),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ToolTable {
        ToolTable::parse(
            "tool = 1 | name=V bit, 30 deg | diameter=0.2 | flutes=1\n\
             tool = 2 | name=End mill | diameter=1 | length=-12.5 | flutes=2 | reach=6 | life=240 | used=15.5\n\
             tool = 7 | diameter=3.175\n",
        )
    }

    #[test]
    fn the_own_format_goes_out_and_comes_back_the_same() {
        let t = sample();
        assert_eq!(t.tools.len(), 3);
        let back = ToolTable::parse(&phoenix_text(&t));
        assert_eq!(back, t);
        assert_eq!(import(&phoenix_text(&t)), t);
    }

    #[test]
    fn the_table_of_values_goes_out_and_comes_back_with_a_comma_in_a_name() {
        let t = sample();
        let text = csv_text(&t);
        assert!(text.starts_with("tool,name,diameter,length,flutes,reach,life,used\n"));
        assert!(text.contains("1,\"V bit, 30 deg\",0.2,0,1,0,0,0\n"));
        let back = import(&text);
        assert!(back.issues.is_empty(), "{:?}", back.issues);
        assert_eq!(back, t);
    }

    #[test]
    fn a_table_of_values_with_other_columns_in_any_order_is_read_by_their_names() {
        let t = import("Dia,Number,Comment,Z\n6,3,\"Drill, 6\",-4\n2,4,,1.5\n");
        assert!(t.issues.is_empty(), "{:?}", t.issues);
        assert_eq!(t.tools.len(), 2);
        assert_eq!(
            (
                t.tools[0].number,
                t.tools[0].diameter_mm,
                t.tools[0].length_mm
            ),
            (3, 6.0, -4.0)
        );
        assert_eq!(t.tools[0].name, "Drill, 6");
        assert_eq!(t.tools[1].number, 4);
        // with no line of names the columns are the ones that the export writes
        let t = import("5,Mill,2,0,3\n");
        assert_eq!((t.tools[0].number, t.tools[0].flutes), (5, 3));
    }

    #[test]
    fn the_lines_of_linuxcnc_go_out_and_come_back_without_what_they_cannot_hold() {
        let t = sample();
        let text = linuxcnc_text(&t);
        assert!(text.contains("T2 P2 Z-12.5 D1 ;End mill\n"), "{text}");
        assert!(text.contains("T7 P7 Z0 D3.175\n"));
        assert_eq!(lost_in_linuxcnc(&t), 2);
        let back = import(&text);
        assert!(back.issues.is_empty(), "{:?}", back.issues);
        assert_eq!(back.tools.len(), 3);
        assert_eq!(back.tools[1].length_mm, -12.5);
        assert_eq!(
            (
                back.tools[1].flutes,
                back.tools[1].reach_mm,
                back.tools[1].life_min
            ),
            (0, 0.0, 0.0)
        );
        // a line of a real file: other axes, a pocket and a comment
        let real = import("; tool table\nT3 P1 X0.5 Y0 Z4.25 D6 ;ball nose\n");
        assert_eq!(real.tools[0].number, 3);
        assert_eq!(real.tools[0].diameter_mm, 6.0);
        assert_eq!(real.tools[0].name, "ball nose");
    }

    #[test]
    fn what_cannot_be_read_is_left_out_with_its_line_and_the_reason() {
        let t = import("T1 P1 D3\nT0 P1 D3\nT2 P2 D0\nT3 Q9 R5 D2\nT1 P4 D5\nTx\n");
        assert_eq!(t.tools.len(), 1);
        let why: Vec<(usize, ToolError)> = t.issues.iter().map(|i| (i.line, i.error)).collect();
        assert_eq!(
            why,
            vec![
                (2, ToolError::Number),
                (3, ToolError::Diameter),
                (4, ToolError::Syntax),
                (5, ToolError::Repeated),
                (6, ToolError::Number),
            ]
        );
        let c = import("tool,diameter,flutes\n1,2,1.5\n2,nan,1\n3,1e999,1\n4,1,65\n5,1,2\n");
        assert_eq!(c.tools.len(), 1);
        assert_eq!(c.issues.len(), 4);
        assert!(c.issues.iter().all(|i| i.error != ToolError::Syntax));
        // a first line that is neither names nor a tool
        assert_eq!(
            import("hello,world\n").issues,
            vec![Issue {
                line: 1,
                error: ToolError::Syntax
            }]
        );
        assert!(import("").tools.is_empty() && import("").issues.is_empty());
    }

    #[test]
    fn the_limits_of_the_table_hold_for_what_is_read() {
        let mut text = String::from("tool,diameter\n");
        for n in 1..=(MAX_TOOLS + 3) {
            text.push_str(&format!("{n},1\n"));
        }
        let t = import(&text);
        assert_eq!(t.tools.len(), MAX_TOOLS);
        assert_eq!(t.issues.len(), 3);
        assert!(t.issues.iter().all(|i| i.error == ToolError::Full));
        assert_eq!(
            import("tool,diameter\n256,1\n").issues[0].error,
            ToolError::Number
        );
        assert_eq!(
            import("tool,diameter\n1,1001\n").issues[0].error,
            ToolError::Diameter
        );
    }

    #[test]
    fn a_damaged_table_is_read_without_a_panic() {
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let base = [
            csv_text(&sample()),
            linuxcnc_text(&sample()),
            phoenix_text(&sample()),
        ];
        for text in &base {
            let bytes = text.as_bytes();
            for _ in 0..2000 {
                let mut b = bytes.to_vec();
                for _ in 0..4 {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    let at = (seed % b.len() as u64) as usize;
                    b[at] = (seed >> 24) as u8;
                }
                let damaged = String::from_utf8_lossy(&b).to_string();
                let t = import(&damaged);
                assert!(t.tools.len() <= MAX_TOOLS);
            }
        }
    }

    #[test]
    fn the_format_is_told_by_its_name() {
        assert_eq!(Format::parse(" CSV "), Some(Format::Csv));
        assert_eq!(Format::parse("linuxcnc"), Some(Format::LinuxCnc));
        assert_eq!(Format::parse("phoenix"), Some(Format::Phoenix));
        assert_eq!(Format::parse("excel"), None);
        for name in FORMATS {
            assert!(Format::parse(name).is_some());
        }
    }

    #[test]
    fn a_file_of_a_spreadsheet_with_semicolons_or_tabs_and_decimal_commas_is_read() {
        for text in [
            "tool;name;diameter;length\n1;End mill, short;3,175;-1,5\n",
            "tool\tname\tdiameter\tlength\n1\tEnd mill, short\t3,175\t-1,5\n",
            "1;End mill, short;3,175;-1,5\n",
        ] {
            let t = import(text);
            assert!(t.issues.is_empty(), "{text:?}: {:?}", t.issues);
            let tool = &t.tools[0];
            assert_eq!(
                (tool.diameter_mm, tool.length_mm),
                (3.175, -1.5),
                "{text:?}"
            );
            assert_eq!(tool.name, "End mill, short");
        }
    }

    #[test]
    fn a_table_in_inches_is_read_in_mm_and_written_back_in_inches() {
        let t = import_in("T1 P1 Z-0.5 D0.125 ;eighth\n", true);
        assert!(t.issues.is_empty());
        assert!((t.tools[0].diameter_mm - 3.175).abs() < 1e-9);
        assert!((t.tools[0].length_mm + 12.7).abs() < 1e-9);
        assert_eq!(linuxcnc_text_in(&t, true), "T1 P1 Z-0.5 D0.125 ;eighth\n");
        assert!(csv_text_in(&t, true).contains("1,eighth,0.125,-0.5,"));
        // the limits are those of the table, in mm
        assert!(import_in("T1 D40\n", true).tools.is_empty());
    }
}
