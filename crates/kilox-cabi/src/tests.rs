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
        let mut missing = config();
        missing.midlet_number = 99;
        assert_eq!(
            kilox_engine_create(
                VERSION,
                &missing,
                JAR.as_ptr(),
                JAR.len(),
                ptr::null(),
                0,
                &mut slot,
                &mut e
            ),
            INVALID_INPUT
        );
        assert_eq!(&e.message[..e.len as usize], b"Requested MIDlet is missing");
        e.message[0] = 77;
        assert_eq!(
            kilox_engine_create(
                VERSION + 1,
                &c,
                JAR.as_ptr(),
                3,
                ptr::null(),
                0,
                &mut slot,
                &mut e
            ),
            ABI_MISMATCH
        );
        assert_eq!(e.message[0], 77);
        assert_eq!(
            report(&mut e, || Err(classify(kilox_ffi::FfiError::InvalidLocale))),
            INVALID_INPUT
        );
        assert_eq!(&e.message[..e.len as usize], b"Invalid ASCII MIDP locale");
        assert_eq!(
            report(&mut e, || Err(classify(
                kilox_ffi::FfiError::PackageMismatch
            ))),
            INVALID_INPUT
        );
        assert_eq!(
            &e.message[..e.len as usize],
            b"JAR differs from inspected package"
        );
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
            assert_eq!(
                Engine::run(slot, |_| panic!("injected")),
                Err(INTERNAL.into())
            );
            assert_eq!(Engine::run(slot, |_| Ok(())), Err(POISONED.into()));
            assert_eq!(kilox_engine_destroy(&mut slot), OK);
            assert!(slot.is_null());
            assert_eq!(kilox_engine_destroy(&mut slot), OK);
        }
    }
}

use crate::tick::*;
#[allow(unsafe_code)]
fn prepared() -> *mut Engine {
    let mut p = ptr::null_mut();
    // SAFETY: initialized local configuration, live package and exclusive output.
    assert_eq!(
        unsafe {
            kilox_engine_create(
                VERSION,
                &config(),
                JAR.as_ptr(),
                JAR.len(),
                ptr::null(),
                0,
                &mut p,
                ptr::null_mut(),
            )
        },
        OK
    );
    p
}
fn step() -> Step {
    Step {
        size: size_of::<Step>() as u32,
        ..Step::default()
    }
}
fn frame() -> Frame {
    Frame {
        size: size_of::<Frame>() as u32,
        ..Frame::default()
    }
}

#[test]
#[allow(unsafe_code)]
fn budgeted_boot_pixels_input_and_invalidation() {
    let mut p = prepared();
    let mut s = Step::default();
    let mut f = frame();
    let null = ptr::null_mut();
    // SAFETY: all outputs live on this stack, read pixels only before next call.
    unsafe {
        assert_eq!(kilox_engine_advance(p, 0, &mut s, null), STRUCT_TOO_SMALL);
        s = step();
        assert_eq!(kilox_engine_advance(p, 0, &mut s, null), OK);
        assert_eq!((s.flags & 1, s.execution), (1, 2));
        assert_eq!(kilox_engine_advance(p, 10_000_000, &mut s, null), OK);
        assert_eq!((s.flags & 1, s.state), (0, 2));
        assert_eq!(kilox_engine_advance(p, 0, &mut s, null), OK);
        assert_eq!(kilox_engine_frame(p, &mut f), OK);
        assert_eq!((f.count, f.stride, f.height), (384, 16, 24));
        assert_eq!(
            std::slice::from_raw_parts(f.pixels, f.count),
            &[0xff112233; 384]
        );
        assert_eq!(kilox_engine_control(p, 7, null), OK);
        assert_eq!(kilox_engine_frame(p, &mut f), OK);
        assert_ne!(f.generation, s.generation);
        assert_eq!(kilox_engine_key(p, 49, 1), OK);
        assert_eq!(kilox_engine_advance(p, 16_666_667, &mut s, null), OK);
        assert_eq!(kilox_engine_frame(p, &mut f), OK);
        assert_eq!(*f.pixels, 0xff445566);
        assert_eq!(kilox_engine_pointer(p, 1, 2, 3, 1), UNSUPPORTED);
        assert_eq!(kilox_engine_pointer(p, 0, 2, 3, 0), BAD_ARGUMENT);
        assert_eq!(kilox_engine_control(p, 1, null), OK);
        assert_eq!(kilox_engine_advance(p, 0, &mut s, null), OK);
        // Emulation pause freezes execution while the MIDlet remains active.
        assert_eq!((s.state, s.execution), (2, 4));
        assert_eq!(kilox_engine_control(p, 2, null), OK);
        assert_eq!(kilox_engine_destroy(&mut p), OK);
    }
}

use crate::audio::*;
#[test]
#[allow(unsafe_code)]
fn device_lease_bounds_and_shutdown() {
    let mut p = prepared();
    let mut a = ptr::null_mut();
    let mut other = ptr::null_mut();
    let mut pcm = [123i16; 2050];
    let mut s = step();
    // SAFETY: initialized samples with two guards, leases never shared.
    unsafe {
        for dt in [0, 10_000_000, 0] {
            assert_eq!(kilox_engine_advance(p, dt, &mut s, ptr::null_mut()), OK)
        }
        assert_eq!(kilox_engine_take_audio(p, &mut a), OK);
        assert_eq!(kilox_engine_take_audio(p, &mut other), AUDIO_IN_USE);
        assert!(other.is_null());
        assert_eq!(kilox_audio_pull(a, ptr::null_mut(), 0), OK);
        assert_eq!(kilox_audio_pull(a, ptr::null_mut(), 1), BAD_ARGUMENT);
        assert_eq!(
            kilox_audio_pull(a, pcm.as_mut_ptr(), usize::MAX),
            BAD_ARGUMENT
        );
        assert_eq!(kilox_audio_pull(a, pcm[1..].as_mut_ptr(), 1024), OK);
        assert_eq!((pcm[0], pcm[2049]), (123, 123));
        assert!(pcm[1..2049]
            .as_chunks::<2>()
            .0
            .iter()
            .any(|v| v[0] != 0 && v[1] != 0));
        let mut uninit_pcm = [std::mem::MaybeUninit::<i16>::uninit(); 128];
        assert_eq!(kilox_audio_pull(a, uninit_pcm.as_mut_ptr().cast(), 64), OK);
        let init_pcm: [i16; 128] = uninit_pcm.map(|s| s.assume_init());
        assert!(init_pcm.iter().any(|&v| v != 0));
        assert_eq!(kilox_engine_control(p, 1, ptr::null_mut()), OK);
        assert_eq!(kilox_audio_pull(a, pcm.as_mut_ptr(), 1025), OK);
        assert_eq!(pcm, [0; 2050]);
        assert_eq!(kilox_audio_destroy(&mut a), OK);
        assert_eq!(kilox_engine_take_audio(p, &mut other), OK);
        assert_eq!(kilox_engine_destroy(&mut p), OK);
        pcm.fill(123);
        assert_eq!(kilox_audio_pull(other, pcm.as_mut_ptr(), 1025), OK);
        assert_eq!(pcm, [0; 2050]);
        assert_eq!(kilox_audio_destroy(&mut other), OK);
    }
}

use crate::storage::*;
#[test]
#[allow(unsafe_code)]
fn portable_images_outlive_engine_and_exchange_with_safe_rust() {
    let mut p = prepared();
    let (mut rms, mut saved) = (ptr::null_mut(), ptr::null_mut());
    let mut s = step();
    let null = ptr::null_mut();
    let mut data = ptr::null();
    let mut len = 0;
    let mut warnings = 9;
    // SAFETY: both immutable blobs remain live for all borrowed input reads.
    unsafe {
        for dt in [0, 10_000_000, 0] {
            assert_eq!(kilox_engine_advance(p, dt, &mut s, null), OK)
        }
        assert_eq!(kilox_engine_save_state(p, &mut saved, null), OK);
        assert_eq!(kilox_engine_export_rms(p, &mut rms, null), OK);
        assert_eq!(kilox_engine_destroy(&mut p), OK);
        assert_eq!(kilox_blob_view(rms, &mut data, &mut len), OK);
        let image = std::slice::from_raw_parts(data, len);
        let mut rust =
            KiloxEngine::prepare_runtime(JAR, None, 1, 16, 24, EngineConfig::default()).unwrap();
        rust.import_rms_bytes(image).unwrap();
        assert_eq!(rust.export_rms_bytes().unwrap(), image);
        let wrong = include_bytes!("../../../tests/fixtures/live-midi-burst-48_0.jar");
        let mut other =
            KiloxEngine::prepare_runtime(wrong, None, 1, 16, 24, EngineConfig::default()).unwrap();
        assert!(other.import_rms_bytes(image).is_err());
        assert_eq!(kilox_blob_view(saved, &mut data, &mut len), OK);
        let state = std::slice::from_raw_parts(data, len);
        assert!(other.load_state(state).is_err());
        rust.load_state(state).unwrap();
        assert_eq!(rust.cpu_frame().unwrap()[0], 0xff112233);
        rust.send_key(49, true).unwrap();
        rust.advance(16_666_667).unwrap();
        let updated = rust.save_state().unwrap();
        p = prepared();
        let records = rust.export_rms_bytes().unwrap();
        assert_eq!(
            kilox_engine_import_rms(p, records.as_ptr(), records.len(), null),
            OK
        );
        assert_eq!(
            kilox_engine_load_state(p, updated.as_ptr(), updated.len(), &mut warnings, null),
            OK
        );
        assert_eq!(warnings, 0);
        assert_eq!(
            kilox_engine_load_state(p, data, len - 1, &mut warnings, null),
            SNAPSHOT
        );
        assert_ne!(
            kilox_engine_import_rms(p, records.as_ptr(), records.len(), null),
            OK
        );
        let mut f = frame();
        assert_eq!(kilox_engine_frame(p, &mut f), OK);
        assert_eq!(*f.pixels, 0xff445566);
        assert_eq!(
            Blob::run(rms, |_| panic!("poison blob")),
            Err(INTERNAL.into())
        );
        assert_eq!(kilox_blob_view(rms, &mut data, &mut len), POISONED);
        assert_eq!(kilox_blob_destroy(&mut saved), OK);
        assert_eq!(kilox_blob_destroy(&mut rms), OK);
        assert_eq!(kilox_engine_destroy(&mut p), OK);
    }
}

// The package verifier runs this test in producer and consumer processes.
#[test]
fn native_package_oracle() {
    use std::fmt::Write;
    use std::mem::{align_of, offset_of};
    let mut layout = String::new();
    macro_rules! check {
        ($ty:ty, $name:literal, $($field:ident => $c:ident),+) => {{
            writeln!(layout, "CHECK_LAYOUT(Kilox{}, {}, {});",
                $name, size_of::<$ty>(), align_of::<$ty>()).unwrap();
            $(writeln!(layout, "CHECK_OFFSET(Kilox{}, {}, {});",
                $name, stringify!($c), offset_of!($ty, $field)).unwrap();)+
        }}
    }
    check!(package::PackageInfo, "PackageInfo", size => struct_size, count => count, name => name, name_len => name_len, vendor => vendor, vendor_len => vendor_len, version => version, version_len => version_len, digest => digest);
    check!(package::Entry, "Entry", size => struct_size, number => number, name => name, name_len => name_len, class_name => class_name, class_name_len => class_name_len, icon => icon, icon_len => icon_len);
    check!(ui::Screen, "Screen", size => struct_size, kind => kind, commands => commands, fields => fields, title => title, title_len => title_len);
    check!(ui::Command, "Command", size => struct_size, kind => command_type, priority => priority, label => label, label_len => label_len, long_label => long_label, long_len => long_label_len);
    check!(ui::Field, "Field", size => struct_size, constraints => constraints, max_size => max_utf16_units, label => label, label_len => label_len, initial => initial, initial_len => initial_len);
    check!(events::Event, "Event", size => struct_size, kind => kind, light => light, level => level, frequency => frequency, duration_ms => duration_ms, request_id => request_id, field_slot => field_slot, dropped => dropped, clipboard => clipboard, clipboard_len => clipboard_len, url => url, url_units => url_units);
    check!(Config, "Config", size => struct_size, width => width, height => height,
        midlet_number => midlet_number, audio_rate_hz => audio_rate_hz, flags => flags,
        initial_epoch_ms => initial_epoch_ms, locale => locale, locale_len => locale_len);
    check!(Error, "Error", size => struct_size, code => code, len => message_len,
        message => message);
    check!(Step, "Step", size => struct_size, state => state, execution => execution,
        flags => flags, width => width, height => height, generation => generation);
    check!(Frame, "Frame", size => struct_size, width => width, height => height,
        stride => stride_pixels, generation => generation, pixels => pixels, count => pixel_count);
    let mut e =
        KiloxEngine::prepare_runtime(JAR, None, 1, 16, 24, EngineConfig::default()).unwrap();
    for dt in [0, 10_000_000, 0] {
        e.advance(dt).unwrap();
    }
    let Some(directory) = std::env::var_os("KILOX_NATIVE_TEST_DIR") else {
        return;
    };
    let path = std::path::PathBuf::from(directory);
    let jar = include_bytes!("../../../tests/fixtures/android-embedding.jar");
    let mut counter =
        KiloxEngine::prepare_runtime(jar, None, 1, 240, 320, EngineConfig::default()).unwrap();
    let records = path.join("counter.rms");
    if std::env::var_os("KILOX_NATIVE_READ").is_some() {
        counter
            .import_rms_bytes(&std::fs::read(records).unwrap())
            .unwrap();
        counter.advance(0).unwrap();
        assert_eq!(counter.cpu_frame().unwrap()[20 * 240 + 130], 0xff902006);
        let mut fresh =
            KiloxEngine::prepare_runtime(JAR, None, 1, 16, 24, EngineConfig::default()).unwrap();
        let rms = std::fs::read(path.join("exchange.rms")).unwrap();
        fresh.import_rms_bytes(&rms).unwrap();
        assert_eq!(fresh.export_rms_bytes().unwrap(), rms);
        fresh
            .load_state(&std::fs::read(path.join("exchange.state")).unwrap())
            .unwrap();
        assert_eq!(fresh.cpu_frame().unwrap(), &[0xff112233; 384]);
    } else {
        counter.advance(0).unwrap();
        assert_eq!(counter.cpu_frame().unwrap()[20 * 240 + 130], 0xff902001);
        std::fs::write(records, counter.export_rms_bytes().unwrap()).unwrap();
        std::fs::write(path.join("layout.h"), layout).unwrap();
        std::fs::write(path.join("exchange.state"), e.save_state().unwrap()).unwrap();
        std::fs::write(path.join("exchange.rms"), e.export_rms_bytes().unwrap()).unwrap();
    }
}

#[test]
fn boundary_releases_caught_payload_and_contains_destructor_panics() {
    use std::sync::Arc;
    let owned = Arc::new(());
    let payload = owned.clone();
    assert_eq!(
        guard::<()>(|| std::panic::panic_any(payload)),
        Err(INTERNAL.into())
    );
    assert_eq!(Arc::strong_count(&owned), 1);
    struct ThrowsOnDrop;
    impl Drop for ThrowsOnDrop {
        fn drop(&mut self) {
            panic!("injected payload destructor")
        }
    }
    assert_eq!(
        guard::<()>(|| std::panic::panic_any(ThrowsOnDrop)),
        Err(INTERNAL.into())
    );
}

#[test]
#[allow(unsafe_code)]
fn native_package_profiles_and_bank() {
    use crate::package::*;
    let mut pkg = ptr::null_mut();
    let mut info = PackageInfo {
        size: size_of::<PackageInfo>() as u32,
        ..Default::default()
    };
    let mut entry = Entry {
        size: size_of::<Entry>() as u32,
        ..Default::default()
    };
    let mut icon = ptr::null_mut();
    let jad=format!("MIDlet-Name: Embedding Tests\nMIDlet-Vendor: Kilox Tests\nMIDlet-Version: 1.0\nMIDlet-Jar-URL: test.jar\nMIDlet-Jar-Size: {}\nMIDlet-Icon: /META-INF/MANIFEST.MF\n",JAR.len());
    let err = ptr::null_mut();
    // SAFETY: initialized separate slots, views read before releasing their owner.
    unsafe {
        assert_eq!(
            kilox_package_inspect(
                JAR.as_ptr(),
                JAR.len(),
                jad.as_ptr(),
                jad.len(),
                &mut pkg,
                &mut info,
                err
            ),
            OK
        );
        assert_eq!(info.count, 2);
        assert_eq!(kilox_package_entry(pkg, 0, &mut entry), BAD_ARGUMENT);
        assert_eq!(kilox_package_entry(pkg, 2, &mut entry), OK);
        assert_eq!(
            std::slice::from_raw_parts(entry.class_name, entry.class_name_len),
            b"EmbeddingBudgetFaultMidlet"
        );
        assert_eq!(
            kilox_package_icon(pkg, JAR.as_ptr(), JAR.len(), 1, 1, &mut icon, err),
            LIMIT
        );
        assert!(icon.is_null());
        assert_eq!(
            kilox_package_icon(pkg, JAR.as_ptr(), JAR.len(), 1, 1024, &mut icon, err),
            OK
        );
        assert_eq!(kilox_package_destroy(&mut pkg), OK);
        assert!((*icon).value.starts_with(b"Manifest-Version:"));
        assert_eq!(storage::kilox_blob_destroy(&mut icon), OK);
        let mut e = ptr::null_mut();
        for (version, flags, status) in [
            (65536, 0, OK),
            (65536, 256, BAD_ARGUMENT),
            (VERSION, 1280, BAD_ARGUMENT),
            (VERSION, 256, OK),
            (VERSION, 512, OK),
            (VERSION, 768, OK),
            (VERSION, 1024, OK),
        ] {
            let mut c = config();
            c.flags = flags;
            assert_eq!(
                kilox_engine_create(
                    version,
                    &c,
                    JAR.as_ptr(),
                    JAR.len(),
                    ptr::null(),
                    0,
                    &mut e,
                    err
                ),
                status
            );
            if status == OK {
                assert_eq!((*e).value.capabilities().device_profile as u32, flags >> 8);
                let bank = include_bytes!("../../../tests/fixtures/embedding-sine.sf2");
                assert_eq!(
                    kilox_engine_set_sound_bank(e, bank.as_ptr(), bank.len(), err),
                    OK
                );
                assert_eq!(kilox_engine_set_sound_bank(e, bank.as_ptr(), 2, err), AUDIO);
                assert!((*e).value.capabilities().sound_bank_selected);
                assert_eq!(kilox_engine_set_sound_bank(e, ptr::null(), 0, err), OK);
                assert!(!(*e).value.capabilities().sound_bank_selected);
                assert_eq!(kilox_engine_destroy(&mut e), OK);
            } else {
                assert!(e.is_null())
            }
        }
    }
}
