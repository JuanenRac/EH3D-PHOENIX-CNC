// =============================================================================
// EH3D-PHOENIX-CNC - src/gui/dockpanels.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The bodies of the panels of the docking window. The frame (`eh3d-dock`) gives each one the room of its group and calls it only for the tab on
//! show; a body must not assume its size. The things the panels decide are in `workflow` and `panels`, which have no window and are tested
//! there; here are only the widgets.

use super::*;
use crate::eh3dfile::Held;
use crate::import::FillChoices;
use crate::notes::Label;
use crate::paneltext::{fill, text, Pt};
use crate::progcheck::Level;
use crate::words::Msg;
use crate::workflow::{self, Imported};

/// The width from which the zeros stand beside the pad of the jog.
const JOG_SIDE_BY_SIDE: f32 = 400.0;

/// The words of the choice of the layer of a board, in the order of `ImportUi::layer`.
const LAYER_WORDS: [Pt; 4] = [
    Pt::ImportLayerAuto,
    Pt::ImportLayerIsolation,
    Pt::ImportLayerProfile,
    Pt::ImportLayerDrill,
];

/// The word of a kind of layer.
fn layer_word(kind: crate::pcb::Kind) -> Pt {
    match kind {
        crate::pcb::Kind::Isolation => Pt::ImportLayerIsolation,
        crate::pcb::Kind::Profile => Pt::ImportLayerProfile,
        crate::pcb::Kind::Drill => Pt::ImportLayerDrill,
    }
}

/// What the panel of the import holds between frames.
#[derive(Default)]
pub(super) struct ImportUi {
    /// The path of the drawing and the name (or path) of the post-processor, as typed.
    pub(super) path: String,
    pub(super) post: String,
    /// The layer a board file is cut as (0: what the file says, 1: isolation, 2: profile, 3: drill) and whether it is mirrored.
    pub(super) layer: usize,
    pub(super) mirror: bool,
    /// What reading the drawing gave: the program that cuts along it, or why it could not be read.
    pub(super) result: Option<Result<Imported, String>>,
    /// The drawing that was read last (not a board layer) and the choice made for single figures of it.
    pub(super) read: Option<Held>,
    pub(super) choices: FillChoices,
    /// The drawing a project came with: it is read from here when the path names it and no file does.
    pub(super) held: Option<Held>,
    /// The drawing the program of the window was made from, for the project.
    pub(super) used: Option<Used>,
}

/// A drawing that was used as the program: the number of that program, the drawing and the choice of its figures.
pub(super) struct Used {
    pub(super) program: u64,
    pub(super) drawing: Held,
    pub(super) figures: FillChoices,
}

/// The program, the map, the limits and the language a preview of the autolevel was made with.
#[derive(PartialEq)]
pub(super) struct AutolevelKey {
    program: u64,
    map: crate::heightmap::HeightMap,
    cfg: crate::motioncfg::AutolevelCfg,
    lang: &'static str,
}

/// The last preview of the autolevel: what it said and whether the correction can be made.
pub(super) struct AutolevelSeen {
    key: AutolevelKey,
    said: String,
    good: bool,
}

/// What the panel of the tool setter holds between frames.
pub(super) struct SetterUi {
    /// The number of the tool in the spindle (the line of the table the length goes to).
    pub(super) tool: u32,
    /// The operator said the setter is there and clear; it holds for one measure only.
    pub(super) confirmed: bool,
    /// What happened the last time the length was written (or why it was not).
    pub(super) message: Option<String>,
}

/// What the panel of the wizards holds between frames.
#[derive(Default)]
pub(super) struct WizardUi {
    /// The wizard that is chosen.
    pub(super) kind: crate::wizard::Kind,
    /// The operator said they looked at the program; it holds for one loading only.
    pub(super) confirmed: bool,
    /// The program of the chosen wizard, made again only when its numbers change.
    pub(super) cache: crate::wizard::Cache,
}

impl Default for SetterUi {
    fn default() -> Self {
        SetterUi {
            tool: 1,
            confirmed: false,
            message: None,
        }
    }
}

impl App {
    /// A word of this part of the window in the language of the window.
    fn pt(&self, w: Pt) -> &'static str {
        text(self.lang.code(), w)
    }

    fn heading(&self, ui: &mut egui::Ui, s: &str) {
        ui.label(RichText::new(s.to_uppercase()).color(col(self.theme.accent)));
    }

    /// The machine is free: nothing runs and nothing is being sent.
    pub(super) fn machine_idle(&self) -> bool {
        !self.session.running && !self.session.busy() && !self.server_busy()
    }

    // ------------------------------------------------------------------------------------------------------------ the attachments

    /// The attachments of the project of the window; what it writes is read again by the window.
    pub(super) fn panel_attachments(&mut self, ui: &mut egui::Ui) {
        let file = self.suite.file.clone();
        if self.attachments.show(ui, file.as_deref(), self.lang.code()) {
            self.suite_refresh();
        }
    }

    // ------------------------------------------------------------------------------------------------------------ the state of the machine

    /// The position, the speeds, the codes in force and the guard of the controller.
    pub(super) fn panel_position(&mut self, ui: &mut egui::Ui) {
        let compact = ui.available_height() < COMPACT_STATE_BELOW;
        egui::ScrollArea::vertical()
            .id_salt("positionscroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.position_block(ui, compact);
                ui.add_space(4.0);
                self.speed_rows(ui, compact);
                ui.add_space(4.0);
                self.info_block(ui, compact);
                ui.separator();
                self.guard_row(ui);
                self.sim_row(ui);
            });
    }

    /// Whether the guard watches the controller, and the all clear when it stopped the machine.
    fn guard_row(&mut self, ui: &mut egui::Ui) {
        match (&self.guard, self.guard_trip) {
            (None, _) => {
                ui.label(RichText::new(self.pt(Pt::GuardOff)).color(col(self.theme.dim)));
            }
            (Some(_), None) => {
                ui.label(RichText::new(self.pt(Pt::GuardWatching)).color(col(self.theme.ok)));
            }
            (Some(g), Some(trip)) => {
                ui.label(
                    RichText::new(self.pt(Pt::GuardStopped))
                        .strong()
                        .color(col(self.theme.danger)),
                );
                ui.label(crate::guard::trip_text(trip, self.lang.code()));
                if ui.button(self.pt(Pt::GuardReset)).clicked() {
                    g.reset();
                }
            }
        }
    }

    // ------------------------------------------------------------------------------------------------------------ the hand control

    /// The jog: the step and the speed, the buttons of the axes, and (when the settings show them) the zeros and stored positions: beside the pad when the panel is wide, under it
    /// when it is not, so that no button is cut.
    pub(super) fn panel_jog(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("jogscroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if !self.settings.show_buttons {
                    self.jog_block(ui);
                } else if ui.available_width() >= JOG_SIDE_BY_SIDE {
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| self.zero_buttons(ui));
                        ui.separator();
                        ui.vertical(|ui| self.jog_block(ui));
                    });
                } else {
                    self.jog_block(ui);
                    ui.separator();
                    ui.horizontal_wrapped(|ui| self.zero_buttons(ui));
                }
            });
    }

    // ------------------------------------------------------------------------------------------------------------ the files and the program

    /// The box follows the file of the program when that file changes. What is typed in it names nothing until Open is pressed, so the
    /// editor, the marks and the reports stay on the file the program came from.
    fn follow_path_box(&mut self) {
        if self.path_box_of != self.path {
            self.path_box.clone_from(&self.path);
            self.path_box_of.clone_from(&self.path);
        }
    }

    /// The file that is loaded, the recent ones and the queue.
    pub(super) fn panel_files(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("filesscroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.heading(ui, self.t(Text::McProgram));
                // the button goes under the box, and is there once a name was typed
                let room = (ui.available_width() - 8.0).clamp(80.0, 900.0);
                self.follow_path_box();
                clipmenu::text_box(
                    ui,
                    egui::TextEdit::singleline(&mut self.path_box)
                        .desired_width(room)
                        .hint_text("job.nc"),
                );
                if !self.path_box.is_empty()
                    && ribbonui::panel_button(
                        ui,
                        glyphs::Glyph::OpenFile,
                        ribbon::Tint::Amber,
                        self.t(Text::McOpenGcode),
                    )
                {
                    let p = PathBuf::from(self.path_box.clone());
                    self.open(&p);
                }
                let recent: Vec<String> = self
                    .settings
                    .recent
                    .iter()
                    .filter(|p| Path::new(p.as_str()).exists())
                    .cloned()
                    .collect();
                if !recent.is_empty() {
                    ui.add_space(4.0);
                    self.heading(ui, self.t(Text::Recent));
                    for p in &recent {
                        let name = Path::new(p)
                            .file_name()
                            .map_or_else(|| p.clone(), |n| n.to_string_lossy().to_string());
                        if ui.link(name).on_hover_text(p).clicked() {
                            let p = PathBuf::from(p);
                            self.open(&p);
                        }
                    }
                }
                self.queue_panel(ui);
            });
    }

    /// The run (start, pause, stop, send to the server), where the program is, and its lines.
    pub(super) fn panel_job(&mut self, ui: &mut egui::Ui) {
        // only what can be done now; a button goes to a further row, whole, when its words do not fit in the panel
        ui.horizontal_wrapped(|ui| {
            use glyphs::Glyph;
            use ribbon::Tint;
            let has_program = !self.session.program.is_empty();
            if self.can_start()
                && has_program
                && ribbonui::panel_button(ui, Glyph::Play, Tint::Green, self.t(Text::Start))
            {
                self.request_start();
            }
            if self.can_pause()
                && ribbonui::panel_button_hint(
                    ui,
                    Glyph::Pause,
                    Tint::Amber,
                    self.t(Text::Pause),
                    self.w(crate::words::Msg::PauseFamilies),
                )
            {
                self.program_pause();
            }
            if self.can_stop()
                && ribbonui::panel_button_hint(
                    ui,
                    Glyph::Stop,
                    Tint::Red,
                    self.t(Text::Stop),
                    self.w(crate::words::Msg::StopFamilies),
                )
            {
                self.program_stop();
            }
            if self.can_send_to_server()
                && ribbonui::panel_button(
                    ui,
                    Glyph::Upload,
                    Tint::Violet,
                    self.t(Text::McSendServer),
                )
            {
                self.request_send();
            }
        });
        ui.label(format!(
            "{} {} / {}",
            self.t(Text::McLine),
            self.program_line(),
            self.session.program.len()
        ));
        if let Some(left) = self.time_left_text() {
            ui.label(RichText::new(left).color(col(self.theme.dim)));
        }
        ui.separator();
        let next = self.program_line();
        let running = self.session.running || self.server_busy();
        let (focus, scroll_to_focus) = (self.focus_line, self.focus_scroll);
        let mut scrolled = false;
        let mut clicked: Option<usize> = None;
        let mut double_clicked: Option<usize> = None;
        egui::ScrollArea::vertical()
            .id_salt("program")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (n, line) in self.session.program.iter().enumerate() {
                    let current = running && n == next;
                    let marked = focus == Some(n);
                    // a bookmarked line has a star after its number
                    let star = if self.bookmarks.contains(n) { '*' } else { ' ' };
                    let text = RichText::new(format!("{:>4}{star} {line}", n + 1)).monospace();
                    let text = if n < next {
                        text.color(col(self.theme.ok))
                    } else if current {
                        text.color(col(self.theme.accent)).strong()
                    } else {
                        text.color(col(self.theme.dim))
                    };
                    // a line that a window asked to show is marked until another one is
                    let text = if marked {
                        text.strong()
                            .background_color(alpha(col(self.theme.accent), 70))
                    } else {
                        text
                    };
                    let r = ui.add(egui::Label::new(text).sense(egui::Sense::click()));
                    if r.double_clicked() {
                        double_clicked = Some(n);
                    } else if r.clicked() {
                        clicked = Some(n);
                    }
                    if current {
                        r.scroll_to_me(None);
                    } else if marked && scroll_to_focus {
                        r.scroll_to_me(None);
                        scrolled = true;
                    }
                }
            });
        if scrolled {
            self.focus_scroll = false;
        }
        // a click selects a line and a double click bookmarks it
        if let Some(n) = double_clicked {
            self.focus_line = Some(n);
            self.bookmarks.toggle(n);
        } else if let Some(n) = clicked {
            self.focus_line = Some(n);
        }
    }

    // ------------------------------------------------------------------------------------------------------------ the console

    /// The line of commands of the operator and the log of the session.
    pub(super) fn panel_console(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(self.t(Text::McMdi));
            // Tab finishes the code being typed (`complete`), only while the box has the keyboard
            let id = egui::Id::unique("command-box");
            let completed = ui.memory(|m| m.has_focus(id))
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab))
                && self.complete_command();
            let r = clipmenu::text_box(
                ui,
                egui::TextEdit::singleline(&mut self.mdi)
                    .id(id)
                    .desired_width((ui.available_width() - 130.0).clamp(60.0, 600.0))
                    .font(egui::TextStyle::Monospace)
                    .hint_text("G0 X10 Y10"),
            );
            if completed {
                // the cursor goes to the end of the text that was finished
                if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
                    let end = egui::text::CCursor::new(self.mdi.chars().count());
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::one(end)));
                    state.store(ui.ctx(), id);
                }
            } else if r.changed() {
                self.mdi_options.clear();
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let send = ribbonui::panel_button(
                ui,
                glyphs::Glyph::SendLine,
                ribbon::Tint::Accent,
                self.t(Text::McSend),
            );
            if send || enter {
                let line = std::mem::take(&mut self.mdi);
                self.mdi_options.clear();
                self.session.mdi(&line);
                r.request_focus();
            }
            if !self.mdi_options.is_empty() {
                ui.label(
                    RichText::new(self.mdi_options.join("  "))
                        .monospace()
                        .color(col(self.theme.dim)),
                );
            }
        });
        ui.separator();
        ui.label(RichText::new(self.t(Text::McLog).to_uppercase()).color(col(self.theme.dim)));
        egui::ScrollArea::vertical()
            .id_salt("log")
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for l in &self.session.log {
                    let c = if l.contains(':') && !l.starts_with('>') {
                        col(self.theme.warn)
                    } else {
                        col(self.theme.dim)
                    };
                    ui.label(RichText::new(l).monospace().color(c));
                }
            });
    }

    // ------------------------------------------------------------------------------------------------------------ the tools and the tool setter

    /// The table of tools of the operator (read-only: it is a text file the operator keeps).
    pub(super) fn panel_tool_table(&mut self, ui: &mut egui::Ui) {
        let table = self.settings.tuning.tools.clone();
        let path = crate::tools::table_path(&self.settings_path);
        egui::ScrollArea::vertical()
            .id_salt("toolsscroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if table.tools.is_empty() {
                    ui.label(
                        RichText::new(fill(
                            self.lang.code(),
                            Pt::ToolsEmpty,
                            &[path.display().to_string()],
                        ))
                        .color(col(self.theme.dim)),
                    );
                }
                for t in &table.tools {
                    let length = if t.length_mm != 0.0 {
                        format!("  L {:.3} mm", t.length_mm)
                    } else {
                        String::new()
                    };
                    ui.label(
                        RichText::new(format!(
                            "T{:<3} {}  {:.3} mm{}",
                            t.number, t.name, t.diameter_mm, length
                        ))
                        .monospace(),
                    );
                }
                ui.add_space(6.0);
                if ui.button(self.pt(Pt::ToolsReload)).clicked() {
                    self.apply_settings();
                }
            });
    }

    /// The tool setter: the numbers of the cycle, the operator's confirmation, the measure and the write into the table.
    pub(super) fn panel_toolsetter(&mut self, ui: &mut egui::Ui) {
        let cfg = self.motion.setter;
        let idle = self.machine_idle();
        let has_probe = self.session.has_probe();
        egui::ScrollArea::vertical()
            .id_salt("setterscroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "X {} Y {}  Z {}  ({} mm, {} mm/min)",
                        cfg.x_mm, cfg.y_mm, cfg.start_z_mm, cfg.max_travel_mm, cfg.feed_mm_min
                    ))
                    .monospace()
                    .color(col(self.theme.dim)),
                );
                ui.label(RichText::new(self.pt(Pt::SetterDisabled)).color(col(self.theme.dim)));
                ui.horizontal(|ui| {
                    ui.label(self.pt(Pt::SetterTool));
                    ui.add(egui::DragValue::new(&mut self.setter_ui.tool).range(1..=255));
                });
                if cfg.confirm {
                    let confirm = self.pt(Pt::SetterConfirm);
                    ui.checkbox(&mut self.setter_ui.confirmed, confirm);
                }
                let can = workflow::can_measure(&cfg, self.setter_ui.confirmed, idle, has_probe);
                if ui
                    .add_enabled(can, egui::Button::new(self.pt(Pt::SetterMeasure)))
                    .clicked()
                {
                    // the confirmation holds for this measure only
                    self.setter_ui.confirmed = false;
                    self.setter_ui.message = None;
                    let _ = self.session.measure_tool(&cfg, true);
                }
                if let Some(length) = self.session.setter_length {
                    ui.separator();
                    ui.label(
                        RichText::new(fill(
                            self.lang.code(),
                            Pt::SetterLength,
                            &[format!("{length:.3}")],
                        ))
                        .strong(),
                    );
                    ui.horizontal(|ui| {
                        if ui.button(self.pt(Pt::SetterWrite)).clicked() {
                            self.write_setter_length(length);
                        }
                        if ui.button(self.pt(Pt::SetterDrop)).clicked() {
                            self.session.setter_length = None;
                        }
                    });
                }
                if let Some(m) = &self.setter_ui.message {
                    ui.label(RichText::new(m).color(col(self.theme.warn)));
                }
            });
    }

    /// Writes the length that was measured into the line of the tool in the table of tools, after the operator pressed the button.
    fn write_setter_length(&mut self, length: f64) {
        let tool = self.setter_ui.tool;
        let lang = self.lang.code();
        self.setter_ui.message = Some(
            match workflow::write_tool_length(&self.settings_path, tool, length) {
                Ok(()) => {
                    self.session.setter_length = None;
                    // the table is read again, so the panel and the checks see the new length
                    self.apply_settings();
                    fill(
                        lang,
                        Pt::SetterWritten,
                        &[tool.to_string(), format!("{length:.3}")],
                    )
                }
                Err(workflow::WriteError::NoTool) => text(lang, Pt::SetterNoTool).to_string(),
                Err(workflow::WriteError::NoTable) => fill(
                    lang,
                    Pt::SetterNoTable,
                    &[crate::tools::table_path(&self.settings_path)
                        .display()
                        .to_string()],
                ),
                Err(workflow::WriteError::Length) => text(lang, Pt::SetterBadLength).to_string(),
                Err(workflow::WriteError::Refused(code)) => fill(
                    lang,
                    Pt::SetterWriteFailed,
                    &[crate::problem::refusal(
                        &crate::tools::table_path(&self.settings_path),
                        code,
                        lang,
                    )],
                ),
                Err(workflow::WriteError::Other(e)) => fill(lang, Pt::SetterWriteFailed, &[e]),
            },
        );
    }

    // ------------------------------------------------------------------------------------------------------------ the probe and the height map

    /// The probe cycles, the height map and the files of the map.
    pub(super) fn panel_probe(&mut self, ui: &mut egui::Ui) {
        use probe::{word, Ask, W};
        let idle = self.machine_idle();
        egui::ScrollArea::vertical()
            .id_salt("probescroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if ui
                    .add_enabled(idle, egui::Button::new(word(self.lang, W::MenuZ)))
                    .clicked()
                {
                    self.win = Some(Win::Probe(Ask::Z));
                }
                if ui
                    .add_enabled(idle, egui::Button::new(word(self.lang, W::MenuGrid)))
                    .clicked()
                {
                    if let Some(ask) = self.grid_ask() {
                        self.win = Some(Win::Probe(ask));
                    }
                }
                ui.separator();
                let span = self.session.height_map.as_ref().map(|m| m.span());
                match span {
                    Some((lo, hi)) => {
                        ui.label(fill(
                            self.lang.code(),
                            Pt::ProbeMap,
                            &[format!("{lo:.3}"), format!("{hi:.3}")],
                        ));
                    }
                    None => {
                        ui.label(RichText::new(self.pt(Pt::ProbeNoMap)).color(col(self.theme.dim)));
                    }
                }
                if self.session.corrected() {
                    ui.label(RichText::new(self.pt(Pt::ProbeCorrected)).color(col(self.theme.ok)));
                }
                let can_use = idle
                    && span.is_some()
                    && !self.session.corrected()
                    && !self.session.program.is_empty();
                if ui
                    .add_enabled(can_use, egui::Button::new(word(self.lang, W::MenuUseMap)))
                    .clicked()
                {
                    self.use_height_map();
                }
                if ui
                    .add_enabled(
                        idle && self.session.corrected(),
                        egui::Button::new(word(self.lang, W::MenuDropMap)),
                    )
                    .clicked()
                    && self.session.drop_height_correction()
                {
                    self.refresh_path();
                }
                ui.separator();
                self.autolevel_rows(ui, idle);
                ui.separator();
                self.map_files_menu(ui);
            });
    }

    /// The autolevel of the motion file in the panel of the probe: what the map covers, a preview that says what the correction would do (or
    /// why it refuses) and the button that makes it. Nothing is sent to the machine; "Undo the height correction" puts the program back.
    fn autolevel_rows(&mut self, ui: &mut egui::Ui, idle: bool) {
        self.heading(ui, self.pt(Pt::AutoTitle));
        let Some(map) = self.session.height_map.as_ref() else {
            ui.label(RichText::new(self.pt(Pt::ProbeNoMap)).color(col(self.theme.dim)));
            return;
        };
        let area = map.area();
        ui.label(fill(
            self.lang.code(),
            Pt::AutoMap,
            &[
                map.nx.to_string(),
                map.ny.to_string(),
                crate::heightmap::num(area[2] - area[0]),
                crate::heightmap::num(area[3] - area[1]),
            ],
        ));
        let ready = idle && !self.session.corrected() && !self.session.program.is_empty();
        if ui
            .add_enabled(ready, egui::Button::new(self.pt(Pt::AutoPreview)))
            .clicked()
        {
            self.autolevel_preview();
        }
        // a report of another program, map, limits or language is not shown
        let key = self.autolevel_key();
        let shown = self
            .autolevel_seen
            .as_ref()
            .filter(|seen| Some(&seen.key) == key.as_ref());
        let good = shown.is_some_and(|seen| seen.good);
        if let Some(seen) = shown {
            let tint = if seen.good {
                self.theme.ok
            } else {
                self.theme.warn
            };
            ui.colored_label(col(tint), &seen.said);
        }
        if ui
            .add_enabled(ready && good, egui::Button::new(self.pt(Pt::AutoApply)))
            .clicked()
            && self.session.apply_autolevel(&self.motion.autolevel)
        {
            self.autolevel_seen = None;
            self.refresh_path();
        }
    }

    /// What a preview of the autolevel was made of.
    fn autolevel_key(&self) -> Option<AutolevelKey> {
        self.autolevel_seen.as_ref()?;
        Some(AutolevelKey {
            program: workflow::program_key(&self.session.program),
            map: self.session.height_map.clone()?,
            cfg: self.motion.autolevel,
            lang: self.lang.code(),
        })
    }

    /// Works out the autolevel of the program that is loaded and keeps what it says; the program is not changed.
    fn autolevel_preview(&mut self) {
        let Some(map) = self.session.height_map.clone() else {
            return;
        };
        let lang = self.lang.code();
        let cfg = self.motion.autolevel;
        let (said, good) = match crate::autolevel::level(&map, &self.session.program, &cfg) {
            Ok(done) => (done.report(lang, &|line| line), true),
            Err(e) => (e.text(lang), false),
        };
        self.autolevel_seen = Some(AutolevelSeen {
            key: AutolevelKey {
                program: workflow::program_key(&self.session.program),
                map,
                cfg,
                lang,
            },
            said,
            good,
        });
    }

    // ------------------------------------------------------------------------------------------------------------ the import

    /// A drawing (HPGL, DXF or SVG) read and turned into a program, with the post-processor, and the choice to use it as the program.
    pub(super) fn panel_import(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("importscroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.label(self.pt(Pt::ImportFile));
                let room = (ui.available_width() - 20.0).clamp(120.0, 900.0);
                clipmenu::text_box(
                    ui,
                    egui::TextEdit::singleline(&mut self.import_ui.path)
                        .desired_width(room)
                        .hint_text("drawing.svg"),
                );
                ui.label(self.pt(Pt::ImportPost));
                clipmenu::text_box(
                    ui,
                    egui::TextEdit::singleline(&mut self.import_ui.post)
                        .desired_width(room)
                        .hint_text("shop"),
                );
                ui.label(self.pt(Pt::ImportLayer));
                let layers = LAYER_WORDS.map(|w| self.pt(w));
                let chosen = layers[self.import_ui.layer.min(layers.len() - 1)];
                egui::ComboBox::from_id_salt("importlayer")
                    .selected_text(chosen)
                    .show_ui(ui, |ui| {
                        for (i, name) in layers.iter().enumerate() {
                            ui.selectable_value(&mut self.import_ui.layer, i, *name);
                        }
                    });
                let mirror = self.pt(Pt::ImportMirror);
                ui.checkbox(&mut self.import_ui.mirror, mirror);
                ui.label(RichText::new(self.pt(Pt::ImportCfgNote)).color(col(self.theme.dim)));
                if ui.button(self.pt(Pt::ImportRead)).clicked() {
                    self.read_drawing();
                }
                ui.separator();
                match &self.import_ui.result {
                    None => {
                        ui.label(RichText::new(self.pt(Pt::ImportNone)).color(col(self.theme.dim)));
                    }
                    Some(Err(why)) => {
                        ui.label(RichText::new(why).color(col(self.theme.danger)));
                    }
                    Some(Ok(got)) => {
                        ui.label(fill(
                            self.lang.code(),
                            Pt::ImportSize,
                            &[
                                format!("{:.2}", got.size_mm.0),
                                format!("{:.2}", got.size_mm.1),
                            ],
                        ));
                        ui.label(format!(
                            "{}: {}   {}: {}",
                            Label::Paths.text(self.lang.code()),
                            got.paths,
                            Label::Lines.text(self.lang.code()),
                            got.lines.len()
                        ));
                        if let Some(b) = &got.board {
                            let kind = self.pt(layer_word(b.kind));
                            ui.label(fill(
                                self.lang.code(),
                                Pt::ImportBoard,
                                &[kind.to_string(), b.cuts.to_string(), b.tools.to_string()],
                            ));
                        }
                        for n in &got.notes {
                            ui.label(RichText::new(n).color(col(self.theme.warn)));
                        }
                    }
                }
                self.figure_choices(ui);
                let ready = matches!(&self.import_ui.result, Some(Ok(_)));
                if ui
                    .add_enabled(
                        ready && self.machine_idle(),
                        egui::Button::new(self.pt(Pt::ImportUse)),
                    )
                    .clicked()
                {
                    self.use_drawing();
                }
            });
    }

    /// The closed shapes of the drawing that was read, each with its choice: the outline only, or the inside cleared too. A change
    /// makes the program again.
    fn figure_choices(&mut self, ui: &mut egui::Ui) {
        let Some(Ok(got)) = &self.import_ui.result else {
            return;
        };
        if got.figures.is_empty() {
            return;
        }
        let lang = self.lang.code();
        ui.separator();
        ui.label(self.pt(Pt::ImportFigures));
        let (outline, inside) = (self.pt(Pt::ImportOutline), self.pt(Pt::ImportClear));
        let mut changed = None;
        let row = ui.spacing().interact_size.y;
        egui::ScrollArea::vertical()
            .id_salt("importfigures")
            .max_height(180.0)
            .show_rows(ui, row, got.figures.len(), |ui, shown| {
                for n in shown {
                    let (figure, clear) = got.figures[n];
                    ui.horizontal(|ui| {
                        ui.label(fill(
                            lang,
                            Pt::ImportFigure,
                            &[
                                (n + 1).to_string(),
                                format!("{:.2}", figure.width_mm),
                                format!("{:.2}", figure.height_mm),
                            ],
                        ));
                        if ui.selectable_label(!clear, outline).clicked() && clear {
                            changed = Some((n + 1, false));
                        }
                        if ui.selectable_label(clear, inside).clicked() && !clear {
                            changed = Some((n + 1, true));
                        }
                    });
                }
            });
        if let Some((number, clear)) = changed {
            self.import_ui.choices.insert(number, clear);
            self.read_drawing();
        }
    }

    /// Takes the drawing a project came with and the choice of its figures (or forgets the one of the project of before).
    pub(super) fn restore_drawing(&mut self, drawing: Option<(Held, FillChoices)>) {
        self.import_ui.used = None;
        match drawing {
            Some((held, choices)) => {
                self.import_ui.path.clone_from(&held.name);
                self.import_ui.read = Some(held.clone());
                self.import_ui.held = Some(held);
                self.import_ui.choices = choices;
                self.read_drawing();
            }
            None => {
                if self.import_ui.held.take().is_some() {
                    self.import_ui.read = None;
                    self.import_ui.result = None;
                    self.import_ui.choices.clear();
                }
            }
        }
    }

    /// Reads the drawing of the panel with the post-processor it names.
    pub(super) fn read_drawing(&mut self) {
        let lang = self.lang.code();
        let path = self.import_ui.path.trim().to_string();
        if path.is_empty() {
            self.import_ui.result = Some(Err(self.pt(Pt::ImportNeedsFile).to_string()));
            return;
        }
        let post = if self.import_ui.post.trim().is_empty() {
            None
        } else {
            match workflow::load_post(&self.import_ui.post, &self.settings_path, lang) {
                Ok(p) => Some(p),
                Err(e) => {
                    self.import_ui.result = Some(Err(e));
                    return;
                }
            }
        };
        let ask = crate::pcb::Ask {
            kind: [
                None,
                Some(crate::pcb::Kind::Isolation),
                Some(crate::pcb::Kind::Profile),
                Some(crate::pcb::Kind::Drill),
            ][self.import_ui.layer.min(3)],
            mirror: self.import_ui.mirror,
        };
        let file = Path::new(&path);
        let held = self
            .import_ui
            .held
            .as_ref()
            .filter(|held| held.name == path && !file.is_file())
            .cloned();
        if held.is_none() && crate::pcb::detect_path(file).is_some() {
            self.import_ui.read = None;
            self.import_ui.result = Some(workflow::import_file_with(
                file,
                &self.motion,
                post.as_ref(),
                lang,
                &ask,
            ));
            return;
        }
        let drawing = match held {
            Some(held) => Ok(held),
            None => crate::import::read_bytes(file, &self.motion.import).map(|bytes| Held {
                name: file
                    .file_name()
                    .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned()),
                bytes,
            }),
        };
        let drawing = match drawing {
            Ok(drawing) => drawing,
            Err(e) => {
                self.import_ui.read = None;
                self.import_ui.result = Some(Err(e.text(lang).to_string()));
                return;
            }
        };
        // the choices are of one drawing: another one starts with none
        if self.import_ui.read.as_ref() != Some(&drawing) {
            self.import_ui.choices.clear();
        }
        self.import_ui.result = Some(workflow::import_drawing(
            &drawing.name,
            &drawing.bytes,
            &self.motion,
            post.as_ref(),
            lang,
            &self.import_ui.choices,
        ));
        self.import_ui.read = Some(drawing);
    }

    /// The drawing that was read becomes the program (a queue that was there is dropped, as when a file is opened).
    pub(super) fn use_drawing(&mut self) {
        let Some(Ok(got)) = self.import_ui.result.as_ref() else {
            return;
        };
        let (text, n) = (got.lines.join("\n"), got.lines.len());
        self.queue = Queue::default();
        self.queue_seen = false;
        self.queue_gate = None;
        self.session.load(&text);
        self.bookmarks.clear();
        self.focus_line = None;
        self.refresh_path();
        self.path.clear();
        let program = workflow::program_key(&self.session.program);
        self.import_ui.used = self.import_ui.read.as_ref().map(|drawing| Used {
            program,
            drawing: drawing.clone(),
            figures: self.import_ui.choices.clone(),
        });
        let said = fill(self.lang.code(), Pt::ImportUsed, &[n.to_string()]);
        self.session.log.push(said);
    }

    // ------------------------------------------------------------------------------------------------------------ the wizards

    /// The wizards: the drill array and the two pockets. The switch and the numbers are keys of the motion file; the panel shows the program that
    /// they make, and takes it as the program of the window only when the operator confirmed and the machine is free. It sends nothing.
    pub(super) fn panel_wizards(&mut self, ui: &mut egui::Ui) {
        use crate::wizard::{self, Kind};
        let lang = self.lang.code();
        egui::ScrollArea::vertical()
            .id_salt("wizscroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (k, w) in [
                        (Kind::Drill, Pt::WizDrill),
                        (Kind::Rect, Pt::WizRect),
                        (Kind::Round, Pt::WizRound),
                    ] {
                        let name = self.pt(w);
                        if ui
                            .selectable_label(self.wizard_ui.kind == k, name)
                            .clicked()
                            && self.wizard_ui.kind != k
                        {
                            self.wizard_ui.kind = k;
                            self.wizard_ui.confirmed = false;
                        }
                    }
                });
                ui.label(RichText::new(self.pt(Pt::WizHint)).color(col(self.theme.dim)));
                let kind = self.wizard_ui.kind;
                ui.label(
                    RichText::new(wizard::summary(kind, &self.motion))
                        .monospace()
                        .color(col(self.theme.dim)),
                );
                ui.separator();
                let idle = self.machine_idle();
                let confirmed = self.wizard_ui.confirmed;
                let (error, shown, n, can) = {
                    let p = self.wizard_ui.cache.get(kind, &self.motion, lang);
                    (
                        p.error.clone(),
                        p.shown(|more| fill(lang, Pt::WizMore, &[more.to_string()])),
                        p.lines.len(),
                        wizard::can_load(p, confirmed, idle),
                    )
                };
                if let Some(why) = &error {
                    ui.label(RichText::new(why).color(col(self.theme.warn)));
                    self.wizard_ui.confirmed = false;
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt("wizpreview")
                    .max_height(240.0)
                    .show(ui, |ui| {
                        ui.label(RichText::new(shown).monospace());
                    });
                ui.separator();
                let said = self.pt(Pt::WizConfirm);
                ui.checkbox(&mut self.wizard_ui.confirmed, said);
                if ui
                    .add_enabled(
                        can && self.wizard_ui.confirmed,
                        egui::Button::new(self.pt(Pt::WizLoad)),
                    )
                    .clicked()
                {
                    self.take_wizard_program(n);
                }
            });
    }

    /// The program of the chosen wizard becomes the program of the window (a queue that was there is dropped, as when a file is opened). Nothing is
    /// sent to the machine.
    fn take_wizard_program(&mut self, n: usize) {
        let kind = self.wizard_ui.kind;
        let lang = self.lang.code();
        let text = self.wizard_ui.cache.get(kind, &self.motion, lang).program();
        self.wizard_ui.confirmed = false;
        self.queue = Queue::default();
        self.queue_seen = false;
        self.queue_gate = None;
        self.session.load(&text);
        self.bookmarks.clear();
        self.focus_line = None;
        self.refresh_path();
        self.path.clear();
        let said = fill(lang, Pt::WizLoaded, &[n.to_string()]);
        self.session.log.push(said);
    }

    // ------------------------------------------------------------------------------------------------------------ the planning and the time

    /// The time of the program with the look-ahead and without it, and what the look-ahead saves.
    pub(super) fn panel_plan(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang.code();
        egui::ScrollArea::vertical()
            .id_salt("planscroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.session.program.is_empty() {
                    ui.label(RichText::new(self.pt(Pt::PlanEmpty)).color(col(self.theme.dim)));
                    return;
                }
                if ui.button(self.pt(Pt::PlanCalculate)).clicked() {
                    self.plan_ui = Some(workflow::time_compare(
                        &self.session.program,
                        &self.settings,
                        &self.motion,
                    ));
                }
                let Some(t) = self.plan_ui.clone() else {
                    return;
                };
                if t.is_stale(&self.session.program) {
                    ui.label(RichText::new(self.pt(Pt::PlanStale)).color(col(self.theme.warn)));
                }
                let row = |ui: &mut egui::Ui, label: Label, v: String| {
                    ui.label(format!("{}: {v}", label.text(lang)));
                };
                row(
                    ui,
                    Label::Time,
                    format!("{} ({:.1} s)", crate::sim::hms(t.with_s), t.with_s),
                );
                row(
                    ui,
                    Label::TimeStopToStop,
                    format!("{} ({:.1} s)", crate::sim::hms(t.without_s), t.without_s),
                );
                if t.saved_s() > 0.0 {
                    ui.label(
                        RichText::new(fill(
                            lang,
                            Pt::PlanSaved,
                            &[
                                format!("{:.1}", t.saved_s()),
                                format!("{:.0}", t.saved_percent()),
                            ],
                        ))
                        .color(col(self.theme.ok)),
                    );
                } else {
                    ui.label(
                        RichText::new(self.pt(Pt::PlanSavedNothing)).color(col(self.theme.dim)),
                    );
                }
                row(ui, Label::Blocks, t.blocks.to_string());
                row(ui, Label::Stops, t.stops.to_string());
                row(ui, Label::Length, format!("{:.1}", t.length_mm));
                if t.arcs_rebuilt > 0 {
                    row(ui, Label::ArcsRebuilt, t.arcs_rebuilt.to_string());
                }
            });
    }

    // ------------------------------------------------------------------------------------------------------------ the stock and the flat program

    /// A finding of a tool of the program with the line to jump to, in the colour of its level.
    fn finding_row(
        &self,
        ui: &mut egui::Ui,
        f: &crate::progcheck::Finding,
        jump: &mut Option<usize>,
    ) {
        let color = match f.level {
            Level::Danger => self.theme.danger,
            Level::Warning => self.theme.warn,
            Level::Info => self.theme.ok,
        };
        ui.horizontal(|ui| {
            if let Some(l) = f.line {
                let tip = self.ws(Msg::CheckJump, &[(l + 1).to_string()]);
                if ui
                    .small_button(format!("{:>5}", l + 1))
                    .on_hover_text(tip)
                    .clicked()
                {
                    *jump = Some(l);
                }
            }
            ui.colored_label(col(color), f.text(self.lang.code()));
        });
    }

    /// What the program takes away from a block of stock, and where the tool meets material it should not. Read only: the simulation looks at the
    /// path of the program (the block and the model are the `stock_*` keys of the motion file, and it is off until the file says so); nothing is
    /// sent to the machine.
    pub(super) fn panel_stock(&mut self, ui: &mut egui::Ui) {
        let mut jump: Option<usize> = None;
        egui::ScrollArea::vertical()
            .id_salt("stockscroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.label(RichText::new(self.pt(Pt::ReadOnlyNote)).color(col(self.theme.dim)));
                if self.session.program.is_empty() {
                    ui.label(RichText::new(self.pt(Pt::PlanEmpty)).color(col(self.theme.dim)));
                    return;
                }
                if ui.button(self.pt(Pt::StockRun)).clicked() {
                    self.stock_ui = Some(workflow::stock_view(
                        &self.session.program,
                        &self.settings.tuning.tools,
                        &self.motion,
                    ));
                }
                let Some(v) = self.stock_ui.clone() else {
                    return;
                };
                if v.is_stale(&self.session.program) {
                    ui.label(RichText::new(self.pt(Pt::PlanStale)).color(col(self.theme.warn)));
                }
                match &v.result {
                    Err(why) => {
                        ui.label(
                            RichText::new(why.text(self.lang.code())).color(col(self.theme.warn)),
                        );
                    }
                    Ok(s) => {
                        for f in &s.findings {
                            self.finding_row(ui, f, &mut jump);
                        }
                    }
                }
            });
        if let Some(l) = jump {
            self.show_line(l);
        }
    }

    /// The program with its parameters, expressions, subroutines and loops worked out into plain lines, each with the number of the line it comes
    /// from, or the line and the reason it cannot be done. Read only: the program that is loaded stays as it is and nothing is sent to the machine.
    pub(super) fn panel_flatten(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang.code();
        let mut jump: Option<usize> = None;
        egui::ScrollArea::vertical()
            .id_salt("flatscroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.label(RichText::new(self.pt(Pt::ReadOnlyNote)).color(col(self.theme.dim)));
                if self.session.program.is_empty() {
                    ui.label(RichText::new(self.pt(Pt::PlanEmpty)).color(col(self.theme.dim)));
                    return;
                }
                if ui.button(self.pt(Pt::FlatRun)).clicked() {
                    self.flat_ui = Some(workflow::flat_view(&self.session.program));
                }
                let Some(v) = self.flat_ui.clone() else {
                    return;
                };
                if v.is_stale(&self.session.program) {
                    ui.label(RichText::new(self.pt(Pt::PlanStale)).color(col(self.theme.warn)));
                }
                match &v.result {
                    Err(why) => self.finding_row(ui, why, &mut jump),
                    Ok(f) => {
                        ui.label(fill(
                            lang,
                            Pt::FlatCount,
                            &[f.source_lines.to_string(), f.total.to_string()],
                        ));
                        for r in &f.rows {
                            ui.label(
                                RichText::new(format!("{:>5}  {}", r.origin + 1, r.text))
                                    .monospace(),
                            );
                        }
                        if f.hidden() > 0 {
                            ui.label(
                                RichText::new(fill(lang, Pt::WizMore, &[f.hidden().to_string()]))
                                    .color(col(self.theme.dim)),
                            );
                        }
                    }
                }
            });
        if let Some(l) = jump {
            self.show_line(l);
        }
    }

    // ------------------------------------------------------------------------------------------------------------ the report

    /// What looks wrong in the program, with the line of each finding to jump to.
    pub(super) fn panel_report(&mut self, ui: &mut egui::Ui) {
        if self.session.program.is_empty() {
            ui.label(RichText::new(self.t(Text::NoFile)).color(col(self.theme.dim)));
            return;
        }
        let notes = self.program_notes();
        let problems = notes.iter().filter(|n| n.problem).count();
        ui.label(self.ws(
            Msg::CheckCounts,
            &[problems.to_string(), (notes.len() - problems).to_string()],
        ));
        if notes.is_empty() {
            ui.colored_label(col(self.theme.ok), self.w(Msg::ReportClean));
        }
        let mut jump: Option<usize> = None;
        egui::ScrollArea::vertical()
            .id_salt("reportnotes")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for n in &notes {
                    let color = match n.level {
                        Level::Danger => self.theme.danger,
                        Level::Warning => self.theme.warn,
                        Level::Info => self.theme.dim,
                    };
                    ui.horizontal(|ui| {
                        if let Some(l) = n.line {
                            let tip = self.ws(Msg::CheckJump, &[(l + 1).to_string()]);
                            if ui
                                .small_button(format!("{:>5}", l + 1))
                                .on_hover_text(tip)
                                .clicked()
                            {
                                jump = Some(l);
                            }
                        }
                        ui.colored_label(col(color), &n.text);
                    });
                }
            });
        if let Some(l) = jump {
            self.show_line(l);
        }
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    /// A text that was painted, its place and the part of the screen it could use.
    type Painted = (String, Rect, Rect);

    /// Draws a panel in a screen of this size, with no window, and gives every text that was painted.
    fn painted(size: Vec2, mut draw: impl FnMut(&mut egui::Ui)) -> Vec<Painted> {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, size);
        let input = || egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        // the first frames only measure
        for _ in 0..3 {
            ctx.run_ui(input(), &mut draw)
                .drop_without_applying_deltas();
        }
        let out = ctx.run_ui(input(), &mut draw);
        let texts = out
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) => Some((
                    t.galley.text().to_string(),
                    c.shape.visual_bounding_rect(),
                    c.clip_rect.intersect(screen),
                )),
                _ => None,
            })
            .collect();
        out.drop_without_applying_deltas();
        texts
    }

    fn whole(texts: &[Painted], label: &str, at: Vec2) {
        let found: Vec<_> = texts.iter().filter(|t| t.0 == label).collect();
        assert!(!found.is_empty(), "{at:?}: {label} is not drawn");
        for (_, place, room) in found {
            assert!(
                room.expand(0.5).contains_rect(*place),
                "{at:?}: {label} is cut: {place:?} in {room:?}"
            );
        }
    }

    #[test]
    fn a_path_typed_in_the_files_panel_does_not_rename_the_loaded_program() {
        let mut a = App::isolated();
        a.path = "job.nc".to_string();
        a.follow_path_box();
        assert_eq!(a.path_box, "job.nc");
        a.path_box = "other.nc".to_string();
        a.follow_path_box();
        assert_eq!(
            (a.path.as_str(), a.path_box.as_str()),
            ("job.nc", "other.nc")
        );
        // a file that is opened or saved fills the box again
        a.path = "new.nc".to_string();
        a.follow_path_box();
        assert_eq!(a.path_box, "new.nc");
    }

    #[test]
    fn the_head_of_the_path_view_and_the_size_of_the_table_are_whole_in_every_language() {
        let mut a = App::isolated();
        for lang in Lang::ALL {
            a.lang = lang;
            for width in [320.0, 412.0, 676.0, 900.0] {
                let size = Vec2::new(width, 520.0);
                let texts = painted(size, |ui| a.panel_viewer(ui));
                for label in [
                    Text::ViewPlan,
                    Text::ViewMachine,
                    Text::ResetView,
                    Text::NavHint2d,
                ] {
                    whole(&texts, a.t(label), size);
                }
                let table = texts
                    .iter()
                    .find(|t| t.0.ends_with(" mm") && t.0.contains(" x "))
                    .map(|t| t.0.clone())
                    .expect("the size of the table is drawn");
                whole(&texts, &table, size);
            }
        }
    }

    #[test]
    fn the_tabs_of_the_wizards_are_whole_in_a_narrow_panel_in_every_language() {
        let mut a = App::isolated();
        for lang in Lang::ALL {
            a.lang = lang;
            for width in [260.0, 320.0, 412.0, 676.0] {
                let size = Vec2::new(width, 520.0);
                let texts = painted(size, |ui| a.panel_wizards(ui));
                for w in [Pt::WizDrill, Pt::WizRect, Pt::WizRound] {
                    whole(&texts, text(lang.code(), w), size);
                }
            }
        }
    }

    #[test]
    fn the_wizards_load_a_program_only_after_the_operator_confirmed_and_send_nothing() {
        use crate::wizard::Kind;
        let mut a = App::isolated();
        a.session.load("G21\nM30");
        // off by default: a reason and no lines
        assert!(!a.motion.array.enabled);
        let size = Vec2::new(500.0, 600.0);
        let texts = painted(size, |ui| a.panel_wizards(ui));
        assert!(
            texts.iter().any(|t| t.0.contains("drill_array = on")),
            "the reason is on show"
        );
        assert_eq!(a.session.program, ["G21", "M30"], "nothing was loaded");
        // switched on in the motion file
        a.motion.array.enabled = true;
        a.wizard_ui.kind = Kind::Drill;
        let texts = painted(size, |ui| a.panel_wizards(ui));
        assert!(texts
            .iter()
            .any(|t| t.0.contains("(drill array 4 x 3, 12 holes)")));
        assert_eq!(a.session.program, ["G21", "M30"], "looking is not loading");
        let sent = a.session.log.len();
        // the loading itself
        a.take_wizard_program(4 + 12 * 3);
        assert_eq!(a.session.program[0], "(drill array 4 x 3, 12 holes)");
        assert_eq!(a.session.program.len(), 4 + 12 * 3);
        assert!(!a.session.running, "taking the program starts nothing");
        assert!(
            !a.wizard_ui.confirmed,
            "the confirmation holds for one loading"
        );
        assert_eq!(
            a.session.log.len(),
            sent + 1,
            "one line of the log, no order"
        );
    }

    #[test]
    fn the_autolevel_of_the_panel_previews_without_changing_the_program_and_corrects_only_when_it_is_on(
    ) {
        let mut a = App::new(&Options::default());
        a.session
            .load("G21 G90\nG0 X0 Y0 Z5\nG1 Z-1 F100\nG1 X10\n");
        let before = a.session.program.clone();
        a.session.height_map = Some(
            crate::heightmap::HeightMap::from_readings(
                [0.0, 0.0, 10.0, 10.0],
                2,
                2,
                &[0.0, 0.2, 0.2, 0.0],
            )
            .unwrap(),
        );
        // off in the motion file: the preview says why and nothing can be applied
        a.motion.autolevel.enabled = false;
        a.autolevel_preview();
        assert!(!a.autolevel_seen.as_ref().unwrap().good);
        assert!(!a.session.apply_autolevel(&a.motion.autolevel));
        assert_eq!(a.session.program, before);
        a.motion.autolevel.enabled = true;
        // the report of the other limits is stale
        assert!(a.autolevel_key().unwrap() != a.autolevel_seen.as_ref().unwrap().key);
        a.autolevel_preview();
        assert!(a.autolevel_seen.as_ref().unwrap().good);
        assert!(a.autolevel_key().unwrap() == a.autolevel_seen.as_ref().unwrap().key);
        assert_eq!(a.session.program, before, "a preview changes nothing");
        assert!(a.session.apply_autolevel(&a.motion.autolevel));
        assert!(a.session.corrected() && a.session.program != before);
        assert!(a.session.drop_height_correction());
        assert_eq!(a.session.program, before);
    }

    #[test]
    fn the_jog_pad_cuts_no_button_in_a_narrow_panel() {
        let mut a = App::isolated();
        let tall = [220.0, 260.0, 300.0, 360.0, 412.0, 440.0, 520.0, 700.0].map(|w| (w, 700.0));
        // the height of the panel in the window of the pictures
        let low = [260.0, 300.0, 412.0].map(|w| (w, 345.0));
        for (width, height) in tall.into_iter().chain(low) {
            let size = Vec2::new(width, height);
            let texts = painted(size, |ui| a.panel_jog(ui));
            for label in ["X-", "X+", "Y-", "Y+", "Z-", "Z+", "A-", "A+"] {
                whole(&texts, label, size);
            }
        }
    }

    #[test]
    fn the_buttons_of_the_program_are_whole_in_a_narrow_panel_in_every_language() {
        // a program and a server, so that every button has a moment when it is there
        let with_program = || {
            let mut a = App::isolated();
            a.settings.server_address = "192.0.2.10:18200".into();
            a.settings.server_token = "a-token".into();
            a.settings.server_machine = "router".into();
            a.session.load("G21\nG1 X5 F100\nG1 X0\nM30");
            a
        };
        let waiting = with_program();
        let mut running = with_program();
        running.session.start();
        let mut paused = with_program();
        paused.session.start();
        paused.session.pause();
        // each state with the buttons that do something in it; the others are not there
        let all = [Text::Start, Text::Pause, Text::Stop, Text::McSendServer];
        for (mut a, there) in [
            (App::isolated(), Vec::new()),
            (waiting, vec![Text::Start, Text::McSendServer]),
            (running, vec![Text::Pause, Text::Stop]),
            (paused, vec![Text::Start, Text::Stop]),
        ] {
            for lang in Lang::ALL {
                a.lang = lang;
                for width in [260.0, 300.0, 412.0] {
                    let size = Vec2::new(width, 700.0);
                    let texts = painted(size, |ui| a.panel_job(ui));
                    for label in all {
                        if there.contains(&label) {
                            whole(&texts, a.t(label), size);
                        } else {
                            assert!(
                                !texts.iter().any(|t| t.0 == a.t(label)),
                                "{lang:?} {label:?} is drawn and does nothing"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_codes_in_force_are_in_sight_in_a_low_panel_of_the_state() {
        let mut a = App::isolated();
        let codes = [
            a.session.modal.g_codes().join("  "),
            a.session.modal.m_codes().join("  "),
        ];
        for lang in Lang::ALL {
            a.lang = lang;
            for size in [
                Vec2::new(412.0, 320.0),
                Vec2::new(520.0, 360.0),
                Vec2::new(412.0, 600.0),
            ] {
                let texts = painted(size, |ui| a.panel_position(ui));
                for label in [a.t(Text::McActiveG), a.t(Text::McActiveM)] {
                    whole(&texts, label, size);
                }
                for label in &codes {
                    whole(&texts, label, size);
                }
            }
        }
    }
}
