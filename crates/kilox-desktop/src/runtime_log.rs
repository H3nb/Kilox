// SPDX-License-Identifier: GPL-3.0-only
//! Opt-in desktop file log for runtime faults and periodic guest thread snapshots.

use std::fmt::Write as _;
use std::fs::File;
use std::io::Write as _;

use kilox::session::MidletRuntime;

use crate::config::RunConfig;
use crate::diagnostics::capture_telemetry;

const SNAPSHOT_INTERVAL_NS: u64 = 2_000_000_000;

pub(crate) struct RuntimeLog {
    file: Option<File>,
    next_snapshot: u64,
}

impl RuntimeLog {
    pub(crate) fn open(config: &RunConfig) -> Result<Self, String> {
        let file = config
            .log_path
            .as_ref()
            .map(|path| {
                File::create_new(path).map_err(|err| {
                    format!("could not create runtime log '{}': {err}", path.display())
                })
            })
            .transpose()?;
        let mut log = Self {
            file,
            next_snapshot: SNAPSHOT_INTERVAL_NS,
        };
        if log.file.is_some() {
            log.write(&format!(
                "Kilox {} jar={:?} midlet={} class={:?} device={:?} screen={}x{} fps={} budget={} heap={:?}\n",
                env!("CARGO_PKG_VERSION"),
                config.jar_path,
                config.midlet_number,
                config.main_class,
                config.device_profile,
                config.width,
                config.height,
                config.fps,
                config.step_budget,
                config.limits.heap,
            ));
        }
        Ok(log)
    }

    pub(crate) fn write(&mut self, text: &str) {
        if let Some(file) = &mut self.file {
            if let Err(err) = file.write_all(text.as_bytes()) {
                eprintln!("warning: runtime logging stopped: {err}");
                self.file = None;
            }
        }
    }

    pub(crate) fn sample(&mut self, runtime: &MidletRuntime) {
        if self.file.is_some() && runtime.session().timeline().now_nanos() >= self.next_snapshot {
            self.snapshot(runtime, "sample");
        }
    }

    pub(crate) fn snapshot(&mut self, runtime: &MidletRuntime, reason: &str) {
        if self.file.is_none() {
            return;
        }
        let now = runtime.session().timeline().now_nanos();
        self.next_snapshot = now.saturating_add(SNAPSHOT_INTERVAL_NS);
        let snap = capture_telemetry(runtime);
        let mut text = format!(
            "\n{} ms {reason}: state={} display={:?} painting={} objects={} steps={} gc={}\n",
            snap.virtual_time_ms,
            snap.state,
            snap.display_class,
            snap.is_painting,
            snap.object_count,
            snap.executed_steps,
            snap.gc_collections,
        );
        if let Some(owner) = snap.display_monitor_owner {
            let _ = writeln!(text, "  display monitor owner=thread {owner}");
        }
        for thread in &snap.threads {
            let _ = writeln!(text, "  thread {} {}", thread.id, thread.state);
            if let Some(exception) = &thread.uncaught_exception {
                let _ = writeln!(text, "    exception={exception:?}");
            }
            for frame in &thread.stack_frames {
                let _ = writeln!(text, "    {frame}");
            }
        }
        self.write(&text);
    }
}
