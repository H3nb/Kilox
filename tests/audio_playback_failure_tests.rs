// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{SchedulerRunStop, Value};
use kilox::session::MidletRuntime;
use kilox::surface::Surface;
#[cfg(feature = "legacy-checkpoint")]
use kilox::{
    execution::CheckpointError,
    session::{MidletError, SessionError},
};

const JAR: &[u8] = include_bytes!("fixtures/playback-failure-48_0.jar");
const CLASS: &[u8] = b"audio/PlaybackFailureMidlet";

fn started_runtime() -> MidletRuntime {
    let mut runtime =
        MidletRuntime::new_from_package(JAR, None, 1, Surface::new(1, 1, 0).unwrap()).unwrap();
    assert_eq!(runtime.run(8_192).unwrap(), SchedulerRunStop::Complete);
    runtime.request_start().unwrap();
    assert_eq!(runtime.run(65_536).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(runtime.session().playing_mp3().count(), 1);
    assert_eq!(runtime.session().playing_aac().count(), 1);
    runtime
}

fn field(runtime: &MidletRuntime, name: &[u8]) -> i32 {
    match runtime
        .session()
        .scheduler()
        .static_field_for_class(CLASS, name, b"I")
    {
        Some(Value::Int(value)) => value,
        other => panic!("missing guest field {name:?}: {other:?}"),
    }
}

#[test]
fn disabling_aac_preserves_amr_in_3gpp() {
    let mut runtime =
        MidletRuntime::new_from_package(JAR, None, 1, Surface::new(1, 1, 0).unwrap()).unwrap();
    runtime.set_aac_playback_supported(false);
    runtime.run(8_192).unwrap();
    runtime.request_start().unwrap();
    runtime.run(65_536).unwrap();
    assert_eq!(field(&runtime, b"amrContainer"), 1);
    assert_eq!(field(&runtime, b"aacStreamUnsupported"), 1);
    assert_eq!(field(&runtime, b"aacLocatorUnsupported"), 1);
    assert_eq!(field(&runtime, b"failures"), 0);
}

#[test]
fn terminal_audio_error_closes_player_and_runs_guest_stream_cleanup_once() {
    let mut runtime = started_runtime();
    let stream = runtime.session().playing_mp3().next().unwrap().player;
    let locator = runtime.session().playing_aac().next().unwrap().player;
    let foreign = started_runtime()
        .session()
        .playing_mp3()
        .next()
        .unwrap()
        .player;
    assert_eq!(stream.logical_id(), foreign.logical_id());
    assert!(!runtime.report_audio_playback_failure(foreign).unwrap());
    assert_eq!(field(&runtime, b"streamOrder"), 1);
    assert_eq!(field(&runtime, b"locatorOrder"), 1);

    assert!(runtime.report_audio_playback_failure(stream).unwrap());
    assert!(!runtime.report_audio_playback_failure(stream).unwrap());
    assert_eq!(runtime.session().playing_mp3().count(), 0);
    assert_eq!(runtime.session().playing_aac().count(), 1);
    runtime.run(8_192).unwrap();
    assert_eq!(field(&runtime, b"streamOrder"), 12);
    assert_eq!(field(&runtime, b"locatorOrder"), 1);
    assert_eq!(field(&runtime, b"closes"), 1);
    assert_eq!(field(&runtime, b"failures"), 0);

    assert!(runtime.report_audio_playback_failure(locator).unwrap());
    #[cfg(feature = "legacy-checkpoint")]
    assert!(matches!(
        runtime.checkpoint(),
        Err(MidletError::Session(SessionError::CoreCheckpoint(
            CheckpointError::UnsupportedState
        )))
    ));
    assert_eq!(runtime.run(8_192).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(runtime.session().playing_aac().count(), 0);
    assert_eq!(field(&runtime, b"locatorOrder"), 12);
    assert_eq!(field(&runtime, b"closes"), 1);
    assert_eq!(field(&runtime, b"failures"), 0);
    assert_eq!(field(&runtime, b"streamOrder"), 12);

    #[cfg(feature = "legacy-checkpoint")]
    {
        let saved = runtime.checkpoint().unwrap();
        let mut restored =
            MidletRuntime::new_from_package(JAR, None, 1, Surface::new(1, 1, 0).unwrap()).unwrap();
        restored.restore_checkpoint(&saved).unwrap();
        assert_eq!(field(&restored, b"streamOrder"), 12);
        assert_eq!(field(&restored, b"locatorOrder"), 12);
        assert_eq!(field(&restored, b"closes"), 1);
    }
}

#[test]
fn terminal_audio_error_follows_a_start_that_is_still_queued() {
    let mut runtime =
        MidletRuntime::new_from_package(JAR, None, 1, Surface::new(1, 1, 0).unwrap()).unwrap();
    runtime.run(8_192).unwrap();
    runtime.request_start().unwrap();
    let stream = (0..65_536)
        .find_map(|_| {
            runtime.run(1).unwrap();
            runtime
                .session()
                .playing_mp3()
                .next()
                .map(|voice| voice.player)
        })
        .expect("guest must start its MPEG player");
    assert_eq!(field(&runtime, b"streamOrder"), 0);
    assert!(runtime.report_audio_playback_failure(stream).unwrap());
    runtime.run(65_536).unwrap();
    assert_eq!(field(&runtime, b"streamOrder"), 12);
    assert_eq!(field(&runtime, b"locatorOrder"), 1);
    assert_eq!(field(&runtime, b"closes"), 1);
    assert_eq!(field(&runtime, b"failures"), 0);
}
