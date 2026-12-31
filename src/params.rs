// =============================================================================
// EH3D-PHOENIX-CNC - src/params.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Parameters, expressions, subroutines and loops of a G-code program worked out into plain lines. A program that says `#1 = 5` and `G1 X[#1 * 2]`,
//! or that calls `o100 call [10] [20]`, or that repeats a block with `o10 while [#1 LT 5]`, is read by the rest of this program only after it has
//! been flattened: every parameter and expression is replaced by its number, every call and loop by the lines it stands for, and the lines that only set
//! a parameter or mark a block are dropped. Each line that is left remembers the line of the original program it comes from.
//!
//! The words are those of the public RS274/NGC standard that several controllers share: numbered parameters `#1` and named ones `#<name>` (the numbers 1 to
//! 30 and the names that do not start with an underscore are local to a subroutine; the others are global), expressions in brackets with `+ - * / ** MOD`,
//! the comparisons `EQ NE GT GE LT LE`, `AND OR XOR`, the functions `ABS ACOS ASIN ATAN COS EXP FIX FUP LN ROUND SIN SQRT TAN` (angles in degrees), and
//! the blocks `o<label> sub / endsub / return / call`, `if / elseif / else / endif`, `while / endwhile`, `do ... while`, `repeat / endrepeat`,
//! `break` and `continue`. The numbered programs that controllers of the Fanuc kind call are followed as the public documentation of LinuxCNC gives
//! them: `M98 P100 L2` runs twice the block that a line `O100` starts and `M99` ends, which is written after the call; the parameters are those of
//! the caller. Nothing is invented: a parameter read before it has a value, an expression with no number, a block that does not close, a
//! subroutine that does not exist, a program that would not end, the macro calls of `G65` and the `IF`, `WHILE` and `GOTO` of the macro
//! languages stop the flattening with the line and the reason. Nothing here moves a machine.

use crate::gcode::{code_of, words};
use crate::progcheck::{Finding, Level};
use crate::words::Msg;
use std::collections::HashMap;

/// The most lines the flat program may have.
pub const MAX_LINES: usize = 200_000;

/// The most statements the program may run while it is flattened (a loop that never ends reaches it).
pub const MAX_STEPS: usize = 1_000_000;

/// How many subroutines may be inside each other.
pub const MAX_DEPTH: usize = 16;

/// The highest number of a numbered parameter.
const MAX_PARAM: f64 = 99_999.0;

/// The functions of an expression.
const FUNCTIONS: [&str; 13] = [
    "abs", "acos", "asin", "atan", "cos", "exp", "fix", "fup", "ln", "round", "sin", "sqrt", "tan",
];

/// A program worked out.
#[derive(Debug, Clone, PartialEq)]
pub struct Flat {
    /// The lines of the flat program.
    pub lines: Vec<String>,
    /// The line of the original program (from 0) that each flat line comes from.
    pub origin: Vec<usize>,
}

/// What went wrong: the message and what fills its holes after the line number.
type Fail = (Msg, Vec<String>);

fn fail(msg: Msg, arg: &str) -> Fail {
    (msg, vec![arg.to_string()])
}

fn limit() -> Fail {
    (
        Msg::ParamLimit,
        vec![MAX_LINES.to_string(), MAX_STEPS.to_string()],
    )
}

/// A number as short as it can be written back (up to five decimals, no negative zero).
fn fmt(v: f64) -> String {
    let s = format!("{v:.5}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".to_string()
    } else {
        s.to_string()
    }
}

fn finite(v: f64, what: &str) -> Result<f64, Fail> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(fail(Msg::ParamMath, what))
    }
}

/// The start of a line, for a message.
fn snippet(line: &str) -> String {
    code_of(line).trim().chars().take(40).collect()
}

/// A frame of the calls: the values local to a subroutine, the repeats that are open in it and where it goes back to.
#[derive(Default)]
struct Frame {
    vars: HashMap<String, f64>,
    loops: Vec<(usize, i64)>,
    ret: usize,
    /// For a call by `M98`: the line of its `O` number and the runs still to do. Such a frame has no parameters of its own.
    numbered: Option<(usize, u64)>,
}

struct Vars {
    globals: HashMap<String, f64>,
    frames: Vec<Frame>,
}

/// Whether a parameter belongs to the subroutine that is running: the numbers 1 to 30 and the names that do not start with an underscore.
fn is_local(key: &str) -> bool {
    match key.parse::<u32>() {
        Ok(n) => (1..=30).contains(&n),
        Err(_) => !key.starts_with('_'),
    }
}

impl Vars {
    fn new() -> Vars {
        Vars {
            globals: HashMap::new(),
            frames: vec![Frame::default()],
        }
    }

    fn get(&self, key: &str) -> Option<f64> {
        if is_local(key) {
            let own = self.frames.iter().rev().find(|f| f.numbered.is_none());
            own.and_then(|f| f.vars.get(key)).copied()
        } else {
            self.globals.get(key).copied()
        }
    }

    fn set(&mut self, key: &str, v: f64) {
        if is_local(key) {
            if let Some(f) = self.frames.iter_mut().rev().find(|f| f.numbered.is_none()) {
                f.vars.insert(key.to_string(), v);
            }
        } else {
            self.globals.insert(key.to_string(), v);
        }
    }
}

/// Reads numbers, parameters and expressions from a line.
struct Parser<'a> {
    s: &'a [char],
    i: usize,
    vars: &'a Vars,
}

impl<'a> Parser<'a> {
    fn new(s: &'a [char], i: usize, vars: &'a Vars) -> Parser<'a> {
        Parser {
            s,
            i: i.min(s.len()),
            vars,
        }
    }

    fn bad(&self) -> Fail {
        let rest: String = self.s[self.i.min(self.s.len())..].iter().take(30).collect();
        fail(Msg::ParamSyntax, rest.trim())
    }

    fn skip_ws(&mut self) {
        while self.s.get(self.i).is_some_and(|c| c.is_whitespace()) {
            self.i += 1;
        }
    }

    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn expect(&mut self, c: char) -> Result<(), Fail> {
        self.skip_ws();
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            Err(self.bad())
        }
    }

    /// The run of letters that starts here, in lower case.
    fn letters(&self) -> String {
        self.s[self.i.min(self.s.len())..]
            .iter()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect::<String>()
            .to_ascii_lowercase()
    }

    fn unset(key: &str) -> Fail {
        fail(Msg::ParamUnset, &format!("#{key}"))
    }

    /// The whole number that a value stands for as the number of a parameter.
    fn index_of(v: f64) -> Result<String, Fail> {
        let r = v.round();
        if (v - r).abs() < 1e-9 && (1.0..=MAX_PARAM).contains(&r) {
            Ok((r as u32).to_string())
        } else {
            Err(fail(Msg::ParamSyntax, &fmt(v)))
        }
    }

    /// What follows a `#`: a number, a name in angle brackets, an expression in brackets or another parameter. It gives the key of the parameter.
    fn param_key(&mut self) -> Result<String, Fail> {
        match self.peek() {
            Some('<') => {
                self.i += 1;
                let start = self.i;
                while self.peek().is_some_and(|c| c != '>') {
                    self.i += 1;
                }
                if self.peek() != Some('>') {
                    return Err(self.bad());
                }
                let name: String = self.s[start..self.i]
                    .iter()
                    .filter(|c| !c.is_whitespace())
                    .collect();
                self.i += 1;
                if name.is_empty() {
                    return Err(self.bad());
                }
                Ok(name.to_ascii_lowercase())
            }
            Some(c) if c.is_ascii_digit() => {
                let start = self.i;
                while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                    self.i += 1;
                }
                let digits: String = self.s[start..self.i].iter().collect();
                match digits.parse::<u32>() {
                    Ok(n) if (1..=99_999).contains(&n) => Ok(n.to_string()),
                    _ => Err(fail(Msg::ParamSyntax, &format!("#{digits}"))),
                }
            }
            Some('[') => {
                self.i += 1;
                let v = self.expr()?;
                self.expect(']')?;
                Parser::index_of(v)
            }
            Some('#') => {
                self.i += 1;
                let k = self.param_key()?;
                let v = self.vars.get(&k).ok_or_else(|| Parser::unset(&k))?;
                Parser::index_of(v)
            }
            _ => Err(self.bad()),
        }
    }

    fn number(&mut self) -> Result<f64, Fail> {
        let start = self.i;
        let mut dots = 0;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() {
                self.i += 1;
            } else if c == '.' && dots == 0 {
                dots += 1;
                self.i += 1;
            } else {
                break;
            }
        }
        let t: String = self.s[start..self.i].iter().collect();
        t.parse::<f64>().map_err(|_| fail(Msg::ParamSyntax, &t))
    }

    fn function(&mut self) -> Result<f64, Fail> {
        let name = self.letters();
        if !FUNCTIONS.contains(&name.as_str()) {
            return Err(self.bad());
        }
        self.i += name.len();
        self.expect('[')?;
        let a = self.expr()?;
        self.expect(']')?;
        let v = match name.as_str() {
            "abs" => a.abs(),
            "acos" => a.acos().to_degrees(),
            "asin" => a.asin().to_degrees(),
            "atan" => {
                self.expect('/')?;
                self.expect('[')?;
                let b = self.expr()?;
                self.expect(']')?;
                a.atan2(b).to_degrees()
            }
            "cos" => a.to_radians().cos(),
            "exp" => a.exp(),
            "fix" => a.floor(),
            "fup" => a.ceil(),
            "ln" => a.ln(),
            "round" => a.round(),
            "sin" => a.to_radians().sin(),
            "sqrt" => a.sqrt(),
            _ => a.to_radians().tan(),
        };
        finite(v, &name)
    }

    /// A number, a parameter, an expression in brackets or a function, with no sign.
    fn atom(&mut self) -> Result<f64, Fail> {
        self.skip_ws();
        match self.peek() {
            Some('[') => {
                self.i += 1;
                let v = self.expr()?;
                self.expect(']')?;
                Ok(v)
            }
            Some('#') => {
                self.i += 1;
                let k = self.param_key()?;
                self.vars.get(&k).ok_or_else(|| Parser::unset(&k))
            }
            Some(c) if c.is_ascii_digit() || c == '.' => self.number(),
            Some(c) if c.is_ascii_alphabetic() => self.function(),
            _ => Err(self.bad()),
        }
    }

    /// An atom with the signs in front of it: what stands where a word takes its number.
    fn operand(&mut self) -> Result<f64, Fail> {
        self.skip_ws();
        match self.peek() {
            Some('+') => {
                self.i += 1;
                self.operand()
            }
            Some('-') => {
                self.i += 1;
                Ok(-self.operand()?)
            }
            _ => self.atom(),
        }
    }

    fn power(&mut self) -> Result<f64, Fail> {
        let base = self.atom()?;
        self.skip_ws();
        if self.peek() == Some('*') && self.s.get(self.i + 1) == Some(&'*') {
            self.i += 2;
            let e = self.unary()?;
            return finite(base.powf(e), "**");
        }
        Ok(base)
    }

    fn unary(&mut self) -> Result<f64, Fail> {
        self.skip_ws();
        match self.peek() {
            Some('+') => {
                self.i += 1;
                self.unary()
            }
            Some('-') => {
                self.i += 1;
                Ok(-self.unary()?)
            }
            _ => self.power(),
        }
    }

    fn mul(&mut self) -> Result<f64, Fail> {
        let mut v = self.unary()?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some('*') if self.s.get(self.i + 1) != Some(&'*') => {
                    self.i += 1;
                    let r = self.unary()?;
                    v = finite(v * r, "*")?;
                }
                Some('/') => {
                    self.i += 1;
                    let d = self.unary()?;
                    if d == 0.0 {
                        return Err(fail(Msg::ParamMath, "/"));
                    }
                    v = finite(v / d, "/")?;
                }
                _ => {
                    if self.letters() != "mod" {
                        return Ok(v);
                    }
                    self.i += 3;
                    let d = self.unary()?;
                    if d == 0.0 {
                        return Err(fail(Msg::ParamMath, "MOD"));
                    }
                    let mut r = v % d;
                    if r < 0.0 {
                        r += d.abs();
                    }
                    v = r;
                }
            }
        }
    }

    fn add(&mut self) -> Result<f64, Fail> {
        let mut v = self.mul()?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some('+') => {
                    self.i += 1;
                    let r = self.mul()?;
                    v = finite(v + r, "+")?;
                }
                Some('-') => {
                    self.i += 1;
                    let r = self.mul()?;
                    v = finite(v - r, "-")?;
                }
                _ => return Ok(v),
            }
        }
    }

    fn compare(&mut self) -> Result<f64, Fail> {
        let v = self.add()?;
        self.skip_ws();
        let w = self.letters();
        if !matches!(w.as_str(), "eq" | "ne" | "gt" | "ge" | "lt" | "le") {
            return Ok(v);
        }
        self.i += 2;
        let r = self.add()?;
        let yes = match w.as_str() {
            "eq" => (v - r).abs() < 1e-9,
            "ne" => (v - r).abs() >= 1e-9,
            "gt" => v > r,
            "ge" => v >= r,
            "lt" => v < r,
            _ => v <= r,
        };
        Ok(if yes { 1.0 } else { 0.0 })
    }

    fn expr(&mut self) -> Result<f64, Fail> {
        let mut v = self.compare()?;
        loop {
            self.skip_ws();
            let w = self.letters();
            if !matches!(w.as_str(), "and" | "or" | "xor") {
                return Ok(v);
            }
            self.i += w.len();
            let r = self.compare()?;
            let (a, b) = (v != 0.0, r != 0.0);
            let yes = match w.as_str() {
                "and" => a && b,
                "or" => a || b,
                _ => a != b,
            };
            v = if yes { 1.0 } else { 0.0 };
        }
    }
}

/// What kind of line this is.
#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Plain,
    Sub,
    EndSub,
    Return,
    Call,
    If,
    ElseIf,
    Else,
    EndIf,
    While,
    DoWhile,
    EndWhile,
    Do,
    Repeat,
    EndRepeat,
    Break,
    Continue,
}

/// The word that names a kind in a message.
fn word_of(k: &Kind) -> &'static str {
    match k {
        Kind::Plain => "",
        Kind::Sub => "sub",
        Kind::EndSub => "endsub",
        Kind::Return => "return",
        Kind::Call => "call",
        Kind::If => "if",
        Kind::ElseIf => "elseif",
        Kind::Else => "else",
        Kind::EndIf => "endif",
        Kind::While | Kind::DoWhile => "while",
        Kind::EndWhile => "endwhile",
        Kind::Do => "do",
        Kind::Repeat => "repeat",
        Kind::EndRepeat => "endrepeat",
        Kind::Break => "break",
        Kind::Continue => "continue",
    }
}

struct Stmt {
    kind: Kind,
    /// The label of a block word (`100`, or `<name>` in lower case).
    label: String,
    /// What follows the word: the condition, the count or the arguments of a call.
    rest: String,
}

fn parse_stmt(line: &str) -> Result<Stmt, Fail> {
    let plain = Stmt {
        kind: Kind::Plain,
        label: String::new(),
        rest: String::new(),
    };
    let code = code_of(line);
    let t = code.trim();
    let mut ch = t.chars();
    let (Some(first), Some(second)) = (ch.next(), ch.next()) else {
        return Ok(plain);
    };
    if !(first == 'o' || first == 'O') || !(second.is_ascii_digit() || second == '<') {
        return Ok(plain);
    }
    let body = &t[1..];
    let (label, after) = if second == '<' {
        match body.find('>') {
            Some(e) => (
                body[..=e].to_ascii_lowercase().replace(' ', ""),
                &body[e + 1..],
            ),
            None => return Err(fail(Msg::ParamSyntax, &snippet(line))),
        }
    } else {
        let e = body
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(body.len());
        (body[..e].to_string(), &body[e..])
    };
    let after = after.trim();
    if after.is_empty() {
        // the number of a program (`O1000`), not a block
        return Ok(plain);
    }
    let end = after
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(after.len());
    let kind = match after[..end].to_ascii_lowercase().as_str() {
        "sub" => Kind::Sub,
        "endsub" => Kind::EndSub,
        "return" => Kind::Return,
        "call" => Kind::Call,
        "if" => Kind::If,
        "elseif" => Kind::ElseIf,
        "else" => Kind::Else,
        "endif" => Kind::EndIf,
        "while" => Kind::While,
        "endwhile" => Kind::EndWhile,
        "do" => Kind::Do,
        "repeat" => Kind::Repeat,
        "endrepeat" => Kind::EndRepeat,
        "break" => Kind::Break,
        "continue" => Kind::Continue,
        _ => return Err(fail(Msg::ParamSyntax, &snippet(line))),
    };
    Ok(Stmt {
        kind,
        label,
        rest: after[end..].trim().to_string(),
    })
}

/// A block that is open while the program is scanned.
struct Open {
    kind: Kind,
    label: String,
    start: usize,
    /// For an `if`: the line of the `if` and of each `elseif` and `else` after it.
    members: Vec<usize>,
}

/// Where each block word goes: the matching end of a block (and back), the next branch of an `if`, the end of an `if`, the loop a `break` leaves.
struct Plan {
    jump: Vec<usize>,
    end: Vec<usize>,
    loop_of: Vec<usize>,
    subs: HashMap<String, usize>,
    /// The numbered programs: the line of the `O` of each number, and the line of each `O` with the line its program ends at.
    numbers: HashMap<u64, usize>,
    headers: HashMap<usize, usize>,
}

const NONE: usize = usize::MAX;

/// The open block of that kind and label that is on top of the stack, taken off it.
fn close(stack: &mut Vec<Open>, kind: &Kind, label: &str) -> Option<Open> {
    if stack
        .last()
        .is_some_and(|o| &o.kind == kind && o.label == label)
    {
        stack.pop()
    } else {
        None
    }
}

fn scan(stmts: &mut [Stmt]) -> Result<Plan, (usize, Fail)> {
    let n = stmts.len();
    let mut plan = Plan {
        jump: vec![NONE; n],
        end: vec![NONE; n],
        loop_of: vec![NONE; n],
        subs: HashMap::new(),
        numbers: HashMap::new(),
        headers: HashMap::new(),
    };
    let mut stack: Vec<Open> = Vec::new();
    // the lines of the `else` words: nothing but the end may follow one
    let mut elses: Vec<usize> = Vec::new();
    for (i, st) in stmts.iter_mut().enumerate() {
        let wrong = |k: &Kind| (i, fail(Msg::ParamBlock, word_of(k)));
        match st.kind.clone() {
            Kind::Sub => {
                if !stack.is_empty() {
                    return Err(wrong(&Kind::Sub));
                }
                stack.push(Open {
                    kind: Kind::Sub,
                    label: st.label.clone(),
                    start: i,
                    members: vec![i],
                });
            }
            Kind::EndSub => {
                let o =
                    close(&mut stack, &Kind::Sub, &st.label).ok_or_else(|| wrong(&Kind::EndSub))?;
                plan.jump[o.start] = i;
                plan.jump[i] = o.start;
                // a second subprogram of the same name would take the calls of the first without a word
                if plan.subs.insert(st.label.clone(), o.start).is_some() {
                    return Err(wrong(&Kind::Sub));
                }
            }
            Kind::If | Kind::Do | Kind::Repeat => stack.push(Open {
                kind: st.kind.clone(),
                label: st.label.clone(),
                start: i,
                members: vec![i],
            }),
            Kind::ElseIf | Kind::Else => {
                let ok = stack
                    .last()
                    .is_some_and(|o| o.kind == Kind::If && o.label == st.label);
                let Some(o) = stack.last_mut().filter(|_| ok) else {
                    return Err(wrong(&st.kind));
                };
                if let Some(&last) = o.members.last() {
                    if elses.contains(&last) {
                        return Err(wrong(&st.kind));
                    }
                    plan.jump[last] = i;
                }
                o.members.push(i);
                if st.kind == Kind::Else {
                    elses.push(i);
                }
            }
            Kind::EndIf => {
                let o =
                    close(&mut stack, &Kind::If, &st.label).ok_or_else(|| wrong(&Kind::EndIf))?;
                if let Some(&last) = o.members.last() {
                    plan.jump[last] = i;
                }
                for &m in &o.members {
                    plan.end[m] = i;
                }
            }
            Kind::While => {
                if let Some(o) = close(&mut stack, &Kind::Do, &st.label) {
                    // the end of a `do` loop
                    st.kind = Kind::DoWhile;
                    plan.jump[o.start] = i;
                    plan.jump[i] = o.start;
                } else {
                    stack.push(Open {
                        kind: Kind::While,
                        label: st.label.clone(),
                        start: i,
                        members: vec![i],
                    });
                }
            }
            Kind::EndWhile => {
                let o = close(&mut stack, &Kind::While, &st.label)
                    .ok_or_else(|| wrong(&Kind::EndWhile))?;
                plan.jump[o.start] = i;
                plan.jump[i] = o.start;
            }
            Kind::EndRepeat => {
                let o = close(&mut stack, &Kind::Repeat, &st.label)
                    .ok_or_else(|| wrong(&Kind::EndRepeat))?;
                plan.jump[o.start] = i;
                plan.jump[i] = o.start;
            }
            Kind::Break | Kind::Continue => {
                let inside = stack
                    .iter()
                    .rev()
                    .find(|o| matches!(o.kind, Kind::While | Kind::Do | Kind::Repeat))
                    .map(|o| o.start);
                match inside {
                    Some(start) => plan.loop_of[i] = start,
                    None => return Err(wrong(&st.kind)),
                }
            }
            Kind::Plain | Kind::Return | Kind::Call | Kind::DoWhile => {}
        }
    }
    if let Some(o) = stack.last() {
        return Err((o.start, fail(Msg::ParamBlock, word_of(&o.kind))));
    }
    Ok(plan)
}

/// The number of a line that is only `O` and digits.
fn program_number(line: &str) -> Option<u64> {
    let code = code_of(line);
    let digits = code.trim().strip_prefix(['o', 'O'])?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// Whether the line has the `M` code `code`.
fn has_m(line: &str, code: i32) -> bool {
    !line.trim_start().starts_with(['$', '%'])
        && words(line)
            .iter()
            .any(|&(c, v)| c == 'M' && v == f64::from(code))
}

/// The numbered programs: an `O` line written after the first `M98` whose block, up to the next `O` line, has an `M99`. The `O` of the main
/// program comes before every call, so it is never one of them.
fn numbered(lines: &[String], plan: &mut Plan) {
    let Some(first_call) = lines.iter().position(|l| has_m(l, 98)) else {
        return;
    };
    let mut open: Option<(u64, usize)> = None;
    for (i, line) in lines.iter().enumerate().skip(first_call + 1) {
        if let Some(n) = program_number(line) {
            open = Some((n, i));
        } else if let Some((n, start)) = open {
            if has_m(line, 99) {
                plan.numbers.entry(n).or_insert(start);
                plan.headers.insert(start, i);
                open = None;
            }
        }
    }
}

/// `M98` calls a numbered program and `M99` returns from it: the next statement.
fn call_numbered(plan: &Plan, line: &str, vars: &mut Vars, pc: usize) -> Result<usize, Fail> {
    let back = has_m(line, 99);
    let code = if back { "M99" } else { "M98" };
    let ws = words(&render(line, vars)?);
    let (mut number, mut times) = (None, 1.0f64);
    for (c, v) in ws {
        match c {
            'N' => {}
            'M' if v == 98.0 || v == 99.0 => {}
            'P' if !back => number = Some(v),
            'L' if !back => times = v,
            // another word on the line would be lost with it
            _ => return Err(fail(Msg::ParamSyntax, &snippet(line))),
        }
    }
    if back {
        let Some(f) = vars.frames.last_mut() else {
            return Err(fail(Msg::ParamForeign, code));
        };
        // `M99` in the main program makes it run for ever
        let Some((start, left)) = f.numbered else {
            return Err(fail(Msg::ParamForeign, code));
        };
        if left > 1 {
            f.numbered = Some((start, left - 1));
            f.loops.clear();
            return Ok(start + 1);
        }
        let ret = f.ret;
        vars.frames.pop();
        return Ok(ret);
    }
    let whole = |v: f64| v >= 0.0 && v.fract() == 0.0 && v <= 1e9;
    let Some(number) = number.filter(|&v| whole(v)) else {
        return Err(fail(Msg::ParamSyntax, &snippet(line)));
    };
    if !whole(times) {
        return Err(fail(Msg::ParamSyntax, &snippet(line)));
    }
    if times == 0.0 {
        return Ok(pc + 1);
    }
    // the program must be written after the call
    let Some(&start) = plan.numbers.get(&(number as u64)).filter(|&&s| s > pc) else {
        return Err(fail(Msg::ParamNoSub, &format!("O{number}")));
    };
    if vars.frames.len() > MAX_DEPTH {
        return Err(fail(Msg::ParamDepth, &MAX_DEPTH.to_string()));
    }
    vars.frames.push(Frame {
        ret: pc + 1,
        numbered: Some((start, times as u64)),
        ..Frame::default()
    });
    Ok(start + 1)
}

/// The word of a macro language (`IF`, `WHILE`, `GOTO`...) that starts the code of a line, if it does.
fn macro_word(code: &str) -> Option<&'static str> {
    let mut t = code.trim_start();
    if let Some(rest) = t.strip_prefix(['n', 'N']) {
        t = rest
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .trim_start();
    }
    let word: String = t
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .to_ascii_uppercase();
    ["IF", "WHILE", "GOTO", "END", "DO"]
        .into_iter()
        .find(|&k| k == word)
}

/// The value of a condition or a count written as `[expression]`.
fn cond(rest: &str, vars: &Vars) -> Result<f64, Fail> {
    let chars: Vec<char> = rest.chars().collect();
    let mut p = Parser::new(&chars, 0, vars);
    let v = p.operand()?;
    p.skip_ws();
    if p.peek().is_some() {
        return Err(p.bad());
    }
    Ok(v)
}

/// The values of the `[...]` groups after a `call`.
fn call_args(rest: &str, vars: &Vars) -> Result<Vec<f64>, Fail> {
    let chars: Vec<char> = rest.chars().collect();
    let mut p = Parser::new(&chars, 0, vars);
    let mut out = Vec::new();
    loop {
        p.skip_ws();
        match p.peek() {
            None => return Ok(out),
            Some('[') => out.push(p.operand()?),
            Some(_) => return Err(p.bad()),
        }
    }
}

/// Whether a function of an expression starts here (its name and then a bracket).
fn function_at(chars: &[char], i: usize) -> bool {
    let run: String = chars[i..]
        .iter()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .to_ascii_lowercase();
    if !FUNCTIONS.contains(&run.as_str()) {
        return false;
    }
    let mut j = i + run.len();
    while chars.get(j).is_some_and(|c| c.is_whitespace()) {
        j += 1;
    }
    chars.get(j) == Some(&'[')
}

/// A line of code with its parameters and expressions replaced by their numbers; the comments stay as they are.
fn render(line: &str, vars: &Vars) -> Result<String, Fail> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let after_letter = out
            .trim_end()
            .chars()
            .last()
            .is_some_and(|l| l.is_ascii_alphabetic());
        let signed_value = (c == '+' || c == '-')
            && after_letter
            && matches!(chars.get(i + 1), Some('#') | Some('['));
        if c == '(' {
            while i < chars.len() {
                out.push(chars[i]);
                i += 1;
                if chars[i - 1] == ')' {
                    break;
                }
            }
        } else if c == ';' {
            out.extend(chars[i..].iter());
            i = chars.len();
        } else if c == '#'
            || c == '['
            || signed_value
            || (c.is_ascii_alphabetic() && function_at(&chars, i))
        {
            let mut p = Parser::new(&chars, i, vars);
            let v = p.operand()?;
            i = p.i;
            out.push_str(&fmt(v));
        } else {
            out.push(c);
            i += 1;
        }
    }
    Ok(out)
}

/// A line that sets parameters (`#1 = 5 #<name> = [#1 + 2]`).
fn assignments(code: &str, vars: &mut Vars) -> Result<(), Fail> {
    let chars: Vec<char> = code.chars().collect();
    let mut i = 0;
    loop {
        let (key, value, next) = {
            let mut p = Parser::new(&chars, i, vars);
            p.skip_ws();
            if p.peek().is_none() {
                return Ok(());
            }
            if p.peek() != Some('#') {
                return Err(p.bad());
            }
            p.i += 1;
            let key = p.param_key()?;
            p.expect('=')?;
            let v = p.unary()?;
            (key, v, p.i)
        };
        vars.set(&key, value);
        i = next;
    }
}

/// A line that is not a block word: the line to write, or nothing when it only sets parameters.
fn plain(line: &str, vars: &mut Vars) -> Result<Option<String>, Fail> {
    let t = line.trim_start();
    if t.is_empty() || t.starts_with('$') || t.starts_with('%') {
        return Ok(Some(line.to_string()));
    }
    for (c, v) in words(line) {
        if c == 'G' && v.round() as i32 == 65 {
            return Err(fail(Msg::ParamForeign, "G65"));
        }
    }
    let code = code_of(line);
    if let Some(word) = macro_word(&code) {
        return Err(fail(Msg::ParamForeign, word));
    }
    if code.trim_start().starts_with('#') {
        assignments(code.trim_start(), vars)?;
        return Ok(None);
    }
    render(line, vars).map(Some)
}

/// Runs the statement at `pc` and gives the next one.
fn exec(
    stmts: &[Stmt],
    plan: &Plan,
    lines: &[String],
    vars: &mut Vars,
    out: &mut Flat,
    pc: usize,
) -> Result<usize, Fail> {
    let st = &stmts[pc];
    match st.kind {
        Kind::Plain => {
            if let Some(&end) = plan.headers.get(&pc) {
                // a numbered program is run only when it is called; running on into one is a return that never came
                if vars.frames.last().is_some_and(|f| f.numbered.is_some()) {
                    return Err(fail(Msg::ParamBlock, "M99"));
                }
                return Ok(end + 1);
            }
            if has_m(&lines[pc], 98) || has_m(&lines[pc], 99) {
                return call_numbered(plan, &lines[pc], vars, pc);
            }
            if let Some(text) = plain(&lines[pc], vars)? {
                if out.lines.len() >= MAX_LINES {
                    return Err(limit());
                }
                out.lines.push(text);
                out.origin.push(pc);
            }
            Ok(pc + 1)
        }
        Kind::Sub => Ok(plan.jump[pc] + 1),
        Kind::EndSub | Kind::Return => {
            if vars.frames.len() > 1 && vars.frames.last().is_some_and(|f| f.numbered.is_none()) {
                if let Some(f) = vars.frames.pop() {
                    return Ok(f.ret);
                }
            }
            Err(fail(Msg::ParamBlock, word_of(&st.kind)))
        }
        Kind::Call => {
            let args = call_args(&st.rest, vars)?;
            let Some(&start) = plan.subs.get(&st.label) else {
                return Err(fail(Msg::ParamNoSub, &format!("o{}", st.label)));
            };
            if vars.frames.len() > MAX_DEPTH {
                return Err(fail(Msg::ParamDepth, &MAX_DEPTH.to_string()));
            }
            let mut f = Frame {
                ret: pc + 1,
                ..Frame::default()
            };
            for (k, v) in args.iter().enumerate().take(30) {
                f.vars.insert((k + 1).to_string(), *v);
            }
            vars.frames.push(f);
            Ok(start + 1)
        }
        Kind::If => {
            let mut at = pc;
            loop {
                let s = &stmts[at];
                let take = match s.kind {
                    Kind::Else => true,
                    _ => cond(&s.rest, vars)? != 0.0,
                };
                if take {
                    return Ok(at + 1);
                }
                let next = plan.jump[at];
                if stmts[next].kind == Kind::EndIf {
                    return Ok(next + 1);
                }
                at = next;
            }
        }
        // the end of a branch that was taken: on to the end of the `if`
        Kind::ElseIf | Kind::Else => Ok(plan.end[pc] + 1),
        Kind::EndIf | Kind::Do => Ok(pc + 1),
        Kind::While => {
            if cond(&st.rest, vars)? != 0.0 {
                Ok(pc + 1)
            } else {
                Ok(plan.jump[pc] + 1)
            }
        }
        Kind::EndWhile => Ok(plan.jump[pc]),
        Kind::DoWhile => {
            if cond(&st.rest, vars)? != 0.0 {
                Ok(plan.jump[pc] + 1)
            } else {
                Ok(pc + 1)
            }
        }
        Kind::Repeat => {
            let count = cond(&st.rest, vars)?.round();
            if count >= 1.0 {
                if let Some(f) = vars.frames.last_mut() {
                    f.loops.push((pc, count.min(1e9) as i64));
                }
                Ok(pc + 1)
            } else {
                Ok(plan.jump[pc] + 1)
            }
        }
        Kind::EndRepeat => {
            let start = plan.jump[pc];
            if let Some(f) = vars.frames.last_mut() {
                if let Some(top) = f.loops.last_mut() {
                    if top.0 == start {
                        top.1 -= 1;
                        if top.1 > 0 {
                            return Ok(start + 1);
                        }
                        f.loops.pop();
                    }
                }
            }
            Ok(pc + 1)
        }
        Kind::Break => {
            let start = plan.loop_of[pc];
            if stmts[start].kind == Kind::Repeat {
                if let Some(f) = vars.frames.last_mut() {
                    if f.loops.last().is_some_and(|l| l.0 == start) {
                        f.loops.pop();
                    }
                }
            }
            Ok(plan.jump[start] + 1)
        }
        Kind::Continue => {
            let start = plan.loop_of[pc];
            if stmts[start].kind == Kind::While {
                Ok(start)
            } else {
                Ok(plan.jump[start])
            }
        }
    }
}

/// Works the program out into plain lines, or says why it cannot (the finding names the line and the reason, in the usual way).
pub fn flatten(lines: &[String]) -> Result<Flat, Finding> {
    let at = |line: usize, f: Fail| Finding {
        line: Some(line),
        level: Level::Danger,
        msg: f.0,
        args: f.1,
    };
    let mut stmts = Vec::with_capacity(lines.len());
    for (n, l) in lines.iter().enumerate() {
        stmts.push(parse_stmt(l).map_err(|f| at(n, f))?);
    }
    let mut plan = scan(&mut stmts).map_err(|(n, f)| at(n, f))?;
    numbered(lines, &mut plan);
    let mut vars = Vars::new();
    let mut out = Flat {
        lines: Vec::new(),
        origin: Vec::new(),
    };
    let (mut pc, mut steps) = (0usize, 0usize);
    while pc < stmts.len() {
        steps += 1;
        if steps > MAX_STEPS {
            return Err(at(pc, limit()));
        }
        pc = exec(&stmts, &plan, lines, &mut vars, &mut out, pc).map_err(|f| at(pc, f))?;
    }
    Ok(out)
}

/// Whether the program has anything to work out: a parameter, an expression or a block word.
pub fn needs_flattening(lines: &[String]) -> bool {
    lines.iter().any(|l| {
        let c = code_of(l);
        let t = c.trim();
        let block = t.starts_with(['o', 'O'])
            && t.chars()
                .nth(1)
                .is_some_and(|x| x.is_ascii_digit() || x == '<');
        t.contains('#') || t.contains('[') || block
    })
}

/// The program as the tools that measure it read it: the flat program when it has parameters, expressions, subroutines or loops that can be worked out,
/// and the program as it is otherwise. A program that has them and cannot be worked out is read as it is, and `failed` says the line and the reason, so
/// that a tool can warn that what it measured is only part of the program.
#[derive(Debug, Clone, PartialEq)]
pub struct Effective<'a> {
    source: &'a [String],
    flat: Option<Flat>,
    /// Why the program could not be worked out (a warning with the line of the program), when it has something to work out and could not be.
    pub failed: Option<Finding>,
}

impl<'a> Effective<'a> {
    /// Works the program out when it needs it.
    pub fn of(lines: &'a [String]) -> Effective<'a> {
        if !needs_flattening(lines) {
            return Effective {
                source: lines,
                flat: None,
                failed: None,
            };
        }
        match flatten(lines) {
            Ok(f) => Effective {
                source: lines,
                flat: Some(f),
                failed: None,
            },
            Err(mut why) => {
                why.level = Level::Warning;
                Effective {
                    source: lines,
                    flat: None,
                    failed: Some(why),
                }
            }
        }
    }

    /// The lines to read: the flat program, or the program as it is.
    pub fn lines(&self) -> &[String] {
        self.flat
            .as_ref()
            .map_or(self.source, |f| f.lines.as_slice())
    }

    /// Whether the lines to read are the flat program.
    pub fn is_flat(&self) -> bool {
        self.flat.is_some()
    }

    /// The line of the program (from 0) that a line of `lines()` comes from; a line that is not known is returned as it is.
    pub fn origin(&self, line: usize) -> usize {
        self.flat
            .as_ref()
            .and_then(|f| f.origin.get(line).copied())
            .unwrap_or(line)
    }

    /// The findings of a tool that read `lines()`, with their lines turned into lines of the program.
    pub fn map_findings(&self, mut found: Vec<Finding>) -> Vec<Finding> {
        for f in &mut found {
            f.line = f.line.map(|l| self.origin(l));
        }
        found
    }

    /// What to say about the reading: that the program was worked out first (information), or why it could not be (a warning). Nothing when it had
    /// nothing to work out.
    pub fn remark(&self) -> Option<Finding> {
        if let Some(why) = &self.failed {
            return Some(why.clone());
        }
        self.flat.as_ref().map(|f| Finding {
            line: None,
            level: Level::Info,
            msg: Msg::FlatRead,
            args: vec![f.lines.len().to_string(), self.source.len().to_string()],
        })
    }

    /// The remark as a line of text in the language, with its line break, or nothing.
    pub fn remark_text(&self, lang: &str) -> String {
        self.remark()
            .map_or_else(String::new, |f| format!("{}\n", f.text(lang)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prog(text: &str) -> Vec<String> {
        text.lines().map(str::to_string).collect()
    }

    fn flat(text: &str) -> Flat {
        flatten(&prog(text)).unwrap_or_else(|f| panic!("{:?} {:?}", f.msg, f.args))
    }

    fn refused(text: &str) -> Finding {
        flatten(&prog(text)).expect_err("the program should be refused")
    }

    #[test]
    fn a_parameter_and_an_expression_are_replaced_by_their_numbers() {
        let f = flat("#1 = 5\nG1 X#1 Y[#1*2+1] F100");
        assert_eq!(f.lines, ["G1 X5 Y11 F100"]);
        assert_eq!(f.origin, [1]);
        let g = flat("#<depth> = 1.5\nG1 Z-#<depth>\nG1 Z[0-#<depth>]");
        assert_eq!(g.lines, ["G1 Z-1.5", "G1 Z-1.5"]);
    }

    #[test]
    fn a_sign_in_front_of_a_parameter_follows_the_sign_of_its_value() {
        assert_eq!(flat("#1 = 5\nG0 X-#1").lines, ["G0 X-5"]);
        assert_eq!(flat("#1 = -5\nG0 X-#1").lines, ["G0 X5"]);
        assert_eq!(flat("#1 = -5\nG0 X+#1").lines, ["G0 X-5"]);
    }

    #[test]
    fn the_operators_and_the_functions_give_the_numbers_of_the_standard() {
        let cases = [
            ("2+3*4", "14"),
            ("[2+3]*4", "20"),
            ("10 MOD 3", "1"),
            ("-7 MOD 3", "2"),
            ("7/2", "3.5"),
            ("2**3", "8"),
            ("2**3**2", "512"),
            ("-2**2", "-4"),
            ("1 LT 2 AND 3 GT 2", "1"),
            ("1 EQ 2 OR 3 EQ 4", "0"),
            ("1 XOR 1", "0"),
            ("5 NE 5", "0"),
            ("SQRT[16]", "4"),
            ("SIN[30]*10", "5"),
            ("COS[90]", "0"),
            ("ATAN[1]/[1]", "45"),
            ("ABS[-3]", "3"),
            ("FIX[2.7]", "2"),
            ("FUP[2.1]", "3"),
            ("ROUND[2.5]", "3"),
            ("EXP[0]", "1"),
            ("LN[1]", "0"),
            ("TAN[45]", "1"),
            ("ACOS[1]", "0"),
            ("ASIN[1]", "90"),
        ];
        for (expr, want) in cases {
            let f = flat(&format!("G1 X[{expr}]"));
            assert_eq!(f.lines, [format!("G1 X{want}")], "{expr}");
        }
    }

    #[test]
    fn a_subroutine_is_written_where_it_is_called_with_its_arguments() {
        let f = flat("o100 sub\nG1 X#1 Y#2\no100 endsub\no100 call [1] [2]\no100 call [3] [4+1]");
        assert_eq!(f.lines, ["G1 X1 Y2", "G1 X3 Y5"]);
        assert_eq!(f.origin, [1, 1]);
        // a name for the label, and a subroutine defined after the call
        let g = flat("o<hole> call [7]\no<hole> sub\nG0 X#1\no<hole> endsub");
        assert_eq!(g.lines, ["G0 X7"]);
    }

    #[test]
    fn the_numbers_one_to_thirty_are_local_and_the_names_with_an_underscore_are_global() {
        let f = flat(
            "o1 sub\n#<_total> = [#<_total> + #1]\no1 endsub\n#<_total> = 0\no1 call [2]\no1 call [3]\nG1 X#<_total>",
        );
        assert_eq!(f.lines, ["G1 X5"]);
        // a local value does not outlive the call
        let e = refused("o2 sub\n#5 = 7\no2 endsub\no2 call\nG1 X#5");
        assert_eq!((e.msg, e.line), (Msg::ParamUnset, Some(4)));
        assert_eq!(e.args, ["#5"]);
        // a number above thirty is global
        assert_eq!(
            flat("o3 sub\n#40 = 9\no3 endsub\no3 call\nG1 X#40").lines,
            ["G1 X9"]
        );
    }

    #[test]
    fn an_if_takes_the_first_branch_that_is_true() {
        let p = |n: &str| {
            format!("#1 = {n}\no10 if [#1 EQ 1]\nG1 X1\no10 elseif [#1 EQ 2]\nG1 X2\no10 else\nG1 X3\no10 endif\nM30")
        };
        assert_eq!(flat(&p("1")).lines, ["G1 X1", "M30"]);
        assert_eq!(flat(&p("2")).lines, ["G1 X2", "M30"]);
        assert_eq!(flat(&p("5")).lines, ["G1 X3", "M30"]);
        // no else, nothing true
        assert_eq!(flat("o1 if [0]\nG1 X1\no1 endif\nG1 X2").lines, ["G1 X2"]);
    }

    #[test]
    fn the_loops_run_as_many_times_as_they_say() {
        let w = flat("#1 = 0\no20 while [#1 LT 3]\nG1 X#1\n#1 = [#1 + 1]\no20 endwhile");
        assert_eq!(w.lines, ["G1 X0", "G1 X1", "G1 X2"]);
        let d = flat("#1 = 0\no30 do\nG1 X#1\n#1 = [#1 + 1]\no30 while [#1 LT 2]");
        assert_eq!(d.lines, ["G1 X0", "G1 X1"]);
        // a do loop runs once even when its condition is false at once
        assert_eq!(flat("o31 do\nG1 X1\no31 while [0]").lines, ["G1 X1"]);
        let r = flat("o40 repeat [3]\nG91\nG1 X1\no40 endrepeat");
        assert_eq!(r.lines.len(), 6);
        assert_eq!(r.origin, [1, 2, 1, 2, 1, 2]);
        assert!(flat("o41 repeat [0]\nG1 X1\no41 endrepeat")
            .lines
            .is_empty());
    }

    #[test]
    fn break_leaves_a_loop_and_continue_goes_to_its_next_turn() {
        let f = flat(
            "#1 = 0\no50 while [1]\n#1 = [#1 + 1]\no51 if [#1 EQ 2]\no50 continue\no51 endif\no52 if [#1 GT 4]\no50 break\no52 endif\nG1 X#1\no50 endwhile\nM30",
        );
        assert_eq!(f.lines, ["G1 X1", "G1 X3", "G1 X4", "M30"]);
        let r = flat(
            "#1 = 0\no60 repeat [5]\n#1 = [#1 + 1]\no61 if [#1 EQ 3]\no60 break\no61 endif\no60 endrepeat\nG1 X#1",
        );
        assert_eq!(r.lines, ["G1 X3"]);
    }

    #[test]
    fn a_numbered_program_runs_where_m98_calls_it_as_many_times_as_l_says() {
        let f = flat("O1\n#1 = 0\nM98 P100 L2\nG0 X#1\nM30\nO100\n#1 = [#1 + 5]\nG1 X#1\nM99");
        assert_eq!(f.lines, ["O1", "G1 X5", "G1 X10", "G0 X10", "M30"]);
        assert_eq!(f.origin, [0, 7, 7, 3, 4]);
        // L0 runs nothing, and one numbered program may call another written after it
        let f = flat(
            "M98 P100 L0\nM98 P200\nM30\nO100\nG1 X1\nM99\nO200\nM98 P300\nM99\nO300\nG1 X3\nM99",
        );
        assert_eq!(f.lines, ["G1 X3", "M30"]);
        // a program cannot call one written before the call, itself among them
        let r = refused("M98 P100\nM30\nO100\nM98 P100\nM99");
        assert_eq!(r.msg, Msg::ParamNoSub);
    }

    #[test]
    fn a_return_ends_the_call_early() {
        let f = flat(
            "o1 sub\no2 if [#1 GT 5]\no1 return\no2 endif\nG1 X#1\no1 endsub\no1 call [9]\no1 call [4]",
        );
        assert_eq!(f.lines, ["G1 X4"]);
    }

    #[test]
    fn a_program_with_nothing_to_work_out_comes_back_as_it_was() {
        let p = "%\n$H\n(set #1 to [x])\nG21 G90 ; and #2 [3]\nG1 X1 Y2 F100\n\nM30\n%";
        let f = flat(p);
        assert_eq!(f.lines, prog(p));
        assert_eq!(f.origin, (0..8).collect::<Vec<usize>>());
        assert!(!needs_flattening(&prog(p)));
        assert!(needs_flattening(&prog("G1 X#1")));
        assert!(needs_flattening(&prog("o1 call")));
        assert!(needs_flattening(&prog("G1 X[1]")));
        // the number of a program is not a block
        assert_eq!(flat("O1000 (name)\nG1 X1").lines.len(), 2);
    }

    #[test]
    fn what_cannot_be_worked_out_stops_with_the_line_and_the_reason() {
        let cases = [
            ("G1 X#1", Msg::ParamUnset, 0),
            ("G1 X[1/0]", Msg::ParamMath, 0),
            ("G1 X[SQRT[-1]]", Msg::ParamMath, 0),
            ("G1 X[5 MOD 0]", Msg::ParamMath, 0),
            ("G0 X1\nG1 X[1+", Msg::ParamSyntax, 1),
            ("G1 X[1 FOO 2]", Msg::ParamSyntax, 0),
            ("#1 = \nG1 X1", Msg::ParamSyntax, 0),
            ("#<a G1 X1", Msg::ParamSyntax, 0),
            ("o1 foo", Msg::ParamSyntax, 0),
            ("G0\no1 if [1]\nG1 X1", Msg::ParamBlock, 1),
            ("o1 endif", Msg::ParamBlock, 0),
            ("o1 if [1]\no2 endif", Msg::ParamBlock, 1),
            ("o1 break", Msg::ParamBlock, 0),
            ("o1 return", Msg::ParamBlock, 0),
            ("o1 sub\no2 sub\no2 endsub\no1 endsub", Msg::ParamBlock, 1),
            ("o9 call", Msg::ParamNoSub, 0),
            ("G0 X1\nM98 P100", Msg::ParamNoSub, 1),
            ("O100\nG1 X1\nM99\nM98 P100\nM30", Msg::ParamForeign, 2),
            ("M98 P100 X5\nM30\nO100\nM99", Msg::ParamSyntax, 0),
            (
                "M98 P100\nM30\nO100\nIF [1 GT 0] GOTO 10\nM99",
                Msg::ParamForeign,
                3,
            ),
            ("G65 P9010 A1", Msg::ParamForeign, 0),
            ("M99", Msg::ParamForeign, 0),
        ];
        for (text, msg, line) in cases {
            let e = refused(text);
            assert_eq!(
                (e.msg, e.line, e.level),
                (msg, Some(line), Level::Danger),
                "{text}"
            );
        }
        let e = refused("G1 X#<speed>");
        assert_eq!(e.args, ["#speed"]);
        assert!(e.text("es").starts_with("Línea 1:"), "{}", e.text("es"));
    }

    #[test]
    fn a_program_that_never_ends_or_calls_itself_forever_is_stopped() {
        let e = refused("o1 while [1]\no1 endwhile");
        assert_eq!(e.msg, Msg::ParamLimit);
        let e = refused("o1 sub\no1 call\no1 endsub\no1 call");
        assert_eq!(e.msg, Msg::ParamDepth);
        assert_eq!(e.args, [MAX_DEPTH.to_string()]);
        let e = refused("o1 while [1]\nG1 X1\no1 endwhile");
        assert_eq!(e.msg, Msg::ParamLimit);
    }

    #[test]
    fn a_line_in_the_wrong_shape_never_panics() {
        for text in [
            "#",
            "#<",
            "#<>",
            "#[",
            "#[#[",
            "[",
            "]",
            "X#",
            "X[",
            "o",
            "o<",
            "o<x",
            "o1 ",
            "o1 call [",
            "o1 call [1",
            "o1 call 5",
            "o1 if",
            "o1 while",
            "o1 repeat",
            "o1 repeat [",
            "SIN[",
            "SIN",
            "ATAN[1]",
            "ATAN[1]/",
            "#1=",
            "#1=[",
            "#0=1",
            "#99999=1",
            "#100000=1",
            "#[1.5]=1",
            "X[1**]",
            "X[1 MOD]",
            "X[AND]",
            "(",
            ")",
            ";",
            "É#1",
            "G1 X#1É",
            "o\u{e9}1 sub",
            "o1 sub (x\u{e9})",
            "#<\u{e9}>=1\nX#<\u{e9}>",
        ] {
            let _ = flatten(&prog(text));
        }
    }

    #[test]
    fn the_flat_program_is_read_by_the_path_of_the_program() {
        let f = flat("#1 = 10\nG0 X0 Y0\nG1 X#1 F100\nG1 Y[#1/2]");
        let path = crate::gcode::toolpath(&f.lines);
        assert!(!path.is_empty());
        assert_eq!(path.last().map(|s| s.to.1), Some(5.0));
    }

    #[test]
    fn a_program_with_nothing_to_work_out_is_read_as_it_is() {
        let p = prog("G21\nG1 X5 F100\nM30");
        let e = Effective::of(&p);
        assert!(!e.is_flat() && e.failed.is_none() && e.remark().is_none());
        assert_eq!(e.lines(), p.as_slice());
        assert_eq!((e.origin(1), e.origin(40)), (1, 40));
        assert_eq!(e.remark_text("en"), "");
    }

    #[test]
    fn a_program_with_parameters_is_read_flat_and_its_lines_go_back_to_the_program() {
        let p = prog("#1 = 5\nG0 X0 Y0\no10 repeat [2]\nG1 X#1 F100\nG1 Y#1\no10 endrepeat\nM30");
        let e = Effective::of(&p);
        assert!(e.is_flat() && e.failed.is_none());
        assert_eq!(e.lines().len(), 6);
        // the line that sets the parameter is gone, and the second pass of the loop comes from the same lines of the program as the first
        assert_eq!(e.lines()[0], "G0 X0 Y0");
        assert_eq!((e.origin(0), e.origin(1), e.origin(3)), (1, 3, 3));
        let found = e.map_findings(vec![
            Finding {
                line: Some(2),
                level: Level::Info,
                msg: Msg::FlatRead,
                args: vec![],
            },
            Finding {
                line: None,
                level: Level::Info,
                msg: Msg::FlatRead,
                args: vec![],
            },
        ]);
        assert_eq!((found[0].line, found[1].line), (Some(4), None));
        let r = e.remark().expect("a remark");
        assert_eq!((r.msg, r.level, r.line), (Msg::FlatRead, Level::Info, None));
        assert_eq!(r.args, ["6", "7"]);
        assert!(e
            .remark_text("en")
            .starts_with("The parameters, expressions"));
        assert!(e.remark_text("es").ends_with('\n'));
    }

    #[test]
    fn a_program_that_cannot_be_worked_out_is_read_as_it_is_with_a_warning() {
        let p = prog("G1 X#2 F100\nM30");
        let e = Effective::of(&p);
        assert!(!e.is_flat());
        assert_eq!(e.lines(), p.as_slice());
        let why = e.failed.as_ref().expect("the reason");
        assert_eq!(
            (why.msg, why.level, why.line),
            (Msg::ParamUnset, Level::Warning, Some(0))
        );
        assert_eq!(e.remark().as_ref(), Some(why));
        assert!(e.remark_text("en").starts_with("Line 1: the parameter"));
    }

    #[test]
    fn a_subprogram_written_twice_and_a_branch_after_the_else_are_refused() {
        refused("o100 sub\nG1 X1\no100 endsub\no100 sub\nG1 X2\no100 endsub\no100 call\nM30");
        refused("o1 if [1]\nG1 X1\no1 else\nG1 X2\no1 elseif [1]\nG1 X3\no1 endif\nM30");
        refused("o1 if [1]\nG1 X1\no1 else\nG1 X2\no1 else\nG1 X3\no1 endif\nM30");
    }
}
