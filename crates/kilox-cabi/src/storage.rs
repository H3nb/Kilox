// SPDX-License-Identifier: MPL-2.0
use super::*;
pub(super) type Blob = Handle<Vec<u8>>;

// SAFETY: owner supplies disjoint exclusive engine, slot and optional error.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_engine_save_state(
    p: *mut Engine,
    out: *mut *mut Blob,
    err: *mut Error,
) -> u32 {
    // SAFETY: check the output slot before serializing, transfer ownership once.
    unsafe {
        report(err, || {
            Engine::run(p, |e| {
                let slot = empty(out)?;
                Blob::publish(slot, e.save_state().map_err(classify)?);
                Ok(())
            })
        })
    }
}

// SAFETY: owner supplies disjoint exclusive engine, slot and optional error.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_engine_export_rms(
    p: *mut Engine,
    out: *mut *mut Blob,
    err: *mut Error,
) -> u32 {
    // SAFETY: the checked empty slot receives the independent RMS image.
    unsafe {
        report(err, || {
            Engine::run(p, |e| {
                let slot = empty(out)?;
                Blob::publish(slot, e.export_rms_bytes().map_err(classify)?);
                Ok(())
            })
        })
    }
}

// SAFETY: immutable live blob, disjoint output addresses, no concurrent destroy.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_blob_view(
    blob: *const Blob,
    data: *mut *const u8,
    len: *mut usize,
) -> u32 {
    guard(|| {
        range(blob, 1)?;
        range(data, 1)?;
        range(len, 1)?;
        // SAFETY: host retains the blob throughout all reads of this allocation.
        unsafe {
            let bytes = (*blob).value.as_slice();
            data.write(bytes.as_ptr());
            len.write(bytes.len());
        }
        Ok(())
    })
    .map_or_else(|failure| failure.code, |_| OK)
}

// SAFETY: all views have expired, caller surrenders its only owning slot.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_blob_destroy(slot: *mut *mut Blob) -> u32 {
    // SAFETY: destroy consumes the Box transferred by publish.
    unsafe { Blob::destroy(slot) }
}

fn restore_warnings(warning: Option<kilox_ffi::FfiError>) -> u32 {
    warning.is_some() as u32
}

// SAFETY: engine, warnings, error and immutable input are disjoint.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_engine_load_state(
    p: *mut Engine,
    data: *const u8,
    len: usize,
    warnings: *mut u32,
    err: *mut Error,
) -> u32 {
    // SAFETY: all caller ranges validated before restore commits.
    unsafe {
        report(err, || {
            Engine::run(p, |e| {
                range(warnings, 1)?;
                e.load_state(bytes(data, len)?).map_err(classify)?;
                e.identity = Arc::new(());
                warnings.write(restore_warnings(e.take_restore_audio_warning()));
                Ok(())
            })
        })
    }
}

// SAFETY: exclusive engine and optional error separate from borrowed RMS bytes.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_engine_import_rms(
    p: *mut Engine,
    data: *const u8,
    len: usize,
    err: *mut Error,
) -> u32 {
    // SAFETY: borrow the checked input only for the synchronous import.
    unsafe {
        report(err, || {
            Engine::run(p, |e| {
                e.import_rms_bytes(bytes(data, len)?).map_err(classify)
            })
        })
    }
}

#[test]
fn committed_warning_is_a_bit() {
    assert_eq!(
        restore_warnings(Some(kilox_ffi::FfiError::PlaybackReport(
            kilox_ffi::ExecutionError::CallDepthExceeded
        ))),
        1
    );
}
