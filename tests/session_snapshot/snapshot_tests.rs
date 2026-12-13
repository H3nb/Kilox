// SPDX-License-Identifier: GPL-3.0-only
//! End-to-end save/load state regression tests across `kilox-vm` and `kilox-midp`.

use std::sync::{Arc, Mutex};

use kilox::execution::{IntProgram, SchedulerMachine, SchedulerRunStop, MAX_RUN_STEPS};
use kilox::session::{
    HeadlessSession, KeyInput, MidletLimits, MidletRuntime, RecordStorage, RecordStorageError,
    TimedInput,
};
use kilox::snapshot::{crc32_ieee, SnapshotError, SNAPSHOT_SCHEMA_VERSION};
use kilox::surface::Surface;

const GAME_JAR: &[u8] = include_bytes!("../fixtures/classlib-game-48_0.jar");
const M3G_WORLD_JAR: &[u8] = include_bytes!("../fixtures/m3g-world.jar");
const ANDROID_EMBED_JAR: &[u8] = include_bytes!("../fixtures/android-embedding.jar");
const BENCH_MICRO_JAR: &[u8] = include_bytes!("../fixtures/bench-micro-48_0.jar");
const LARGE_RESOURCE_JAR: &[u8] = include_bytes!("../fixtures/large-class-resource.jar");
const INPUT_STREAM_JAR: &[u8] = include_bytes!("../fixtures/input-stream-reader-45_3.jar");
const CANVAS_SCENE_JAR: &[u8] = include_bytes!("../fixtures/canvas-scene-45_3.jar");
const M3G_IMMEDIATE_JAR: &[u8] = include_bytes!("../fixtures/m3g-immediate.jar");
const SESSION_ARCHIVE_JAR: &[u8] = include_bytes!("../fixtures/session-archive.jar");
const SESSION_ROOTS: &[(&[u8], &[u8], &[u8])] = &[
    (b"BundleRoot", b"process", b"()I"),
    (b"BundleBackground", b"process", b"()I"),
];

const FRAME_NANOS: u64 = 16_666_667;

fn boot_midlet(jar: &[u8], width: u32, height: u32) -> MidletRuntime {
    let surface = Surface::new(width, height, 0xff00_0000).unwrap();
    let mut rt = MidletRuntime::new_from_package_with_limits(
        jar,
        None,
        1,
        surface,
        MidletLimits::frontend_defaults(),
    )
    .unwrap();
    for _ in 0..8 {
        if rt.pending_operation().is_none() {
            break;
        }
        let _ = rt.drive(0, MAX_RUN_STEPS).unwrap();
    }
    if rt.pending_operation().is_none() {
        let _ = rt.request_start();
    }
    for _ in 0..8 {
        if rt.pending_operation().is_none() {
            break;
        }
        let _ = rt.drive(0, MAX_RUN_STEPS).unwrap();
    }
    rt
}

fn step_frames(rt: &mut MidletRuntime, count: usize) {
    for _ in 0..count {
        let _ = rt.drive(FRAME_NANOS, MAX_RUN_STEPS).unwrap();
    }
}

#[test]
fn midlet_save_restore_continues_identically_to_uninterrupted_run() {
    let mut rt = boot_midlet(GAME_JAR, 240, 320);
    step_frames(&mut rt, 5);
    let saved = rt.save_snapshot().unwrap();
    assert!(!saved.is_empty());

    // Continue with deterministic key input and capture the reference outcome.
    let now = rt.session().timeline().now_nanos();
    rt.enqueue_input(TimedInput {
        at_nanos: now,
        key: KeyInput::Pressed(-4),
    })
    .unwrap();
    step_frames(&mut rt, 10);
    let now2 = rt.session().timeline().now_nanos();
    rt.enqueue_input(TimedInput {
        at_nanos: now2,
        key: KeyInput::Released(-4),
    })
    .unwrap();
    step_frames(&mut rt, 10);
    let expected_pixels = rt.session().surface().pixels().to_vec();
    let expected_now = rt.session().timeline().now_nanos();

    // Restore into the SAME runtime and replay the exact same inputs.
    rt.restore_snapshot(&saved).unwrap();
    let now_r = rt.session().timeline().now_nanos();
    assert_eq!(now_r, now);
    rt.enqueue_input(TimedInput {
        at_nanos: now_r,
        key: KeyInput::Pressed(-4),
    })
    .unwrap();
    step_frames(&mut rt, 10);
    let now2_r = rt.session().timeline().now_nanos();
    rt.enqueue_input(TimedInput {
        at_nanos: now2_r,
        key: KeyInput::Released(-4),
    })
    .unwrap();
    step_frames(&mut rt, 10);
    assert_eq!(rt.session().surface().pixels(), expected_pixels.as_slice());
    assert_eq!(rt.session().timeline().now_nanos(), expected_now);

    // Also restore into a brand-new cold runtime instance.
    let mut fresh = boot_midlet(GAME_JAR, 240, 320);
    fresh.restore_snapshot(&saved).unwrap();
    let now_f = fresh.session().timeline().now_nanos();
    assert_eq!(now_f, now);
    fresh
        .enqueue_input(TimedInput {
            at_nanos: now_f,
            key: KeyInput::Pressed(-4),
        })
        .unwrap();
    step_frames(&mut fresh, 10);
    let now2_f = fresh.session().timeline().now_nanos();
    fresh
        .enqueue_input(TimedInput {
            at_nanos: now2_f,
            key: KeyInput::Released(-4),
        })
        .unwrap();
    step_frames(&mut fresh, 10);
    assert_eq!(
        fresh.session().surface().pixels(),
        expected_pixels.as_slice()
    );
    assert_eq!(fresh.session().timeline().now_nanos(), expected_now);
}

#[test]
fn snapshot_roundtrip_preserves_m3g_3d_scene_and_rebuilds_renderer_caches() {
    let mut rt = boot_midlet(M3G_WORLD_JAR, 240, 320);
    step_frames(&mut rt, 3);
    let saved = rt.save_snapshot().unwrap();

    step_frames(&mut rt, 10);
    let expected_pixels = rt.session().surface().pixels().to_vec();

    // Restore into a fresh runtime (empty 3D texture cache) and advance identically.
    let mut fresh = boot_midlet(M3G_WORLD_JAR, 240, 320);
    fresh.restore_snapshot(&saved).unwrap();
    step_frames(&mut fresh, 10);
    assert_eq!(
        fresh.session().surface().pixels(),
        expected_pixels.as_slice()
    );
}

#[test]
fn snapshot_roundtrip_handles_sparse_gc_heap_and_multithreaded_wait_notify() {
    // BenchMicroMidlet exercises GC churn (key 53, creating sparse ObjectHeap IDs)
    // and two-thread synchronized wait/notify + Thread.join handoffs (key 54).
    let surface = Surface::new(64, 64, 0xff00_0000).unwrap();
    let mut limits = MidletLimits::frontend_defaults();
    limits.heap.object_records = 512;
    let mut rt =
        MidletRuntime::new_from_package_with_limits(BENCH_MICRO_JAR, None, 1, surface, limits)
            .unwrap();
    for _ in 0..8 {
        if rt.pending_operation().is_none() {
            break;
        }
        let _ = rt.drive(0, MAX_RUN_STEPS).unwrap();
    }
    rt.request_start().unwrap();
    for _ in 0..8 {
        if rt.pending_operation().is_none() {
            break;
        }
        let _ = rt.drive(0, MAX_RUN_STEPS).unwrap();
    }
    // Trigger GC churn first so the heap has sparse IDs and an active lookup table.
    let t0 = rt.session().timeline().now_nanos();
    rt.enqueue_input(TimedInput {
        at_nanos: t0,
        key: KeyInput::Pressed(53),
    })
    .unwrap();
    for _ in 0..16 {
        let _ = rt.drive(FRAME_NANOS, MAX_RUN_STEPS).unwrap();
    }
    assert!(rt.session().scheduler().gc_collections() > 0);

    // Start two-thread wait/notify + Thread.join and snapshot mid-execution!
    let t1 = rt.session().timeline().now_nanos();
    rt.enqueue_input(TimedInput {
        at_nanos: t1,
        key: KeyInput::Pressed(54),
    })
    .unwrap();
    let _ = rt.drive(FRAME_NANOS, 2_048).unwrap();
    let saved_mid = rt.save_snapshot().unwrap();

    // Continue to completion / quiescence on the original runtime.
    let mut original_stop = SchedulerRunStop::BudgetExhausted;
    for _ in 0..64 {
        original_stop = rt.drive(FRAME_NANOS, MAX_RUN_STEPS).unwrap();
        if matches!(
            original_stop,
            SchedulerRunStop::Complete | SchedulerRunStop::Quiescent
        ) {
            break;
        }
    }
    let expected_pixels = rt.session().surface().pixels().to_vec();
    let expected_steps = rt.session().scheduler().executed_steps();
    let expected_gc = rt.session().scheduler().gc_collections();

    // Restore the mid-ping-pong snapshot and run the exact same loop.
    rt.restore_snapshot(&saved_mid).unwrap();
    let mut restored_stop = SchedulerRunStop::BudgetExhausted;
    for _ in 0..64 {
        restored_stop = rt.drive(FRAME_NANOS, MAX_RUN_STEPS).unwrap();
        if matches!(
            restored_stop,
            SchedulerRunStop::Complete | SchedulerRunStop::Quiescent
        ) {
            break;
        }
    }
    assert_eq!(restored_stop, original_stop);
    assert_eq!(rt.session().surface().pixels(), expected_pixels.as_slice());
    assert_eq!(rt.session().scheduler().executed_steps(), expected_steps);
    assert_eq!(rt.session().scheduler().gc_collections(), expected_gc);
}

#[derive(Clone, Default)]
struct MemoryRecordStorage {
    data: Arc<Mutex<Option<Vec<u8>>>>,
    fail_saves: Arc<Mutex<bool>>,
}

impl RecordStorage for MemoryRecordStorage {
    fn load(&self) -> Result<Option<Vec<u8>>, RecordStorageError> {
        Ok(self.data.lock().unwrap().clone())
    }

    fn save(&mut self, bytes: &[u8]) -> Result<(), RecordStorageError> {
        if *self.fail_saves.lock().unwrap() {
            return Err(RecordStorageError::Io("injected storage failure".into()));
        }
        *self.data.lock().unwrap() = Some(bytes.to_vec());
        Ok(())
    }
}

#[test]
fn snapshot_restores_rms_to_durable_storage_and_rolls_back_atomically_on_io_failure() {
    let storage = MemoryRecordStorage::default();
    let shared_data = Arc::clone(&storage.data);
    let fail_flag = Arc::clone(&storage.fail_saves);

    let boot_with_storage = |storage: MemoryRecordStorage| {
        let surface = Surface::new(240, 320, 0xff00_0000).unwrap();
        let mut rt = MidletRuntime::new_from_package_with_limits(
            ANDROID_EMBED_JAR,
            None,
            1,
            surface,
            MidletLimits::frontend_defaults(),
        )
        .unwrap();
        rt.attach_record_storage(Box::new(storage)).unwrap();
        for _ in 0..8 {
            if rt.pending_operation().is_none() {
                break;
            }
            let _ = rt.drive(0, MAX_RUN_STEPS).unwrap();
        }
        rt.request_start().unwrap();
        for _ in 0..8 {
            if rt.pending_operation().is_none() {
                break;
            }
            let _ = rt.drive(0, MAX_RUN_STEPS).unwrap();
        }
        step_frames(&mut rt, 2);
        rt
    };

    // Launch 1 writes initial RMS state to durable storage.
    let mut rt1 = boot_with_storage(storage.clone());
    let saved_launch1 = rt1.save_snapshot().unwrap();
    let disk_launch1 = shared_data.lock().unwrap().clone().unwrap();
    let pixels_launch1 = rt1.session().surface().pixels().to_vec();
    drop(rt1);

    // Launch 2 increments the RMS launch counter on durable storage & changes the rendered screen.
    let mut rt2 = boot_with_storage(storage);
    let disk_launch2 = shared_data.lock().unwrap().clone().unwrap();
    assert_ne!(disk_launch1, disk_launch2);
    let pixels_launch2 = rt2.session().surface().pixels().to_vec();
    assert_ne!(pixels_launch1, pixels_launch2);
    let now_launch2 = rt2.session().timeline().now_nanos();

    // Inject a durable storage failure: restore MUST fail with RecordStorageCommit
    // and leave in-memory VM + RMS state completely untouched!
    *fail_flag.lock().unwrap() = true;
    assert_eq!(
        rt2.restore_snapshot(&saved_launch1),
        Err(SnapshotError::RecordStorageCommit)
    );
    assert_eq!(rt2.session().timeline().now_nanos(), now_launch2);
    assert_eq!(rt2.session().surface().pixels(), pixels_launch2.as_slice());
    assert_eq!(shared_data.lock().unwrap().clone().unwrap(), disk_launch2);

    // Clear the failure: restore succeeds and rolls durable storage back to launch 1.
    *fail_flag.lock().unwrap() = false;
    rt2.restore_snapshot(&saved_launch1).unwrap();
    assert_eq!(rt2.session().surface().pixels(), pixels_launch1.as_slice());
    assert_eq!(shared_data.lock().unwrap().clone().unwrap(), disk_launch1);
}

#[test]
fn snapshot_reopens_package_input_streams_and_rejects_corrupt_or_mismatched_inputs() {
    // Exercise MidletRuntime snapshot with an open PackageInputStream mid-read.
    let surface = Surface::new(16, 16, 0xff00_0000).unwrap();
    let mut rt_stream =
        MidletRuntime::new_from_package(LARGE_RESOURCE_JAR, None, 1, surface).unwrap();
    let _ = rt_stream.drive(0, MAX_RUN_STEPS).unwrap();
    rt_stream.request_start().unwrap();
    // Run a tiny slice so startApp opens Class.getResourceAsStream and begins reading.
    let _ = rt_stream.drive(0, 256).unwrap();
    let saved_stream = rt_stream.save_snapshot().unwrap();

    for _ in 0..64 {
        if matches!(
            rt_stream.drive(FRAME_NANOS, MAX_RUN_STEPS).unwrap(),
            SchedulerRunStop::Complete | SchedulerRunStop::Quiescent
        ) {
            break;
        }
    }
    let expected_stream_outcome = rt_stream.session().scheduler().thread_terminal_outcome(1);
    let expected_stream_state = rt_stream.state();

    // Restore into a fresh runtime (reopening PackageInputStream from the archive) and finish.
    let surface2 = Surface::new(16, 16, 0xff00_0000).unwrap();
    let mut rt_stream2 =
        MidletRuntime::new_from_package(LARGE_RESOURCE_JAR, None, 1, surface2).unwrap();
    rt_stream2.restore_snapshot(&saved_stream).unwrap();
    for _ in 0..64 {
        if matches!(
            rt_stream2.drive(FRAME_NANOS, MAX_RUN_STEPS).unwrap(),
            SchedulerRunStop::Complete | SchedulerRunStop::Quiescent
        ) {
            break;
        }
    }
    assert_eq!(
        rt_stream2.session().scheduler().thread_terminal_outcome(1),
        expected_stream_outcome
    );
    assert_eq!(rt_stream2.state(), expected_stream_state);

    // Exercise standalone SchedulerMachine snapshot (kilox-vm layer directly).
    let program = IntProgram::prepare_scheduler_bundle_from_jar(
        INPUT_STREAM_JAR,
        &[
            (b"InputStreamReaderProof", b"run", b"()I"),
            (b"InputStreamReaderProof", b"idle", b"()I"),
        ],
    )
    .unwrap();
    let mut vm = SchedulerMachine::new(program.clone()).unwrap();
    let _ = vm.run(128);
    let vm_snap = vm.save_snapshot().unwrap();
    assert_eq!(vm.run(10_000), SchedulerRunStop::Complete);
    let expected_vm_outcome = vm.thread_terminal_outcome(1);

    let mut vm2 = SchedulerMachine::new(program).unwrap();
    vm2.restore_snapshot(&vm_snap).unwrap();
    assert_eq!(vm2.run(10_000), SchedulerRunStop::Complete);
    assert_eq!(vm2.thread_terminal_outcome(1), expected_vm_outcome);

    // Exercise HeadlessSession snapshot envelope kind separation.
    let mut session = HeadlessSession::new_for_midlet(
        CANVAS_SCENE_JAR,
        b"CanvasSceneMidlet",
        Surface::new(240, 320, 0xff00_0000).unwrap(),
    )
    .unwrap();
    let saved_session = session.save_snapshot().unwrap();
    session.restore_snapshot(&saved_session).unwrap();

    // Hostile / negative snapshot validation tests (must never mutate live runtime!).
    let mut rt = boot_midlet(GAME_JAR, 240, 320);
    step_frames(&mut rt, 4);
    let valid = rt.save_snapshot().unwrap();
    let snapshot_now = rt.session().timeline().now_nanos();
    let snapshot_pixels = rt.session().surface().pixels().to_vec();

    // 1. Empty / truncated -> CorruptData or ChecksumMismatch
    assert_eq!(rt.restore_snapshot(&[]), Err(SnapshotError::CorruptData));
    assert_eq!(
        rt.restore_snapshot(&valid[..valid.len() / 2]),
        Err(SnapshotError::ChecksumMismatch)
    );

    // 2. Single bit flip -> ChecksumMismatch
    let mut bitflipped = valid.clone();
    bitflipped[24] ^= 0x80;
    assert_eq!(
        rt.restore_snapshot(&bitflipped),
        Err(SnapshotError::ChecksumMismatch)
    );

    // 3. Invalid magic (with recomputed valid CRC-32) -> InvalidMagic
    let mut bad_magic = valid[..valid.len() - 4].to_vec();
    bad_magic[0] = b'X';
    bad_magic.extend_from_slice(&crc32_ieee(&bad_magic).to_le_bytes());
    assert_eq!(
        rt.restore_snapshot(&bad_magic),
        Err(SnapshotError::InvalidMagic)
    );

    // 4. Unsupported schema version (with recomputed valid CRC-32) -> UnsupportedVersion
    let mut bad_version = valid[..valid.len() - 4].to_vec();
    bad_version[8..12].copy_from_slice(&99u32.to_le_bytes());
    bad_version.extend_from_slice(&crc32_ieee(&bad_version).to_le_bytes());
    assert_eq!(
        rt.restore_snapshot(&bad_version),
        Err(SnapshotError::UnsupportedVersion {
            found: 99,
            expected: SNAPSHOT_SCHEMA_VERSION,
        })
    );

    // Older layouts differ in arena placement (v2) and class ID encoding (v3).
    for version in [2u32, 3] {
        let mut legacy = valid[..valid.len() - 4].to_vec();
        legacy[8..12].copy_from_slice(&version.to_le_bytes());
        legacy.extend_from_slice(&crc32_ieee(&legacy).to_le_bytes());
        assert_eq!(
            rt.restore_snapshot(&legacy),
            Err(SnapshotError::UnsupportedVersion {
                found: version,
                expected: SNAPSHOT_SCHEMA_VERSION,
            })
        );
    }

    // 5. Wrong envelope kind (HeadlessSession snapshot given to MidletRuntime) -> InvalidState
    assert_eq!(
        rt.restore_snapshot(&saved_session),
        Err(SnapshotError::InvalidState)
    );

    // 6. Different JAR package -> PackageMismatch
    let mut other_jar_rt = boot_midlet(ANDROID_EMBED_JAR, 240, 320);
    assert_eq!(
        other_jar_rt.restore_snapshot(&valid),
        Err(SnapshotError::PackageMismatch)
    );

    // 7. Same JAR with mismatched screen dimensions -> ProgramMismatch
    let mut other_dims_rt = boot_midlet(GAME_JAR, 176, 220);
    assert_eq!(
        other_dims_rt.restore_snapshot(&valid),
        Err(SnapshotError::ProgramMismatch)
    );

    // Verify none of the failed restores mutated live state.
    assert_eq!(rt.session().timeline().now_nanos(), snapshot_now);
    assert_eq!(rt.session().surface().pixels(), snapshot_pixels.as_slice());
}

#[test]
fn snapshot_rejects_unresolved_m3g_render_pass_and_succeeds_after_release() {
    let mut rt = MidletRuntime::new_with_limits(
        M3G_IMMEDIATE_JAR,
        b"m3gprobe/M3gImmediateProof",
        Surface::new(64, 64, 0xff00_0000).unwrap(),
        MidletLimits::frontend_defaults(),
    )
    .unwrap();
    assert_eq!(rt.run(500), Ok(SchedulerRunStop::Complete));
    rt.request_start().unwrap();

    let mut rejected_bound_pass = false;
    for _ in 0..4_000 {
        match rt.run(31).unwrap() {
            SchedulerRunStop::BudgetExhausted => {
                if !rejected_bound_pass {
                    let is_bound = {
                        let scheduler = rt.session().scheduler();
                        let thread = scheduler.thread_id_at(0).unwrap();
                        scheduler.thread_frame_method_signature(thread, 0)
                            == Some((b"startApp".as_slice(), b"()V".as_slice()))
                            && scheduler
                                .thread_frame_pc(thread, 0)
                                .is_some_and(|pc| (300..950).contains(&pc))
                    };
                    if is_bound {
                        assert_eq!(rt.save_snapshot(), Err(SnapshotError::UnresolvedRenderPass));
                        rejected_bound_pass = true;
                    }
                }
            }
            SchedulerRunStop::Complete => break,
            other => panic!("unexpected stop: {other:?}"),
        }
    }
    assert!(rejected_bound_pass);
    // After releaseTarget() and completion, saving and restoring succeeds cleanly.
    let saved = rt.save_snapshot().unwrap();
    rt.restore_snapshot(&saved).unwrap();
}

#[test]
fn snapshot_preserves_private_and_ui_surface_ownership_and_rejects_shape_mismatch() {
    // 1. Non-UI session owns a private surface: mutate, save, overwrite, restore, mutate, continue.
    let mut non_ui = HeadlessSession::new(
        SESSION_ARCHIVE_JAR,
        SESSION_ROOTS,
        Surface::new(8, 6, 0).unwrap(),
    )
    .unwrap();
    let original_pixels: Vec<u32> = {
        let surface = non_ui
            .surface_mut()
            .expect("non-UI session owns private surface");
        surface.pixels_mut()[0] = 0xff11_2233;
        surface.pixels_mut()[7] = 0xff44_5566;
        surface.pixels_mut()[47] = 0xff77_8899;
        surface.pixels().to_vec()
    };
    assert_eq!(non_ui.run(1), SchedulerRunStop::BudgetExhausted);
    let saved_non_ui = non_ui.save_snapshot().unwrap();

    // Mutate pixels after save, then verify restore recovers exact dimensions and pixels.
    non_ui.surface_mut().unwrap().pixels_mut().fill(0xffaa_bbcc);
    non_ui.restore_snapshot(&saved_non_ui).unwrap();
    assert_eq!(non_ui.surface().dimensions(), (8, 6));
    assert_eq!(non_ui.surface().pixels(), original_pixels.as_slice());

    // 2. Mismatched private-surface shape flag (valid CRC) and mismatched dimensions both fail
    //    atomically with ProgramMismatch without altering pixels or preventing continuation.
    let mut wrong_dims = HeadlessSession::new(
        SESSION_ARCHIVE_JAR,
        SESSION_ROOTS,
        Surface::new(4, 4, 0).unwrap(),
    )
    .unwrap();
    let wrong_dims_snap = wrong_dims.save_snapshot().unwrap();
    assert_eq!(
        non_ui.restore_snapshot(&wrong_dims_snap),
        Err(SnapshotError::ProgramMismatch)
    );
    let mut flipped_flag = saved_non_ui[..saved_non_ui.len() - 4].to_vec();
    // Envelope header: 8 magic + 4 version + 1 kind + 32 pkg + 32 prog + 4 w + 4 h = 85 bytes.
    assert_eq!(flipped_flag[85], 1);
    flipped_flag[85] = 0;
    flipped_flag.extend_from_slice(&crc32_ieee(&flipped_flag).to_le_bytes());
    assert_eq!(
        non_ui.restore_snapshot(&flipped_flag),
        Err(SnapshotError::ProgramMismatch)
    );
    assert_eq!(non_ui.surface().pixels(), original_pixels.as_slice());
    // Surface remains mutable and execution finishes cleanly after rejected restores.
    non_ui
        .surface_mut()
        .expect("private surface stays mutable")
        .pixels_mut()[1] = 0xff12_3456;
    assert_eq!(non_ui.surface().pixels()[1], 0xff12_3456);
    assert_eq!(non_ui.run(MAX_RUN_STEPS), SchedulerRunStop::Complete);

    // 3. UI session delegates surface ownership to UiState: surface_mut() stays None across restore.
    let mut ui_session = HeadlessSession::new_for_midlet(
        CANVAS_SCENE_JAR,
        b"CanvasSceneMidlet",
        Surface::new(64, 64, 0xff00_0000).unwrap(),
    )
    .unwrap();
    assert!(ui_session.surface_mut().is_none());
    assert_eq!(ui_session.run(1_000), SchedulerRunStop::Complete);
    let ui_before = ui_session.surface().pixels().to_vec();
    let ui_snap = ui_session.save_snapshot().unwrap();
    // Flipping has_private_surface from 0 to 1 on a UI session snapshot fails with ProgramMismatch.
    let mut ui_flipped = ui_snap[..ui_snap.len() - 4].to_vec();
    assert_eq!(ui_flipped[85], 0);
    ui_flipped[85] = 1;
    ui_flipped.extend_from_slice(&crc32_ieee(&ui_flipped).to_le_bytes());
    assert_eq!(
        ui_session.restore_snapshot(&ui_flipped),
        Err(SnapshotError::ProgramMismatch)
    );
    ui_session.restore_snapshot(&ui_snap).unwrap();
    assert!(ui_session.surface_mut().is_none());
    assert_eq!(ui_session.surface().dimensions(), (64, 64));
    assert_eq!(ui_session.surface().pixels(), ui_before.as_slice());

    // End-to-end active UI MIDlet frame survives restore and continues rendering.
    let mut ui_rt = boot_midlet(GAME_JAR, 240, 320);
    step_frames(&mut ui_rt, 4);
    let rt_before = ui_rt.session().surface().pixels().to_vec();
    let rt_snap = ui_rt.save_snapshot().unwrap();
    step_frames(&mut ui_rt, 6);
    ui_rt.restore_snapshot(&rt_snap).unwrap();
    assert_eq!(ui_rt.session().surface().dimensions(), (240, 320));
    assert_eq!(ui_rt.session().surface().pixels(), rt_before.as_slice());
    step_frames(&mut ui_rt, 4);
}
