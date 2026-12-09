// SPDX-License-Identifier: GPL-3.0-only
//! Multi-threaded headless batch sweep runner for testing commercial MIDlets
//! and fixture suites in parallel.

pub mod config;
pub mod macro_script;
pub mod report;
mod runner;

#[allow(unused_imports)]
pub use runner::{
    discover_jars, run_sweep, run_sweep_cli, DiscoveredJar, SweepConfig, DEFAULT_SWEEP_TICKS,
    DEFAULT_SWEEP_TIMEOUT_MS,
};
