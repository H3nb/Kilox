// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    execution::Value,
    session::{MidletRuntime, MidletState},
    surface::Surface,
};

fn start(jar: &[u8]) -> MidletRuntime {
    let mut vm =
        MidletRuntime::new_from_package(jar, None, 1, Surface::new(1, 1, 0).unwrap()).unwrap();
    vm.run(50_000).unwrap();
    vm.request_start().unwrap();
    vm.run(50_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
    vm
}

#[test]
fn siemens_player_array_preserves_media_errors_and_drives_midi() {
    let mut vm = start(include_bytes!("../fixtures/siemens-media-48_0.jar"));
    assert_eq!(
        vm.session().scheduler().static_field(b"checks", b"I"),
        Some(Value::Int(255))
    );
    {
        let mut voices = vm.session().playing_midi();
        let midi = voices.next().unwrap();
        assert_eq!(midi.volume, 64);
        assert_eq!(midi.remaining_passes, 2);
        assert_eq!(midi.duration_nanos, 500_000_000);
        assert!(voices.next().is_none());
    }
    vm.drive(550_000_000, 50_000).unwrap();
    assert_eq!(
        vm.session().playing_midi().next().unwrap().remaining_passes,
        1
    );
    vm.drive(500_000_000, 50_000).unwrap();
    assert_eq!(vm.session().playing_midi().count(), 0);
}

#[test]
fn mmpp_preserves_active_source_on_error_and_resumes_at_paused_position() {
    let mut vm = start(include_bytes!("../fixtures/mmpp-media-48_0.jar"));
    let check = |vm: &MidletRuntime, value| {
        assert_eq!(
            vm.session().scheduler().static_field(b"checks", b"I"),
            Some(Value::Int(value))
        );
    };
    check(&vm, 15);
    {
        let midi = vm.session().playing_midi().next().unwrap();
        assert_eq!(midi.volume, 60);
        assert_eq!(midi.remaining_passes, -1);
    }
    vm.drive(100_000_000, 50_000).unwrap();
    assert_eq!(vm.session().playing_midi().count(), 0);
    vm.drive(150_000_000, 50_000).unwrap();
    assert_eq!(
        vm.session().playing_midi().next().unwrap().position_nanos,
        100_000_000
    );
    vm.drive(100_000_000, 50_000).unwrap();
    check(&vm, 31);
    {
        let mut voices = vm.session().playing_midi();
        let midi = voices.next().unwrap();
        assert_eq!(midi.volume, 100);
        assert_eq!(midi.position_nanos, 0);
        assert_eq!(midi.remaining_passes, 1);
        assert!(voices.next().is_none());
    }
    vm.drive(500_000_000, 50_000).unwrap();
    assert_eq!(vm.session().playing_midi().count(), 0);
}
