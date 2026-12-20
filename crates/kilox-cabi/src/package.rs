// SPDX-License-Identifier: MPL-2.0
use super::*;
use storage::Blob;
type Package = Handle<kilox_ffi::KiloxPackage>;

#[repr(C)]
#[derive(Default)]
pub(super) struct PackageInfo {
    pub size: u32,
    pub count: u32,
    pub name: *const u8,
    pub name_len: usize,
    pub vendor: *const u8,
    pub vendor_len: usize,
    pub version: *const u8,
    pub version_len: usize,
    pub digest: *const u8,
}
#[repr(C)]
#[derive(Default)]
pub(super) struct Entry {
    pub size: u32,
    pub number: u32,
    pub name: *const u8,
    pub name_len: usize,
    pub class_name: *const u8,
    pub class_name_len: usize,
    pub icon: *const u8,
    pub icon_len: usize,
}

// SAFETY: immutable input slices and separate initialized writable outputs.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_package_inspect(
    jar: *const u8,
    len: usize,
    jad: *const u8,
    n: usize,
    out: *mut *mut Package,
    info: *mut PackageInfo,
    error: *mut Error,
) -> u32 {
    // SAFETY: validate all ranges first. Borrow fields only after the handle is boxed.
    unsafe {
        report(error, || {
            let slot = empty(out)?;
            prefix(info)?;
            let descriptor = if jad.is_null() && n == 0 {
                None
            } else {
                Some(bytes(jad, n)?)
            };
            let pkg =
                kilox_ffi::KiloxPackage::inspect(bytes(jar, len)?, descriptor).map_err(classify)?;
            Package::publish(slot, pkg);
            let pkg = &(**slot).value;
            let i = &mut *info;
            i.count = pkg.entries().len() as u32;
            (i.name, i.name_len) = span(pkg.name());
            (i.vendor, i.vendor_len) = span(pkg.vendor());
            (i.version, i.version_len) = span(pkg.version());
            i.digest = pkg.package_digest().as_ptr();
            Ok(())
        })
    }
}

// SAFETY: package remains live until the caller releases all views.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_package_entry(
    p: *mut Package,
    number: u32,
    out: *mut Entry,
) -> u32 {
    // SAFETY: exclusive package handle and disjoint sized entry output.
    unsafe {
        guard(|| {
            let pkg = Package::view(p)?;
            prefix(out)?;
            let entry = pkg
                .entries()
                .get(number.wrapping_sub(1) as usize)
                .ok_or(BAD_ARGUMENT)?;
            let o = &mut *out;
            o.number = entry.number.into();
            (o.name, o.name_len) = span(Some(&entry.name));
            (o.class_name, o.class_name_len) = span(Some(&entry.class_name));
            (o.icon, o.icon_len) = span(entry.icon.as_deref());
            Ok(())
        })
    }
    .map_or_else(|f| f.code, |_| OK)
}

// SAFETY: caller lends original bytes and separate exclusive outputs.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_package_icon(
    p: *mut Package,
    jar: *const u8,
    len: usize,
    number: u32,
    max_bytes: usize,
    out: *mut *mut Blob,
    error: *mut Error,
) -> u32 {
    // SAFETY: validate slot and ranges before reading. Transfer only owned bytes.
    unsafe {
        report(error, || {
            guard(|| {
                let pkg = Package::view(p)?;
                let slot = empty(out)?;
                let number = u16::try_from(number).map_err(|_| BAD_ARGUMENT)?;
                if let Some(icon) = pkg
                    .read_icon(bytes(jar, len)?, number, max_bytes)
                    .map_err(classify)?
                {
                    Blob::publish(slot, icon);
                }
                Ok(())
            })
        })
    }
}

// SAFETY: owner surrenders all views and the sole owning slot.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_package_destroy(p: *mut *mut Package) -> u32 {
    // SAFETY: same ownership contract as Handle::destroy.
    unsafe { Package::destroy(p) }
}

// SAFETY: immutable bytes and exclusive handle and error storage.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_engine_set_sound_bank(
    p: *mut Engine,
    sf2: *const u8,
    len: usize,
    error: *mut Error,
) -> u32 {
    // SAFETY: bytes checked and borrowed only for decoding.
    unsafe {
        report(error, || {
            Engine::run(p, |e| {
                if sf2.is_null() && len == 0 {
                    e.set_sound_bank(None)
                } else {
                    e.set_sound_bank_bytes(bytes(sf2, len)?)
                }
                .map_err(classify)
            })
        })
    }
}
