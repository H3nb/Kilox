// SPDX-License-Identifier: GPL-3.0-only

#[cfg(feature = "legacy-checkpoint")]
use std::fs;
#[cfg(feature = "legacy-checkpoint")]
use std::process::Command;
#[cfg(feature = "legacy-checkpoint")]
use std::time::{SystemTime, UNIX_EPOCH};

use kilox::execution::{
    IntFrame, IntMachine, IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerTerminalOutcome,
    Step, Value,
};

const CLASS: &[u8] = include_bytes!("fixtures/compiled/FloatExecutionProof.class");
const COMPANION: &[u8] = include_bytes!("fixtures/compiled/MinimalClass.class");
const ENTRY: (&[u8], &[u8], &[u8]) = (b"FloatExecutionProof", b"answer", b"()I");
const FLOAT_CALL_PC: usize = 67;

fn assert_paused_float_values(frame: &IntFrame) {
    let quotient = Value::Float(4.25f32.to_bits());
    assert_eq!(frame.locals()[6], Some(quotient));
    assert_eq!(frame.operand_stack().last(), Some(&quotient));
}

#[test]
fn scalar_float_values_survive_frames_and_scheduling() {
    let mut single = IntMachine::new(
        IntProgram::prepare_class_bundle_from_bytes(&[CLASS], ENTRY.0, ENTRY.1, ENTRY.2).unwrap(),
    );
    let mut scheduled = SchedulerMachine::new(
        IntProgram::prepare_scheduler_bundle_from_bytes(
            &[CLASS, COMPANION],
            &[ENTRY, (b"MinimalClass", b"answer", b"()I")],
        )
        .unwrap(),
    )
    .unwrap();
    let first_thread = scheduled.thread_id_at(0).unwrap();
    let second_thread = scheduled.thread_id_at(1).unwrap();

    #[cfg(feature = "legacy-checkpoint")]
    if let Some(directory) = std::env::var_os("KILOX_FLOAT_CHECKPOINT_DIRECTORY") {
        let directory = std::path::PathBuf::from(directory);
        let single_image = fs::read(directory.join("single.bin")).unwrap();
        single.restore_checkpoint(&single_image).unwrap();
        assert_paused_float_values(&single.frames()[0]);
        assert_eq!(single.checkpoint().unwrap(), single_image);
        assert_eq!(single.run(600), Some(42));

        let scheduled_image = fs::read(directory.join("scheduled.bin")).unwrap();
        scheduled.restore_checkpoint(&scheduled_image).unwrap();
        assert_paused_float_values(&scheduled.thread_frames(first_thread).unwrap()[0]);
        assert_eq!(scheduled.checkpoint().unwrap(), scheduled_image);
        assert_eq!(scheduled.run(1_200), SchedulerRunStop::Complete);
        for thread in [first_thread, second_thread] {
            assert_eq!(
                scheduled.thread_terminal_outcome(thread),
                Some(SchedulerTerminalOutcome::Returned(42))
            );
        }
        return;
    }

    for _ in 0..600 {
        if single.frame_pc(0) == Some(FLOAT_CALL_PC) {
            break;
        }
        assert!(matches!(single.step(), Step::Advanced { .. }));
    }
    assert_eq!(single.frame_pc(0), Some(FLOAT_CALL_PC));
    assert_paused_float_values(&single.frames()[0]);
    assert_eq!(
        single.static_field(b"staticValue", b"F"),
        Some(Value::Float(3.5f32.to_bits()))
    );

    for _ in 0..1_200 {
        if scheduled.thread_frame_pc(first_thread, 0) == Some(FLOAT_CALL_PC) {
            break;
        }
        scheduled.step();
    }
    assert_eq!(
        scheduled.thread_frame_pc(first_thread, 0),
        Some(FLOAT_CALL_PC)
    );
    assert_paused_float_values(&scheduled.thread_frames(first_thread).unwrap()[0]);

    #[cfg(feature = "legacy-checkpoint")]
    {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("kilox-float-{}-{nonce}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        let single_path = directory.join("single.bin");
        let scheduled_path = directory.join("scheduled.bin");
        fs::write(&single_path, single.checkpoint().unwrap()).unwrap();
        fs::write(&scheduled_path, scheduled.checkpoint().unwrap()).unwrap();
        let resumed = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "scalar_float_values_survive_frames_and_scheduling",
                "--nocapture",
            ])
            .env("KILOX_FLOAT_CHECKPOINT_DIRECTORY", &directory)
            .output()
            .unwrap();
        fs::remove_file(single_path).unwrap();
        fs::remove_file(scheduled_path).unwrap();
        fs::remove_dir(directory).unwrap();
        assert!(
            resumed.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&resumed.stdout),
            String::from_utf8_lossy(&resumed.stderr)
        );
    }

    assert_eq!(single.run(600), Some(42));
    assert_eq!(scheduled.run(1_200), SchedulerRunStop::Complete);
    for thread in [first_thread, second_thread] {
        assert_eq!(
            scheduled.thread_terminal_outcome(thread),
            Some(SchedulerTerminalOutcome::Returned(42))
        );
    }
}
