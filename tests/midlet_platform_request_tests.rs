// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    session::{
        MidletRuntime, MidletState, PlatformRequest, PlatformRequestDisposition,
        PlatformRequestError, PlatformRequestPolicy,
    },
    surface::Surface,
};
use std::sync::{Arc, Mutex};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};

const JAR: &[u8] = include_bytes!("fixtures/platform-request-48_0.jar");
#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_PLATFORM_REQUEST_IMAGE";
#[cfg(feature = "legacy-checkpoint")]
const MODE: &str = "KILOX_PLATFORM_REQUEST_MODE";
#[cfg(feature = "legacy-checkpoint")]
const OUTPUT: &str = "KILOX_PLATFORM_REQUEST_OUTPUT";

#[derive(Default)]
struct FixtureHostInbox {
    concurrent_requests: Vec<PlatformRequest>,
    cancellation_count: usize,
}

#[derive(Clone, Default)]
struct FixturePolicy {
    inbox: Arc<Mutex<FixtureHostInbox>>,
}

impl FixturePolicy {
    fn concurrent_requests(&self) -> Vec<PlatformRequest> {
        self.inbox.lock().unwrap().concurrent_requests.clone()
    }

    fn user_decision(&self, sequence: u64, accepted: bool) -> Option<PlatformRequest> {
        let mut inbox = self.inbox.lock().unwrap();
        let index = inbox
            .concurrent_requests
            .iter()
            .position(|request| request.sequence == sequence)?;
        let request = inbox.concurrent_requests.remove(index);
        accepted.then_some(request)
    }

    fn cancellation_count(&self) -> usize {
        self.inbox.lock().unwrap().cancellation_count
    }
}

impl PlatformRequestPolicy for FixturePolicy {
    fn classify(&self, url: &[u16]) -> Option<PlatformRequestDisposition> {
        let bytes = url
            .iter()
            .map(|unit| u8::try_from(*unit).ok())
            .collect::<Option<Vec<_>>>()?;
        let text = String::from_utf8(bytes).ok()?;
        match text.as_str() {
            "http://fixture.invalid/immediate"
            | "http://fixture.invalid/pair-first"
            | "http://fixture.invalid/pair-second" => Some(PlatformRequestDisposition::Concurrent),
            "tel:5550100" | "https://fixture.invalid/latest" => {
                Some(PlatformRequestDisposition::AfterMidletExit)
            }
            _ => None,
        }
    }

    fn submit_concurrent_request(&self, request: &PlatformRequest) -> bool {
        self.inbox
            .lock()
            .unwrap()
            .concurrent_requests
            .push(request.clone());
        true
    }

    fn cancel_pending_requests(&self) {
        let mut inbox = self.inbox.lock().unwrap();
        inbox.concurrent_requests.clear();
        inbox.cancellation_count += 1;
    }
}

fn runtime() -> MidletRuntime {
    MidletRuntime::new(
        JAR,
        b"PlatformRequestMidlet",
        Surface::new(1, 1, 0xff00_0000).unwrap(),
    )
    .unwrap()
}

fn field(vm: &MidletRuntime, name: &[u8]) -> i32 {
    let scheduler = vm.session().scheduler();
    let Some(kilox::execution::Value::Int(value)) =
        scheduler.instance_field(scheduler.launch_receiver().unwrap(), name, b"I")
    else {
        panic!("missing field {}", String::from_utf8_lossy(name));
    };
    value
}

fn advance_to_stage(vm: &mut MidletRuntime, stage: i32) {
    for _ in 0..2_000 {
        if field(vm, b"stage") >= stage {
            return;
        }
        vm.step().unwrap();
    }
    panic!("MIDlet did not reach stage {stage}");
}

fn start(vm: &mut MidletRuntime) {
    vm.run(2_000).unwrap();
    vm.request_start().unwrap();
}

fn latest(vm: &MidletRuntime) -> &PlatformRequest {
    vm.pending_platform_request()
        .expect("pending platform request")
}

#[cfg(feature = "legacy-checkpoint")]
fn repair_checksum(image: &mut [u8]) {
    let (body, checksum) = image.split_last_chunk_mut::<4>().unwrap();
    *checksum = rawzip::crc32(body).to_be_bytes();
}

fn finish_exit_request(vm: &mut MidletRuntime) {
    let mut fake_host_actions = Vec::new();
    let request = latest(vm).clone();
    assert_eq!(request.sequence, 3);
    assert_eq!(
        request.url.as_ref(),
        "https://fixture.invalid/latest"
            .encode_utf16()
            .collect::<Vec<_>>()
    );
    assert_eq!(
        request.disposition,
        PlatformRequestDisposition::AfterMidletExit
    );

    assert_eq!(
        vm.acknowledge_platform_request(request.sequence + 1, true),
        Err(PlatformRequestError::StaleRequest)
    );
    assert_eq!(
        vm.acknowledge_platform_request(request.sequence, true),
        Err(PlatformRequestError::MidletNotExited)
    );
    assert_eq!(latest(vm), &request);
    assert!(fake_host_actions.is_empty());

    vm.request_destroy(false).unwrap();
    assert_eq!(
        vm.run(2_000),
        Ok(kilox::execution::SchedulerRunStop::Complete)
    );
    assert_eq!(vm.state(), Some(MidletState::Destroyed));
    let acknowledged = vm
        .acknowledge_platform_request(request.sequence, true)
        .unwrap()
        .unwrap();
    fake_host_actions.push(acknowledged);
    assert_eq!(fake_host_actions, [request]);
    assert_eq!(vm.pending_platform_request(), None);
}

fn assert_settled_request(vm: &mut MidletRuntime) {
    let fake_host_actions: Vec<PlatformRequest> = Vec::new();
    assert!(vm.pending_platform_request().is_none());
    assert_eq!(
        vm.acknowledge_platform_request(3, true),
        Err(PlatformRequestError::NoPendingRequest)
    );
    assert!(fake_host_actions.is_empty());
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn platform_request_restore_worker() {
    let Some(input) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let mode = std::env::var(MODE).unwrap();
    let image = fs::read(input).unwrap();
    let mut vm = runtime();
    let policy = FixturePolicy::default();
    vm.set_platform_request_policy(policy.clone());
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), image);
    assert!(policy.concurrent_requests().is_empty());

    if mode == "pending" {
        finish_exit_request(&mut vm);
        fs::write(
            std::env::var_os(OUTPUT).map(PathBuf::from).unwrap(),
            vm.checkpoint().unwrap(),
        )
        .unwrap();
    } else {
        assert_settled_request(&mut vm);
        assert_eq!(vm.checkpoint().unwrap(), image);
    }
}

#[test]
fn guest_observes_immediate_exit_cancel_and_unsupported_requests() {
    let pending = || {
        let mut vm = runtime();
        let policy = FixturePolicy::default();
        vm.set_platform_request_policy(policy.clone());
        start(&mut vm);

        advance_to_stage(&mut vm, 1);
        assert_eq!(field(&vm, b"concurrentResult"), 0);
        assert!(vm.pending_platform_request().is_none());
        let first_request = policy.concurrent_requests();
        assert_eq!(first_request.len(), 1);
        assert_eq!(first_request[0].sequence, 1);
        assert_eq!(
            first_request[0].url.as_ref(),
            "http://fixture.invalid/immediate"
                .encode_utf16()
                .collect::<Vec<_>>()
        );
        assert_eq!(
            first_request[0].disposition,
            PlatformRequestDisposition::Concurrent
        );

        advance_to_stage(&mut vm, 2);
        assert_eq!(field(&vm, b"exitResult"), 1);
        assert_eq!(latest(&vm).sequence, 2);
        assert_eq!(
            latest(&vm).url.as_ref(),
            "tel:5550100".encode_utf16().collect::<Vec<_>>()
        );
        assert_eq!(
            latest(&vm).disposition,
            PlatformRequestDisposition::AfterMidletExit
        );

        advance_to_stage(&mut vm, 3);
        assert_eq!(field(&vm, b"unsupportedCaught"), 1);
        assert_eq!(latest(&vm).sequence, 2);

        advance_to_stage(&mut vm, 4);
        assert_eq!(field(&vm, b"nullCaught"), 1);
        assert_eq!(latest(&vm).sequence, 2);

        advance_to_stage(&mut vm, 5);
        assert_eq!(field(&vm, b"cancelResult"), 0);
        assert!(vm.pending_platform_request().is_none());
        assert!(policy.concurrent_requests().is_empty());
        assert_eq!(policy.cancellation_count(), 1);

        advance_to_stage(&mut vm, 6);
        assert_eq!(field(&vm, b"exitResult"), 1);
        assert_eq!(latest(&vm).sequence, 3);
        assert_eq!(
            latest(&vm).url.as_ref(),
            "https://fixture.invalid/latest"
                .encode_utf16()
                .collect::<Vec<_>>()
        );

        advance_to_stage(&mut vm, 7);
        assert_eq!(field(&vm, b"pairFirstResult"), 0);
        assert_eq!(latest(&vm).sequence, 3);
        advance_to_stage(&mut vm, 8);
        assert_eq!(field(&vm, b"pairSecondResult"), 0);
        assert_eq!(latest(&vm).sequence, 3);
        let pair = policy.concurrent_requests();
        assert_eq!(pair.len(), 2);
        assert_eq!(pair[0].sequence, 4);
        assert_eq!(
            pair[0].url.as_ref(),
            "http://fixture.invalid/pair-first"
                .encode_utf16()
                .collect::<Vec<_>>()
        );
        assert_eq!(pair[1].sequence, 5);
        assert_eq!(
            pair[1].url.as_ref(),
            "http://fixture.invalid/pair-second"
                .encode_utf16()
                .collect::<Vec<_>>()
        );

        while vm.pending_operation().is_some() {
            vm.step().unwrap();
        }
        assert_eq!(vm.state(), Some(MidletState::Active));
        (vm, policy)
    };
    let (mut vm, policy) = pending();
    assert_eq!(policy.concurrent_requests().len(), 2);
    #[cfg(feature = "legacy-checkpoint")]
    let image = vm.checkpoint().unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    let mut declined = {
        let mut vm = runtime();
        vm.restore_checkpoint(&image).unwrap();
        vm
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut declined = pending().0;
    let declined_sequence = latest(&declined).sequence;
    assert_eq!(
        declined.acknowledge_platform_request(declined_sequence, false),
        Ok(None)
    );
    assert!(declined.pending_platform_request().is_none());
    #[cfg(feature = "legacy-checkpoint")]
    {
        let declined_image = declined.checkpoint().unwrap();
        let mut declined_restore = runtime();
        declined_restore
            .restore_checkpoint(&declined_image)
            .unwrap();
        assert!(declined_restore.pending_platform_request().is_none());
    }

    #[cfg(feature = "legacy-checkpoint")]
    {
        let mut invalid_sequence = image.clone();
        let encoded_url = "https://fixture.invalid/latest"
            .encode_utf16()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<_>>();
        let url_start = invalid_sequence
            .windows(encoded_url.len())
            .position(|window| window == encoded_url)
            .expect("pending URL in checkpoint");
        let sequence_start = url_start
            .checked_sub(13)
            .expect("request header before URL");
        invalid_sequence[sequence_start..sequence_start + 8].copy_from_slice(&6u64.to_be_bytes());
        let mut invalid_disposition = image.clone();
        invalid_disposition[sequence_start + 8] = 0;
        const SESSION_START: usize = 16;
        let session_len = u32::from_be_bytes(
            invalid_sequence[12..16]
                .try_into()
                .expect("MIDlet checkpoint session length"),
        ) as usize;
        let session_end = SESSION_START + session_len;
        repair_checksum(&mut invalid_sequence[SESSION_START..session_end]);
        repair_checksum(&mut invalid_sequence);
        assert!(vm.restore_checkpoint(&invalid_sequence).is_err());
        assert_eq!(vm.checkpoint().unwrap(), image);
        repair_checksum(&mut invalid_disposition[SESSION_START..session_end]);
        repair_checksum(&mut invalid_disposition);
        assert!(vm.restore_checkpoint(&invalid_disposition).is_err());
        assert_eq!(vm.checkpoint().unwrap(), image);
        assert_eq!(policy.concurrent_requests().len(), 2);
        let previous_cancellations = policy.cancellation_count();
        vm.restore_checkpoint(&image).unwrap();
        assert!(policy.concurrent_requests().is_empty());
        assert_eq!(policy.cancellation_count(), previous_cancellations + 1);
        assert_eq!(vm.checkpoint().unwrap(), image);
        let session_header = image
            .windows(8)
            .position(|window| window == b"J2MSES\0\0")
            .expect("session checkpoint section");
        assert_eq!(
            &image[session_header + 8..session_header + 10],
            &8u16.to_be_bytes()
        );

        let unique = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!(
            "kilox-platform-request-{}-{unique}",
            std::process::id()
        ));
        let image_path = base.with_extension("pending");
        let settled_path = base.with_extension("settled");
        fs::write(&image_path, image).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "platform_request_restore_worker", "--nocapture"])
            .env(TRANSFER, &image_path)
            .env(MODE, "pending")
            .env(OUTPUT, &settled_path)
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
        let settled = fs::read(&settled_path).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "platform_request_restore_worker", "--nocapture"])
            .env(TRANSFER, &settled_path)
            .env(MODE, "settled")
            .output()
            .unwrap();
        fs::remove_file(image_path).unwrap();
        fs::remove_file(settled_path).unwrap();
        assert!(
            child.status.success(),
            "{} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
        assert!(!settled.is_empty());
    }

    #[cfg(not(feature = "legacy-checkpoint"))]
    {
        finish_exit_request(&mut vm);
        assert_settled_request(&mut vm);
    }
}

#[test]
fn no_platform_policy_means_no_ambient_dispatch() {
    let mut vm = runtime();
    start(&mut vm);
    while vm.pending_operation().is_some() {
        vm.step().unwrap();
    }
    assert_eq!(field(&vm, b"stage"), 8);
    assert_eq!(field(&vm, b"concurrentResult"), 0);
    assert_eq!(field(&vm, b"exitResult"), 0);
    assert_eq!(field(&vm, b"pairFirstResult"), 0);
    assert_eq!(field(&vm, b"pairSecondResult"), 0);
    assert!(vm.pending_platform_request().is_none());
}

#[test]
fn consecutive_concurrent_requests_reach_host_during_one_drive() {
    let mut vm = runtime();
    let policy = FixturePolicy::default();
    vm.set_platform_request_policy(policy.clone());
    start(&mut vm);

    assert_eq!(
        vm.drive(100, 2_000),
        Ok(kilox::execution::SchedulerRunStop::Complete)
    );
    assert_eq!(field(&vm, b"stage"), 8);
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(latest(&vm).sequence, 3);

    let requests = policy.concurrent_requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].sequence, 4);
    assert_eq!(requests[1].sequence, 5);
    assert_eq!(
        requests[0].url.as_ref(),
        "http://fixture.invalid/pair-first"
            .encode_utf16()
            .collect::<Vec<_>>()
    );
    assert_eq!(
        requests[1].url.as_ref(),
        "http://fixture.invalid/pair-second"
            .encode_utf16()
            .collect::<Vec<_>>()
    );

    let fake_host_actions = vec![policy.user_decision(requests[0].sequence, true).unwrap()];
    assert_eq!(policy.user_decision(requests[1].sequence, false), None);
    assert_eq!(fake_host_actions, [requests[0].clone()]);
    assert!(policy.concurrent_requests().is_empty());
}

#[test]
fn replacing_or_detaching_platform_policy_cancels_host_prompts() {
    let mut vm = runtime();
    let first_policy = FixturePolicy::default();
    vm.set_platform_request_policy(first_policy.clone());
    start(&mut vm);
    assert_eq!(
        vm.drive(100, 2_000),
        Ok(kilox::execution::SchedulerRunStop::Complete)
    );
    assert_eq!(first_policy.concurrent_requests().len(), 2);
    let cancellations_before_replacement = first_policy.cancellation_count();
    let deferred = latest(&vm).clone();

    let replacement_policy = FixturePolicy::default();
    vm.set_platform_request_policy(replacement_policy.clone());
    assert!(first_policy.concurrent_requests().is_empty());
    assert_eq!(
        first_policy.cancellation_count(),
        cancellations_before_replacement + 1
    );
    assert_eq!(latest(&vm), &deferred);

    vm.clear_platform_request_policy();
    assert_eq!(replacement_policy.cancellation_count(), 1);
    assert_eq!(latest(&vm), &deferred);
}
