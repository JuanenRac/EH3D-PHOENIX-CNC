// =============================================================================
// EH3D-PHOENIX-CNC - src/postscript.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The scripts of the post-processors: a Lua script, run in a sandbox with limits, that rewrites the lines of a program for what a rule of
//! a post-processor cannot say. It is OFF by default (`post_scripts` in the motion file) and it runs nothing on a machine: it only gives the
//! lines back.
//!
//! **The contract.** The script is a file beside the post-processor (`script = NAME` in the post-processor; a name inside the folder, no link
//! and no path out of it). It is run as a chunk that gets two values (`...`): the list of the lines of the program (texts, from 1) and a table
//! with `count`, the number of lines. It must return a list of texts of one line each. Only `string`, `table` and `math` (without the
//! random functions) and the basic functions that handle values are there; nothing reaches a file, the clock, the system, the network, other
//! code, error handling (`pcall`) or the garbage collector. The pattern functions of `string` are limited in the size of their subject and
//! the number of their repeats and charge their work to the same limit of steps, because the work of a pattern is not counted by the
//! instructions of the script.
//!
//! **The limits** are keys of the motion file ([`ScriptLimits`]): the steps (`post_script_fuel`, instructions of the virtual machine), the
//! memory, the lines and bytes that come back and the size of the script file. The engine fails CLOSED: a script that does not end, uses
//! too much, gives back something that is not a list of lines or raises an error leaves the program as it was and says why in the eight
//! languages ([`ScriptFail`]). The engine is the Lua 5.4 of the crate `mlua` (MIT, its C source carried by the crate) behind the trait
//! [`ScriptEngine`], so that it can be changed without touching the post-processors; it is in the build with the feature `scripts` (which the
//! feature `gui` brings) and without it a post-processor that names a script says that the build has no engine.

use std::path::{Component, Path};

/// What a script may use, every number a key of the motion file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptLimits {
    /// The most steps (instructions of the virtual machine, and the work of the pattern functions counted as such) a script may take.
    pub fuel: u64,
    /// The most memory the script may hold, in KiB.
    pub memory_kb: usize,
    /// The most lines a script gets and gives back.
    pub max_lines: usize,
    /// The most bytes of text a script gives back.
    pub max_bytes: usize,
    /// The biggest script file read, in bytes.
    pub max_file: u64,
}

impl Default for ScriptLimits {
    fn default() -> Self {
        ScriptLimits {
            fuel: 20_000_000,
            memory_kb: 65_536,
            max_lines: 1_000_000,
            max_bytes: 64 * 1024 * 1024,
            max_file: 64 * 1024,
        }
    }
}

/// Why a script did not give its lines (the program stays as it was).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptFail {
    /// There is no such file beside the post-processor.
    NoFile,
    /// The name is not a file inside the folder of the post-processor (a path out of it, a link).
    BadPath,
    /// The file is bigger than `post_script_max_file`.
    TooBig,
    /// The file is not text in UTF-8.
    NotText,
    /// The script has a syntax error.
    Syntax,
    /// The script stopped with an error.
    Runtime,
    /// The script used more steps than `post_script_fuel`.
    OutOfSteps,
    /// The script used more memory than `post_script_memory_kb`.
    OutOfMemory,
    /// The program, or what the script gave back, has more lines than `post_script_max_lines`.
    TooManyLines,
    /// What the script gave back has more bytes than `post_script_max_bytes`.
    TooManyBytes,
    /// The script did not return a list of texts of one line each.
    BadReturn,
    /// The engine could not start.
    Engine,
}

impl ScriptFail {
    pub const ALL: [ScriptFail; 12] = [
        ScriptFail::NoFile,
        ScriptFail::BadPath,
        ScriptFail::TooBig,
        ScriptFail::NotText,
        ScriptFail::Syntax,
        ScriptFail::Runtime,
        ScriptFail::OutOfSteps,
        ScriptFail::OutOfMemory,
        ScriptFail::TooManyLines,
        ScriptFail::TooManyBytes,
        ScriptFail::BadReturn,
        ScriptFail::Engine,
    ];

    /// The reason, in a language of the suite (English for any other), with no full stop at the end.
    pub fn reason(self, lang: &str) -> &'static str {
        let row: [&str; 8] = match self {
            ScriptFail::NoFile => [
                "The script of the post-processor was not found beside the settings",
                "No se encontró el script del postprocesador junto a los ajustes",
                "Das Skript des Postprozessors wurde neben den Einstellungen nicht gefunden",
                "Le script du post-processeur est introuvable à côté des réglages",
                "Lo script del post-processore non è stato trovato accanto alle impostazioni",
                "ポストプロセッサーのスクリプトが設定ファイルの隣に見つかりません",
                "在设置文件旁找不到后处理器的脚本",
                "O script do pós-processador não foi encontrado junto às definições",
            ],
            ScriptFail::BadPath => [
                "The script of the post-processor must be a file inside the folder of the post-processor, with no link and no path out of it",
                "El script del postprocesador debe ser un archivo dentro de la carpeta del postprocesador, sin enlaces ni ruta que salga de ella",
                "Das Skript des Postprozessors muss eine Datei im Ordner des Postprozessors sein, ohne Verknüpfung und ohne Pfad nach außen",
                "Le script du post-processeur doit être un fichier dans le dossier du post-processeur, sans lien ni chemin qui en sorte",
                "Lo script del post-processore deve essere un file nella cartella del post-processore, senza collegamenti né percorsi che ne escano",
                "ポストプロセッサーのスクリプトは、ポストプロセッサーのフォルダー内のファイルでなければならず、リンクやフォルダー外へのパスは使えません",
                "后处理器的脚本必须是后处理器文件夹内的文件，不能是链接，也不能用指向文件夹外的路径",
                "O script do pós-processador tem de ser um ficheiro dentro da pasta do pós-processador, sem ligações nem caminho que saia dela",
            ],
            ScriptFail::TooBig => [
                "The script of the post-processor is bigger than post_script_max_file",
                "El script del postprocesador es más grande que post_script_max_file",
                "Das Skript des Postprozessors ist größer als post_script_max_file",
                "Le script du post-processeur est plus grand que post_script_max_file",
                "Lo script del post-processore è più grande di post_script_max_file",
                "ポストプロセッサーのスクリプトが post_script_max_file より大きいです",
                "后处理器的脚本超过了 post_script_max_file",
                "O script do pós-processador é maior do que post_script_max_file",
            ],
            ScriptFail::NotText => [
                "The script of the post-processor is not text in UTF-8",
                "El script del postprocesador no es texto en UTF-8",
                "Das Skript des Postprozessors ist kein UTF-8-Text",
                "Le script du post-processeur n'est pas du texte UTF-8",
                "Lo script del post-processore non è testo UTF-8",
                "ポストプロセッサーのスクリプトが UTF-8 のテキストではありません",
                "后处理器的脚本不是 UTF-8 文本",
                "O script do pós-processador não é texto em UTF-8",
            ],
            ScriptFail::Syntax => [
                "The script of the post-processor has a syntax error",
                "El script del postprocesador tiene un error de sintaxis",
                "Das Skript des Postprozessors hat einen Syntaxfehler",
                "Le script du post-processeur contient une erreur de syntaxe",
                "Lo script del post-processore ha un errore di sintassi",
                "ポストプロセッサーのスクリプトに構文エラーがあります",
                "后处理器的脚本有语法错误",
                "O script do pós-processador tem um erro de sintaxe",
            ],
            ScriptFail::Runtime => [
                "The script of the post-processor stopped with an error",
                "El script del postprocesador se detuvo con un error",
                "Das Skript des Postprozessors wurde mit einem Fehler beendet",
                "Le script du post-processeur s'est arrêté sur une erreur",
                "Lo script del post-processore si è fermato con un errore",
                "ポストプロセッサーのスクリプトがエラーで停止しました",
                "后处理器的脚本因错误而停止",
                "O script do pós-processador parou com um erro",
            ],
            ScriptFail::OutOfSteps => [
                "The script of the post-processor used more steps than post_script_fuel allows",
                "El script del postprocesador usó más pasos de los que permite post_script_fuel",
                "Das Skript des Postprozessors hat mehr Schritte verbraucht, als post_script_fuel erlaubt",
                "Le script du post-processeur a utilisé plus de pas que post_script_fuel n'en permet",
                "Lo script del post-processore ha usato più passi di quanti ne consenta post_script_fuel",
                "ポストプロセッサーのスクリプトが post_script_fuel の許す以上のステップを使いました",
                "后处理器的脚本使用的步数超过了 post_script_fuel 的允许值",
                "O script do pós-processador usou mais passos do que post_script_fuel permite",
            ],
            ScriptFail::OutOfMemory => [
                "The script of the post-processor used more memory than post_script_memory_kb allows",
                "El script del postprocesador usó más memoria de la que permite post_script_memory_kb",
                "Das Skript des Postprozessors hat mehr Speicher verbraucht, als post_script_memory_kb erlaubt",
                "Le script du post-processeur a utilisé plus de mémoire que post_script_memory_kb n'en permet",
                "Lo script del post-processore ha usato più memoria di quanta ne consenta post_script_memory_kb",
                "ポストプロセッサーのスクリプトが post_script_memory_kb の許す以上のメモリを使いました",
                "后处理器的脚本使用的内存超过了 post_script_memory_kb 的允许值",
                "O script do pós-processador usou mais memória do que post_script_memory_kb permite",
            ],
            ScriptFail::TooManyLines => [
                "The program or what the script of the post-processor gave back has more lines than post_script_max_lines allows",
                "El programa o lo que devolvió el script del postprocesador tiene más líneas de las que permite post_script_max_lines",
                "Das Programm oder das, was das Skript des Postprozessors lieferte, hat mehr Zeilen, als post_script_max_lines erlaubt",
                "Le programme ou ce que le script du post-processeur a rendu a plus de lignes que post_script_max_lines n'en permet",
                "Il programma o ciò che lo script del post-processore ha restituito ha più righe di quante ne consenta post_script_max_lines",
                "プログラム、またはポストプロセッサーのスクリプトが返した内容の行数が post_script_max_lines の許す数を超えています",
                "程序或后处理器脚本返回的内容的行数超过了 post_script_max_lines 的允许值",
                "O programa ou o que o script do pós-processador devolveu tem mais linhas do que post_script_max_lines permite",
            ],
            ScriptFail::TooManyBytes => [
                "The script of the post-processor gave back more text than post_script_max_bytes allows",
                "El script del postprocesador devolvió más texto del que permite post_script_max_bytes",
                "Das Skript des Postprozessors lieferte mehr Text, als post_script_max_bytes erlaubt",
                "Le script du post-processeur a rendu plus de texte que post_script_max_bytes n'en permet",
                "Lo script del post-processore ha restituito più testo di quanto ne consenta post_script_max_bytes",
                "ポストプロセッサーのスクリプトが post_script_max_bytes の許す以上のテキストを返しました",
                "后处理器的脚本返回的文本超过了 post_script_max_bytes 的允许值",
                "O script do pós-processador devolveu mais texto do que post_script_max_bytes permite",
            ],
            ScriptFail::BadReturn => [
                "The script of the post-processor must return a list of lines (texts of one line each)",
                "El script del postprocesador debe devolver una lista de líneas (textos de una sola línea)",
                "Das Skript des Postprozessors muss eine Liste von Zeilen zurückgeben (Texte von je einer Zeile)",
                "Le script du post-processeur doit rendre une liste de lignes (des textes d'une seule ligne)",
                "Lo script del post-processore deve restituire un elenco di righe (testi di una sola riga)",
                "ポストプロセッサーのスクリプトは行のリスト（各 1 行のテキスト）を返さなければなりません",
                "后处理器的脚本必须返回行列表（每项是单行文本）",
                "O script do pós-processador tem de devolver uma lista de linhas (textos de uma só linha)",
            ],
            ScriptFail::Engine => [
                "The script engine could not start",
                "El motor de scripts no pudo arrancar",
                "Die Skript-Engine konnte nicht starten",
                "Le moteur de scripts n'a pas pu démarrer",
                "Il motore di script non è riuscito ad avviarsi",
                "スクリプトエンジンを起動できませんでした",
                "脚本引擎无法启动",
                "O motor de scripts não conseguiu arrancar",
            ],
        };
        row[crate::ctltext::LANGS
            .iter()
            .position(|l| *l == lang)
            .unwrap_or(0)]
    }

    /// The sentence that says the program was left as it was.
    pub fn unchanged(lang: &str) -> &'static str {
        match lang {
            "es" => "El programa no cambia.",
            "de" => "Das Programm bleibt unverändert.",
            "fr" => "Le programme est inchangé.",
            "it" => "Il programma resta invariato.",
            "ja" => "プログラムは変更されません。",
            "zh" => "程序保持不变。",
            "pt" => "O programa fica inalterado.",
            _ => "The program is unchanged.",
        }
    }
}

/// A script that did not give its lines: why, and the line of the script it happened at when the engine said one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptError {
    pub fail: ScriptFail,
    pub line: Option<u32>,
}

impl ScriptError {
    pub fn new(fail: ScriptFail) -> Self {
        ScriptError { fail, line: None }
    }

    /// What is said to the person, in a language of the suite: the reason (with the line of the script when there is one) and that the
    /// program is as it was.
    pub fn text(&self, lang: &str) -> String {
        let reason = self.fail.reason(lang);
        let at = match (self.line, lang) {
            (None, _) => String::new(),
            (Some(n), "es") => format!(" (línea {n})"),
            (Some(n), "de") => format!(" (Zeile {n})"),
            (Some(n), "fr") => format!(" (ligne {n})"),
            (Some(n), "it") => format!(" (riga {n})"),
            (Some(n), "ja") => format!("（{n} 行目）"),
            (Some(n), "zh") => format!("（第 {n} 行）"),
            (Some(n), "pt") => format!(" (linha {n})"),
            (Some(n), _) => format!(" (line {n})"),
        };
        let stop = if matches!(lang, "ja" | "zh") {
            "。"
        } else {
            "."
        };
        format!("{reason}{at}{stop} {}", ScriptFail::unchanged(lang))
    }
}

impl From<ScriptFail> for ScriptError {
    fn from(fail: ScriptFail) -> Self {
        ScriptError::new(fail)
    }
}

/// An engine that runs the text of a script on the lines of a program. It has to fail closed: whatever the script does, it returns the new
/// lines or an error, within the limits, and never touches anything outside.
pub trait ScriptEngine {
    fn run(
        &self,
        script: &str,
        lines: &[String],
        limits: &ScriptLimits,
    ) -> Result<Vec<String>, ScriptError>;
}

/// The engine of this build: the Lua of the feature `scripts`, or none.
pub fn engine() -> Option<Box<dyn ScriptEngine>> {
    #[cfg(feature = "scripts")]
    {
        Some(Box::new(lua::LuaEngine))
    }
    #[cfg(not(feature = "scripts"))]
    {
        None
    }
}

/// Reads the script a post-processor names. The name has to be a path inside `dir` (the folder of the post-processor): no root, no `..`,
/// no link at any step, and the file is read only up to `limits.max_file` bytes and only if it is text in UTF-8.
pub fn read_script(dir: &Path, name: &str, limits: &ScriptLimits) -> Result<String, ScriptError> {
    let rel = Path::new(name);
    if name.is_empty()
        || name.contains(['\\', ':'])
        || rel.is_absolute()
        || rel.has_root()
        || !rel.components().all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(ScriptFail::BadPath.into());
    }
    // no step of the way may be a link (a link or a junction can lead out of the folder)
    let mut walk = dir.to_path_buf();
    for part in rel.components() {
        walk.push(part);
        match std::fs::symlink_metadata(&walk) {
            Ok(m) if m.file_type().is_symlink() => return Err(ScriptFail::BadPath.into()),
            Ok(_) => {}
            Err(_) => return Err(ScriptFail::NoFile.into()),
        }
    }
    let meta = std::fs::metadata(&walk).map_err(|_| ScriptError::new(ScriptFail::NoFile))?;
    if !meta.is_file() {
        return Err(ScriptFail::NoFile.into());
    }
    // and what it resolves to is still under the folder (a hard way out that the check above could not see)
    match (walk.canonicalize(), dir.canonicalize()) {
        (Ok(file), Ok(base)) if file.starts_with(&base) => {}
        _ => return Err(ScriptFail::BadPath.into()),
    }
    if meta.len() > limits.max_file {
        return Err(ScriptFail::TooBig.into());
    }
    let bytes = std::fs::read(&walk).map_err(|_| ScriptError::new(ScriptFail::NoFile))?;
    if bytes.len() as u64 > limits.max_file {
        return Err(ScriptFail::TooBig.into());
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| ScriptError::new(ScriptFail::NotText))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.contains('\0') || text.contains('\u{1b}') {
        return Err(ScriptFail::NotText.into());
    }
    Ok(text.to_string())
}

/// The line of the script an engine message names (`post:12: ...`), when it names one.
pub fn line_of_message(message: &str) -> Option<u32> {
    let mut parts = message.split(':');
    parts.next()?;
    let n = parts.next()?.trim();
    if n.is_empty() || !n.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    n.parse().ok()
}

#[cfg(feature = "scripts")]
mod lua {
    use super::{line_of_message, ScriptEngine, ScriptError, ScriptFail, ScriptLimits};
    use mlua::{
        ChunkMode, Error as LuaError, Function, HookTriggers, Lua, LuaOptions, MultiValue, StdLib,
        Table, Value, VmState,
    };
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::Arc;

    /// How many instructions pass between two looks at the limit of steps.
    const SLICE: u32 = 1000;
    /// The longest pattern and the longest subject the pattern functions take, and the most repeats in a pattern: past those the work of a
    /// pattern is not bounded by anything the script counts.
    const MAX_PATTERN: usize = 128;
    const MAX_SUBJECT: usize = 1 << 16;
    const MAX_REPEATS: usize = 4;
    /// A pattern work that costs one step.
    const PATTERN_WORK_PER_STEP: u64 = 8;
    /// What the script has of its own in the way of global names that are taken out of the sandbox.
    const TAKEN_OUT: [&str; 14] = [
        "dofile",
        "loadfile",
        "load",
        "loadstring",
        "collectgarbage",
        "print",
        "require",
        "package",
        "getmetatable",
        "setmetatable",
        "pcall",
        "xpcall",
        "rawequal",
        "newproxy",
    ];

    pub struct LuaEngine;

    /// The state of one run: the steps spent, and whether the limit was the reason of the stop.
    struct Meter {
        spent: AtomicU64,
        fuel: u64,
        out_of_steps: AtomicBool,
    }

    impl Meter {
        fn charge(&self, steps: u64) -> Result<(), LuaError> {
            let spent = self
                .spent
                .fetch_add(steps, Ordering::Relaxed)
                .saturating_add(steps);
            if spent > self.fuel {
                self.out_of_steps.store(true, Ordering::Relaxed);
                return Err(LuaError::runtime("out of steps"));
            }
            Ok(())
        }
    }

    /// The work a pattern may take: the subject to the power of the repeats of the pattern (each `*`, `+`, `-` and `?` that is not escaped).
    fn pattern_work(subject: usize, pattern: &str) -> Option<u64> {
        if pattern.len() > MAX_PATTERN || subject > MAX_SUBJECT {
            return None;
        }
        let mut repeats = 0usize;
        let mut escaped = false;
        for c in pattern.chars() {
            if escaped {
                escaped = false;
            } else if c == '%' {
                escaped = true;
            } else if matches!(c, '*' | '+' | '-' | '?') {
                repeats += 1;
            }
        }
        if repeats > MAX_REPEATS {
            return None;
        }
        let n = subject.max(1) as u64;
        // a pattern that backtracks costs up to one power more than its repeats
        Some(n.saturating_pow(repeats as u32 + 1))
    }

    fn text_len(v: &Value) -> Option<usize> {
        match v {
            Value::String(s) => Some(s.as_bytes().len()),
            Value::Integer(_) | Value::Number(_) => Some(32),
            _ => None,
        }
    }

    /// A pattern function of `string` that charges its work to the meter and refuses what cannot be bounded.
    fn guarded(
        lua: &Lua,
        original: Function,
        meter: &Arc<Meter>,
        iterator: bool,
    ) -> Result<Function, LuaError> {
        let meter = Arc::clone(meter);
        lua.create_function(move |lua, args: MultiValue| {
            // the wrong arguments are the error of the original function to say
            let work = match (args.front(), args.get(1)) {
                (Some(subject), Some(Value::String(pattern))) => {
                    match (text_len(subject), pattern.to_str()) {
                        (Some(n), Ok(p)) => Some(pattern_work(n, &p)),
                        _ => None,
                    }
                }
                _ => None,
            };
            match work {
                Some(Some(work)) => meter.charge(work / PATTERN_WORK_PER_STEP)?,
                Some(None) => return Err(LuaError::runtime("pattern too complex")),
                None => {}
            }
            let per_turn = match (iterator, args.front().and_then(text_len)) {
                (true, Some(n)) => Some((n as u64) / PATTERN_WORK_PER_STEP + 1),
                _ => None,
            };
            let result = original.call::<MultiValue>(args)?;
            // `gmatch` gives a function that is called once for each match: each call is charged by the length of the subject, not only the first
            if let (Some(cost), Some(Value::Function(next))) = (per_turn, result.front()) {
                let (next, meter) = (next.clone(), Arc::clone(&meter));
                let turn = lua.create_function(move |_, args: MultiValue| {
                    meter.charge(cost)?;
                    next.call::<MultiValue>(args)
                })?;
                return Ok(MultiValue::from_iter([Value::Function(turn)]));
            }
            Ok(result)
        })
    }

    /// `string.rep` with the bytes it makes charged to the meter (one step for 16 bytes), so that repeating a text again and again is not free.
    fn guarded_rep(
        lua: &Lua,
        original: Function,
        meter: &Arc<Meter>,
    ) -> Result<Function, LuaError> {
        let meter = Arc::clone(meter);
        lua.create_function(move |_, args: MultiValue| {
            let text = args.front().and_then(text_len).unwrap_or(0) as u64;
            let times = match args.get(1) {
                Some(Value::Integer(n)) => u64::try_from(*n).unwrap_or(0),
                Some(Value::Number(n)) if *n > 0.0 => *n as u64,
                _ => 0,
            };
            meter.charge(text.saturating_mul(times) / 16)?;
            original.call::<MultiValue>(args)
        })
    }

    fn sandbox(lua: &Lua, meter: &Arc<Meter>) -> Result<(), LuaError> {
        let globals = lua.globals();
        for name in TAKEN_OUT {
            globals.raw_set(name, Value::Nil)?;
        }
        let string: Table = globals.get("string")?;
        let rep: Function = string.get("rep")?;
        string.raw_set("rep", guarded_rep(lua, rep, meter)?)?;
        string.raw_set("dump", Value::Nil)?;
        for name in ["find", "match", "gmatch", "gsub"] {
            let original: Function = string.get(name)?;
            string.raw_set(name, guarded(lua, original, meter, name == "gmatch")?)?;
        }
        let math: Table = globals.get("math")?;
        for name in ["random", "randomseed"] {
            math.raw_set(name, Value::Nil)?;
        }
        Ok(())
    }

    fn failed(e: &LuaError, meter: &Meter) -> ScriptError {
        if meter.out_of_steps.load(Ordering::Relaxed) {
            return ScriptFail::OutOfSteps.into();
        }
        match e {
            LuaError::MemoryError(_) => ScriptFail::OutOfMemory.into(),
            LuaError::SyntaxError { message, .. } => ScriptError {
                fail: ScriptFail::Syntax,
                line: line_of_message(message),
            },
            LuaError::RuntimeError(message) => {
                if message.contains("not enough memory") {
                    ScriptFail::OutOfMemory.into()
                } else {
                    ScriptError {
                        fail: ScriptFail::Runtime,
                        line: line_of_message(message),
                    }
                }
            }
            LuaError::CallbackError { cause, .. } | LuaError::WithContext { cause, .. } => {
                failed(cause, meter)
            }
            _ => ScriptFail::Runtime.into(),
        }
    }

    impl ScriptEngine for LuaEngine {
        fn run(
            &self,
            script: &str,
            lines: &[String],
            limits: &ScriptLimits,
        ) -> Result<Vec<String>, ScriptError> {
            if lines.len() > limits.max_lines {
                return Err(ScriptFail::TooManyLines.into());
            }
            let lua = Lua::new_with(
                StdLib::STRING | StdLib::TABLE | StdLib::MATH,
                LuaOptions::new(),
            )
            .map_err(|_| ScriptError::new(ScriptFail::Engine))?;
            let meter = Arc::new(Meter {
                spent: AtomicU64::new(0),
                fuel: limits.fuel,
                out_of_steps: AtomicBool::new(false),
            });
            sandbox(&lua, &meter).map_err(|_| ScriptError::new(ScriptFail::Engine))?;
            // the memory the script may add to what the sandbox already holds
            let allowed = lua
                .used_memory()
                .saturating_add(limits.memory_kb.saturating_mul(1024));
            lua.set_memory_limit(allowed)
                .map_err(|_| ScriptError::new(ScriptFail::Engine))?;
            let hook_meter = Arc::clone(&meter);
            lua.set_hook(
                HookTriggers::new().every_nth_instruction(SLICE),
                move |_, _| {
                    hook_meter.charge(u64::from(SLICE))?;
                    Ok(VmState::Continue)
                },
            );
            let outcome = (|| -> Result<Vec<String>, ScriptError> {
                let chunk = lua
                    .load(script)
                    .set_name("=post")
                    .set_mode(ChunkMode::Text)
                    .into_function()
                    .map_err(|e| failed(&e, &meter))?;
                let input = lua
                    .create_table_with_capacity(lines.len(), 0)
                    .map_err(|e| failed(&e, &meter))?;
                for (i, line) in lines.iter().enumerate() {
                    let text = lua.create_string(line).map_err(|e| failed(&e, &meter))?;
                    input.raw_set(i + 1, text).map_err(|e| failed(&e, &meter))?;
                }
                let info = lua.create_table().map_err(|e| failed(&e, &meter))?;
                info.raw_set("count", lines.len())
                    .map_err(|e| failed(&e, &meter))?;
                let returned: Value = chunk.call((input, info)).map_err(|e| failed(&e, &meter))?;
                collect(returned, limits).map_err(|e| match e {
                    Collect::Fail(f) => f.into(),
                    Collect::Lua(e) => failed(&e, &meter),
                })
            })();
            // what was built goes before the state is dropped, with no limit left to trip over
            drop(lua);
            outcome
        }
    }

    enum Collect {
        Fail(ScriptFail),
        Lua(LuaError),
    }

    impl From<LuaError> for Collect {
        fn from(e: LuaError) -> Self {
            Collect::Lua(e)
        }
    }

    /// The lines of what the script returned: a list (a table with the keys 1 to n and no other) of texts of one line each, within limits.
    fn collect(returned: Value, limits: &ScriptLimits) -> Result<Vec<String>, Collect> {
        let Value::Table(list) = returned else {
            return Err(Collect::Fail(ScriptFail::BadReturn));
        };
        let len = list.raw_len();
        if len > limits.max_lines {
            return Err(Collect::Fail(ScriptFail::TooManyLines));
        }
        let mut seen = 0usize;
        for pair in list.pairs::<Value, Value>() {
            pair?;
            seen += 1;
            if seen > len {
                return Err(Collect::Fail(ScriptFail::BadReturn));
            }
        }
        if seen != len {
            return Err(Collect::Fail(ScriptFail::BadReturn));
        }
        let mut out = Vec::with_capacity(len.min(1 << 16));
        let mut bytes = 0usize;
        for i in 1..=len {
            let Value::String(s) = list.raw_get::<Value>(i)? else {
                return Err(Collect::Fail(ScriptFail::BadReturn));
            };
            let Ok(text) = s.to_str() else {
                return Err(Collect::Fail(ScriptFail::BadReturn));
            };
            if text.contains(['\n', '\r', '\0']) {
                return Err(Collect::Fail(ScriptFail::BadReturn));
            }
            bytes = bytes.saturating_add(text.len());
            if bytes > limits.max_bytes {
                return Err(Collect::Fail(ScriptFail::TooManyBytes));
            }
            out.push(text.to_string());
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn languages(row: &dyn Fn(&str) -> String) -> Vec<String> {
        crate::ctltext::LANGS.iter().map(|l| row(l)).collect()
    }

    #[test]
    fn every_failure_is_told_in_the_eight_languages_and_they_differ() {
        for f in ScriptFail::ALL {
            let mut texts = languages(&|l| f.reason(l).to_string());
            assert!(texts.iter().all(|t| t.len() > 8), "{f:?} {texts:?}");
            texts.sort_unstable();
            texts.dedup();
            assert_eq!(texts.len(), 8, "{f:?}");
            assert_eq!(f.reason("xx"), f.reason("en"));
            for t in languages(&|l| ScriptError::new(f).text(l)) {
                assert!(t.ends_with('.') || t.ends_with('。'), "{t}");
            }
        }
        let mut said = languages(&|l| ScriptFail::unchanged(l).to_string());
        said.sort_unstable();
        said.dedup();
        assert_eq!(said.len(), 8);
        let pt = ScriptFail::BadPath.reason("pt");
        assert!(pt.contains("ficheiro") && !pt.contains("arquivo"));
    }

    #[test]
    fn the_line_of_the_script_is_said_in_the_language_of_the_person() {
        let e = ScriptError {
            fail: ScriptFail::Syntax,
            line: Some(7),
        };
        assert!(e.text("en").contains("(line 7)") && e.text("en").ends_with("unchanged."));
        assert!(e.text("de").contains("Zeile 7") && e.text("es").contains("línea 7"));
        assert!(e.text("ja").contains("7 行目") && e.text("zh").contains("第 7 行"));
        assert!(e.text("fr").contains("ligne 7") && e.text("it").contains("riga 7"));
        assert!(e.text("pt").contains("linha 7"));
        assert!(!ScriptError::new(ScriptFail::Syntax)
            .text("en")
            .contains("line"));
    }

    #[test]
    fn the_line_of_an_engine_message_is_read_when_there_is_one() {
        assert_eq!(
            line_of_message("post:12: attempt to call a nil value"),
            Some(12)
        );
        assert_eq!(line_of_message("post:x: nothing"), None);
        assert_eq!(line_of_message("out of steps"), None);
        assert_eq!(line_of_message("post::"), None);
        assert_eq!(line_of_message(""), None);
    }

    #[test]
    fn the_defaults_are_conservative_and_inside_the_ranges_of_the_motion_file() {
        let d = ScriptLimits::default();
        assert!((1_000..=10_000_000_000).contains(&d.fuel));
        assert!((256..=1_048_576).contains(&d.memory_kb));
        assert!((1..=10_000_000).contains(&d.max_lines));
        assert!((1024..=1_073_741_824).contains(&d.max_bytes));
        assert!((64..=1_048_576).contains(&d.max_file));
    }

    /// A folder of its own in the temporary folder, taken out at the end.
    struct Folder(std::path::PathBuf);

    impl Folder {
        fn new(tag: &str) -> Folder {
            let p =
                std::env::temp_dir().join(format!("eh3d-postscript-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Folder(p)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_script_file_is_a_text_inside_the_folder_of_the_post_processor_and_within_the_size() {
        let f = Folder::new("file");
        let limits = ScriptLimits {
            max_file: 64,
            ..ScriptLimits::default()
        };
        std::fs::write(f.0.join("tidy.lua"), "return ...\n").unwrap();
        std::fs::create_dir_all(f.0.join("sub")).unwrap();
        std::fs::write(f.0.join("sub").join("deep.lua"), "\u{feff}return ...").unwrap();
        assert_eq!(
            read_script(&f.0, "tidy.lua", &limits).unwrap(),
            "return ...\n"
        );
        assert_eq!(
            read_script(&f.0, "sub/deep.lua", &limits).unwrap(),
            "return ..."
        );
        let fail = |name: &str| read_script(&f.0, name, &limits).unwrap_err().fail;
        assert_eq!(fail("missing.lua"), ScriptFail::NoFile);
        assert_eq!(fail("sub"), ScriptFail::NoFile);
        assert_eq!(fail(""), ScriptFail::BadPath);
        assert_eq!(fail("../tidy.lua"), ScriptFail::BadPath);
        assert_eq!(fail("sub/../tidy.lua"), ScriptFail::BadPath);
        assert_eq!(fail("/etc/passwd"), ScriptFail::BadPath);
        assert_eq!(fail("C:\\Windows\\win.ini"), ScriptFail::BadPath);
        assert_eq!(fail("\\tidy.lua"), ScriptFail::BadPath);
        // too big, not text, a byte of control
        std::fs::write(f.0.join("big.lua"), "-".repeat(65)).unwrap();
        assert_eq!(fail("big.lua"), ScriptFail::TooBig);
        std::fs::write(f.0.join("utf16.lua"), [0xff, 0xfe, b'r', 0, b'e', 0]).unwrap();
        assert_eq!(fail("utf16.lua"), ScriptFail::NotText);
        std::fs::write(f.0.join("latin.lua"), [b'-', b'-', 0xe9, b'\n']).unwrap();
        assert_eq!(fail("latin.lua"), ScriptFail::NotText);
        std::fs::write(f.0.join("bytecode.lua"), "\u{1b}Lua").unwrap();
        assert_eq!(fail("bytecode.lua"), ScriptFail::NotText);
        std::fs::write(f.0.join("nul.lua"), "return 1\0").unwrap();
        assert_eq!(fail("nul.lua"), ScriptFail::NotText);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_script_is_not_followed() {
        let f = Folder::new("link");
        let out = Folder::new("linkout");
        std::fs::write(out.0.join("outside.lua"), "return ...").unwrap();
        std::os::unix::fs::symlink(out.0.join("outside.lua"), f.0.join("l.lua")).unwrap();
        std::os::unix::fs::symlink(&out.0, f.0.join("dir")).unwrap();
        let limits = ScriptLimits::default();
        assert_eq!(
            read_script(&f.0, "l.lua", &limits).unwrap_err().fail,
            ScriptFail::BadPath
        );
        assert_eq!(
            read_script(&f.0, "dir/outside.lua", &limits)
                .unwrap_err()
                .fail,
            ScriptFail::BadPath
        );
    }

    #[cfg(feature = "scripts")]
    mod engine {
        use super::*;

        fn run(script: &str, lines: &[&str]) -> Result<Vec<String>, ScriptError> {
            run_with(script, lines, &ScriptLimits::default())
        }

        fn run_with(
            script: &str,
            lines: &[&str],
            limits: &ScriptLimits,
        ) -> Result<Vec<String>, ScriptError> {
            let lines: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
            engine().expect("the engine").run(script, &lines, limits)
        }

        fn fail(script: &str) -> ScriptFail {
            run(script, &["G0 X1"]).unwrap_err().fail
        }

        #[test]
        fn a_script_gets_the_lines_and_gives_lines_back() {
            assert_eq!(
                run(
                    "local l, info = ...; return {info.count .. ':' .. l[1], l[2]}",
                    &["G0", "G1"]
                )
                .unwrap(),
                ["2:G0", "G1"]
            );
            assert_eq!(run("return {}", &["G0"]).unwrap(), Vec::<String>::new());
            assert_eq!(
                run("local l = ...; local o = {}; for i, v in ipairs(l) do o[i] = v:lower():rep(2, ' ') end return o", &["G0 X1"])
                    .unwrap(),
                ["g0 x1 g0 x1"]
            );
            // the same script on the same program gives the same lines twice
            let a = run(
                "local l = ...; return {string.format('%.3f', 1/3) .. l[1]}",
                &["X"],
            )
            .unwrap();
            let b = run(
                "local l = ...; return {string.format('%.3f', 1/3) .. l[1]}",
                &["X"],
            )
            .unwrap();
            assert_eq!(a, b);
            assert_eq!(a, ["0.333X"]);
        }

        #[test]
        fn what_the_sandbox_must_not_have_is_nil_inside_a_script() {
            // every global that touches a file, the system, the clock, other code, error handling or the collector
            for name in [
                "io",
                "os",
                "package",
                "require",
                "debug",
                "load",
                "loadstring",
                "dofile",
                "loadfile",
                "collectgarbage",
                "getmetatable",
                "setmetatable",
                "pcall",
                "xpcall",
                "print",
                "coroutine",
                "utf8",
                "rawequal",
                "newproxy",
            ] {
                let script = format!("return {{type({name})}}");
                assert_eq!(run(&script, &["x"]).unwrap(), ["nil"], "{name}");
            }
            for member in [
                "string.dump",
                "math.random",
                "math.randomseed",
                "os.time",
                "io.open",
            ] {
                let script = format!("local ok = {member} == nil; return {{tostring(ok)}}");
                let said = run(&script, &["x"]);
                // `os.time` and `io.open` index a nil: a failure and not an effect
                match said {
                    Ok(v) => assert_eq!(v, ["true"], "{member}"),
                    Err(e) => assert_eq!(e.fail, ScriptFail::Runtime, "{member}"),
                }
            }
            assert_eq!(
                run(
                    "return {type(string.rep), type(table.concat), type(math.floor), type(select)}",
                    &["x"]
                )
                .unwrap(),
                ["function", "function", "function", "function"]
            );
        }

        #[test]
        fn a_script_that_tries_to_reach_out_ends_with_a_failure_and_no_effect() {
            let f = Folder::new("reach");
            let target = f.0.join("made.txt");
            let target_text = target.to_string_lossy().replace('\\', "/");
            for script in [
                format!("local h = io.open('{target_text}', 'w'); h:write('x'); return {{}}"),
                format!("os.execute('echo x > {target_text}'); return {{}}"),
                "return {tostring(os.time())}".to_string(),
                "local s = require('socket'); return {}".to_string(),
                "local f = load('return 1'); return {}".to_string(),
                "return {(('x'):rep(3)):upper(), tostring(debug.traceback())}".to_string(),
            ] {
                let said = run(&script, &["G0"]);
                assert_eq!(said.unwrap_err().fail, ScriptFail::Runtime, "{script}");
            }
            assert!(!target.exists(), "no file was made");
        }

        #[test]
        fn an_endless_loop_ends_with_the_failure_of_the_steps_and_the_program_is_not_touched() {
            let limits = ScriptLimits {
                fuel: 100_000,
                ..ScriptLimits::default()
            };
            for script in [
                "while true do end",
                "local n = 0; repeat n = n + 1 until false",
                "for i = 1, math.huge do end",
                "local function f() return f() end return {f()}",
                "local t = {} ; while true do t[#t + 1] = 1 end",
            ] {
                let e = run_with(script, &["G0"], &limits).unwrap_err();
                assert!(
                    matches!(e.fail, ScriptFail::OutOfSteps | ScriptFail::OutOfMemory),
                    "{script}: {e:?}"
                );
            }
            // the same limit counts the same steps whatever the speed of the computer
            let a = run_with("while true do end", &["G0"], &limits).unwrap_err();
            let b = run_with("while true do end", &["G0"], &limits).unwrap_err();
            assert_eq!(a, b);
            assert_eq!(a.fail, ScriptFail::OutOfSteps);
        }

        #[test]
        fn the_pattern_functions_do_not_get_round_the_limit_of_steps() {
            let limits = ScriptLimits {
                fuel: 1_000_000,
                ..ScriptLimits::default()
            };
            // a pattern made to take long, on a subject of the size of a line of a program, with the most repeats that are taken
            let e = run_with(
                "local s = ('a'):rep(20); return {tostring(s:find('.-.-.-.-b'))}",
                &["G0"],
                &limits,
            );
            assert_eq!(e.unwrap(), ["nil"]);
            // five repeats and more are refused
            assert_eq!(
                run_with(
                    "return {tostring(('a'):find('.-.-.-.-.-.-b'))}",
                    &["G0"],
                    &limits
                )
                .unwrap_err()
                .fail,
                ScriptFail::Runtime
            );
            // a long subject with a pattern that repeats is charged to the steps
            let e = run_with(
                "local s = ('a'):rep(60000); return {tostring(s:find('.-.-b'))}",
                &["G0"],
                &limits,
            )
            .unwrap_err();
            assert_eq!(e.fail, ScriptFail::OutOfSteps);
            // the ordinary patterns of a post-processor are cheap
            assert_eq!(
                run(
                    "local l = ...; return {(l[1]:gsub('^N%d+%s*', ''))}",
                    &["N100  G0 X1"]
                )
                .unwrap(),
                ["G0 X1"]
            );
            assert_eq!(
                run("local l = ...; local o = {}; for w in l[1]:gmatch('%S+') do o[#o + 1] = w end return o", &["G1 X1 Y2"]).unwrap(),
                ["G1", "X1", "Y2"]
            );
            assert_eq!(
                run("return {tostring(('abc'):match('b'))}", &["x"]).unwrap(),
                ["b"]
            );
        }

        #[test]
        fn a_backtracking_pattern_a_long_subject_and_the_repeat_of_text_are_charged_to_the_steps() {
            let limits = ScriptLimits {
                fuel: 1_000_000,
                ..ScriptLimits::default()
            };
            let started = std::time::Instant::now();
            // one repeat on a long subject backtracks to the square of its length: it is stopped by the steps and not run
            let e = run_with(
                "local s = ('a'):rep(60000); return {tostring(s:find('a-b'))}",
                &["G0"],
                &limits,
            )
            .unwrap_err();
            assert_eq!(e.fail, ScriptFail::OutOfSteps);
            // a subject over 64 KiB is refused outright
            assert_eq!(
                run_with(
                    "local s = ('a'):rep(70000); return {tostring(s:find('a-b'))}",
                    &["G0"],
                    &limits
                )
                .unwrap_err()
                .fail,
                ScriptFail::Runtime
            );
            // text repeated again and again spends the steps even when no pattern is used
            let e = run_with(
                "local n = 0; for i = 1, 100000 do n = n + #(('x'):rep(60000)) end return {tostring(n)}",
                &["G0"],
                &limits,
            )
            .unwrap_err();
            assert_eq!(e.fail, ScriptFail::OutOfSteps);
            // each match of `gmatch` is charged by the length of the subject
            let e = run_with(
                "local s = ('a '):rep(30000); local n = 0; for w in s:gmatch('%S') do n = n + 1 end return {tostring(n)}",
                &["G0"],
                &limits,
            )
            .unwrap_err();
            assert_eq!(e.fail, ScriptFail::OutOfSteps);
            assert!(started.elapsed().as_secs() < 30);
        }

        #[test]
        fn a_script_that_builds_a_long_string_ends_with_the_failure_of_the_memory() {
            let limits = ScriptLimits {
                memory_kb: 1024,
                ..ScriptLimits::default()
            };
            for script in [
                "return {('x'):rep(100000000)}",
                "local s = 'x'; while true do s = s .. s end",
                "local t = {}; for i = 1, 1e7 do t[i] = ('y'):rep(100) .. i end return t",
            ] {
                let e = run_with(script, &["G0"], &limits).unwrap_err();
                assert!(
                    matches!(e.fail, ScriptFail::OutOfMemory | ScriptFail::OutOfSteps),
                    "{script}: {e:?}"
                );
            }
            assert_eq!(
                run_with("return {('x'):rep(100000000)}", &["G0"], &limits)
                    .unwrap_err()
                    .fail,
                ScriptFail::OutOfMemory
            );
        }

        #[test]
        fn what_comes_back_is_refused_whole_when_it_is_over_a_limit_or_not_a_list_of_lines() {
            let lines = ScriptLimits {
                max_lines: 3,
                ..ScriptLimits::default()
            };
            assert_eq!(
                run_with("return {'a', 'b', 'c', 'd'}", &["G0"], &lines)
                    .unwrap_err()
                    .fail,
                ScriptFail::TooManyLines
            );
            assert_eq!(
                run_with("return {'a', 'b', 'c'}", &["G0"], &lines)
                    .unwrap()
                    .len(),
                3
            );
            // the program itself is over the limit
            assert_eq!(
                run_with("return {}", &["a", "b", "c", "d"], &lines)
                    .unwrap_err()
                    .fail,
                ScriptFail::TooManyLines
            );
            let bytes = ScriptLimits {
                max_bytes: 10,
                ..ScriptLimits::default()
            };
            assert_eq!(
                run_with("return {'123456', '78901'}", &["G0"], &bytes)
                    .unwrap_err()
                    .fail,
                ScriptFail::TooManyBytes
            );
            assert_eq!(
                run_with("return {'123456', '7890'}", &["G0"], &bytes)
                    .unwrap()
                    .len(),
                2
            );
            for script in [
                "return",
                "return nil",
                "return 'text'",
                "return 5",
                "return true",
                "return {1, 2}",
                "return {'a', 3}",
                "return {'a', nil, 'c'}",
                "return {x = 'a'}",
                "return {'a', x = 'b'}",
                "return {'a\\nb'}",
                "return {'a\\rb'}",
                "return {'a\\0b'}",
                "return {{'a'}}",
                "return {function() end}",
                "return {'\\xff'}",
                "return print",
            ] {
                assert_eq!(fail(script), ScriptFail::BadReturn, "{script}");
            }
        }

        #[test]
        fn a_script_with_a_syntax_error_or_an_error_of_its_own_says_the_line() {
            let e = run("local x = = 1", &["G0"]).unwrap_err();
            assert_eq!((e.fail, e.line), (ScriptFail::Syntax, Some(1)));
            let e = run("local a = 1\nlocal b = 2\nerror('no')", &["G0"]).unwrap_err();
            assert_eq!(e.fail, ScriptFail::Runtime);
            let e = run("local a = 1\n\nlocal b = a.x.y", &["G0"]).unwrap_err();
            assert_eq!((e.fail, e.line), (ScriptFail::Runtime, Some(3)));
            // bytecode is not taken as a script
            let e = run("\u{1b}Lua", &["G0"]).unwrap_err();
            assert_eq!(e.fail, ScriptFail::Syntax);
            // the error of a function the script gave to the library
            let e = run(
                "local o = ('abc'):gsub('b', function() error('boom') end) return {o}",
                &["G0"],
            )
            .unwrap_err();
            assert_eq!(e.fail, ScriptFail::Runtime);
        }

        #[test]
        fn a_deep_recursion_and_a_long_chain_of_calls_end_with_a_failure_and_not_a_crash() {
            let limits = ScriptLimits::default();
            for script in [
                "local function f(n) return 1 + f(n + 1) end return {tostring(f(1))}",
                "local function f(n) return {f(n + 1)} end return f(1)",
                "local t = setmetatable and 1; local function a() return a() + 1 end return {tostring(a())}",
                "return {string.rep('(', 100000)}",
                "local s = ('('):rep(100000) .. ('x'):rep(1) .. (')'):rep(100000); return {tostring(load)}",
            ] {
                let said = run_with(script, &["G0"], &limits);
                if let Err(e) = &said {
                    assert!(
                        matches!(
                            e.fail,
                            ScriptFail::Runtime
                                | ScriptFail::OutOfMemory
                                | ScriptFail::OutOfSteps
                                | ScriptFail::BadReturn
                        ),
                        "{script}: {e:?}"
                    );
                }
            }
            // a pcall is not there to hide the stop of the limit from the loop that follows it
            assert_eq!(
                fail("while true do local ok = pcall(function() while true do end end) end"),
                ScriptFail::Runtime
            );
        }

        /// Made-up scripts from fixed pieces and a fixed seed: whatever they do they end, inside the limits, with lines or with a failure.
        #[test]
        fn made_up_scripts_from_a_fixed_seed_end_with_lines_or_a_failure_and_never_hang_or_panic() {
            let pieces = [
                "local l = ...",
                "return l",
                "return {l[1]}",
                "for i = 1, #l do end",
                "while true do end",
                "local x = 0",
                "x = x + 1",
                "error('e')",
                "return {}",
                "local t = {}",
                "t[#t + 1] = 'a'",
                "return t",
                "string.rep('x', 1e9)",
                "local s = 'a' .. 'b'",
                "return {s}",
                "if x then end",
                "repeat until true",
                "for k, v in pairs({}) do end",
                "local f = function() end",
                "f()",
                "return 1",
                "end",
                "((",
                "'unclosed",
                "--[[",
                "]]",
                "goto x",
                "::x::",
                "local function g() return g() end",
                "g()",
                "table.sort({3, 2, 1})",
                "return {tostring(math.floor(2.5))}",
                "select('#', ...)",
                "return {table.concat({'a', 'b'}, ',')}",
                "return {('x'):upper()}",
                "%",
                "\u{1b}",
            ];
            let limits = ScriptLimits {
                fuel: 200_000,
                memory_kb: 2048,
                max_lines: 1000,
                max_bytes: 100_000,
                max_file: 4096,
            };
            let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
            let mut next = move || {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                seed
            };
            let (mut good, mut bad) = (0, 0);
            for _ in 0..600 {
                let n = 1 + (next() % 8) as usize;
                let script: Vec<&str> = (0..n)
                    .map(|_| pieces[(next() % pieces.len() as u64) as usize])
                    .collect();
                let script = script.join("\n");
                match run_with(&script, &["G0 X1", "G1 Y2"], &limits) {
                    Ok(lines) => {
                        good += 1;
                        assert!(lines.len() <= 1000);
                    }
                    Err(_) => bad += 1,
                }
            }
            assert!(good > 0 && bad > 0, "{good} {bad}");
        }

        #[test]
        fn the_sample_of_a_change_by_hand_stops_for_every_m6_and_keeps_the_rest_of_the_line() {
            let script = include_str!("../examples/post_tool_change.lua");
            let done = run(
                script,
                &[
                    "G0 Z20",
                    "T2 M6 (drill)",
                    "M06 T3 G43 H3",
                    "M60",
                    "G1 X1 (M6)",
                ],
            )
            .unwrap();
            assert_eq!(
                done,
                [
                    "G0 Z20",
                    "M5",
                    "M0 (change to tool 2, set its length, then resume)",
                    "(drill)",
                    "M5",
                    "M0 (change to tool 3, set its length, then resume)",
                    "G43 H3",
                    "M60",
                    "G1 X1 (M6)"
                ]
            );
        }

        #[test]
        fn the_sample_for_marlin_writes_the_seconds_of_a_wait_in_s() {
            let script = include_str!("../examples/post_dwell_marlin.lua");
            let done = run(script, &["G4 P2", "G04 P0.5 ; P9", "G1 X1 P3", "G40 P1"]).unwrap();
            assert_eq!(done, ["G4 S2", "G04 S0.5 ; P9", "G1 X1 P3", "G40 P1"]);
        }

        #[test]
        fn the_sample_that_waits_for_the_spindle_adds_one_wait_after_it_starts() {
            let script = include_str!("../examples/post_spindle_wait.lua");
            let done = run(script, &["M3 S1000", "G1 X1", "M4", "G4 P1", "M5", "M30"]).unwrap();
            assert_eq!(
                done,
                ["M3 S1000", "G4 P3", "G1 X1", "M4", "G4 P1", "M5", "M30"]
            );
        }

        #[test]
        fn the_sample_that_lists_the_tools_adds_one_comment_at_the_top() {
            let script = include_str!("../examples/post_tool_header.lua");
            let done = run(script, &["T3 M6", "G1 X1 (T9)", "T1", "M6", "T3 M6"]).unwrap();
            assert_eq!(done[0], "(tools: T3 T1)");
            assert_eq!(done.len(), 6);
            assert_eq!(run(script, &["G1 X1"]).unwrap(), ["G1 X1"]);
        }

        #[test]
        fn the_sample_script_of_the_documentation_gives_the_lines_the_documentation_shows() {
            let script = include_str!("../examples/post_renumber.lua");
            let lines = [
                "%",
                "N5 G21 G90",
                "G0 X1",
                "",
                "$X",
                "N900 G1 X2 F100",
                "M30",
            ];
            let done = run(script, &lines).unwrap();
            assert_eq!(
                done,
                [
                    "%",
                    "N10 G21 G90",
                    "N20 G0 X1",
                    "",
                    "$X",
                    "N30 G1 X2 F100",
                    "N40 M30"
                ]
            );
            // and the sample is in the files of the repository for the person to read
            assert!(std::fs::metadata(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/examples/post_renumber.lua"
            ))
            .is_ok());
        }
    }

    #[test]
    fn the_licences_of_the_engine_are_on_the_list_of_notices() {
        let notices = include_str!("../docs/THIRD_PARTY_NOTICES");
        for name in ["mlua |", "mlua-sys |"] {
            let row = notices
                .lines()
                .find(|l| l.starts_with(name))
                .unwrap_or_else(|| panic!("{name} is not in the notices"));
            assert!(row.contains("MIT"), "{row}");
        }
        // the Lua that is compiled into the program (its source comes with a build crate, which the list of the tool does not hold)
        assert!(notices.contains("Copyright (C) 1994-2024 Lua.org, PUC-Rio."));
    }
}
