// SPDX-License-Identifier: MPL-2.0
use super::*;
use std::{mem::size_of, ptr};
const JAR: &[u8] = include_bytes!("../../../tests/fixtures/embedding-budget-48_0.jar");
fn config() -> Config {
    Config {
        size: size_of::<Config>() as u32,
        width: 16,
        height: 24,
        midlet_number: 1,
        audio_rate_hz: 0,
        flags: 0,
        initial_epoch_ms: 0,
        locale: ptr::null(),
        locale_len: 0,
    }
}

#[test]
#[allow(unsafe_code)]
fn creation_contract() {
    let mut c = config();
    let mut slot = ptr::null_mut();
    let mut e = Error {
        size: size_of::<Error>() as u32,
        code: 0,
        len: 0,
        message: [0; 256],
    };
    // SAFETY: stack outputs, static bytes and initialized config, all disjoint.
    unsafe {
        for version in [0, VERSION + 1, 2 << 16] {
            assert_eq!(
                kilox_engine_create(
                    version,
                    ptr::null(),
                    ptr::null(),
                    0,
                    ptr::null(),
                    0,
                    &mut slot,
                    ptr::null_mut()
                ),
                ABI_MISMATCH
            );
        }
        c.size -= 1;
        assert_eq!(
            kilox_engine_create(
                VERSION,
                &c,
                JAR.as_ptr(),
                JAR.len(),
                ptr::null(),
                0,
                &mut slot,
                &mut e
            ),
            STRUCT_TOO_SMALL
        );
        c.size += 1;
        assert_ne!(
            kilox_engine_create(
                VERSION,
                &c,
                JAR.as_ptr(),
                3,
                ptr::null(),
                0,
                &mut slot,
                &mut e
            ),
            OK
        );
        assert!(slot.is_null() && e.len > 0 && e.message[e.len as usize] == 0);
        for _ in 0..3 {
            assert_eq!(
                kilox_engine_create(
                    VERSION,
                    &c,
                    JAR.as_ptr(),
                    JAR.len(),
                    ptr::null(),
                    0,
                    &mut slot,
                    &mut e
                ),
                OK
            );
            assert_eq!(e.len, 0);
            assert_eq!(Engine::run(slot, |_| panic!("injected")), Err(INTERNAL));
            assert_eq!(Engine::run(slot, |_| Ok(())), Err(POISONED));
            assert_eq!(kilox_engine_destroy(&mut slot), OK);
            assert!(slot.is_null());
            assert_eq!(kilox_engine_destroy(&mut slot), OK);
        }
    }
}
