// SPDX-License-Identifier: GPL-3.0-only
//! Top-level Kilox Desktop GUI coordinator integrating Library, Player,
//! Dev Workbench (Console + Inspector), and Visual Parallel Sweep.

mod app;
mod controller;
mod dev_panels;
mod library_view;
mod player_view;
mod renderer;
mod settings;
mod sweep_view;
mod theme;
mod watch_panel;
mod watch_panel_heap;
#[cfg(test)]
mod workbench_tests;

use std::path::PathBuf;

use self::app::KiloxGuiApp;
use self::renderer::run_host_loop;

pub fn run_gui(initial_jar: Option<PathBuf>) -> Result<(), String> {
    let app = KiloxGuiApp::new(initial_jar);
    run_host_loop(app)
}
