// SPDX-License-Identifier: MPL-2.0

use kilox::execution::{ExecutionError, Value, MAX_RUN_STEPS};
use kilox::session::{
    MidletError, MidletFault, MidletHeapProfile, MidletLimits, MidletRuntime, RecordSlotError,
    RecordStorage,
};
use kilox_host::{
    Clear3d, DrawBatch3d, PipelineState3d, PlatformRequest, PlatformRequestDisposition,
    PlatformRequestError, PlatformRequestPolicy, RecordStorageError, Rect, RenderError3d,
    RenderTarget3d, Renderer3d, Surface, TextureFormat3d, TextureKey, TextureUpload, Viewport3d,
};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::*;

const CANVAS_JAR: &[u8] = include_bytes!("../../../tests/fixtures/canvas-scene-45_3.jar");
const AUDIO_FAILURE_JAR: &[u8] =
    include_bytes!("../../../tests/fixtures/playback-failure-48_0.jar");
const CONFIG_JAR: &[u8] = include_bytes!("../../../tests/fixtures/embedding-config-48_0.jar");
const CONFIG_CLASS: &[u8] = b"EmbeddingConfigMidlet";
const SOUNDFONT: &[u8] = include_bytes!("../../../tests/fixtures/embedding-sine.sf2");

#[test]
fn live_midi_survives_delayed_pulls_and_resets_on_guest_restart() {
    const JAR: &[u8] = include_bytes!("../../../tests/fixtures/live-midi-burst-48_0.jar");
    let config = EngineConfig {
        sound_bank: Some(SoundBank::from_bytes(SOUNDFONT).unwrap()),
        ..EngineConfig::default()
    };
    let mut engine = KiloxEngine::prepare_runtime(JAR, None, 1, 8, 8, config).unwrap();
    assert_eq!(engine.boot(0).unwrap(), RunStatus::Complete);
    let voice = engine.runtime.session().playing_live_midi().next().unwrap();
    let handle = voice.player.logical_id();
    assert_eq!(voice.events.len(), 608);
    assert_eq!(
        voice.events[..6]
            .iter()
            .map(|event| (event.channel, event.command, event.data1, event.data2))
            .collect::<Vec<_>>(),
        [
            (1, 0xB0, 0, 1),
            (1, 0xB0, 32, 1),
            (1, 0xC0, 42, 0),
            (0, 0xB0, 64, 127),
            (0, 0x90, 60, 110),
            (0, 0x80, 60, 0),
        ]
    );
    assert_eq!(engine.mixer.delivered_midi_sequence(handle), 0);

    let pull_peak = |engine: &mut KiloxEngine| {
        let mut stereo = [0i16; 8192];
        assert_eq!(engine.pull_audio_pcm(&mut stereo), 4096);
        stereo.into_iter().map(i16::unsigned_abs).max().unwrap()
    };
    assert!(pull_peak(&mut engine) > 100);
    assert_eq!(engine.mixer.delivered_midi_sequence(handle), 256);

    engine.pause();
    assert_eq!(pull_peak(&mut engine), 0);
    assert_eq!(engine.mixer.delivered_midi_sequence(handle), 256);
    engine.resume();
    engine.step_frame(0).unwrap();
    let tail = engine.runtime.session().playing_live_midi().next().unwrap();
    assert_eq!(tail.events.first().unwrap().seq, 257);
    assert_eq!(tail.events.last().unwrap().seq, 608);
    assert!(pull_peak(&mut engine) > 100);
    assert_eq!(engine.mixer.delivered_midi_sequence(handle), 512);
    pull_peak(&mut engine);
    assert_eq!(engine.mixer.delivered_midi_sequence(handle), 608);
    // The synth's effect tail can outlive the last channel message.
    for _ in 0..16 {
        pull_peak(&mut engine);
    }
    assert!(pull_peak(&mut engine) < 5);
    engine.step_frame(0).unwrap();
    assert!(engine
        .runtime
        .session()
        .playing_live_midi()
        .next()
        .unwrap()
        .events
        .is_empty());

    let press = |engine: &mut KiloxEngine, key: u8| {
        engine.send_key(i32::from(key), true).unwrap();
        engine.step_frame(16_666_667).unwrap();
    };
    press(&mut engine, b'1');
    assert_eq!(engine.mixer.delivered_midi_sequence(handle), 608);
    press(&mut engine, b'2'); // Stop and start occur in one guest callback.
    let voice = engine.runtime.session().playing_live_midi().next().unwrap();
    assert!(voice.events[0].is_stream_reset());
    assert_eq!(pull_peak(&mut engine), 0);
    press(&mut engine, b'3');
    assert!(pull_peak(&mut engine) > 100);
    press(&mut engine, b'4');
    assert_eq!(pull_peak(&mut engine), 0);
    press(&mut engine, b'5');
    assert!(pull_peak(&mut engine) > 100);
}

fn int_field(runtime: &MidletRuntime, class: &[u8], name: &[u8]) -> i32 {
    let value = runtime
        .session()
        .scheduler()
        .static_field_for_class(class, name, b"I");
    match value {
        Some(Value::Int(value)) => value,
        other => panic!("missing integer guest field {name:?}: {other:?}"),
    }
}

#[derive(Clone, Default)]
struct MemoryStorage(Arc<Mutex<Option<Vec<u8>>>>);

impl RecordStorage for MemoryStorage {
    fn load(&self) -> Result<Option<Vec<u8>>, RecordStorageError> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn save(&mut self, data: &[u8]) -> Result<(), RecordStorageError> {
        *self.0.lock().unwrap() = Some(data.to_vec());
        Ok(())
    }
}

struct StartupPolicy;

impl PlatformRequestPolicy for StartupPolicy {
    fn classify(&self, url: &[u16]) -> Option<PlatformRequestDisposition> {
        url.iter()
            .copied()
            .eq("https://fixture.invalid/boot".encode_utf16())
            .then_some(PlatformRequestDisposition::AfterMidletExit)
    }
    fn submit_concurrent_request(&self, _: &PlatformRequest) -> bool {
        false
    }
    fn cancel_pending_requests(&self) {}
}

struct BootRenderer(Arc<AtomicUsize>);

impl Renderer3d for BootRenderer {
    fn begin_target(
        &mut self,
        target: RenderTarget3d,
        _: Rect,
        _: bool,
        _: Option<&Surface>,
    ) -> Result<(), RenderError3d> {
        assert!(matches!(
            target,
            RenderTarget3d::Offscreen {
                width: 2,
                height: 2,
                ..
            }
        ));
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    fn clear(
        &mut self,
        _: Clear3d<'_>,
        _: Viewport3d,
        _: Option<Rect>,
    ) -> Result<(), RenderError3d> {
        Ok(())
    }
    fn sync_texture(&mut self, _: TextureUpload<'_>) -> Result<(), RenderError3d> {
        Ok(())
    }
    fn sync_texture_levels(
        &mut self,
        _: TextureKey,
        _: (u32, u32),
        _: TextureFormat3d,
        _: &[&[i8]],
    ) -> Result<(), RenderError3d> {
        Ok(())
    }
    fn retain_textures(&mut self, _: &mut dyn FnMut(u64) -> bool) {}
    fn draw(&mut self, _: &PipelineState3d, _: &DrawBatch3d<'_>) -> Result<(), RenderError3d> {
        Ok(())
    }
    fn draw_into(
        &mut self,
        _: RenderTarget3d,
        _: &mut Surface,
        _: Option<&mut [u32]>,
        _: Rect,
        _: &PipelineState3d,
        _: &DrawBatch3d<'_>,
    ) -> Result<(), RenderError3d> {
        Ok(())
    }
    fn end_target(
        &mut self,
        _: RenderTarget3d,
        _: Option<&mut Surface>,
    ) -> Result<(), RenderError3d> {
        Ok(())
    }
    fn invalidate_caches(&mut self) {}
}

#[test]
fn host_configuration_is_installed_before_constructor_and_start() {
    let storage = MemoryStorage::default();
    let renders = Arc::new(AtomicUsize::new(0));
    let config = EngineConfig {
        device_profile: DeviceProfile::SonyEricssonK800i,
        record_storage: Some(Box::new(storage.clone())),
        sound_bank: Some(SoundBank::from_bytes(SOUNDFONT).unwrap()),
        renderer_3d: Some(Box::new(BootRenderer(renders.clone()))),
        ..EngineConfig::default()
    };
    assert_eq!(config.limits.heap, MidletHeapProfile::Large.into());
    assert_eq!(config.limits.heap.array_bytes, 32 * 1024 * 1024);
    assert_eq!(
        config.limits.archive,
        MidletLimits::frontend_defaults().archive
    );
    // Seed the persisted blob via the guest, then reopen it as desktop does.
    let profile = DeviceProfile::SonyEricssonK800i;
    let open = || {
        MidletRuntime::new_from_package_with_limits(
            CONFIG_JAR,
            None,
            1,
            Surface::new(4, 4, 0xff00_0000).unwrap(),
            MidletHeapProfile::Large.into(),
        )
        .unwrap()
    };
    let mut seed = open();
    seed.set_device_profile(profile);
    assert!(!seed
        .attach_record_storage(Box::new(storage.clone()))
        .unwrap());
    seed.run(8_192).unwrap();
    seed.request_start().unwrap();
    seed.run(8_192).unwrap();
    assert_eq!(int_field(&seed, CONFIG_CLASS, b"startValue"), -1);
    let committed = storage.load().unwrap().unwrap();
    drop(seed);

    let mut engine = KiloxEngine::prepare_runtime(CONFIG_JAR, None, 1, 4, 4, config).unwrap();
    assert!(matches!(
        engine.import_rms_bytes(&committed),
        Err(FfiError::Storage(RecordSlotError::AlreadyAttached))
    ));
    assert_eq!(engine.export_rms_bytes().unwrap(), committed);
    engine.set_platform_request_policy(StartupPolicy);
    assert!(matches!(engine.step_frame(0), Err(FfiError::NotBooted)));
    assert_eq!(renders.load(Ordering::Relaxed), 0);
    assert!(engine.pending_platform_request().is_none());
    assert_eq!(
        storage.load().unwrap().as_deref(),
        Some(committed.as_slice())
    );
    assert_eq!(engine.boot(0).unwrap(), RunStatus::Complete);
    let mut desktop = open();
    desktop.set_device_profile(profile);
    desktop.set_platform_request_policy(StartupPolicy);
    assert!(desktop
        .attach_record_storage(Box::new(storage.clone()))
        .unwrap());
    desktop.run(8_192).unwrap();
    desktop.request_start().unwrap();
    desktop.run(8_192).unwrap();
    for (name, expected) in [
        (b"constructedValue".as_slice(), 73),
        (b"startValue", 73),
        (b"profileMatches", 1),
        (b"leftToHost", 1),
        (b"startCalls", 1),
    ] {
        assert_eq!(int_field(&engine.runtime, CONFIG_CLASS, name), expected);
        assert_eq!(int_field(&desktop, CONFIG_CLASS, name), expected);
    }
    assert_eq!(storage.load().unwrap(), Some(committed));
    assert_eq!(renders.load(Ordering::Relaxed), 1);
    let request = engine.pending_platform_request().unwrap().clone();
    assert_eq!(
        request.disposition,
        PlatformRequestDisposition::AfterMidletExit
    );
    assert_eq!(desktop.pending_platform_request(), Some(&request));
    assert_eq!(
        engine.acknowledge_platform_request(request.sequence, true),
        Err(PlatformRequestError::MidletNotExited)
    );
    let mut pcm = [0; 1024];
    engine.pull_audio_pcm(&mut pcm);
    assert!(pcm.iter().any(|&sample| sample != 0));

    engine.pause();
    assert_eq!(
        engine.step_frame(1_000_000).unwrap().state,
        EngineState::Active
    );
    assert_eq!(int_field(&engine.runtime, CONFIG_CLASS, b"pauseCalls"), 0);
    engine.pull_audio_pcm(&mut pcm);
    assert!(pcm.iter().all(|&sample| sample == 0));
    engine.resume();
    engine.request_midlet_pause().unwrap();
    assert_eq!(engine.step_frame(0).unwrap().state, EngineState::Paused);
    assert_eq!(int_field(&engine.runtime, CONFIG_CLASS, b"pauseCalls"), 1);
    engine.request_midlet_start().unwrap();
    assert_eq!(engine.step_frame(0).unwrap().state, EngineState::Active);
    assert_eq!(int_field(&engine.runtime, CONFIG_CLASS, b"startCalls"), 2);
    engine.request_midlet_destroy(true).unwrap();
    assert_eq!(engine.step_frame(0).unwrap().state, EngineState::Destroyed);
    assert_eq!(int_field(&engine.runtime, CONFIG_CLASS, b"destroyCalls"), 1);
    assert_eq!(
        engine.acknowledge_platform_request(request.sequence, true),
        Ok(Some(request))
    );
}

mod budgets {
    use super::*;
    use kilox::session::MidletOperation;

    const JAR: &[u8] = include_bytes!("../../../tests/fixtures/embedding-budget-48_0.jar");
    const CLASS: &[u8] = b"EmbeddingBudgetMidlet";
    const SUM: i32 = 71_994_000;

    fn open() -> KiloxEngine {
        KiloxEngine::prepare_runtime(JAR, None, 1, 16, 24, EngineConfig::default()).unwrap()
    }

    #[test]
    fn startup_resumes_after_budget_wait_and_emulator_pause() {
        let mut engine = open();
        engine.set_boot_budget(MAX_RUN_STEPS);
        engine.pause();
        assert_eq!(engine.boot(1_000_000).unwrap(), RunStatus::Paused);
        engine.resume();

        assert_eq!(engine.boot(0).unwrap(), RunStatus::BudgetExhausted);
        assert_eq!(
            engine.runtime.pending_operation(),
            Some(MidletOperation::Construct)
        );
        assert_eq!(int_field(&engine.runtime, CLASS, b"constructed"), 0);

        assert_eq!(engine.boot(0).unwrap(), RunStatus::BudgetExhausted);
        assert_eq!(
            engine.runtime.pending_operation(),
            Some(MidletOperation::Start)
        );
        assert_eq!(int_field(&engine.runtime, CLASS, b"constructed"), SUM);
        assert_eq!(int_field(&engine.runtime, CLASS, b"startWork"), 0);
        assert!(matches!(engine.step_frame(0), Err(FfiError::NotBooted)));

        assert_eq!(engine.boot(0).unwrap(), RunStatus::Quiescent);
        assert_eq!(int_field(&engine.runtime, CLASS, b"workerRuns"), 1);
        assert_eq!(int_field(&engine.runtime, CLASS, b"awake"), 0);
        assert_eq!(engine.boot(9_999_999).unwrap(), RunStatus::Quiescent);
        assert_eq!(engine.boot(1).unwrap(), RunStatus::Complete);
        assert_eq!(engine.boot(500_000_000).unwrap(), RunStatus::Complete);
        assert_eq!(engine.runtime.session().timeline().now_nanos(), 10_000_000);
        assert_eq!(int_field(&engine.runtime, CLASS, b"awake"), 1);
        assert_eq!(int_field(&engine.runtime, CLASS, b"startCalls"), 1);
    }

    #[test]
    fn large_budgets_complete_multiple_slices_and_keep_frame_time_and_audio_aligned() {
        let mut engine = open();
        assert_eq!(engine.boot(2_000_000).unwrap(), RunStatus::Quiescent);
        assert_eq!(int_field(&engine.runtime, CLASS, b"constructed"), SUM);
        assert_eq!(int_field(&engine.runtime, CLASS, b"startWork"), SUM);
        assert_eq!(engine.runtime.session().timeline().now_nanos(), 2_000_000);
        assert_eq!(engine.boot(10_000_000).unwrap(), RunStatus::Complete);
        assert!(engine.step_frame(0).unwrap().has_active_audio);
        assert_eq!(engine.framebuffer_argb()[0], 0xff11_2233);

        engine.set_frame_budget(MAX_RUN_STEPS);
        engine.send_key(i32::from(b'1'), true).unwrap();
        let step = engine.step_frame(5_000_000).unwrap();
        assert_eq!(step.execution, RunStatus::BudgetExhausted);
        assert!(engine.runtime.is_painting());
        assert_eq!(engine.framebuffer_argb()[0], 0xff11_2233);
        assert_eq!(int_field(&engine.runtime, CLASS, b"painted"), 0);
        assert_eq!(engine.runtime.session().timeline().now_nanos(), 17_000_000);

        engine.set_frame_budget(4 * MAX_RUN_STEPS);
        engine.send_key(i32::from(b'2'), true).unwrap();
        let step = engine.step_frame(10_000_000).unwrap();
        assert_ne!(step.execution, RunStatus::BudgetExhausted);
        assert_eq!(engine.framebuffer_argb()[0], 0xff77_8899);
        assert_eq!(int_field(&engine.runtime, CLASS, b"painted"), SUM);
        assert_eq!(engine.runtime.session().timeline().now_nanos(), 27_000_000);
        let voice = engine.runtime.session().playing_audio().next().unwrap();
        assert_eq!(
            voice.frame as u64,
            15 * u64::from(voice.sample_rate_hz) / 1000
        );
        let mut pcm = [0; 512];
        engine.pull_audio_pcm(&mut pcm);
        assert!(pcm.iter().any(|&sample| sample != 0));
        assert!(!engine.step_frame(100_000_000).unwrap().has_active_audio);
        engine.pull_audio_pcm(&mut pcm);
        assert!(pcm.iter().all(|&sample| sample == 0));
    }

    #[test]
    fn startup_distinguishes_guest_execution_failure_from_waiting() {
        assert!(matches!(
            KiloxEngine::create_runtime(JAR, None, 16, 24),
            Err(FfiError::BootWaiting)
        ));
        let mut engine =
            KiloxEngine::prepare_runtime(JAR, None, 2, 16, 24, EngineConfig::default()).unwrap();
        assert!(
            matches!(engine.boot(0), Err(FfiError::Midlet(MidletError::Fault(MidletFault::Execution(failure))))
            if failure.reason == ExecutionError::CallDepthExceeded)
        );
    }
}

#[test]
fn preparation_returns_host_storage_and_archive_errors() {
    let storage = MemoryStorage::default();
    let corrupt = b"invalid persisted blob";
    storage.clone().save(corrupt).unwrap();
    let config = EngineConfig {
        record_storage: Some(Box::new(storage.clone())),
        ..EngineConfig::default()
    };
    assert!(matches!(
        KiloxEngine::prepare_runtime(CONFIG_JAR, None, 1, 4, 4, config),
        Err(FfiError::Storage(RecordSlotError::InvalidImage))
    ));
    assert_eq!(storage.load().unwrap().as_deref(), Some(corrupt.as_slice()));

    let mut config = EngineConfig::default();
    config.limits.archive.archive_bytes = CONFIG_JAR.len() - 1;
    assert!(matches!(
        KiloxEngine::prepare_runtime_for_class(CONFIG_JAR, CONFIG_CLASS, 4, 4, config),
        Err(FfiError::Midlet(MidletError::Session(
            kilox::session::SessionError::Archive(kilox::archive::ArchiveError::LimitExceeded,)
        )))
    ));
}

#[test]
fn embedding_aac_feature_matches_guest_discovery_and_pcm() {
    let aac_enabled = cfg!(feature = "aac");
    let mut engine = KiloxEngine::create_runtime(AUDIO_FAILURE_JAR, None, 1, 1).unwrap();
    for _ in 0..2 {
        let frame = engine.step_frame(0).unwrap();
        assert_eq!(frame.state, EngineState::Active);
        assert!(frame.has_active_audio);
    }
    let session = engine.runtime.session();
    assert_eq!(session.playing_mp3().count(), 1);
    assert_eq!(session.playing_aac().count(), usize::from(aac_enabled));
    let field = |name: &[u8]| {
        session
            .scheduler()
            .static_field_for_class(b"audio/PlaybackFailureMidlet", name, b"I")
    };
    assert_eq!(field(b"streamOrder"), Some(Value::Int(1)));
    assert_eq!(
        field(b"locatorOrder"),
        Some(Value::Int(i32::from(aac_enabled)))
    );
    assert_eq!(
        field(b"aacQueries"),
        Some(Value::Int(if aac_enabled { 7 } else { 0 }))
    );
    for name in [b"aacStreamUnsupported".as_slice(), b"aacLocatorUnsupported"] {
        assert_eq!(field(name), Some(Value::Int(i32::from(!aac_enabled))));
    }
    assert_eq!(field(b"failures"), Some(Value::Int(0)));
    let mpeg = session.playing_mp3().next().unwrap().player;
    let mut pcm = [0; 4096];
    engine.pull_audio_pcm(&mut pcm);
    assert!(pcm.iter().any(|&sample| sample.unsigned_abs() > 1000));

    // Retire MPEG and verify the next output contains PCM from AAC alone.
    assert!(engine.runtime.report_audio_playback_failure(mpeg).unwrap());
    assert_eq!(engine.step_frame(0).unwrap().has_active_audio, aac_enabled);
    assert_eq!(engine.runtime.session().playing_mp3().count(), 0);
    engine.pull_audio_pcm(&mut pcm);
    if aac_enabled {
        assert!(pcm.iter().any(|&sample| sample.unsigned_abs() > 1000));
    } else {
        assert!(pcm.iter().all(|&sample| sample == 0));
    }
}

#[test]
fn kilox_engine_is_send_and_static() {
    fn assert_send_static<T: Send + 'static>() {}
    assert_send_static::<KiloxEngine>();
    assert_send_static::<EngineConfig>();
}

#[test]
fn visible_form_command_activates_without_exposing_guest_handles() {
    let jar = include_bytes!("../../../tests/fixtures/lcdui-form-command-48_0.jar");
    let mut engine = KiloxEngine::create_runtime(jar, None, 240, 320).unwrap();
    engine.step_frame(16_666_667).unwrap();
    let before = engine.framebuffer_argb().to_vec();
    assert!(!engine.activate_visible_command(1).unwrap());
    assert!(engine.activate_visible_command(0).unwrap());
    engine.step_frame(16_666_667).unwrap();
    assert!(!engine.activate_visible_command(0).unwrap());
    assert!(
        engine.framebuffer_argb() != before,
        "Form command did not display Applied"
    );
}

#[test]
fn end_to_end_ffi_smoke_steps_frames_input_and_audio() {
    let mut engine =
        KiloxEngine::create_runtime_for_class(CANVAS_JAR, b"CanvasSceneMidlet", 120, 160)
            .expect("engine should boot CanvasSceneMidlet");

    assert_eq!(engine.framebuffer_dimensions(), (120, 160));
    assert_eq!(engine.framebuffer_argb().len(), 120 * 160);

    engine.send_key(-5, true).unwrap();
    engine.send_key(-5, false).unwrap();
    engine.send_pointer(24, 32, PointerAction::Pressed).unwrap();
    engine.send_pointer(30, 40, PointerAction::Dragged).unwrap();
    engine
        .send_pointer(30, 40, PointerAction::Released)
        .unwrap();

    let step = engine.step_frame(16_666_667).unwrap();
    assert_eq!(step.width, 120);
    assert_eq!(step.height, 160);
    assert_ne!(step.state, EngineState::Booting);

    let mut pcm = [0i16; 256];
    let frames = engine.pull_audio_pcm(&mut pcm);
    assert_eq!(frames, 128);

    // Verify engine can be moved across threads cleanly.
    let handle = std::thread::spawn(move || {
        let next = engine.step_frame(16_666_667).unwrap();
        next.width == 120 && next.height == 160
    });
    assert!(handle.join().unwrap());
}

#[test]
fn save_and_load_state_resets_audio_mixer_and_restores_live_midi_timeline() {
    const JAR: &[u8] = include_bytes!("../../../tests/fixtures/live-midi-burst-48_0.jar");
    let config = EngineConfig {
        sound_bank: Some(SoundBank::from_bytes(SOUNDFONT).unwrap()),
        ..EngineConfig::default()
    };
    let mut engine = KiloxEngine::prepare_runtime(JAR, None, 1, 8, 8, config).unwrap();
    assert_eq!(engine.boot(0).unwrap(), RunStatus::Complete);

    // Save right after boot while all 608 live MIDI messages are still queued.
    let saved = engine.save_state().unwrap();
    assert!(!saved.is_empty());

    // Pull audio to advance the mixer's delivered_seq and drain the guest queue.
    let mut stereo = [0i16; 8192];
    for _ in 0..4 {
        let _ = engine.pull_audio_pcm(&mut stereo);
        let _ = engine.step_frame(16_666_667).unwrap();
    }
    assert!(engine
        .runtime
        .session()
        .playing_live_midi()
        .next()
        .unwrap()
        .events
        .is_empty());

    // Corrupt snapshot must fail atomically without modifying state.
    let mut corrupt = saved.clone();
    corrupt[16] ^= 0xff;
    assert!(matches!(
        engine.load_state(&corrupt),
        Err(FfiError::Snapshot(SnapshotError::ChecksumMismatch))
    ));
    assert!(engine
        .runtime
        .session()
        .playing_live_midi()
        .next()
        .unwrap()
        .events
        .is_empty());

    // Loading the valid snapshot resets mixer delivered_seq and restores all 608 events!
    engine.load_state(&saved).unwrap();
    let restored = engine.runtime.session().playing_live_midi().next().unwrap();
    assert_eq!(restored.events.len(), 608);
    let handle = restored.player.logical_id();
    assert_eq!(engine.mixer.delivered_midi_sequence(handle), 0);
    let _ = engine.pull_audio_pcm(&mut stereo);
    assert!(stereo.into_iter().map(i16::unsigned_abs).max().unwrap() > 100);
}

#[test]
fn engine_send_multi_pointer_and_optional_device_feedback_clipboard_config() {
    struct CountingFeedback(Arc<AtomicUsize>);
    impl DeviceFeedback for CountingFeedback {
        fn set_lights(&self, _light: u8, _level: u8) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
    struct CountingClipboard(Arc<AtomicUsize>);
    impl HostClipboard for CountingClipboard {
        fn copy_text(&self, _text: &str) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    let fb_hits = Arc::new(AtomicUsize::new(0));
    let clip_hits = Arc::new(AtomicUsize::new(0));
    let config = EngineConfig {
        device_profile: DeviceProfile::NokiaTouch,
        device_feedback: Some(Box::new(CountingFeedback(Arc::clone(&fb_hits)))),
        clipboard: Some(Box::new(CountingClipboard(Arc::clone(&clip_hits)))),
        ..EngineConfig::default()
    };
    let mut engine =
        KiloxEngine::prepare_runtime_for_class(CANVAS_JAR, b"CanvasSceneMidlet", 120, 160, config)
            .unwrap();
    assert_eq!(engine.boot(0).unwrap(), RunStatus::Complete);

    // send_pointer and send_multi_pointer both enqueue cleanly without disrupting each other.
    engine.send_pointer(10, 10, PointerAction::Pressed).unwrap();
    engine
        .send_multi_pointer(1, 50, 60, PointerAction::Pressed)
        .unwrap();
    engine
        .send_multi_pointer(1, 70, 80, PointerAction::Dragged)
        .unwrap();
    engine
        .send_multi_pointer(1, 70, 80, PointerAction::Released)
        .unwrap();
    engine
        .send_pointer(10, 10, PointerAction::Released)
        .unwrap();

    // Save/load state preserves queued multi-pointer events cleanly.
    let saved = engine.save_state().unwrap();
    engine.step_frame(16_666_667).unwrap();
    engine.load_state(&saved).unwrap();
    let step = engine.step_frame(16_666_667).unwrap();
    assert_eq!(step.state, EngineState::Active);
    assert_eq!(fb_hits.load(Ordering::Relaxed), 0);
    assert_eq!(clip_hits.load(Ordering::Relaxed), 0);
}

#[test]
fn engine_config_defaults_to_no_vfs_and_accepts_memory_vfs() {
    assert!(EngineConfig::default().vfs.is_none());
    let vfs = DeviceProfile::NokiaS40.default_memory_vfs(256 * 1024);
    let config = EngineConfig {
        device_profile: DeviceProfile::NokiaS40,
        vfs: Some(Box::new(vfs)),
        ..EngineConfig::default()
    };
    let mut engine =
        KiloxEngine::prepare_runtime_for_class(CANVAS_JAR, b"CanvasSceneMidlet", 120, 160, config)
            .unwrap();
    assert_eq!(engine.boot(0).unwrap(), RunStatus::Complete);
    assert!(engine.runtime.vfs().is_some());
    assert_eq!(engine.runtime.vfs().unwrap().roots().len(), 2);
}

#[test]
fn engine_config_wires_optional_http_socket_transports_and_record_limits() {
    use kilox_host::{
        HttpRequest, HttpResponse, HttpTransport, HttpTransportError, SocketHandle,
        SocketOpenRequest, SocketTransport, SocketTransportError,
    };

    struct DenyHttp;
    impl HttpTransport for DenyHttp {
        fn perform(&mut self, _: &HttpRequest) -> Result<HttpResponse, HttpTransportError> {
            Err(HttpTransportError::Denied)
        }
    }
    struct DenySocket;
    impl SocketTransport for DenySocket {
        fn open(&mut self, _: &SocketOpenRequest) -> Result<SocketHandle, SocketTransportError> {
            Err(SocketTransportError::Denied)
        }
        fn read(&mut self, _: SocketHandle, _: &mut [u8]) -> Result<usize, SocketTransportError> {
            Err(SocketTransportError::Closed)
        }
        fn write(&mut self, _: SocketHandle, _: &[u8]) -> Result<usize, SocketTransportError> {
            Err(SocketTransportError::Closed)
        }
        fn close(&mut self, _: SocketHandle) -> Result<(), SocketTransportError> {
            Ok(())
        }
        fn remote_address(&self, _: SocketHandle) -> Result<String, SocketTransportError> {
            Err(SocketTransportError::Closed)
        }
        fn remote_port(&self, _: SocketHandle) -> Result<u16, SocketTransportError> {
            Err(SocketTransportError::Closed)
        }
        fn local_address(&self, _: SocketHandle) -> Result<String, SocketTransportError> {
            Err(SocketTransportError::Closed)
        }
        fn local_port(&self, _: SocketHandle) -> Result<u16, SocketTransportError> {
            Err(SocketTransportError::Closed)
        }
    }

    let defaults = EngineConfig::default();
    assert!(defaults.http_transport.is_none());
    assert!(defaults.socket_transport.is_none());
    assert_eq!(
        defaults.limits.records,
        kilox::session::RecordLimits::large()
    );

    let config = EngineConfig {
        limits: MidletLimits {
            records: kilox::session::RecordLimits::default(),
            ..MidletLimits::frontend_defaults()
        },
        http_transport: Some(Box::new(DenyHttp)),
        socket_transport: Some(Box::new(DenySocket)),
        ..EngineConfig::default()
    };
    let mut engine =
        KiloxEngine::prepare_runtime_for_class(CANVAS_JAR, b"CanvasSceneMidlet", 120, 160, config)
            .unwrap();
    assert_eq!(engine.boot(0).unwrap(), RunStatus::Complete);
    assert_eq!(
        engine.runtime.session().records().limits(),
        kilox::session::RecordLimits::default()
    );
    engine.clear_http_transport();
    engine.clear_socket_transport();
}

#[test]
fn restore_reports_audio_failure_after_commit_and_recovers() {
    let storage = MemoryStorage::default();
    let config = EngineConfig {
        record_storage: Some(Box::new(storage.clone())),
        sound_bank: Some(SoundBank::from_bytes(SOUNDFONT).unwrap()),
        ..EngineConfig::default()
    };
    let jar = include_bytes!("../../../tests/fixtures/live-midi-burst-48_0.jar");
    let mut engine = KiloxEngine::prepare_runtime(jar, None, 1, 8, 8, config).unwrap();
    engine.boot(0).unwrap();
    let saved = engine.save_state().unwrap();
    engine.step_frame(20_000_000).unwrap();
    let live = engine.save_state().unwrap();
    assert_ne!(live, saved);
    assert!(engine.load_state(&saved[..saved.len() - 1]).is_err());
    assert_eq!(engine.save_state().unwrap(), live);
    engine
        .restore_with_audio(&saved, |engine| {
            assert!(storage.load().unwrap().is_some());
            assert_eq!(engine.save_state().unwrap(), saved);
            Err(FfiError::PlaybackReport(ExecutionError::CallDepthExceeded))
        })
        .unwrap();
    assert!(matches!(
        engine.take_restore_audio_warning(),
        Some(FfiError::PlaybackReport(_))
    ));
    assert!(engine.take_restore_audio_warning().is_none());
    engine.step_frame(0).unwrap();
    let mut pcm = [0; 2048];
    engine.pull_audio_pcm(&mut pcm);
    assert!(pcm.iter().any(|&s| s != 0));
    engine.load_state(&saved).unwrap();
    assert!(engine.take_restore_audio_warning().is_none());
}
