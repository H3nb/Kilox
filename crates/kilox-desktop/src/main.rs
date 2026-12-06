// SPDX-License-Identifier: GPL-3.0-only
//! Desktop frontend and parallel headless test runner for the Kilox Java ME VM.

#![forbid(unsafe_code)]

mod audio;
mod config;
mod diagnostics;
#[cfg(feature = "wgpu")]
mod gpu_3d;
#[cfg(feature = "wgpu")]
mod gpu_window;
mod keymap;
mod runner;
mod runtime_log;
mod save;
mod session;
mod sweep;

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
        CliCommand::Run(config) => runner::run(&config),
        CliCommand::Sweep(config) => sweep::run_sweep_cli(&config),
    };

    if let Err(message) = result {
        eprintln!("error: {message}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}
