// SPDX-License-Identifier: GPL-3.0-only
//! Opt-in desktop diagnostics for runtime faults and stalled guest threads.

use std::fmt::Write as _;
use std::fs::File;
use std::io::Write as _;

use kilox::execution::{SchedulerTerminalOutcome, SchedulerThreadState};
use kilox::session::MidletRuntime;

use crate::config::RunConfig;

const SNAPSHOT_INTERVAL_NS: u64 = 2_000_000_000;
const MAX_STACK_FRAMES: usize = 12;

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

    pub(crate) fn sample(&mut self, runtime: &MidletRuntime<'_>) {
        if self.file.is_some() && runtime.session().timeline().now_nanos() >= self.next_snapshot {
            self.snapshot(runtime, "sample");
        }
    }

    pub(crate) fn snapshot(&mut self, runtime: &MidletRuntime<'_>, reason: &str) {
        if self.file.is_none() {
            return;
        }
        let session = runtime.session();
        let now = session.timeline().now_nanos();
        self.next_snapshot = now.saturating_add(SNAPSHOT_INTERVAL_NS);
        let scheduler = session.scheduler();
        let display = scheduler.current_displayable();
        let display_class = display
            .and_then(|handle| scheduler.object_class_name(handle))
            .map(String::from_utf8_lossy);
        let mut text = format!(
            "\n{} ms {reason}: state={:?} display={display_class:?} painting={} objects={}\n",
            now / 1_000_000,
            runtime.state(),
            session.is_painting(),
            scheduler.object_count(),
        );
        if let Some(handle) = display {
            if let Some(owner) = scheduler.monitor_owner(handle) {
                let _ = writeln!(
                    text,
                    "  display monitor={:?} owner=thread {owner}",
                    handle.logical_id()
                );
            }
        }
        for id in scheduler.thread_ids() {
            let Some(state) = scheduler.thread_state(id) else {
                continue;
            };
            if matches!(state, SchedulerThreadState::Terminated(outcome) if !matches!(outcome, SchedulerTerminalOutcome::Uncaught(_)))
            {
                continue;
            }
            let _ = writeln!(text, "  thread {id} {state:?}");
            if let Some(exception) = scheduler.thread_uncaught_exception(id) {
                let class = scheduler
                    .object_class_name(exception)
                    .map(String::from_utf8_lossy)
                    .or_else(|| scheduler.exception_class_name(exception).map(Into::into));
                let _ = writeln!(text, "    exception={class:?}");
            }
            let depth = scheduler.thread_frames(id).map_or(0, <[_]>::len);
            for index in (depth.saturating_sub(MAX_STACK_FRAMES)..depth).rev() {
                if let (Some(owner), Some((method, desc)), Some(pc)) = (
                    scheduler.thread_frame_owner_name(id, index),
                    scheduler.thread_frame_method_signature(id, index),
                    scheduler.thread_frame_pc(id, index),
                ) {
                    let _ = writeln!(
                        text,
                        "    {}.{}{} pc={pc}",
                        String::from_utf8_lossy(owner),
                        String::from_utf8_lossy(method),
                        String::from_utf8_lossy(desc)
                    );
                }
            }
        }
        self.write(&text);
    }
}
