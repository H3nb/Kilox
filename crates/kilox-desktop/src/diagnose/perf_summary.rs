// SPDX-License-Identifier: GPL-3.0-only

use std::fmt::Write as _;

use kilox::execution::{ExecutionStats, MidpPerfStats};
use kilox::session::MidletRuntime;
use serde::{Deserialize, Serialize};

/// Deterministic VM and MIDP performance counters collected during diagnosis.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PerformanceSummary {
    pub hot_burst_entries: u64,
    pub hot_burst_steps: u64,
    pub slow_steps: u64,
    pub slow_steps_per_1k: f32,
    pub yield_count: u64,
    pub spin_yield_early_stops: u64,
    pub paint_steps: u64,
    pub spin_yield_ticks: u32,
    pub get_rgb_calls: u64,
    pub draw_rgb_calls: u64,
    pub m3g_render_calls: u64,
}

pub(super) fn summarize_performance(
    runtime: &MidletRuntime,
    spin_yield_ticks: u32,
) -> PerformanceSummary {
    from_stats(
        runtime.execution_stats(),
        runtime.midp_perf_stats(),
        spin_yield_ticks,
    )
}

pub(super) fn from_stats(
    exec: ExecutionStats,
    midp: MidpPerfStats,
    spin_yield_ticks: u32,
) -> PerformanceSummary {
    let total_steps = exec.hot_burst_steps.saturating_add(exec.slow_steps);
    let slow_steps_per_1k = if total_steps == 0 {
        0.0
    } else {
        (exec.slow_steps as f64 * 1000.0 / total_steps as f64) as f32
    };
    PerformanceSummary {
        hot_burst_entries: exec.hot_burst_entries,
        hot_burst_steps: exec.hot_burst_steps,
        slow_steps: exec.slow_steps,
        slow_steps_per_1k,
        yield_count: exec.yield_count,
        spin_yield_early_stops: exec.spin_yield_early_stops,
        paint_steps: exec.paint_steps,
        spin_yield_ticks,
        get_rgb_calls: midp.get_rgb_calls,
        draw_rgb_calls: midp.draw_rgb_calls,
        m3g_render_calls: midp.m3g_render_calls,
    }
}

pub(super) fn append_human_performance(out: &mut String, p: &PerformanceSummary) {
    let _ = writeln!(
        out,
        "Performance: hot_bursts={} ({} steps) slow={} ({:.1}/1k) yields={} spin_stops={} spin_ticks={} paint_steps={} | 2D/3D: getRGB={} drawRGB={} m3g_draws={}",
        p.hot_burst_entries,
        p.hot_burst_steps,
        p.slow_steps,
        p.slow_steps_per_1k,
        p.yield_count,
        p.spin_yield_early_stops,
        p.spin_yield_ticks,
        p.paint_steps,
        p.get_rgb_calls,
        p.draw_rgb_calls,
        p.m3g_render_calls
    );
}
