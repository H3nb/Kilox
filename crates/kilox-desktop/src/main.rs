// SPDX-License-Identifier: GPL-3.0-only
//! Desktop frontend (GUI + CLI) and parallel headless test runner for the Kilox Java ME VM.

#![forbid(unsafe_code)]
#![cfg_attr(
    all(windows, feature = "gui", not(test)),
    windows_subsystem = "windows"
)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

#[cfg(feature = "wgpu")]
mod audio;
mod audit;
mod config;
mod diagnose;
mod diagnostics;
#[cfg(feature = "wgpu")]
mod gpu_3d;
#[cfg(feature = "wgpu")]
mod gpu_window;
mod keymap;
#[cfg(feature = "gui")]
mod library;
mod net;
mod package_open;
mod replay;
mod runner;
mod runtime_log;
mod save;
mod session;
mod sweep;
#[cfg(feature = "gui")]
mod ui;
#[cfg(feature = "gui")]
mod watch;

use std::process::ExitCode;

use config::CliCommand;

fn main() -> ExitCode {
    let command = match CliCommand::parse(std::env::args().skip(1)) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("error: {message}");
            return ExitCode::FAILURE;
        }
    };

    let result = match command {
        CliCommand::Help(text) => {
            println!("{text}");
            Ok(())
        }
        #[cfg(feature = "gui")]
        CliCommand::Gui(initial_jar) => ui::run_gui(initial_jar).inspect_err(|message| {
            #[cfg(windows)]
            rfd::MessageDialog::new()
                .set_title("Kilox Desktop")
                .set_level(rfd::MessageLevel::Error)
                .set_description(message)
                .show();
            #[cfg(not(windows))]
            let _ = message;
        }),
        CliCommand::Run(config) => runner::run(&config),
        CliCommand::Sweep(config) => sweep::run_sweep_cli(&config),
        CliCommand::Diagnose(config) => diagnose::run_diagnose_cli(&config),
        CliCommand::Audit(config) => audit::run_audit_cli(&config),
    };

    if let Err(message) = result {
        eprintln!("error: {message}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}
