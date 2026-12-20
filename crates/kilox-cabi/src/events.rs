// SPDX-License-Identifier: MPL-2.0
use super::*;
use kilox_ffi::{HostEvent, PlatformRequestDisposition as Disposition};

pub(super) fn configure(e: &mut KiloxEngine, flags: u32) {
    if flags & 4 != 0 {
        e.queue_device_feedback();
    }
    if flags & 8 != 0 {
        e.queue_clipboard();
    }
    let disposition = match flags & 48 {
        16 => Disposition::Concurrent,
        32 => Disposition::AfterMidletExit,
        _ => return,
    };
    e.queue_platform_requests(move |url| {
        (url.len() > 8 && url.iter().copied().take(8).eq("https://".encode_utf16()))
            .then_some(disposition)
    });
}

pub(super) struct Batch {
    owner: Arc<()>,
    events: Vec<HostEvent>,
}
type Events = Handle<Batch>;
#[repr(C)]
#[derive(Default)]
pub(super) struct Event {
    pub size: u32,
    pub kind: u32,
    pub light: u32,
    pub level: u32,
    pub frequency: u32,
    pub duration_ms: u64,
    pub request_id: u64,
    pub field_slot: usize,
    pub dropped: usize,
    pub clipboard: *const u8,
    pub clipboard_len: usize,
    pub url: *const u16,
    pub url_units: usize,
}
impl Event {
    fn read(&mut self, event: &HostEvent) -> Result {
        use HostEvent::*;
        *self = Self {
            size: self.size,
            ..Default::default()
        };
        self.kind = match event {
            TextInputOpened { request_id, input } => {
                self.request_id = *request_id;
                self.field_slot = input.slot;
                1
            }
            TextInputClosed { request_id } => {
                self.request_id = *request_id;
                2
            }
            SetLights { light, level } => {
                self.light = (*light).into();
                self.level = (*level).into();
                3
            }
            FlashLights { duration_ms } => {
                self.duration_ms = *duration_ms;
                4
            }
            Vibrate {
                frequency,
                duration_ms,
            } => {
                self.frequency = (*frequency).into();
                self.duration_ms = *duration_ms;
                5
            }
            StopVibration => 6,
            CopyToClipboard(text) => {
                (self.clipboard, self.clipboard_len) = span(Some(text));
                7
            }
            PlatformRequest { request, .. } => {
                self.url = request.url.as_ptr();
                self.url_units = request.url.len();
                match request.disposition {
                    Disposition::Concurrent => 8,
                    Disposition::AfterMidletExit => 9,
                    _ => return Err(UNSUPPORTED.into()),
                }
            }
            CancelPlatformRequests => 10,
            Restored => 11,
            Overflow { dropped } => {
                self.dropped = *dropped;
                12
            }
            _ => return Err(UNSUPPORTED.into()),
        };
        Ok(())
    }
}

// SAFETY: exclusive engine, initialized NULL or sole batch slot, separate count.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_engine_drain_events(
    p: *mut Engine,
    out: *mut *mut Events,
    count: *mut usize,
) -> u32 {
    // SAFETY: caller relinquishes old views before borrowing the batch exclusively.
    unsafe {
        Engine::run(p, |e| {
            range(out, 1)?;
            range(count, 1)?;
            let slot = &mut *out;
            if slot.is_null() {
                Events::publish(
                    slot,
                    Batch {
                        owner: e.identity.clone(),
                        events: Vec::new(),
                    },
                );
            }
            Events::run(*slot, |b| {
                b.events.clear();
                if !Arc::ptr_eq(&b.owner, &e.identity) {
                    b.owner = e.identity.clone();
                }
                e.drain_events(&mut b.events);
                count.write(b.events.len());
                Ok(())
            })
        })
    }
    .map_or_else(|f| f.code, |_| OK)
}

// SAFETY: immutable batch with separate sized output.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_events_get(
    p: *mut Events,
    index: usize,
    out: *mut Event,
) -> u32 {
    // SAFETY: pointers borrow only the live batch, never the engine.
    unsafe {
        guard(|| {
            prefix(out)?;
            (*out).read(Events::view(p)?.events.get(index).ok_or(BAD_ARGUMENT)?)
        })
    }
    .map_or_else(|f| f.code, |_| OK)
}

// SAFETY: exclusive engine and live independent batch.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_engine_respond(
    p: *mut Engine,
    b: *mut Events,
    index: usize,
    accepted: u32,
) -> u32 {
    // SAFETY: batch identity checked before submitting the opaque ticket.
    unsafe {
        Engine::run(p, |e| {
            let batch = Events::view(b)?;
            if !Arc::ptr_eq(&batch.owner, &e.identity) {
                return Err(INVALID_STATE.into());
            }
            let Some(HostEvent::PlatformRequest { ticket, request }) = batch.events.get(index)
            else {
                return Err(BAD_ARGUMENT.into());
            };
            if accepted > 1 || request.disposition != Disposition::AfterMidletExit {
                return Err(BAD_ARGUMENT.into());
            }
            e.respond_platform_request(*ticket, accepted == 1)
                .map_err(|_| INVALID_STATE)?;
            Ok(())
        })
    }
    .map_or_else(|f| f.code, |_| OK)
}

// SAFETY: all batch views released and sole slot surrendered.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_events_destroy(slot: *mut *mut Events) -> u32 {
    // SAFETY: exclusive slot transferred by owner.
    unsafe { Events::destroy(slot) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn feedback_and_overflow_replace_private_views() {
        let mut out = Event {
            size: 256,
            ..Default::default()
        };
        let text = HostEvent::CopyToClipboard("é".into());
        out.read(&text).unwrap();
        assert!(!out.clipboard.is_null());
        assert_eq!(out.clipboard_len, 2);
        out.read(&HostEvent::SetLights {
            light: 2,
            level: 81,
        })
        .unwrap();
        assert_eq!((out.kind, out.light, out.level), (3, 2, 81));
        assert!(out.clipboard.is_null() && out.clipboard_len == 0);
        out.read(&HostEvent::FlashLights { duration_ms: 18 })
            .unwrap();
        assert_eq!((out.kind, out.duration_ms), (4, 18));
        out.read(&HostEvent::Vibrate {
            frequency: 34,
            duration_ms: 100,
        })
        .unwrap();
        assert_eq!((out.kind, out.frequency, out.duration_ms), (5, 34, 100));
        out.read(&HostEvent::StopVibration).unwrap();
        assert_eq!((out.kind, out.frequency, out.duration_ms), (6, 0, 0));
        out.read(&HostEvent::Overflow { dropped: 7 }).unwrap();
        assert_eq!((out.size, out.kind, out.dropped), (256, 12, 7));
    }
}
