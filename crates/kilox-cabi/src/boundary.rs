// SPDX-License-Identifier: MPL-2.0
use crate::status::*;
use std::{
    mem::size_of,
    panic::{catch_unwind, AssertUnwindSafe},
    ptr,
};

#[repr(C)]
pub struct Error {
    pub size: u32,
    pub code: u32,
    pub len: u32,
    pub message: [u8; 256],
}

pub struct Handle<T> {
    pub(super) value: T,
    poisoned: bool,
}

pub fn range<T>(p: *const T, n: usize) -> Result {
    let bytes = n.checked_mul(size_of::<T>()).ok_or(BAD_ARGUMENT)?;
    if p.is_null()
        || !p.is_aligned()
        || bytes > isize::MAX as usize
        || p.addr().checked_add(bytes).is_none()
    {
        return Err(BAD_ARGUMENT.into());
    }
    Ok(())
}

// SAFETY: caller provides a live size word and the advertised aligned allocation.
#[allow(unsafe_code)]
pub unsafe fn prefix<T>(p: *const T) -> Result {
    range(p, 1)?;
    // SAFETY: every ABI struct begins with an initialized u32.
    if unsafe { p.cast::<u32>().read() } < size_of::<T>() as u32 {
        return Err(STRUCT_TOO_SMALL.into());
    }
    Ok(())
}

// SAFETY: host lends one initialized immutable allocation for this call.
#[allow(unsafe_code)]
pub unsafe fn bytes<'a>(p: *const u8, n: usize) -> Result<&'a [u8]> {
    range(p, n)?;
    if n == 0 {
        return Err(BAD_ARGUMENT.into());
    }
    // SAFETY: range checked above, lifetime bounded by the caller.
    Ok(unsafe { std::slice::from_raw_parts(p, n) })
}

pub fn guard<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|payload| {
        // Only abandon a secondary panic payload if the first destructor
        // unwinds. Recursively dropping hostile payloads could never terminate.
        if let Err(secondary) = catch_unwind(AssertUnwindSafe(|| drop(payload))) {
            std::mem::forget(secondary);
        }
        Err(INTERNAL.into())
    })
}

// SAFETY: optional error storage is exclusive, initialized and disjoint from f.
#[allow(unsafe_code)]
pub unsafe fn report(error: *mut Error, f: impl FnOnce() -> Result) -> u32 {
    if !error.is_null() {
        // SAFETY: caller provides a sized error prefix.
        if let Err(code) = unsafe { prefix(error) } {
            return code.code;
        }
    }
    let Failure { code, detail } = guard(f).err().unwrap_or_else(|| OK.into());
    if !error.is_null() {
        // SAFETY: validated v1 storage, caller owns any trailing extension.
        let out = unsafe { &mut *error };
        let text = &detail.as_bytes()[..detail.floor_char_boundary(255)];
        out.code = code;
        out.len = text.len() as u32;
        out.message.fill(0);
        out.message[..text.len()].copy_from_slice(text);
    }
    code
}

impl<T> Handle<T> {
    // SAFETY: caller keeps the immutable owner alive for the entire borrow.
    #[allow(unsafe_code)]
    pub unsafe fn view<'a>(p: *const Self) -> Result<&'a T> {
        range(p, 1)?;
        // SAFETY: live handle checked above. No mutable borrow of published data.
        let handle = unsafe { &*p };
        if handle.poisoned {
            return Err(POISONED.into());
        }
        Ok(&handle.value)
    }
    pub fn publish(slot: &mut *mut Self, value: T) {
        *slot = Box::into_raw(Box::new(Self {
            value,
            poisoned: false,
        }));
    }
    // SAFETY: pointer must be an exclusive live handle from this library.
    #[allow(unsafe_code)]
    pub unsafe fn run(p: *mut Self, f: impl FnOnce(&mut T) -> Result) -> Result {
        range(p, 1)?;
        // SAFETY: owner serializes calls and keeps p live.
        let handle = unsafe { &mut *p };
        if handle.poisoned {
            return Err(POISONED.into());
        }
        let result = guard(|| f(&mut handle.value));
        if matches!(&result, Err(failure) if failure.code == INTERNAL) {
            handle.poisoned = true
        }
        result
    }
    // SAFETY: slot is writable and contains NULL or the sole owned Box pointer.
    #[allow(unsafe_code)]
    pub unsafe fn destroy(slot: *mut *mut Self) -> u32 {
        guard(|| {
            range(slot, 1)?;
            // SAFETY: invalidate the exclusive slot before any destructor executes.
            let p = unsafe { slot.replace(ptr::null_mut()) };
            if !p.is_null() {
                range(p, 1)?;
                // SAFETY: publish transferred exactly this allocation, all users stopped.
                drop(unsafe { Box::from_raw(p) });
            }
            Ok(())
        })
        .map_or_else(|failure| failure.code, |_| OK)
    }
}

// SAFETY: caller lends an initialized, exclusive handle slot for this call.
#[allow(unsafe_code)]
pub unsafe fn empty<'a, T>(p: *mut *mut T) -> Result<&'a mut *mut T> {
    range(p, 1)?;
    // SAFETY: range checked, caller guarantees exclusivity.
    let slot = unsafe { &mut *p };
    if !slot.is_null() {
        return Err(BAD_ARGUMENT.into());
    }
    Ok(slot)
}

pub fn span(s: Option<&str>) -> (*const u8, usize) {
    s.map_or((ptr::null(), 0), |s| (s.as_ptr(), s.len()))
}
