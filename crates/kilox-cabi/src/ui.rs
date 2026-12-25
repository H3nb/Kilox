// SPDX-License-Identifier: MPL-2.0
use super::*;
use kilox_ffi::{DisplayableKind, TextInput, UiSnapshot};

pub(super) struct Snapshot {
    owner: Arc<()>,
    ui: UiSnapshot,
    fields: Vec<TextInput>,
}
type Ui = Handle<Snapshot>;
#[repr(C)]
#[derive(Default)]
pub(super) struct Screen {
    pub size: u32,
    pub kind: u32,
    pub commands: usize,
    pub fields: usize,
    pub title: *const u8,
    pub title_len: usize,
}
#[repr(C)]
#[derive(Default)]
pub(super) struct Command {
    pub size: u32,
    pub kind: i32,
    pub priority: i32,
    pub label: *const u8,
    pub label_len: usize,
    pub long_label: *const u8,
    pub long_len: usize,
}
#[repr(C)]
#[derive(Default)]
pub(super) struct Field {
    pub size: u32,
    pub constraints: i32,
    pub max_size: usize,
    pub label: *const u8,
    pub label_len: usize,
    pub initial: *const u8,
    pub initial_len: usize,
}

// SAFETY: exclusive owner with disjoint initialized outputs.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_engine_ui(
    p: *mut Engine,
    out: *mut *mut Ui,
    screen: *mut Screen,
) -> u32 {
    // SAFETY: validate both outputs before publishing a stable, immutable snapshot.
    unsafe {
        Engine::run(p, |e| {
            let slot = empty(out)?;
            prefix(screen)?;
            let ui = e.ui_snapshot();
            let fields: Vec<_> = e.text_inputs().collect();
            let kind = match ui.kind {
                DisplayableKind::None => 0,
                DisplayableKind::Canvas => 1,
                DisplayableKind::Form => 2,
                DisplayableKind::List => 3,
                DisplayableKind::Alert => 4,
                DisplayableKind::TextBox => 5,
                _ => 6,
            };
            Ui::publish(
                slot,
                Snapshot {
                    owner: e.identity.clone(),
                    ui,
                    fields,
                },
            );
            // Borrow string spans only after the snapshot is boxed on the heap.
            let snap = &(**slot).value;
            let s = &mut *screen;
            s.commands = snap.ui.commands.len();
            s.fields = snap.fields.len();
            s.kind = kind;
            (s.title, s.title_len) = span(snap.ui.title.as_deref());
            Ok(())
        })
    }
    .map_or_else(|f| f.code, |_| OK)
}

// SAFETY: caller retains the immutable snapshot for every label access.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_ui_command(
    p: *mut Ui,
    slot: usize,
    out: *mut Command,
) -> u32 {
    // SAFETY: live view and disjoint validated output.
    unsafe {
        guard(|| {
            prefix(out)?;
            let c = Ui::view(p)?.ui.commands.get(slot).ok_or(BAD_ARGUMENT)?;
            let o = &mut *out;
            o.kind = c.command_type;
            o.priority = c.priority;
            (o.label, o.label_len) = span(Some(&c.label));
            (o.long_label, o.long_len) = span(c.long_label.as_deref());
            Ok(())
        })
    }
    .map_or_else(|f| f.code, |_| OK)
}

// SAFETY: caller retains the immutable snapshot for every field access.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_ui_field(p: *mut Ui, slot: usize, out: *mut Field) -> u32 {
    // SAFETY: live view and disjoint validated output.
    unsafe {
        guard(|| {
            prefix(out)?;
            let c = Ui::view(p)?.fields.get(slot).ok_or(BAD_ARGUMENT)?;
            let o = &mut *out;
            o.constraints = c.constraints;
            o.max_size = c.max_size;
            (o.label, o.label_len) = span(c.label.as_deref());
            (o.initial, o.initial_len) = span(c.initial_text.as_deref());
            Ok(())
        })
    }
    .map_or_else(|f| f.code, |_| OK)
}

// SAFETY: owner surrenders snapshot and all borrowed views.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_ui_destroy(p: *mut *mut Ui) -> u32 {
    // SAFETY: unique ownership transferred.
    unsafe { Ui::destroy(p) }
}

// SAFETY: exclusive engine and error storage, separate immutable snapshot.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_engine_activate(
    p: *mut Engine,
    ui: *mut Ui,
    slot: usize,
    error: *mut Error,
) -> u32 {
    // SAFETY: handles checked before accessing revision or engine.
    unsafe {
        report(error, || {
            Engine::run(p, |e| {
                let s = Ui::view(ui)?;
                if !Arc::ptr_eq(&e.identity, &s.owner)
                    || !e.activate_command(&s.ui.revision, slot).map_err(classify)?
                {
                    return Err(INVALID_STATE.into());
                }
                Ok(())
            })
        })
    }
}

// SAFETY: exclusive owner, live immutable snapshot and separate request output.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_engine_open_text(
    p: *mut Engine,
    ui: *mut Ui,
    slot: usize,
    id: *mut u64,
) -> u32 {
    // SAFETY: check output before opening a prompt.
    unsafe {
        Engine::run(p, |e| {
            range(id, 1)?;
            let s = Ui::view(ui)?;
            if !Arc::ptr_eq(&e.identity, &s.owner) {
                return Err(INVALID_STATE.into());
            }
            let input = s.fields.get(slot).ok_or(BAD_ARGUMENT)?;
            id.write(e.open_text_input(input).ok_or(INVALID_STATE)?);
            Ok(())
        })
    }
    .map_or_else(|f| f.code, |_| OK)
}

// SAFETY: exclusive engine and error storage, immutable UTF-8 for this call.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_engine_submit_text(
    p: *mut Engine,
    id: u64,
    text: *const u8,
    len: usize,
    error: *mut Error,
) -> u32 {
    // SAFETY: only nonempty buffers are read after validating their ranges.
    unsafe {
        report(error, || {
            Engine::run(p, |e| {
                let value = if len == 0 {
                    (!text.is_null()).then_some("")
                } else {
                    Some(std::str::from_utf8(bytes(text, len)?).map_err(|_| INVALID_INPUT)?)
                };
                if !e.submit_text_input(id, value).map_err(classify)? {
                    return Err(INVALID_STATE.into());
                }
                Ok(())
            })
        })
    }
}
