// =============================================================================
// EH3D-PHOENIX-CNC - src/lib.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The base of the EH3D machine-control program that will hold the drilling mode, the routing mode and the 2D and 3D CNC work. For now it
//! is the view of a job (the scene on the table, the themes and the words of the interface), which lives in `eh3d-view` of EH3D-COMMON
//! and is shared with the other programs of the suite; it is re-exported here so that this program uses it under its own name.

pub use eh3d_view::{crash, scene, texts, theme};

pub mod atc;
pub mod autolevel;
pub mod bookmarks;
pub mod boxes;
pub mod cli;
pub mod cli_tools;
pub mod cncroutes;
pub mod compare;
pub mod complete;
pub mod consumption;
pub mod ctltext;
pub mod cutcomp;
pub mod cycles;
pub mod dialcheck;
pub mod dialect;
pub mod drillarray;
pub mod editor;
pub mod eh3dcli;
pub mod eh3dfile;
pub mod estimate;
pub mod gcode;
pub mod gcodehelp;
pub mod gcolor;
pub mod guard;
#[cfg(feature = "gui")]
pub mod gui;
pub mod heightmap;
pub mod holder;
pub mod import;
pub mod jobs;
pub mod jog;
pub mod life;
pub mod link;
pub mod lint;
pub mod logbook;
pub mod logwords;
pub mod lookahead;
pub mod macrocheck;
pub mod macros;
pub mod materials;
pub mod motioncfg;
pub mod notes;
pub mod offsets;
pub mod outside;
pub mod panels;
pub mod paneltext;
pub mod params;
pub mod partprobe;
pub mod pcb;
pub mod plan;
pub mod pockets;
pub mod post;
pub mod postcheck;
pub mod postscript;
pub mod probe;
pub mod problem;
pub mod profiles;
pub mod progcheck;
pub mod queue;
pub mod ranges;
pub mod recovery;
pub mod report;
pub mod restart;
pub mod server;
pub mod serverlink;
pub mod session;
pub mod settings;
pub mod sharedmat;
pub mod sim;
pub mod startline;
pub mod stats;
pub mod stocksim;
// what the window shows and asks about an `.eh3d` project, and its words, are shared by the programs (crate `eh3d-project` of EH3D-COMMON)
pub use eh3d_project::suitetext;
pub use eh3d_project::suiteview as suitecore;
pub mod templates;
pub mod timesplit;
pub mod toolio;
pub mod tools;
pub mod toolsetter;
pub mod transform;
pub mod tuning;
pub mod units;
pub mod view;
pub mod viewer;
pub mod wcs;
pub mod wizard;
pub mod words;
pub mod workflow;
pub mod workreport;

#[cfg(test)]
mod fuzz;
