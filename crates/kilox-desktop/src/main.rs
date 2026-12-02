// SPDX-License-Identifier: GPL-3.0-only
//! Minimal desktop frontend for the Kilox Java ME virtual machine.

#![forbid(unsafe_code)]

mod audio;
mod config;
#[cfg(feature = "wgpu")]
mod gpu_3d;
#[cfg(feature = "wgpu")]
mod gpu_window;
mod keymap;
mod runner;
mod runtime_log;
mod save;

use std::process::ExitCode;

use config::{usage, RunConfig};

fn main() -> ExitCode {
    let config = match RunConfig::parse(std::env::args().skip(1)) {
        Ok(Some(config)) => config,
        Ok(None) => {
            println!("{}", usage());
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("error: {message}");
            return ExitCode::FAILURE;
        }
    };

    if let Err(message) = runner::run(&config) {
        eprintln!("error: {message}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}
