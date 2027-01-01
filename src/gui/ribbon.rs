// =============================================================================
// EH3D-PHOENIX-CNC - src/gui/ribbon.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! What the ribbon of the window holds, without the window. The ribbon has four views, one for each task (prepare the program, look it over, run it and move the machine); each one shows
//! its own captioned groups of buttons, every button with a drawing and its words, and only what can be done at that moment: a button that would do nothing is not there. The emergency stop
//! is not part of this list: the window draws it first in every view. What does not exist yet is not in the ribbon either; [`NOT_YET`] lists it for a window of its own, turned off.

use eh3d_dock::texts::Text8;
use eh3d_view::texts::{Lang, Text};
use eh3d_view::theme::ThemeId;

use super::glyphs::Glyph;
use crate::panels::{self, id as pid, t8, w8, Cmd};
use crate::words::Msg;

/// A word of the ribbon in the eight languages: English, Spanish, Italian, German, French, Portuguese (of Portugal), Chinese, Japanese.
pub type Word = Text8;

/// The four views of the ribbon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    Prepare,
    Review,
    Run,
    Machine,
}

impl View {
    pub const ALL: [View; 4] = [View::Prepare, View::Review, View::Run, View::Machine];

    /// The name of the view on the command line (`--ribbon`).
    pub fn key(self) -> &'static str {
        match self {
            View::Prepare => "prepare",
            View::Review => "review",
            View::Run => "run",
            View::Machine => "machine",
        }
    }

    pub fn from_key(text: &str) -> Option<View> {
        let t = text.trim().to_ascii_lowercase();
        View::ALL.into_iter().find(|v| v.key() == t)
    }

    fn word(self) -> Word {
        match self {
            View::Prepare => W_PREPARE,
            View::Review => W_REVIEW,
            View::Run => W_RUN,
            View::Machine => W_MACHINE,
        }
    }

    fn glyph(self) -> Glyph {
        match self {
            View::Prepare => Glyph::Prepare,
            View::Review => Glyph::Review,
            View::Run => Glyph::RunView,
            View::Machine => Glyph::Mill,
        }
    }

    /// The arrangement of panels that goes with the view. The view of the machine uses the one of the run, which has the state and the hand control.
    pub fn workspace(self) -> &'static str {
        match self {
            View::Prepare => panels::WS_PREPARE,
            View::Review => panels::WS_REVIEW,
            View::Run | View::Machine => panels::WS_RUN,
        }
    }

    /// The view that goes with an arrangement chosen in the Window menu (the compact one is for a run).
    pub fn of_workspace(name: &str) -> View {
        if name == panels::WS_PREPARE {
            View::Prepare
        } else if name == panels::WS_REVIEW {
            View::Review
        } else {
            View::Run
        }
    }

    /// The panel that comes to the front when the view is chosen.
    pub fn front_panel(self) -> &'static str {
        match self {
            View::Prepare => pid::FILES,
            View::Review => pid::REPORT,
            View::Run => pid::JOB,
            View::Machine => pid::JOG,
        }
    }
}

/// What a button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Show(View),
    /// The same as an entry of the menus.
    Do(Cmd),
    /// Show a panel and bring it to the front.
    Panel(&'static str),
    /// Load one of the example programs that come with the program.
    Example(usize),
    Language(Lang),
    /// The colours of the program (`None`: the amethyst of PHOENIX-CNC).
    Colours(Option<ThemeId>),
    /// The list of what does not exist yet.
    NotYet,
}

/// The colour of the drawing of a button: each family has its own, so that it is found at a glance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tint {
    Plain,
    Accent,
    Amber,
    Green,
    Blue,
    Violet,
    Red,
}

/// A tall button with the words under the drawing, or a short one with the words beside it (two of them make a column).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Big,
    Small,
}

/// A button of the ribbon. One with entries in `menu` opens a list; the others do `act`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub label: Word,
    /// The longer words shown under the pointer.
    pub hint: Option<Word>,
    pub glyph: Glyph,
    pub tint: Tint,
    pub size: Size,
    pub act: Option<Act>,
    pub menu: Vec<(Word, Act)>,
    /// The main action of the view.
    pub primary: bool,
    /// In use now.
    pub on: bool,
}

/// A captioned group of buttons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub caption: Word,
    pub items: Vec<Item>,
}

/// What decides which buttons are there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Facts {
    pub view: View,
    /// The bar of buttons is on in the settings; with it off only the stop and the views stay.
    pub off: bool,
    pub has_program: bool,
    /// The window works on a project file of the suite.
    pub has_suite: bool,
    /// The machine is free: nothing runs and nothing is being sent.
    pub idle: bool,
    pub can_start: bool,
    /// A paused or held program can go on.
    pub resumable: bool,
    pub can_pause: bool,
    pub can_stop: bool,
    pub can_send: bool,
    /// The program is not at its first line.
    pub started: bool,
    pub can_undo: bool,
    pub has_line: bool,
    pub has_bookmarks: bool,
    pub alarm: bool,
    pub guard_stopped: bool,
    pub has_map: bool,
    pub corrected: bool,
    pub spindle_on: bool,
    pub coolant_on: bool,
    pub view_3d: bool,
    /// The view of the path was turned, moved or zoomed.
    pub view_moved: bool,
    /// The view is fitted to the program and not to the table.
    pub fit_program: bool,
}

fn big(word: Word, glyph: Glyph, tint: Tint, act: Act) -> Item {
    Item {
        label: word,
        hint: None,
        glyph,
        tint,
        size: Size::Big,
        act: Some(act),
        menu: Vec::new(),
        primary: false,
        on: false,
    }
}

fn small(word: Word, glyph: Glyph, tint: Tint, act: Act) -> Item {
    Item {
        size: Size::Small,
        ..big(word, glyph, tint, act)
    }
}

fn cmd(word: Word, glyph: Glyph, tint: Tint, c: Cmd) -> Item {
    big(word, glyph, tint, Act::Do(c))
}

fn cmd_small(word: Word, glyph: Glyph, tint: Tint, c: Cmd) -> Item {
    small(word, glyph, tint, Act::Do(c))
}

impl Item {
    fn hint(mut self, text: Word) -> Item {
        self.hint = Some(text);
        self
    }

    fn primary(mut self) -> Item {
        self.primary = true;
        self
    }

    fn on(mut self, on: bool) -> Item {
        self.on = on;
        self
    }

    fn list(mut self, entries: Vec<(Word, Act)>) -> Item {
        self.act = None;
        self.menu = entries;
        self
    }
}

fn group(caption: Word, items: Vec<Item>) -> Group {
    Group { caption, items }
}

/// The group of the four views.
fn views(now: View) -> Group {
    group(
        C_VIEWS,
        View::ALL
            .into_iter()
            .map(|v| {
                let tint = if v == now { Tint::Accent } else { Tint::Plain };
                big(v.word(), v.glyph(), tint, Act::Show(v)).on(v == now)
            })
            .collect(),
    )
}

/// The example programs that come with the program: their names and their text.
pub const EXAMPLES: [(Word, &str); 3] = [
    (
        W_EXAMPLE_SQUARE,
        include_str!("../../examples/01_square.nc"),
    ),
    (
        W_EXAMPLE_POCKET,
        include_str!("../../examples/02_frame_and_pocket.nc"),
    ),
    (
        W_EXAMPLE_SPIRAL,
        include_str!("../../examples/03_spiral.nc"),
    ),
];

/// Open a program, or one of the examples: what a view without a program needs first. Nothing is put in place of the program while the machine moves.
fn source_items(f: &Facts) -> Vec<Item> {
    if !f.idle {
        return Vec::new();
    }
    let open = cmd(
        W_OPEN,
        Glyph::OpenFile,
        Tint::Amber,
        Cmd::Std(eh3d_dock::menu::StdAction::Open),
    )
    .hint(t8(Text::McOpenGcode));
    let open = if f.has_program { open } else { open.primary() };
    let examples = big(W_EXAMPLES, Glyph::Example, Tint::Green, Act::NotYet).list(
        EXAMPLES
            .iter()
            .enumerate()
            .map(|(i, (name, _))| (*name, Act::Example(i)))
            .collect(),
    );
    vec![open, examples]
}

fn project_item(f: &Facts) -> Item {
    let mut entries: Vec<(Word, Act)> = Vec::new();
    let mut add = |word: Word, c: Cmd| entries.push((word, Act::Do(c)));
    if f.idle {
        add(W_PROJECT_OPEN, Cmd::SuiteOpen);
    }
    add(W_PROJECT_SAVE, Cmd::SuiteSave);
    add(W_PROJECT_SAVE_AS, Cmd::SuiteSaveAs);
    if f.has_suite {
        if f.idle {
            add(W_PROJECT_IMPORT, Cmd::SuiteImport);
            add(W_PROJECT_TAKE, Cmd::SuiteTake);
        }
        add(W_PROJECT_EXTRACT, Cmd::SuiteExtract);
        add(W_PROJECT_BRANCHES, Cmd::SuiteBranches);
    }
    entries.push((W_ATTACHMENTS, Act::Panel(pid::ATTACHMENTS)));
    big(W_PROJECT, Glyph::Project, Tint::Violet, Act::NotYet).list(entries)
}

fn prepare_groups(f: &Facts) -> Vec<Group> {
    use eh3d_dock::menu::StdAction;
    let mut files = source_items(f);
    if f.has_program {
        files.push(
            cmd_small(
                W_SAVE,
                Glyph::SaveFile,
                Tint::Blue,
                Cmd::Std(StdAction::Save),
            )
            .hint(t8(Text::McSaveGcode)),
        );
    }
    if f.idle {
        files.push(
            cmd_small(W_EDIT, Glyph::Edit, Tint::Blue, Cmd::EditProgram)
                .hint(t8(Text::McEditProgram)),
        );
    }
    if f.can_undo {
        files.push(cmd_small(
            W_UNDO,
            Glyph::Undo,
            Tint::Plain,
            Cmd::Std(StdAction::Undo),
        ));
    }
    if f.has_program && f.idle {
        files.push(
            cmd_small(W_CLEAR, Glyph::ClearAll, Tint::Red, Cmd::ClearProgram)
                .hint(t8(Text::McClearProgram)),
        );
    }
    let mut make = vec![
        cmd(W_IMPORT, Glyph::Import, Tint::Green, Cmd::ImportDrawing),
        big(
            W_WIZARDS,
            Glyph::Wand,
            Tint::Violet,
            Act::Panel(pid::WIZARDS),
        ),
    ];
    if f.has_program {
        make.push(cmd_small(W_POST, Glyph::Post, Tint::Blue, Cmd::Post));
        if f.idle {
            make.push(cmd_small(
                W_TRANSFORM,
                Glyph::Transform,
                Tint::Blue,
                Cmd::Transform,
            ));
        }
    }
    make.push(cmd_small(W_MACROS, Glyph::Macros, Tint::Plain, Cmd::Macros));
    let panel = |word, glyph, tint, id| small(word, glyph, tint, Act::Panel(id));
    let tools = vec![
        panel(W_TOOL_TABLE, Glyph::EndMill, Tint::Amber, pid::TOOL_TABLE),
        panel(
            W_TOOL_SETTER,
            Glyph::ToolSetter,
            Tint::Blue,
            pid::TOOLSETTER,
        ),
    ];
    vec![
        group(C_PROGRAM, files),
        group(C_MAKE, make),
        group(C_TOOLS, tools),
        group(C_SUITE, vec![project_item(f)]),
    ]
}

fn review_groups(f: &Facts) -> Vec<Group> {
    use eh3d_dock::menu::StdAction;
    if !f.has_program {
        return vec![group(C_PROGRAM, source_items(f))];
    }
    let checks = vec![
        cmd(W_CHECK, Glyph::Check, Tint::Green, Cmd::Check)
            .hint(w8(Msg::MenuCheck))
            .primary(),
        cmd(W_KEEP_OUT, Glyph::KeepOut, Tint::Red, Cmd::KeepOut).hint(w8(Msg::MenuKeepOut)),
        cmd(W_STATS, Glyph::Chart, Tint::Blue, Cmd::Stats).hint(w8(Msg::MenuStats)),
        cmd(
            W_REPORT,
            Glyph::Report,
            Tint::Amber,
            Cmd::Std(StdAction::Export),
        )
        .hint(w8(Msg::RepMenu)),
    ];
    let analyse = vec![
        cmd_small(W_TIME, Glyph::Clock, Tint::Blue, Cmd::LookAhead),
        cmd_small(W_STOCK, Glyph::Stock, Tint::Amber, Cmd::StockSim),
        cmd_small(W_FLAT, Glyph::Flat, Tint::Plain, Cmd::Flatten),
        small(
            W_PROBE_PANEL,
            Glyph::Probe,
            Tint::Violet,
            Act::Panel(pid::PROBE),
        ),
    ];
    let mut path = Vec::new();
    path.push(if f.view_3d {
        cmd(W_PLAN_VIEW, Glyph::PlanView, Tint::Accent, Cmd::ViewPlan)
    } else {
        cmd(W_3D_VIEW, Glyph::Cube, Tint::Accent, Cmd::View3d)
    });
    path.push(
        big(W_ANGLES, Glyph::Eye, Tint::Blue, Act::NotYet).list(vec![
            (w8(Msg::ViewTop), Act::Do(Cmd::ViewTop)),
            (w8(Msg::ViewFront), Act::Do(Cmd::ViewFront)),
            (w8(Msg::ViewSide), Act::Do(Cmd::ViewSide)),
            (w8(Msg::ViewIso), Act::Do(Cmd::ViewIso)),
        ]),
    );
    path.push(if f.fit_program {
        cmd_small(W_FIT_TABLE, Glyph::FitTable, Tint::Plain, Cmd::FitTable)
            .hint(t8(Text::McFitTable))
    } else {
        cmd_small(
            W_FIT_PROGRAM,
            Glyph::FitScreen,
            Tint::Plain,
            Cmd::FitProgram,
        )
        .hint(t8(Text::McFitProgram))
    });
    if f.view_moved {
        path.push(
            cmd_small(W_RESET_VIEW, Glyph::ResetView, Tint::Plain, Cmd::ResetView)
                .hint(t8(Text::ResetView)),
        );
    }
    let mut marks = vec![cmd_small(
        W_BOOKMARKS,
        Glyph::Bookmarks,
        Tint::Amber,
        Cmd::Bookmarks,
    )];
    if f.has_line {
        marks.push(cmd_small(
            W_MARK_LINE,
            Glyph::BookmarkAdd,
            Tint::Green,
            Cmd::BookmarkToggle,
        ));
    }
    if f.has_bookmarks {
        marks.push(cmd_small(
            W_NEXT_MARK,
            Glyph::BookmarkNext,
            Tint::Blue,
            Cmd::BookmarkNext,
        ));
        marks.push(cmd_small(
            W_PREVIOUS_MARK,
            Glyph::BookmarkPrev,
            Tint::Blue,
            Cmd::BookmarkPrevious,
        ));
    }
    vec![
        group(C_CHECK, checks),
        group(C_ANALYSE, analyse),
        group(C_PATH, path),
        group(C_BOOKMARKS, marks),
    ]
}

fn run_groups(f: &Facts) -> Vec<Group> {
    let mut run = Vec::new();
    // the same rules as the keys and the menus: what can be done now, and nothing else
    if f.can_start && f.has_program {
        let word = if f.resumable { W_RESUME } else { W_START };
        run.push(
            cmd(word, Glyph::Play, Tint::Green, Cmd::Start)
                .hint(t8(Text::Start))
                .primary(),
        );
    }
    if f.can_pause {
        run.push(
            cmd(W_PAUSE, Glyph::Pause, Tint::Amber, Cmd::Pause)
                .hint(t8(Text::Pause))
                .primary(),
        );
    }
    if f.can_stop {
        run.push(cmd(W_STOP, Glyph::Stop, Tint::Red, Cmd::Stop).hint(t8(Text::Stop)));
    }
    if f.has_program && f.idle && f.started {
        run.push(cmd(W_REWIND, Glyph::Rewind, Tint::Blue, Cmd::Rewind).hint(t8(Text::McRewind)));
    }
    if f.can_send {
        run.push(
            cmd(W_SEND, Glyph::Upload, Tint::Violet, Cmd::SendToServer)
                .hint(t8(Text::McSendServer)),
        );
    }
    let panel = |word, glyph, tint, id| small(word, glyph, tint, Act::Panel(id));
    let follow = vec![
        panel(W_STATE, Glyph::Axes, Tint::Green, pid::POSITION),
        panel(W_HAND, Glyph::Jog, Tint::Blue, pid::JOG),
        panel(W_PROGRAM_PANEL, Glyph::ProgramLines, Tint::Amber, pid::JOB),
        panel(W_CONSOLE, Glyph::Terminal, Tint::Plain, pid::CONSOLE),
        panel(W_QUEUE, Glyph::Queue, Tint::Violet, pid::FILES),
        cmd_small(W_SAVE_LOG, Glyph::LogOut, Tint::Plain, Cmd::LogExport)
            .hint(w8(Msg::MenuLogExport)),
    ];
    let mut out = vec![group(C_RUN, run), group(C_FOLLOW, follow)];
    if f.idle {
        out.insert(0, group(C_PROGRAM, source_items(f)));
    }
    out
}

/// What gets the machine out of a stop: only there while there is one.
fn recover_group(f: &Facts) -> Group {
    let mut items = Vec::new();
    if f.alarm {
        items.push(cmd(W_UNLOCK, Glyph::Unlock, Tint::Amber, Cmd::Unlock).hint(t8(Text::McUnlock)));
    }
    if f.guard_stopped {
        items.push(cmd(
            W_ALL_CLEAR,
            Glyph::Shield,
            Tint::Green,
            Cmd::ResetGuard,
        ));
    }
    group(C_RECOVER, items)
}

fn machine_groups(f: &Facts) -> Vec<Group> {
    let mut zero = Vec::new();
    let mut go = Vec::new();
    if f.idle {
        zero.push(cmd(W_HOME, Glyph::Home, Tint::Amber, Cmd::Home).hint(t8(Text::McHome)));
        zero.push(
            cmd_small(W_ZERO_XYZ, Glyph::ZeroAll, Tint::Green, Cmd::ZeroXyz)
                .hint(t8(Text::McZeroXyz)),
        );
        zero.push(
            cmd_small(W_ZERO_XY, Glyph::ZeroPlane, Tint::Green, Cmd::ZeroXy)
                .hint(t8(Text::McZeroXy)),
        );
        go.push(
            cmd_small(W_GO_XY, Glyph::GoZeroPlane, Tint::Blue, Cmd::GoZeroXy)
                .hint(t8(Text::McGoZeroXy)),
        );
        go.push(
            cmd_small(W_GO_Z, Glyph::GoZeroDepth, Tint::Blue, Cmd::GoZeroZ)
                .hint(t8(Text::McGoZeroZ)),
        );
        go.push(cmd_small(W_G28, Glyph::ParkOne, Tint::Violet, Cmd::GoG28).hint(t8(Text::McGoG28)));
        go.push(cmd_small(W_G30, Glyph::ParkTwo, Tint::Violet, Cmd::GoG30).hint(t8(Text::McGoG30)));
        go.push(
            big(W_STORE, Glyph::Pin, Tint::Plain, Act::NotYet).list(vec![
                (t8(Text::McSetG28), Act::Do(Cmd::SetG28)),
                (t8(Text::McSetG30), Act::Do(Cmd::SetG30)),
            ]),
        );
    }
    // the spindle and the coolant: while the machine moves the way to turn them off is always there
    let mut outputs = Vec::new();
    if f.spindle_on || !f.idle {
        outputs.push(
            cmd_small(W_SPINDLE_OFF, Glyph::SpindleOff, Tint::Red, Cmd::SpindleOff)
                .hint(t8(Text::McSpindleOff)),
        );
    } else {
        outputs.push(
            cmd_small(W_SPINDLE_ON, Glyph::SpindleOn, Tint::Green, Cmd::SpindleOn)
                .hint(t8(Text::McSpindleOn)),
        );
    }
    if f.coolant_on {
        outputs.push(
            cmd_small(W_COOLANT_OFF, Glyph::CoolantOff, Tint::Red, Cmd::CoolantOff)
                .hint(t8(Text::McCoolantOff)),
        );
    } else {
        outputs.push(
            cmd_small(W_COOLANT_ON, Glyph::CoolantOn, Tint::Blue, Cmd::CoolantOn)
                .hint(t8(Text::McCoolantOn)),
        );
    }
    let mut probe = Vec::new();
    if f.idle {
        probe.push(cmd_small(
            W_PROBE_Z,
            Glyph::Probe,
            Tint::Violet,
            Cmd::ProbeZ,
        ));
        probe.push(cmd_small(
            W_PROBE_GRID,
            Glyph::ProbeGrid,
            Tint::Violet,
            Cmd::ProbeGrid,
        ));
        if f.has_map && !f.corrected && f.has_program {
            probe.push(cmd_small(W_USE_MAP, Glyph::MapOn, Tint::Green, Cmd::UseMap));
        }
        if f.corrected {
            probe.push(cmd_small(
                W_DROP_MAP,
                Glyph::MapOff,
                Tint::Red,
                Cmd::DropMap,
            ));
        }
        probe.push(cmd_small(
            W_TOOL_SETTER,
            Glyph::ToolSetter,
            Tint::Blue,
            Cmd::ToolSetter,
        ));
    }
    let server = vec![
        cmd(W_SERVER, Glyph::Server, Tint::Green, Cmd::MachineOnServer).hint(w8(Msg::CncMenu)),
    ];
    vec![
        group(C_ZERO, zero),
        group(C_GO, go),
        group(C_OUTPUTS, outputs),
        group(C_PROBE, probe),
        group(C_SERVER, server),
    ]
}

/// The names of the languages, each in its own words.
fn language_entries() -> Vec<(Word, Act)> {
    Lang::ALL
        .into_iter()
        .map(|l| (Text8::same(l.native_name()), Act::Language(l)))
        .collect()
}

/// The colours: the amethyst of the program first, then the themes of the suite.
fn colour_entries() -> Vec<(Word, Act)> {
    let mut out = vec![(W_PHOENIX, Act::Colours(None))];
    out.extend(
        ThemeId::ALL
            .into_iter()
            .map(|id| (t8(id.text()), Act::Colours(Some(id)))),
    );
    out
}

/// The group every view ends with: the settings, what is not there yet, the language and the colours. The list of the keys stays in the Help menu and on F1.
fn window_group() -> Group {
    use eh3d_dock::menu::StdAction;
    group(
        C_WINDOW,
        vec![
            cmd_small(
                W_SETTINGS,
                Glyph::Sliders,
                Tint::Plain,
                Cmd::Std(StdAction::Preferences),
            )
            .hint(t8(Text::SettingsTitle)),
            small(W_NOT_YET, Glyph::NotYet, Tint::Plain, Act::NotYet),
            small(W_LANGUAGE, Glyph::Globe, Tint::Blue, Act::NotYet).list(language_entries()),
            small(W_COLOURS, Glyph::Palette, Tint::Accent, Act::NotYet).list(colour_entries()),
        ],
    )
}

/// The groups of the ribbon for what is going on: the four views, the way out of a stop when there is one, those of the view in use and the window. A group with nothing in it is
/// left out.
pub fn groups(f: &Facts) -> Vec<Group> {
    let mut out = vec![views(f.view), recover_group(f)];
    if !f.off {
        out.extend(match f.view {
            View::Prepare => prepare_groups(f),
            View::Review => review_groups(f),
            View::Run => run_groups(f),
            View::Machine => machine_groups(f),
        });
        out.push(window_group());
    }
    out.retain(|g| !g.items.is_empty());
    out
}

/// What is not in the program yet (`docs/NOT_YET.md`), in short words: it is listed in a window of its own, turned off.
pub const NOT_YET: [Word; 12] = [
    Text8([
        "First proof on a real machine",
        "Primera prueba en una máquina real",
        "Prima prova su una macchina reale",
        "Erster Nachweis an einer echten Maschine",
        "Premier essai sur une vraie machine",
        "Primeira prova numa máquina real",
        "在真实机器上的首次验证",
        "実機での最初の確認",
    ]),
    Text8([
        "Filling HPGL drawings in polygon mode",
        "Rellenar dibujos HPGL en modo polígono",
        "Riempire disegni HPGL in modalità poligono",
        "HPGL-Zeichnungen im Polygonmodus füllen",
        "Remplir les dessins HPGL en mode polygone",
        "Preencher desenhos HPGL em modo polígono",
        "填充多边形模式的 HPGL 图形",
        "ポリゴンモードの HPGL 図面の塗りつぶし",
    ]),
    Text8([
        "Script post-processor for a real controller",
        "Post-procesador en guion para un controlador real",
        "Post-processore a script per un controller reale",
        "Skript-Postprozessor für eine echte Steuerung",
        "Post-processeur en script pour un vrai contrôleur",
        "Pós-processador em script para um controlador real",
        "用于真实控制器的脚本后处理器",
        "実機コントローラー用のスクリプトポストプロセッサ",
    ]),
    Text8([
        "Controller of HYDRA-UMC and other families not driven yet",
        "Controlador de HYDRA-UMC y otras familias aún sin manejar",
        "Controller di HYDRA-UMC e altre famiglie non ancora gestite",
        "Steuerung von HYDRA-UMC und weitere, noch nicht unterstützte Familien",
        "Contrôleur de HYDRA-UMC et autres familles pas encore pilotées",
        "Controlador do HYDRA-UMC e outras famílias ainda não suportadas",
        "HYDRA-UMC 控制器及其他尚未支持的系列",
        "HYDRA-UMCのコントローラーなど未対応の系列",
    ]),
    Text8([
        "Drill and route in one job",
        "Taladrar y fresar en un mismo trabajo",
        "Forare e fresare in un unico lavoro",
        "Bohren und Fräsen in einem Auftrag",
        "Percer et détourer en un seul travail",
        "Furar e fresar num só trabalho",
        "在一个作业中钻孔和铣削",
        "穴あけと切削を1つのジョブで",
    ]),
    Text8([
        "Pendant or hand wheel",
        "Mando portátil o volante",
        "Pulsantiera o volantino",
        "Handbediengerät oder Handrad",
        "Boîtier portatif ou manivelle",
        "Comando portátil ou volante",
        "手持操作器或手轮",
        "ペンダントや手動パルサー",
    ]),
    Text8([
        "Find the edges and the centre of a part with the probe",
        "Buscar bordes y centro de una pieza con la sonda",
        "Trovare bordi e centro di un pezzo con il tastatore",
        "Kanten und Mitte eines Werkstücks antasten",
        "Trouver les bords et le centre d'une pièce au palpeur",
        "Encontrar os bordos e o centro de uma peça com o apalpador",
        "用探针寻找工件边缘和中心",
        "プローブで部品の端と中心を検出",
    ]),
    Text8([
        "Live camera of the machine",
        "Cámara de la máquina en directo",
        "Telecamera della macchina dal vivo",
        "Live-Kamera der Maschine",
        "Caméra de la machine en direct",
        "Câmara da máquina em direto",
        "机器实时相机",
        "機械のライブカメラ",
    ]),
    Text8([
        "Programs kept in the cloud",
        "Programas guardados en la nube",
        "Programmi conservati nel cloud",
        "Programme in der Cloud",
        "Programmes conservés dans le nuage",
        "Programas guardados na nuvem",
        "云端保存程序",
        "プログラムのクラウド保存",
    ]),
    Text8([
        "Canned cycles in the autolevel",
        "Ciclos fijos en el auto-nivelado",
        "Cicli fissi nell'autolivellamento",
        "Bohrzyklen in der Auto-Nivellierung",
        "Cycles fixes dans la mise à niveau automatique",
        "Ciclos fixos no nivelamento automático",
        "自动调平中的固定循环",
        "オートレベリングでの固定サイクル",
    ]),
    Text8([
        "G87, G88 and the taper of G76",
        "G87, G88 y la salida cónica de G76",
        "G87, G88 e la conicità di G76",
        "G87, G88 und der Kegel von G76",
        "G87, G88 et le cône de G76",
        "G87, G88 e o cone de G76",
        "G87、G88 和 G76 的锥度",
        "G87、G88 と G76 のテーパー",
    ]),
    Text8([
        "Macro calls (G65) and IF, WHILE, GOTO",
        "Llamadas de macro (G65) e IF, WHILE, GOTO",
        "Chiamate di macro (G65) e IF, WHILE, GOTO",
        "Makroaufrufe (G65) und IF, WHILE, GOTO",
        "Appels de macro (G65) et IF, WHILE, GOTO",
        "Chamadas de macro (G65) e IF, WHILE, GOTO",
        "宏调用（G65）与 IF、WHILE、GOTO",
        "マクロ呼び出し（G65）と IF、WHILE、GOTO",
    ]),
];

pub const W_NOT_YET_TITLE: Word = Text8([
    "Not available yet",
    "Aún no disponible",
    "Non ancora disponibile",
    "Noch nicht verfügbar",
    "Pas encore disponible",
    "Ainda não disponível",
    "尚未提供",
    "まだ利用できません",
]);
pub const W_NOT_YET_HINT: Word = Text8([
    "Planned and not in this version. Nothing here can be pressed.",
    "Previsto y todavía no incluido en esta versión. Nada de aquí se puede pulsar.",
    "Previsto ma non presente in questa versione. Nulla qui si può premere.",
    "Geplant, aber nicht in dieser Version. Nichts davon lässt sich anklicken.",
    "Prévu mais absent de cette version. Rien ici ne peut être activé.",
    "Previsto mas ainda não incluído nesta versão. Nada aqui pode ser premido.",
    "已列入计划,本版本尚未提供。此处按钮无法点击。",
    "予定されていますが、この版にはありません。ここは押せません。",
]);
pub const W_CLOSE: Word = Text8([
    "Close",
    "Cerrar",
    "Chiudi",
    "Schließen",
    "Fermer",
    "Fechar",
    "关闭",
    "閉じる",
]);

// the views
const W_PREPARE: Word = Text8([
    "Prepare",
    "Preparar",
    "Prepara",
    "Vorbereiten",
    "Préparer",
    "Preparar",
    "准备",
    "準備",
]);
const W_REVIEW: Word = Text8([
    "Review",
    "Revisar",
    "Controlla",
    "Prüfen",
    "Vérifier",
    "Rever",
    "检查",
    "確認",
]);
const W_RUN: Word = Text8([
    "Run",
    "Ejecutar",
    "Esegui",
    "Ausführen",
    "Exécuter",
    "Executar",
    "运行",
    "実行",
]);
const W_MACHINE: Word = Text8([
    "Machine", "Máquina", "Macchina", "Maschine", "Machine", "Máquina", "机器", "機械",
]);

// the captions of the groups
const C_VIEWS: Word = Text8([
    "Views",
    "Vistas",
    "Viste",
    "Ansichten",
    "Vues",
    "Vistas",
    "视图",
    "ビュー",
]);
const C_PROGRAM: Word = Text8([
    "Program",
    "Programa",
    "Programma",
    "Programm",
    "Programme",
    "Programa",
    "程序",
    "プログラム",
]);
const C_MAKE: Word = Text8([
    "Make and change",
    "Crear y cambiar",
    "Crea e modifica",
    "Erstellen und ändern",
    "Créer et modifier",
    "Criar e alterar",
    "生成与修改",
    "作成と変更",
]);
const C_TOOLS: Word = Text8([
    "Tools",
    "Herramientas",
    "Utensili",
    "Werkzeuge",
    "Outils",
    "Ferramentas",
    "刀具",
    "工具",
]);
const C_SUITE: Word = Text8([
    "Suite",
    "Suite",
    "Suite",
    "Suite",
    "Suite",
    "Suite",
    "套件",
    "スイート",
]);
const C_CHECK: Word = Text8([
    "Check",
    "Comprobar",
    "Verifica",
    "Kontrolle",
    "Contrôle",
    "Verificar",
    "校验",
    "検査",
]);
const C_ANALYSE: Word = Text8([
    "Analyse", "Analizar", "Analisi", "Analyse", "Analyse", "Analisar", "分析", "分析",
]);
const C_PATH: Word = Text8([
    "Path",
    "Recorrido",
    "Percorso",
    "Bahn",
    "Parcours",
    "Percurso",
    "路径",
    "経路",
]);
const C_BOOKMARKS: Word = Text8([
    "Bookmarks",
    "Marcadores",
    "Segnalibri",
    "Lesezeichen",
    "Signets",
    "Marcadores",
    "书签",
    "しおり",
]);
const C_RUN: Word = Text8([
    "Run the program",
    "Ejecutar el programa",
    "Esecuzione",
    "Programmlauf",
    "Exécution",
    "Executar o programa",
    "运行程序",
    "プログラム実行",
]);
const C_FOLLOW: Word = Text8([
    "Follow",
    "Seguimiento",
    "Controllo",
    "Verfolgen",
    "Suivi",
    "Acompanhar",
    "跟踪",
    "監視",
]);
const C_RECOVER: Word = Text8([
    "Recover",
    "Recuperar",
    "Ripristino",
    "Fortfahren",
    "Reprise",
    "Recuperar",
    "恢复",
    "復帰",
]);
const C_ZERO: Word = Text8([
    "Zero",
    "Ceros",
    "Zeri",
    "Nullpunkte",
    "Origines",
    "Zeros",
    "原点",
    "原点",
]);
const C_GO: Word = Text8([
    "Go to",
    "Ir a",
    "Vai a",
    "Anfahren",
    "Aller à",
    "Ir para",
    "移动到",
    "移動",
]);
const C_OUTPUTS: Word = Text8([
    "Spindle and coolant",
    "Husillo y refrigerante",
    "Mandrino e refrigerante",
    "Spindel und Kühlung",
    "Broche et arrosage",
    "Fuso e refrigeração",
    "主轴与冷却",
    "スピンドルと冷却",
]);
const C_PROBE: Word = Text8([
    "Probe",
    "Sonda",
    "Tastatore",
    "Taster",
    "Palpeur",
    "Apalpador",
    "探测",
    "プローブ",
]);
const C_SERVER: Word = Text8([
    "Server",
    "Servidor",
    "Server",
    "Server",
    "Serveur",
    "Servidor",
    "服务器",
    "サーバー",
]);
const C_WINDOW: Word = Text8([
    "Window",
    "Ventana",
    "Finestra",
    "Fenster",
    "Fenêtre",
    "Janela",
    "窗口",
    "ウィンドウ",
]);

// the buttons
const W_OPEN: Word = Text8([
    "Open", "Abrir", "Apri", "Öffnen", "Ouvrir", "Abrir", "打开", "開く",
]);
const W_EXAMPLES: Word = Text8([
    "Examples",
    "Ejemplos",
    "Esempi",
    "Beispiele",
    "Exemples",
    "Exemplos",
    "示例",
    "サンプル",
]);
const W_EXAMPLE_SQUARE: Word = Text8([
    "A square",
    "Un cuadrado",
    "Un quadrato",
    "Ein Quadrat",
    "Un carré",
    "Um quadrado",
    "正方形",
    "正方形",
]);
const W_EXAMPLE_POCKET: Word = Text8([
    "A frame and a pocket",
    "Un marco y un vaciado",
    "Una cornice e una tasca",
    "Rahmen und Tasche",
    "Un cadre et une poche",
    "Uma moldura e uma caixa",
    "外框与型腔",
    "枠とポケット",
]);
const W_EXAMPLE_SPIRAL: Word = Text8([
    "A spiral",
    "Una espiral",
    "Una spirale",
    "Eine Spirale",
    "Une spirale",
    "Uma espiral",
    "螺旋线",
    "らせん",
]);
const W_SAVE: Word = Text8([
    "Save",
    "Guardar",
    "Salva",
    "Speichern",
    "Enregistrer",
    "Guardar",
    "保存",
    "保存",
]);
const W_EDIT: Word = Text8([
    "Edit",
    "Editar",
    "Modifica",
    "Bearbeiten",
    "Modifier",
    "Editar",
    "编辑",
    "編集",
]);
const W_UNDO: Word = Text8([
    "Undo",
    "Deshacer",
    "Annulla",
    "Rückgängig",
    "Annuler",
    "Anular",
    "撤销",
    "元に戻す",
]);
const W_CLEAR: Word = Text8([
    "Clear", "Vaciar", "Svuota", "Leeren", "Vider", "Limpar", "清空", "消去",
]);
const W_IMPORT: Word = Text8([
    "Import drawing",
    "Importar dibujo",
    "Importa disegno",
    "Zeichnung importieren",
    "Importer un dessin",
    "Importar desenho",
    "导入图纸",
    "図面を取込",
]);
const W_WIZARDS: Word = Text8([
    "Wizards",
    "Asistentes",
    "Procedure",
    "Assistenten",
    "Assistants",
    "Assistentes",
    "向导",
    "ウィザード",
]);
const W_POST: Word = Text8([
    "Post-process",
    "Post-procesar",
    "Post-elabora",
    "Postprozess",
    "Post-traiter",
    "Pós-processar",
    "后处理",
    "ポスト処理",
]);
const W_TRANSFORM: Word = Text8([
    "Move and turn",
    "Mover y girar",
    "Sposta e ruota",
    "Verschieben, drehen",
    "Déplacer, tourner",
    "Mover e rodar",
    "移动旋转",
    "移動と回転",
]);
const W_MACROS: Word = Text8([
    "Macros",
    "Macros",
    "Macro",
    "Makros",
    "Macros",
    "Macros",
    "宏",
    "マクロ",
]);
const W_TOOL_TABLE: Word = Text8([
    "Tool table",
    "Tabla de fresas",
    "Tabella utensili",
    "Werkzeugtabelle",
    "Table d'outils",
    "Tabela de fresas",
    "刀具表",
    "工具表",
]);
const W_TOOL_SETTER: Word = Text8([
    "Tool setter",
    "Medir herramienta",
    "Presetting",
    "Werkzeugmessung",
    "Mesure d'outil",
    "Medir ferramenta",
    "对刀",
    "工具長測定",
]);
const W_ATTACHMENTS: Word = Text8([
    "Attachments",
    "Adjuntos",
    "Allegati",
    "Anhänge",
    "Pièces jointes",
    "Anexos",
    "附件",
    "添付",
]);
const W_PROJECT: Word = Text8([
    "Project",
    "Proyecto",
    "Progetto",
    "Projekt",
    "Projet",
    "Projeto",
    "项目",
    "プロジェクト",
]);
const W_PROJECT_OPEN: Word = Text8([
    "Open a project",
    "Abrir un proyecto",
    "Apri un progetto",
    "Projekt öffnen",
    "Ouvrir un projet",
    "Abrir um projeto",
    "打开项目",
    "プロジェクトを開く",
]);
const W_PROJECT_SAVE: Word = Text8([
    "Save the project",
    "Guardar el proyecto",
    "Salva il progetto",
    "Projekt speichern",
    "Enregistrer le projet",
    "Guardar o projeto",
    "保存项目",
    "プロジェクトを保存",
]);
const W_PROJECT_SAVE_AS: Word = Text8([
    "Save the project as...",
    "Guardar el proyecto como...",
    "Salva il progetto come...",
    "Projekt speichern unter...",
    "Enregistrer le projet sous...",
    "Guardar o projeto como...",
    "项目另存为...",
    "名前を付けて保存...",
]);
const W_PROJECT_IMPORT: Word = Text8([
    "Import a file into it",
    "Importarle un archivo",
    "Importa un file nel progetto",
    "Datei hineinimportieren",
    "Y importer un fichier",
    "Importar um ficheiro para o projeto",
    "向项目导入文件",
    "ファイルを取り込む",
]);
const W_PROJECT_TAKE: Word = Text8([
    "Take a file of another program",
    "Tomar un archivo de otro programa",
    "Prendi un file di un altro programma",
    "Datei eines anderen Programms übernehmen",
    "Reprendre un fichier d'un autre programme",
    "Usar um ficheiro de outro programa",
    "取用其他程序的文件",
    "他のプログラムのファイルを使う",
]);
const W_PROJECT_EXTRACT: Word = Text8([
    "Extract a branch",
    "Extraer una rama",
    "Estrai un ramo",
    "Zweig extrahieren",
    "Extraire une branche",
    "Extrair um ramo",
    "提取分支",
    "ブランチを取り出す",
]);
const W_PROJECT_BRANCHES: Word = Text8([
    "List the branches",
    "Ver las ramas",
    "Elenco dei rami",
    "Zweige anzeigen",
    "Voir les branches",
    "Ver os ramos",
    "查看分支",
    "ブランチ一覧",
]);
const W_CHECK: Word = Text8([
    "Check",
    "Comprobar",
    "Verifica",
    "Prüfen",
    "Vérifier",
    "Verificar",
    "校验",
    "検査",
]);
const W_KEEP_OUT: Word = Text8([
    "Keep-out zones",
    "Zonas prohibidas",
    "Zone vietate",
    "Sperrzonen",
    "Zones interdites",
    "Zonas interditas",
    "禁入区域",
    "禁止領域",
]);
const W_STATS: Word = Text8([
    "Statistics",
    "Estadísticas",
    "Statistiche",
    "Statistik",
    "Statistiques",
    "Estatísticas",
    "统计",
    "統計",
]);
const W_REPORT: Word = Text8([
    "Report",
    "Informe",
    "Rapporto",
    "Bericht",
    "Rapport",
    "Relatório",
    "报告",
    "レポート",
]);
const W_TIME: Word = Text8([
    "Time", "Tiempo", "Tempo", "Zeit", "Durée", "Tempo", "时间", "時間",
]);
const W_STOCK: Word = Text8([
    "Material",
    "Material",
    "Materiale",
    "Rohteil",
    "Matière",
    "Material",
    "毛坯",
    "素材",
]);
const W_FLAT: Word = Text8([
    "Plain lines",
    "Líneas planas",
    "Righe semplici",
    "Klartext",
    "Lignes à plat",
    "Linhas simples",
    "展开程序",
    "展開行",
]);
const W_PROBE_PANEL: Word = Text8([
    "Height map",
    "Mapa de alturas",
    "Mappa altezze",
    "Höhenkarte",
    "Carte des hauteurs",
    "Mapa de alturas",
    "高度图",
    "高さマップ",
]);
const W_PLAN_VIEW: Word = Text8([
    "Plan view",
    "Ver en planta",
    "Vista in pianta",
    "Draufsicht",
    "Vue en plan",
    "Vista em planta",
    "平面视图",
    "平面表示",
]);
const W_3D_VIEW: Word = Text8([
    "3D view",
    "Ver en 3D",
    "Vista 3D",
    "3D-Ansicht",
    "Vue 3D",
    "Vista 3D",
    "三维视图",
    "3D表示",
]);
const W_ANGLES: Word = Text8([
    "Angles",
    "Ángulos",
    "Angoli",
    "Blickwinkel",
    "Angles",
    "Ângulos",
    "视角",
    "視点",
]);
const W_FIT_TABLE: Word = Text8([
    "Fit table",
    "Ver la mesa",
    "Tutto il piano",
    "Tisch zeigen",
    "Voir la table",
    "Ver a mesa",
    "显示工作台",
    "テーブル全体",
]);
const W_FIT_PROGRAM: Word = Text8([
    "Fit program",
    "Ver el programa",
    "Tutto il programma",
    "Programm zeigen",
    "Voir le programme",
    "Ver o programa",
    "显示程序",
    "プログラム全体",
]);
const W_RESET_VIEW: Word = Text8([
    "Reset view",
    "Restablecer vista",
    "Ripristina vista",
    "Ansicht zurück",
    "Vue initiale",
    "Repor vista",
    "复位视图",
    "表示を戻す",
]);
const W_BOOKMARKS: Word = Text8([
    "List", "Lista", "Elenco", "Liste", "Liste", "Lista", "列表", "一覧",
]);
const W_MARK_LINE: Word = Text8([
    "Mark line",
    "Marcar línea",
    "Segna riga",
    "Zeile merken",
    "Marquer la ligne",
    "Marcar linha",
    "标记行",
    "行を登録",
]);
const W_NEXT_MARK: Word = Text8([
    "Next",
    "Siguiente",
    "Successivo",
    "Nächstes",
    "Suivant",
    "Seguinte",
    "下一个",
    "次へ",
]);
const W_PREVIOUS_MARK: Word = Text8([
    "Previous",
    "Anterior",
    "Precedente",
    "Voriges",
    "Précédent",
    "Anterior",
    "上一个",
    "前へ",
]);
const W_START: Word = Text8([
    "Start",
    "Iniciar",
    "Avvia",
    "Starten",
    "Démarrer",
    "Iniciar",
    "开始",
    "開始",
]);
const W_RESUME: Word = Text8([
    "Resume",
    "Continuar",
    "Riprendi",
    "Fortsetzen",
    "Reprendre",
    "Retomar",
    "继续",
    "再開",
]);
const W_PAUSE: Word = Text8([
    "Pause",
    "Pausa",
    "Pausa",
    "Pause",
    "Pause",
    "Pausa",
    "暂停",
    "一時停止",
]);
const W_STOP: Word = Text8([
    "Stop program",
    "Detener programa",
    "Ferma programma",
    "Programm stoppen",
    "Arrêter le programme",
    "Parar programa",
    "停止程序",
    "プログラム停止",
]);
const W_REWIND: Word = Text8([
    "Rewind",
    "Al principio",
    "Riavvolgi",
    "Zum Anfang",
    "Au début",
    "Ao início",
    "回到开头",
    "先頭へ",
]);
const W_SEND: Word = Text8([
    "Send to server",
    "Enviar al servidor",
    "Invia al server",
    "An Server senden",
    "Envoyer au serveur",
    "Enviar ao servidor",
    "发送到服务器",
    "サーバーへ送信",
]);
const W_STATE: Word = Text8([
    "Position",
    "Posición",
    "Posizione",
    "Position",
    "Position",
    "Posição",
    "位置",
    "位置",
]);
const W_HAND: Word = Text8([
    "Hand control",
    "Mando manual",
    "Comando manuale",
    "Handbetrieb",
    "Commande manuelle",
    "Comando manual",
    "手动控制",
    "手動操作",
]);
const W_PROGRAM_PANEL: Word = Text8([
    "Program",
    "Programa",
    "Programma",
    "Programm",
    "Programme",
    "Programa",
    "程序",
    "プログラム",
]);
const W_CONSOLE: Word = Text8([
    "Console",
    "Consola",
    "Console",
    "Konsole",
    "Console",
    "Consola",
    "控制台",
    "コンソール",
]);
const W_QUEUE: Word = Text8([
    "Queue",
    "Cola",
    "Coda",
    "Warteschlange",
    "File d'attente",
    "Fila",
    "队列",
    "待ち行列",
]);
const W_SAVE_LOG: Word = Text8([
    "Save log",
    "Guardar registro",
    "Salva registro",
    "Protokoll speichern",
    "Enregistrer le journal",
    "Guardar registo",
    "保存日志",
    "ログ保存",
]);
const W_UNLOCK: Word = Text8([
    "Unlock",
    "Desbloquear",
    "Sblocca",
    "Entsperren",
    "Déverrouiller",
    "Desbloquear",
    "解锁",
    "ロック解除",
]);
const W_ALL_CLEAR: Word = Text8([
    "Clear guard",
    "Rearmar guarda",
    "Riarma guardia",
    "Wächter quittieren",
    "Réarmer la garde",
    "Rearmar guarda",
    "解除保护停机",
    "監視を解除",
]);
pub const W_HOME: Word = Text8([
    "Home",
    "Referenciar",
    "Azzera assi",
    "Referenzfahrt",
    "Prise d'origine",
    "Referenciar",
    "回零",
    "原点復帰",
]);
pub const W_ZERO_XYZ: Word = Text8([
    "Zero XYZ",
    "Cero XYZ",
    "Zero XYZ",
    "XYZ nullen",
    "Zéro XYZ",
    "Zero XYZ",
    "XYZ 置零",
    "XYZ ゼロ",
]);
pub const W_ZERO_XY: Word = Text8([
    "Zero XY",
    "Cero XY",
    "Zero XY",
    "XY nullen",
    "Zéro XY",
    "Zero XY",
    "XY 置零",
    "XY ゼロ",
]);
pub const W_GO_XY: Word = Text8([
    "To XY zero",
    "Al cero XY",
    "A zero XY",
    "Zu XY-Null",
    "Au zéro XY",
    "Ao zero XY",
    "到 XY 零点",
    "XY原点へ",
]);
pub const W_GO_Z: Word = Text8([
    "To Z zero",
    "Al cero Z",
    "A zero Z",
    "Zu Z-Null",
    "Au zéro Z",
    "Ao zero Z",
    "到 Z 零点",
    "Z原点へ",
]);
pub const W_G28: Word = Text8([
    "To G28", "A G28", "A G28", "Zu G28", "Vers G28", "A G28", "到 G28", "G28へ",
]);
pub const W_G30: Word = Text8([
    "To G30", "A G30", "A G30", "Zu G30", "Vers G30", "A G30", "到 G30", "G30へ",
]);
const W_STORE: Word = Text8([
    "Store position",
    "Guardar posición",
    "Memorizza posizione",
    "Position merken",
    "Mémoriser la position",
    "Guardar posição",
    "存储位置",
    "位置を記憶",
]);
const W_SPINDLE_ON: Word = Text8([
    "Spindle on",
    "Encender husillo",
    "Avvia mandrino",
    "Spindel ein",
    "Broche marche",
    "Ligar fuso",
    "启动主轴",
    "スピンドルオン",
]);
const W_SPINDLE_OFF: Word = Text8([
    "Spindle off",
    "Parar husillo",
    "Ferma mandrino",
    "Spindel aus",
    "Broche arrêt",
    "Parar fuso",
    "停止主轴",
    "スピンドルオフ",
]);
const W_COOLANT_ON: Word = Text8([
    "Coolant on",
    "Abrir refrigerante",
    "Refrigerante on",
    "Kühlung ein",
    "Arrosage marche",
    "Ligar refrigeração",
    "开启冷却",
    "冷却オン",
]);
const W_COOLANT_OFF: Word = Text8([
    "Coolant off",
    "Cerrar refrigerante",
    "Refrigerante off",
    "Kühlung aus",
    "Arrosage arrêt",
    "Parar refrigeração",
    "关闭冷却",
    "冷却オフ",
]);
const W_PROBE_Z: Word = Text8([
    "Probe Z",
    "Palpar Z",
    "Tasta Z",
    "Z antasten",
    "Palper Z",
    "Apalpar Z",
    "探测 Z",
    "Z測定",
]);
const W_PROBE_GRID: Word = Text8([
    "Probe grid",
    "Palpar malla",
    "Tasta griglia",
    "Raster antasten",
    "Palper la grille",
    "Apalpar grelha",
    "网格探测",
    "格子測定",
]);
const W_USE_MAP: Word = Text8([
    "Use height map",
    "Usar mapa",
    "Usa mappa",
    "Karte anwenden",
    "Appliquer la carte",
    "Usar mapa",
    "应用高度图",
    "マップ適用",
]);
const W_DROP_MAP: Word = Text8([
    "Remove height map",
    "Quitar mapa",
    "Togli mappa",
    "Karte entfernen",
    "Retirer la carte",
    "Retirar mapa",
    "移除高度图",
    "マップ解除",
]);
const W_SERVER: Word = Text8([
    "Machine on server",
    "Máquina del servidor",
    "Macchina sul server",
    "Maschine am Server",
    "Machine du serveur",
    "Máquina no servidor",
    "服务器上的机器",
    "サーバーの機械",
]);
const W_SETTINGS: Word = Text8([
    "Settings",
    "Ajustes",
    "Impostazioni",
    "Einstellungen",
    "Réglages",
    "Definições",
    "设置",
    "設定",
]);
const W_LANGUAGE: Word = Text8([
    "Language", "Idioma", "Lingua", "Sprache", "Langue", "Idioma", "语言", "言語",
]);
const W_COLOURS: Word = Text8([
    "Colours", "Colores", "Colori", "Farben", "Couleurs", "Cores", "配色", "配色",
]);
const W_NOT_YET: Word = Text8([
    "Not yet",
    "Aún no",
    "Non ancora",
    "Noch nicht",
    "Pas encore",
    "Ainda não",
    "尚未提供",
    "未対応",
]);
pub const W_PHOENIX: Word = Text8::same("PHOENIX");

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything that can be true at once, so that every button that may ever be there is looked at.
    fn all_of(view: View) -> Vec<Facts> {
        let rich = Facts {
            view,
            has_program: true,
            has_suite: true,
            idle: true,
            can_start: true,
            can_send: true,
            started: true,
            can_undo: true,
            has_line: true,
            has_bookmarks: true,
            alarm: true,
            guard_stopped: true,
            has_map: true,
            view_moved: true,
            ..Facts::default()
        };
        let busy = Facts {
            view,
            has_program: true,
            can_pause: true,
            can_stop: true,
            spindle_on: true,
            coolant_on: true,
            corrected: true,
            view_3d: true,
            fit_program: true,
            ..Facts::default()
        };
        vec![
            rich,
            busy,
            Facts {
                view,
                idle: true,
                can_start: true,
                ..Facts::default()
            },
        ]
    }

    fn acts(groups: &[Group]) -> Vec<Act> {
        groups
            .iter()
            .flat_map(|g| &g.items)
            .flat_map(|i| i.act.into_iter().chain(i.menu.iter().map(|(_, a)| *a)))
            .collect()
    }

    #[test]
    fn every_button_has_words_in_the_eight_languages_and_something_to_do() {
        for view in View::ALL {
            for f in all_of(view) {
                for g in groups(&f) {
                    assert!(g.caption.0.iter().all(|w| !w.trim().is_empty()));
                    assert!(!g.items.is_empty());
                    for i in g.items {
                        assert!(i.label.0.iter().all(|w| !w.trim().is_empty()), "{i:?}");
                        assert!(i.act.is_some() || !i.menu.is_empty(), "{i:?}");
                        assert!(
                            i.menu
                                .iter()
                                .all(|(w, _)| w.0.iter().all(|w| !w.trim().is_empty())),
                            "{i:?}"
                        );
                    }
                }
            }
        }
        for line in NOT_YET {
            assert!(line.0.iter().all(|w| !w.trim().is_empty()));
        }
    }

    #[test]
    fn the_list_of_what_is_not_there_yet_has_a_line_for_each_idea_of_the_page() {
        let page = include_str!("../../docs/NOT_YET.md");
        // the rows of the table, without its head and the line under it
        let rows = page.lines().filter(|l| l.starts_with('|')).count() - 2;
        assert_eq!(NOT_YET.len(), rows);
    }

    /// The button that stands for "not yet" is the only one that opens the list; the others with that placeholder open their own list instead.
    #[test]
    fn only_one_button_opens_the_list_of_what_is_not_there_yet() {
        for view in View::ALL {
            let f = all_of(view)[0];
            let n = acts(&groups(&f))
                .into_iter()
                .filter(|a| *a == Act::NotYet)
                .count();
            assert_eq!(n, 1, "{view:?}");
        }
    }

    #[test]
    fn the_run_buttons_are_there_only_when_they_do_something() {
        let run = |f: Facts| -> Vec<Cmd> {
            acts(&groups(&Facts {
                view: View::Run,
                ..f
            }))
            .into_iter()
            .filter_map(|a| match a {
                Act::Do(c @ (Cmd::Start | Cmd::Pause | Cmd::Stop)) => Some(c),
                _ => None,
            })
            .collect()
        };
        // nothing loaded: nothing to start, pause or stop
        assert!(run(Facts {
            idle: true,
            can_start: true,
            ..Facts::default()
        })
        .is_empty());
        // a program that waits
        assert_eq!(
            run(Facts {
                has_program: true,
                idle: true,
                can_start: true,
                ..Facts::default()
            }),
            vec![Cmd::Start]
        );
        // running
        assert_eq!(
            run(Facts {
                has_program: true,
                can_pause: true,
                can_stop: true,
                ..Facts::default()
            }),
            vec![Cmd::Pause, Cmd::Stop]
        );
        // paused
        assert_eq!(
            run(Facts {
                has_program: true,
                can_start: true,
                resumable: true,
                can_stop: true,
                ..Facts::default()
            }),
            vec![Cmd::Start, Cmd::Stop]
        );
    }

    #[test]
    fn a_busy_machine_is_offered_no_move_and_no_other_program() {
        for view in View::ALL {
            let f = Facts {
                view,
                has_program: true,
                can_pause: true,
                can_stop: true,
                ..Facts::default()
            };
            for a in acts(&groups(&f)) {
                assert!(
                    !matches!(
                        a,
                        Act::Example(_)
                            | Act::Do(
                                Cmd::Home
                                    | Cmd::ZeroXyz
                                    | Cmd::ZeroXy
                                    | Cmd::GoZeroXy
                                    | Cmd::GoZeroZ
                                    | Cmd::GoG28
                                    | Cmd::GoG30
                                    | Cmd::SetG28
                                    | Cmd::SetG30
                                    | Cmd::ProbeZ
                                    | Cmd::ProbeGrid
                                    | Cmd::ToolSetter
                                    | Cmd::SpindleOn
                                    | Cmd::ClearProgram
                                    | Cmd::Transform
                                    | Cmd::SuiteOpen
                                    | Cmd::SuiteImport
                                    | Cmd::SuiteTake
                            )
                    ),
                    "{view:?}: {a:?}"
                );
            }
        }
    }

    #[test]
    fn the_way_out_of_a_stop_is_there_only_after_one_and_in_every_view() {
        for view in View::ALL {
            let quiet = acts(&groups(&Facts {
                view,
                idle: true,
                ..Facts::default()
            }));
            assert!(!quiet.contains(&Act::Do(Cmd::Unlock)));
            assert!(!quiet.contains(&Act::Do(Cmd::ResetGuard)));
            for off in [false, true] {
                let stopped = acts(&groups(&Facts {
                    view,
                    off,
                    alarm: true,
                    guard_stopped: true,
                    ..Facts::default()
                }));
                assert!(stopped.contains(&Act::Do(Cmd::Unlock)), "{view:?}");
                assert!(stopped.contains(&Act::Do(Cmd::ResetGuard)), "{view:?}");
            }
        }
    }

    #[test]
    fn the_views_have_their_names_and_arrangements() {
        for v in View::ALL {
            assert_eq!(View::from_key(v.key()), Some(v));
            assert!(panels::WORKSPACES.contains(&v.workspace()));
        }
        assert_eq!(View::from_key("nothing"), None);
        assert_eq!(View::of_workspace(panels::WS_COMPACT), View::Run);
    }

    #[test]
    fn the_examples_are_programs() {
        for (_, text) in EXAMPLES {
            assert!(
                !crate::gcode::toolpath(&text.lines().map(String::from).collect::<Vec<_>>())
                    .is_empty()
            );
        }
    }
}
