// SPDX-License-Identifier: GPL-3.0-only
//! Integration tests for the opt-in, zero-overhead VM diagnostic tracer
//! (`TraceMask`, `TraceCategory`, `TraceEvent`) across `IntMachine` and
//! `MidletRuntime`.

use std::fs;
use std::path::PathBuf;

use kilox::execution::{
    IntMachine, IntProgram, SchedulerRunStop, TraceCategory, TraceMask, DEFAULT_TRACE_CAPACITY,
};
use kilox::session::{MidletLimits, MidletRuntime};
use kilox::surface::Surface;

const IO_EXCEPTION_PROOF: &[u8] = include_bytes!("../fixtures/compiled/IoExceptionProof.class");
const REFLECTION_PROOF: &[u8] =
    include_bytes!("../fixtures/compiled/ReflectionExceptionProof.class");

fn load_fixture_runtime(name: &str) -> MidletRuntime {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name);
    let jar_bytes = fs::read(&path).expect("fixture jar should exist");
    let surface = Surface::new(240, 320, 0xff00_0000).expect("valid surface");
    MidletRuntime::new_from_package_with_limits(
        &jar_bytes,
        None,
        1,
        surface,
        MidletLimits::frontend_defaults(),
    )
    .expect("fixture should open")
}

fn boot_runtime(runtime: &mut MidletRuntime) {
    for _ in 0..200 {
        if runtime.state().is_some() {
            break;
        }
        let _ = runtime.run(50_000).expect("constructor should run");
    }
    let _ = runtime.request_start();
    for _ in 0..200 {
        if runtime.run(50_000).expect("startApp should run") == SchedulerRunStop::Quiescent {
            break;
        }
    }
}

#[test]
fn disabled_tracer_records_nothing_and_preserves_execution() {
    let program = IntProgram::prepare_class_bundle_from_bytes(
        &[IO_EXCEPTION_PROOF],
        b"IoExceptionProof",
        b"answer",
        b"()I",
    )
    .expect("fixture should prepare");

    let mut plain = IntMachine::new(program.clone());
    assert_eq!(plain.trace_mask(), TraceMask::EMPTY);
    assert_eq!(plain.run(10_000), Some(42));
    assert!(plain.drain_trace_events().is_empty());
    assert_eq!(plain.trace_dropped_count(), 0);

    let mut traced = IntMachine::new(program);
    traced.set_trace_mask(TraceMask::ALL, DEFAULT_TRACE_CAPACITY);
    assert_eq!(traced.run(10_000), Some(42));
    // PartialEq ignores derived diagnostic tracer state, proving identical VM semantics.
    assert_eq!(plain, traced);

    let events = traced.drain_trace_events();
    assert!(
        events.iter().any(|ev| {
            ev.category == TraceCategory::ExceptionCaught
                && ev.summary.contains("EOFException")
                && ev.summary.contains("caught at")
        }),
        "expected caught EOFException trace event, got: {events:#?}"
    );
}

#[test]
fn tracer_captures_swallowed_reflection_exceptions_and_evicts_ring_buffer() {
    let program = IntProgram::prepare_class_bundle_from_bytes(
        &[REFLECTION_PROOF],
        b"ReflectionExceptionProof",
        b"answer",
        b"()I",
    )
    .expect("fixture should prepare");

    let mut vm = IntMachine::new(program.clone());
    vm.set_trace_mask(
        TraceMask::EXCEPTIONS.union(TraceMask::REFLECTION),
        DEFAULT_TRACE_CAPACITY,
    );
    assert_eq!(vm.run(10_000), Some(42));
    let events = vm.drain_trace_events();
    assert!(
        events
            .iter()
            .any(|ev| ev.category == TraceCategory::ExceptionCaught),
        "expected at least one caught exception event, got: {events:#?}"
    );

    // Small capacity must evict oldest entries cleanly and track drop count.
    let mut small = IntMachine::new(program);
    small.set_trace_mask(TraceMask::EXCEPTIONS, 1);
    assert_eq!(small.run(10_000), Some(42));
    let drained = small.drain_trace_events();
    assert_eq!(drained.len(), 1);
    if events
        .iter()
        .filter(|e| e.category == TraceCategory::ExceptionCaught)
        .count()
        > 1
    {
        assert!(small.trace_dropped_count() >= 1);
    }

    // Disabling frees buffer and clears active mask.
    small.set_trace_mask(TraceMask::EMPTY, 0);
    assert_eq!(small.trace_mask(), TraceMask::EMPTY);
    assert!(small.drain_trace_events().is_empty());
}

#[test]
fn midlet_runtime_tracer_records_lcdui_display_transitions() {
    let mut runtime = load_fixture_runtime("m3g-world.jar");
    runtime.set_trace_mask(TraceMask::ALL, DEFAULT_TRACE_CAPACITY);
    boot_runtime(&mut runtime);
    let _ = runtime.drive(16_666_667, 50_000);

    let events = runtime.drain_trace_events();
    assert!(
        events.iter().any(|ev| ev.category == TraceCategory::Lcdui
            && ev.summary.starts_with("Display.setCurrent(")),
        "expected Display.setCurrent trace event, got: {events:#?}"
    );
    // Subsequent drain without new steps is empty.
    assert!(runtime.drain_trace_events().is_empty());
}
