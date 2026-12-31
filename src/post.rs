// =============================================================================
// EH3D-PHOENIX-CNC - src/post.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The post-processors: the last step between the program and a controller, written as a text file of rules (`phoenix-cnc-post-NAME.txt`
//! next to the settings file, `examples/post.txt` is a model) and not as code. A post-processor adds lines at the start and at the end,
//! renames or drops words, numbers the lines, fixes the number of decimals, strips the comments and changes the case. Declarative rules are
//! always on; a rule that asks for a script (`script = FILE`) runs only with `post_scripts = on` in the motion file, which is off by
//! default, and this build has no script engine yet, so even then it is not run and the program says so. Nothing here moves a machine.
//!
//! A line of the file is `key = value`; the keys `header`, `footer`, `replace` (`OLD -> NEW`, a whole word) and `drop` (a whole word) may
//! repeat. Empty lines and lines that start with `#` or `;` are skipped; a line that cannot be used is named, with its number, and left out.

use std::path::{Path, PathBuf};

/// The biggest file read, the most rules and the most lines of a program a post-processor handles.
pub const MAX_FILE_BYTES: u64 = 16 * 1024;
pub const MAX_RULES: usize = 128;
pub const MAX_PROGRAM_LINES: usize = 10_000_000;

/// A post-processor.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Post {
    pub header: Vec<String>,
    pub footer: Vec<String>,
    /// Whole words that are written another way (`G0` -> `G00`).
    pub replace: Vec<(String, String)>,
    /// Whole words that are taken out (`M6`); a line left with nothing is dropped.
    pub drop: Vec<String>,
    /// Number the lines `N<start>`, `N<start+step>`..., when set.
    pub numbers: Option<(u32, u32)>,
    /// The decimals of the numbers of the axes (`X Y Z A B C I J K R`), when set; trailing zeros are not written.
    pub decimals: Option<usize>,
    pub strip_comments: bool,
    pub uppercase: bool,
    /// A script the post-processor asks for: a file in the folder of the post-processor.
    pub script: Option<String>,
    /// The script runs before the rules instead of after them (`script_order = before`).
    pub script_first: bool,
    /// The folder the post-processor was read from, where its script is looked for (none for one that was not read from a file).
    pub dir: Option<PathBuf>,
}

/// What the scripts of the post-processors may do in this run: the switch of the motion file, its limits and the language the failures are
/// told in.
#[derive(Debug, Clone, Copy)]
pub struct ScriptEnv<'a> {
    pub on: bool,
    pub limits: crate::postscript::ScriptLimits,
    pub lang: &'a str,
}

pub use crate::problem::{Problem, Why};

fn flag(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "on" | "yes" | "true" | "1" => Some(true),
        "off" | "no" | "false" | "0" => Some(false),
        _ => None,
    }
}

impl Post {
    pub fn parse(text: &str) -> (Post, Vec<Problem>) {
        let mut p = Post::default();
        let mut problems = Vec::new();
        let (mut numbers_on, mut start, mut step) = (false, 10u32, 10u32);
        let mut rules = 0;
        for (i, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let n = i + 1;
            let mut bad = |why: Why, detail: &str| problems.push(Problem::new(n, why, detail));
            let Some((k, v)) = line.split_once('=') else {
                bad(Why::NotKeyValue, "");
                continue;
            };
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
            rules += 1;
            if rules > MAX_RULES {
                bad(Why::TooManyRules, "");
                break;
            }
            match k.as_str() {
                "header" => p.header.push(v.to_string()),
                "footer" => p.footer.push(v.to_string()),
                "replace" => match v.split_once("->") {
                    Some((a, b)) if is_word(a.trim()) && !b.trim().is_empty() => p
                        .replace
                        .push((a.trim().to_ascii_uppercase(), b.trim().to_string())),
                    _ => bad(Why::ReplaceForm, ""),
                },
                "drop" => {
                    if is_word(v) {
                        p.drop.push(v.to_ascii_uppercase());
                    } else {
                        bad(Why::DropForm, "");
                    }
                }
                "line_numbers" => match flag(v) {
                    Some(b) => numbers_on = b,
                    None => bad(Why::OnOff, ""),
                },
                "line_number_start" => match v.parse::<u32>() {
                    Ok(x) if x <= 99_999 => start = x,
                    _ => bad(Why::OutOfRange, "0 - 99999"),
                },
                "line_number_step" => match v.parse::<u32>() {
                    Ok(x) if (1..=1000).contains(&x) => step = x,
                    _ => bad(Why::OutOfRange, "1 - 1000"),
                },
                "decimals" => match v.parse::<usize>() {
                    Ok(x) if x <= 6 => p.decimals = Some(x),
                    _ => bad(Why::OutOfRange, "0 - 6"),
                },
                "comments" => match v.to_ascii_lowercase().as_str() {
                    "keep" => p.strip_comments = false,
                    "strip" => p.strip_comments = true,
                    _ => bad(Why::Choice, "keep, strip"),
                },
                "case" => match v.to_ascii_lowercase().as_str() {
                    "upper" => p.uppercase = true,
                    "keep" => p.uppercase = false,
                    _ => bad(Why::Choice, "upper, keep"),
                },
                "script" => {
                    if v.is_empty() || v.len() > 260 {
                        bad(Why::NeedsName, "");
                    } else {
                        p.script = Some(v.to_string());
                    }
                }
                "script_order" => match v.to_ascii_lowercase().as_str() {
                    "before" => p.script_first = true,
                    "after" => p.script_first = false,
                    _ => bad(Why::Choice, "before, after"),
                },
                _ => bad(Why::UnknownKey, ""),
            }
        }
        if numbers_on {
            p.numbers = Some((start, step));
        }
        (p, problems)
    }

    /// Whether the post-processor changes nothing at all.
    pub fn is_empty(&self) -> bool {
        Post {
            dir: None,
            ..self.clone()
        } == Post::default()
    }

    /// The program after the post-processor and what is to be said about it (in `env.lang`): the rules, and the script when the post-processor
    /// names one, `env.on` is set and the build has an engine. The order is the one of `script_order` (the script after the rules unless it
    /// says `before`). A script that fails leaves the program as it was, with no rule applied either, and says why. With the switch off, or
    /// in a build with no engine, the script is not run and only the rules are.
    pub fn apply_scripted(&self, lines: &[String], env: &ScriptEnv) -> (Vec<String>, Vec<String>) {
        self.apply_scripted_with(crate::postscript::engine().as_deref(), lines, env)
    }

    /// [`Post::apply_scripted`] with the engine given (none: the build has none).
    pub fn apply_scripted_with(
        &self,
        engine: Option<&dyn crate::postscript::ScriptEngine>,
        lines: &[String],
        env: &ScriptEnv,
    ) -> (Vec<String>, Vec<String>) {
        match self.apply_checked(engine, lines, env) {
            Ok(done) => done,
            Err(why) => (lines.to_vec(), vec![why]),
        }
    }

    /// As [`Post::apply_scripted_with`], with a script that failed told apart: the error is its reason, in the language, and there are no
    /// lines, for a caller that must not hand on a program the script did not do its part on.
    pub fn apply_checked(
        &self,
        engine: Option<&dyn crate::postscript::ScriptEngine>,
        lines: &[String],
        env: &ScriptEnv,
    ) -> Result<(Vec<String>, Vec<String>), String> {
        use crate::postscript::{read_script, ScriptFail};
        let Some(name) = &self.script else {
            return Ok((self.apply(lines), Vec::new()));
        };
        if !env.on {
            return Ok((
                self.apply(lines),
                vec![crate::notes::Label::ScriptsOff.text(env.lang).to_string()],
            ));
        }
        let Some(engine) = engine else {
            return Ok((
                self.apply(lines),
                vec![crate::notes::Label::NoEngine.text(env.lang).to_string()],
            ));
        };
        let kept = |why: crate::postscript::ScriptError| Err(why.text(env.lang));
        let Some(dir) = &self.dir else {
            return kept(ScriptFail::NoFile.into());
        };
        let script = match read_script(dir, name, &env.limits) {
            Ok(s) => s,
            Err(e) => return kept(e),
        };
        let run = |input: &[String]| engine.run(&script, input, &env.limits);
        let done = if self.script_first {
            run(lines).map(|out| self.apply(&out))
        } else {
            run(&self.apply(lines))
        };
        match done {
            Ok(out) => Ok((out, Vec::new())),
            Err(e) => kept(e),
        }
    }

    /// The program after the post-processor. A script is never run here: the caller asks [`Post::script_state`] first.
    pub fn apply(&self, lines: &[String]) -> Vec<String> {
        let mut out: Vec<String> =
            Vec::with_capacity(lines.len() + self.header.len() + self.footer.len());
        let mut n = self.numbers.map(|(s, _)| s);
        for raw in lines.iter().take(MAX_PROGRAM_LINES) {
            // the marks of a program (`%`, `O1000`) and the lines of the controller (`$`) are neither rewritten nor numbered
            if stands_alone(raw) {
                out.push(raw.trim().to_string());
                continue;
            }
            // the block delete mark stays the first character, and the checksum is kept only on a line that comes out as it went in
            let (text, checksum) = match crate::gcode::checksum_at(raw.trim_end()) {
                Some(at) => raw.trim_end().split_at(at),
                None => (raw.as_str(), ""),
            };
            let (slash, text) = match text.trim_start().strip_prefix('/') {
                Some(rest) => ("/", rest),
                None => ("", text),
            };
            let line = self.line(text);
            if line.trim().is_empty() {
                continue;
            }
            let mut done = match (&mut n, self.numbers) {
                (Some(cur), Some((_, step))) => {
                    let done = format!("{slash}N{cur} {line}");
                    *cur = cur.saturating_add(step);
                    done
                }
                _ => format!("{slash}{line}"),
            };
            if !checksum.is_empty()
                && done == raw.trim_end()[..raw.trim_end().len() - checksum.len()]
            {
                done.push_str(checksum);
            }
            out.push(done);
        }
        // the header goes inside the mark that opens a tape, the footer before the mark that closes it and before the end of the program
        let head = usize::from(out.first().is_some_and(|l| l.starts_with('%')));
        let mut foot = out.len();
        while foot > head && (out[foot - 1].is_empty() || out[foot - 1].starts_with('%')) {
            foot -= 1;
        }
        if foot > head && ends_program(&out[foot - 1]) {
            foot -= 1;
        }
        out.splice(foot..foot, self.footer.iter().cloned());
        out.splice(head..head, self.header.iter().cloned());
        out
    }

    fn line(&self, raw: &str) -> String {
        // the text of a message is not G-code: it is kept as it was written, after the words in front of it
        let (raw, message) = match crate::gcode::message_text_at(raw) {
            Some(at) => raw.split_at(at),
            None => (raw, ""),
        };
        let (code, comment) = split_comment(raw);
        let mut words: Vec<String> = Vec::new();
        for w in words_of(&code) {
            let head = w.to_ascii_uppercase();
            // the numbers the lines had give way to the new ones: a line cannot have two
            if self.drop.iter().any(|a| same_word(a, &head))
                || (self.numbers.is_some() && is_line_number(&head))
            {
                // a message whose code is dropped goes with its text
                if !message.is_empty() && !is_line_number(&head) {
                    return String::new();
                }
                continue;
            }
            let mut w = match self.replace.iter().find(|(a, _)| same_word(a, &head)) {
                Some((_, b)) => b.clone(),
                None => w,
            };
            if let Some(d) = self.decimals {
                w = rounded(&w, d);
            }
            if self.uppercase {
                w = w.to_ascii_uppercase();
            }
            words.push(w);
        }
        let mut s = words.join(" ");
        if !self.strip_comments && !comment.is_empty() {
            if !s.is_empty() {
                s.push(' ');
            }
            s.push_str(comment.trim());
        }
        s.push_str(message.trim_end());
        s
    }

    /// What a post-processor that names a script does with the settings: `Ok(())` when it names none, the label to say when it does.
    pub fn script_state(&self, scripts_on: bool) -> Result<(), crate::notes::Label> {
        match (&self.script, scripts_on) {
            (None, _) => Ok(()),
            (Some(_), false) => Err(crate::notes::Label::ScriptsOff),
            (Some(_), true) => Err(crate::notes::Label::NoEngine),
        }
    }
}

/// Whether a word of the program is the one a rule names: `M6` is `M06` and `G0` is `G00`, as every controller reads them.
fn same_word(rule: &str, word: &str) -> bool {
    if rule == word {
        return true;
    }
    let split = |w: &str| {
        let mut c = w.chars();
        let letter = c.next()?;
        Some((letter, c.as_str().parse::<f64>().ok()?))
    };
    matches!((split(rule), split(word)), (Some(a), Some(b)) if a == b)
}

fn is_line_number(word: &str) -> bool {
    word.strip_prefix('N')
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

fn stands_alone(line: &str) -> bool {
    let line = line.trim();
    line.starts_with(['%', '$'])
        || line
            .strip_prefix(['O', 'o'])
            .and_then(|rest| rest.chars().next())
            .is_some_and(|c| c.is_ascii_digit() || c == '<')
}

/// Whether the line ends the program (`M2` or `M30`).
fn ends_program(line: &str) -> bool {
    crate::gcode::words(line)
        .iter()
        .any(|&(c, v)| c == 'M' && (v == 2.0 || v == 30.0))
}

fn is_word(s: &str) -> bool {
    let mut c = s.chars();
    matches!(c.next(), Some(l) if l.is_ascii_alphabetic())
        && s.len() <= 12
        && s.chars().skip(1).all(|ch| ch.is_ascii_digit() || ch == '.')
        && s.len() > 1
}

/// The code of a line and its comments (a `;` to the end, or text in parentheses). The words after a comment in parentheses are code, and a `;` inside one is part of it.
fn split_comment(line: &str) -> (String, String) {
    let (mut code, mut comments) = (String::new(), String::new());
    let mut in_comment = false;
    for (at, c) in line.char_indices() {
        match c {
            ';' if !in_comment => {
                comments.push_str(line.get(at..).unwrap_or(""));
                break;
            }
            '(' => {
                in_comment = true;
                comments.push(c);
            }
            ')' if in_comment => {
                in_comment = false;
                comments.push(c);
            }
            _ if in_comment => comments.push(c),
            _ => code.push(c),
        }
    }
    (code, comments)
}

/// The words of the code of a line: a letter and what follows it up to the next letter (`G1X5Y-2.5` is `G1`, `X5`, `Y-2.5`). The letters
/// inside an expression (`X[SIN[30]]`) and inside the name of a parameter (`#<depth>`) are part of their word.
fn words_of(code: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut depth = 0usize;
    for c in code.chars() {
        if c.is_whitespace() {
            continue;
        }
        let inside = depth > 0;
        match c {
            '[' | '<' => depth += 1,
            ']' | '>' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if (c.is_ascii_alphabetic() && !inside) || out.is_empty() {
            out.push(c.to_string());
        } else if let Some(last) = out.last_mut() {
            last.push(c);
        }
    }
    out
}

fn rounded(word: &str, decimals: usize) -> String {
    let mut c = word.chars();
    let Some(l) = c.next() else {
        return String::new();
    };
    if !"XYZABCIJKR".contains(l.to_ascii_uppercase()) {
        return word.to_string();
    }
    match c.as_str().parse::<f64>() {
        Ok(v) if v.is_finite() => {
            let t = format!("{v:.decimals$}");
            let t = if t.contains('.') {
                t.trim_end_matches('0').trim_end_matches('.').to_string()
            } else {
                t
            };
            let t = if t == "-0" || t.is_empty() {
                "0".to_string()
            } else {
                t
            };
            format!("{l}{t}")
        }
        _ => word.to_string(),
    }
}

/// Where the post-processor `name` is: next to the settings, as `phoenix-cnc-post-NAME.txt`.
pub fn post_path(settings: &Path, name: &str) -> Option<PathBuf> {
    // a name makes a file name: letters, digits, `-` and `_` only, so that it can never leave the folder of the settings
    let clean = name.trim();
    if clean.is_empty()
        || clean.len() > 40
        || !clean
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    let stem = settings.file_stem().map_or_else(
        || "phoenix-cnc".to_string(),
        |s| s.to_string_lossy().to_string(),
    );
    Some(settings.with_file_name(format!("{stem}-post-{clean}.txt")))
}

/// Reads a post-processor from a path (the name of a file of the user or one beside the settings); `None` when it is not there, too big or
/// cannot be read.
pub fn read(path: &Path) -> Option<(Post, Vec<Problem>)> {
    let m = std::fs::metadata(path).ok()?;
    if !m.is_file() || m.len() > MAX_FILE_BYTES {
        return None;
    }
    let b = std::fs::read(path).ok()?;
    // the script is looked for in the folder the file is in
    let dir = path.parent().map(|d| {
        if d.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            d.to_path_buf()
        }
    });
    match crate::gcode::config_text(&b) {
        Ok(text) => {
            let (mut post, problems) = Post::parse(&text);
            post.dir = dir;
            Some((post, problems))
        }
        Err(code) => Some((Post::default(), vec![crate::problem::refused(code)])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::Label;

    fn lines(t: &str) -> Vec<String> {
        t.lines().map(str::to_string).collect()
    }

    #[test]
    fn a_post_processor_with_no_rules_changes_nothing_but_the_spacing() {
        let (p, problems) = Post::parse("# nothing\n");
        assert!(p.is_empty() && problems.is_empty());
        let out = p.apply(&lines("G1 X5.5000 Y2 F100\nM3 S1000 (spindle)\n\n; note"));
        assert_eq!(
            out,
            vec!["G1 X5.5000 Y2 F100", "M3 S1000 (spindle)", "; note"]
        );
    }

    #[test]
    fn header_footer_numbers_and_word_rules_are_applied_in_order() {
        let text = "header = G21 G90\nheader = (made by the post)\nfooter = M5\nfooter = M30\n\
replace = G0 -> G00\nreplace = g1 -> G01\ndrop = M6\nline_numbers = on\nline_number_start = 100\nline_number_step = 5\n\
decimals = 2\ncomments = strip\ncase = upper\n";
        let (p, problems) = Post::parse(text);
        assert!(problems.is_empty(), "{problems:?}");
        let out = p.apply(&lines(
            "g0 x1.23456 y-0.001\ng1x5 f100 (cut)\nT1 M6\nm3 s500",
        ));
        assert_eq!(
            out,
            vec![
                "G21 G90",
                "(made by the post)",
                "N100 G00 X1.23 Y0",
                "N105 G01 X5 F100",
                "N110 T1",
                "N115 M3 S500",
                "M5",
                "M30",
            ]
        );
    }

    #[test]
    fn new_line_numbers_replace_the_old_ones_and_the_marks_of_a_program_stay_alone() {
        let (p, problems) = Post::parse("line_numbers = on\ncase = upper\n");
        assert!(problems.is_empty());
        let out = p.apply(&lines(
            "%\nO1000\nN5 G21\nn900G0 X1\n$J=G91 X1 F100\nG4 P1\n%",
        ));
        assert_eq!(
            out,
            [
                "%",
                "O1000",
                "N10 G21",
                "N20 G0 X1",
                "$J=G91 X1 F100",
                "N30 G4 P1",
                "%"
            ]
        );
        // with no new numbers the old ones are kept
        let (keep, _) = Post::parse("case = upper\n");
        assert_eq!(keep.apply(&lines("N5 g21")), ["N5 G21"]);
    }

    #[test]
    fn the_comments_are_kept_unless_stripped_and_a_line_left_empty_is_dropped() {
        let (p, _) = Post::parse("drop = M8\n");
        let out = p.apply(&lines("M8 (coolant)\nM8\nG4 P1"));
        assert_eq!(out, vec!["(coolant)", "G4 P1"]);
        let (s, _) = Post::parse("drop = M8\ncomments = strip\n");
        assert_eq!(s.apply(&lines("M8 (coolant)\nG4 P1")), vec!["G4 P1"]);
    }

    #[test]
    fn the_lines_that_cannot_be_used_are_named_and_left_out() {
        let (p, problems) = Post::parse(
            "decimals = 9\nreplace = G0\ndrop = XX\nunknown = 1\nline_numbers = maybe\nno equals\ncomments = hide\nline_number_step = 0\nscript =\n",
        );
        assert!(p.is_empty());
        let lines: Vec<usize> = problems.iter().map(|p| p.line).collect();
        assert_eq!(lines, vec![1, 2, 3, 4, 5, 6, 7, 8, 9]);
    }

    #[test]
    fn the_script_runs_only_with_the_switch_and_this_build_has_no_engine() {
        let (p, problems) = Post::parse("header = G21\nscript = tidy.script\n");
        assert!(problems.is_empty());
        // the declarative rules work whatever the switch says
        assert_eq!(p.apply(&lines("G1 X1")), vec!["G21", "G1 X1"]);
        assert_eq!(p.script_state(false), Err(Label::ScriptsOff));
        assert_eq!(p.script_state(true), Err(Label::NoEngine));
        let (none, _) = Post::parse("header = G21\n");
        assert_eq!(none.script_state(false), Ok(()));
    }

    /// An engine that puts a comment `(S)` at the end of every line.
    struct Suffix;

    impl crate::postscript::ScriptEngine for Suffix {
        fn run(
            &self,
            _script: &str,
            lines: &[String],
            _limits: &crate::postscript::ScriptLimits,
        ) -> Result<Vec<String>, crate::postscript::ScriptError> {
            Ok(lines.iter().map(|l| format!("{l} (S)")).collect())
        }
    }

    /// An engine that always fails.
    struct Failing;

    impl crate::postscript::ScriptEngine for Failing {
        fn run(
            &self,
            _script: &str,
            _lines: &[String],
            _limits: &crate::postscript::ScriptLimits,
        ) -> Result<Vec<String>, crate::postscript::ScriptError> {
            Err(crate::postscript::ScriptFail::Runtime.into())
        }
    }

    struct Dir(PathBuf);

    impl Dir {
        fn new(tag: &str) -> Dir {
            let p = std::env::temp_dir().join(format!("eh3d-post-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("x.lua"), "return ...").unwrap();
            Dir(p)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn env(on: bool) -> ScriptEnv<'static> {
        ScriptEnv {
            on,
            limits: crate::postscript::ScriptLimits::default(),
            lang: "en",
        }
    }

    fn with_dir(text: &str, dir: &Dir) -> Post {
        let (mut p, problems) = Post::parse(text);
        assert!(problems.is_empty(), "{problems:?}");
        p.dir = Some(dir.0.clone());
        p
    }

    #[test]
    fn a_script_runs_in_the_order_the_post_processor_says_and_after_the_switch() {
        let d = Dir::new("order");
        let program = lines("g1 x1");
        let after = with_dir("header = G21\nscript = x.lua\n", &d);
        let (out, said) = after.apply_scripted_with(Some(&Suffix), &program, &env(true));
        assert_eq!(
            out,
            ["G21 (S)", "g1 x1 (S)"],
            "the rules first, the script after"
        );
        assert!(said.is_empty());
        let before = with_dir("header = G21\nscript = x.lua\nscript_order = before\n", &d);
        let (out, said) = before.apply_scripted_with(Some(&Suffix), &program, &env(true));
        assert_eq!(
            out,
            ["G21", "g1 x1 (S)"],
            "the script first, the rules after"
        );
        assert!(said.is_empty());
        let (_, problems) = Post::parse("script_order = sometimes\n");
        assert_eq!(problems.len(), 1);
    }

    #[test]
    fn with_the_switch_off_or_no_engine_or_no_script_only_the_rules_run_as_they_did() {
        let d = Dir::new("off");
        let program = lines("g1 x1");
        let p = with_dir("header = G21\nscript = x.lua\n", &d);
        let rules = p.apply(&program);
        let (out, said) = p.apply_scripted_with(Some(&Suffix), &program, &env(false));
        assert_eq!(
            (out, said),
            (
                rules.clone(),
                vec![Label::ScriptsOff.text("en").to_string()]
            )
        );
        let (out, said) = p.apply_scripted_with(None, &program, &env(true));
        assert_eq!(
            (out, said),
            (rules.clone(), vec![Label::NoEngine.text("en").to_string()])
        );
        // a post-processor that names no script is never told anything, whatever the switch and the engine
        let (plain, _) = Post::parse("header = G21\n");
        for on in [false, true] {
            let (out, said) = plain.apply_scripted_with(Some(&Failing), &program, &env(on));
            assert_eq!(out, plain.apply(&program));
            assert!(said.is_empty());
        }
    }

    #[test]
    fn a_script_that_fails_or_is_not_found_leaves_the_program_as_it_was_and_says_why() {
        let d = Dir::new("fail");
        let program = lines("g1 x1");
        let p = with_dir("header = G21\nscript = x.lua\n", &d);
        let (out, said) = p.apply_scripted_with(Some(&Failing), &program, &env(true));
        assert_eq!(out, program, "not even the rules are left on a failure");
        assert_eq!(said.len(), 1);
        assert!(said[0].contains("stopped with an error") && said[0].ends_with("unchanged."));
        let langs: Vec<String> = crate::ctltext::LANGS
            .iter()
            .map(|l| {
                let e = ScriptEnv {
                    lang: l,
                    ..env(true)
                };
                p.apply_scripted_with(Some(&Failing), &program, &e)
                    .1
                    .remove(0)
            })
            .collect();
        let mut sorted = langs.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 8, "{langs:?}");
        // not there, out of the folder, no folder
        for name in ["missing.lua", "../x.lua", "/x.lua"] {
            let p = with_dir(&format!("script = {name}\n"), &d);
            let (out, said) = p.apply_scripted_with(Some(&Suffix), &program, &env(true));
            assert_eq!(out, program, "{name}");
            assert_eq!(said.len(), 1, "{name}");
        }
        let (loose, _) = Post::parse("script = x.lua\n");
        let (out, said) = loose.apply_scripted_with(Some(&Suffix), &program, &env(true));
        assert_eq!((out, said.len()), (program, 1));
    }

    #[test]
    fn a_post_processor_read_from_a_file_looks_for_its_script_in_the_folder_of_the_file() {
        let d = Dir::new("read");
        let file = d.0.join("phoenix-cnc-post-t.txt");
        std::fs::write(&file, "script = x.lua\n").unwrap();
        let (p, problems) = read(&file).unwrap();
        assert!(problems.is_empty());
        assert_eq!(p.dir.as_deref(), Some(d.0.as_path()));
        assert!(!p.is_empty());
        // the folder is not part of what a post-processor changes
        assert!(Post {
            dir: Some(d.0.clone()),
            ..Post::default()
        }
        .is_empty());
    }

    #[cfg(feature = "scripts")]
    #[test]
    fn the_engine_of_the_build_runs_the_script_of_a_file_beside_the_post_processor() {
        let d = Dir::new("real");
        std::fs::write(
            d.0.join("x.lua"),
            include_str!("../examples/post_renumber.lua"),
        )
        .unwrap();
        let p = with_dir("script = x.lua\ncase = upper\n", &d);
        let (out, said) = p.apply_scripted(&lines("g0 x1\ng1 y2"), &env(true));
        assert_eq!(out, ["N10 G0 X1", "N20 G1 Y2"]);
        assert!(said.is_empty(), "{said:?}");
        // a script that does not end leaves the program as it was
        std::fs::write(d.0.join("x.lua"), "while true do end").unwrap();
        let quick = ScriptEnv {
            limits: crate::postscript::ScriptLimits {
                fuel: 10_000,
                ..crate::postscript::ScriptLimits::default()
            },
            ..env(true)
        };
        let (out, said) = p.apply_scripted(&lines("g0 x1"), &quick);
        assert_eq!(out, ["g0 x1"]);
        assert!(
            said[0].contains("more steps than post_script_fuel"),
            "{said:?}"
        );
    }

    #[test]
    fn words_are_cut_at_the_letters_and_odd_text_does_not_panic() {
        assert_eq!(words_of("G1X5Y-2.5"), vec!["G1", "X5", "Y-2.5"]);
        assert_eq!(words_of("  12 G1"), vec!["12", "G1"]);
        assert_eq!(rounded("X1.5e", 2), "X1.5e");
        assert_eq!(rounded("Xabc", 2), "Xabc");
        assert_eq!(rounded("F100.123", 1), "F100.123");
        let (p, _) = Post::parse("decimals = 3\nline_numbers = on\ncase = upper\n");
        for odd in ["", "(", ";", "ü ö", "G1 X\u{0}", "X--5", "((", "N", "1e400"] {
            let _ = p.apply(&[odd.to_string()]);
        }
        // the number of a line cannot overflow
        let (big, _) =
            Post::parse("line_numbers = on\nline_number_start = 99999\nline_number_step = 1000\n");
        let out = big.apply(&lines(&"G1 X1\n".repeat(3)));
        assert_eq!(out.len(), 3);
    }

    #[test]
    fn a_post_processor_is_found_beside_the_settings_by_its_name_and_a_big_file_is_refused() {
        let settings = Path::new("some").join("dir").join("phoenix-cnc.txt");
        assert_eq!(
            post_path(&settings, "grbl-simple"),
            Some(
                Path::new("some")
                    .join("dir")
                    .join("phoenix-cnc-post-grbl-simple.txt")
            )
        );
        assert_eq!(post_path(&settings, "../../etc"), None);
        assert_eq!(post_path(&settings, ""), None);
        assert_eq!(post_path(&settings, "a/b"), None);
        assert_eq!(post_path(&settings, "a b"), None);
        let dir = std::env::temp_dir().join(format!("cnc_post_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("p.txt");
        std::fs::write(&f, "header = G21\n").unwrap();
        assert_eq!(read(&f).unwrap().0.header, vec!["G21".to_string()]);
        assert!(read(&dir.join("none.txt")).is_none());
        std::fs::write(&f, "#".repeat(MAX_FILE_BYTES as usize + 1)).unwrap();
        assert!(read(&f).is_none());
        let _ = std::fs::remove_dir_all(&dir);
        // the example of the repository is read without a problem
        let example = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("examples")
                .join("post.txt"),
        )
        .unwrap();
        let (p, problems) = Post::parse(&example);
        assert!(problems.is_empty(), "{problems:?}");
        assert!(!p.is_empty());
    }

    #[test]
    fn a_message_an_expression_and_a_parameter_come_out_as_they_were_written() {
        let (p, problems) = Post::parse("case = upper\ndecimals = 2\nreplace = G1 -> G01\n");
        assert!(problems.is_empty());
        let program = lines(
            "M117 Cutting part (two) now\nG1 X[SIN[30]] Y#<depth>\no<face> sub\n#<r>=[ABS[-2]]",
        );
        assert_eq!(
            p.apply(&program),
            [
                "M117 Cutting part (two) now",
                "G01 X[SIN[30]] Y#<DEPTH>",
                "o<face> sub",
                "#<R>=[ABS[-2]]"
            ]
        );
        let (drop, _) = Post::parse("drop = M117\n");
        assert_eq!(drop.apply(&lines("M117 bye\nG1 X1")), ["G1 X1"]);
    }

    #[test]
    fn a_rule_names_a_word_however_its_number_is_written() {
        let (p, _) = Post::parse("drop = M6\nreplace = G0 -> G00\n");
        assert_eq!(
            p.apply(&lines("T1 M06\nG0 X1\ng00 X2\nM60")),
            ["T1", "G00 X1", "G00 X2", "M60"]
        );
    }

    #[test]
    fn the_block_delete_mark_stays_first_when_the_lines_are_numbered() {
        let (p, _) = Post::parse("line_numbers = on\n");
        assert_eq!(
            p.apply(&lines("/N5 G1 X1\nG1 X2")),
            ["/N10 G1 X1", "N20 G1 X2"]
        );
    }

    #[test]
    fn a_checksum_is_kept_only_on_a_line_that_comes_out_as_it_went_in() {
        let (p, _) = Post::parse("replace = G1 -> G01\n");
        assert_eq!(
            p.apply(&lines("N3 G1 X5*57\nN4 G0 X1*12")),
            ["N3 G01 X5", "N4 G0 X1*12"]
        );
    }

    #[test]
    fn the_header_and_the_footer_stay_inside_the_marks_and_before_the_end() {
        let (p, _) = Post::parse("header = (made by the post)\nfooter = M5\n");
        assert_eq!(
            p.apply(&lines("%\nG0 X0\nM30\n%")),
            ["%", "(made by the post)", "G0 X0", "M5", "M30", "%"]
        );
        assert_eq!(
            p.apply(&lines("G0 X0\nM2")),
            ["(made by the post)", "G0 X0", "M5", "M2"]
        );
    }
}
