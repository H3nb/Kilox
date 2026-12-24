// SPDX-License-Identifier: MPL-2.0
//! Opt-in command sinks for single-owner hosts. No engine references cross callbacks.
use crate::{
    DeviceFeedback, HostClipboard, KiloxEngine, PlatformRequest, PlatformRequestDisposition,
    PlatformRequestError, PlatformRequestPolicy,
};
use std::sync::{Arc, Mutex, MutexGuard};

const CAPACITY: usize = 64;
const MAX_CLIPBOARD_BYTES: usize = 8192;

// Host-only nonce shared by engine epochs and editor handles. Never enters
// the guest timeline or snapshot. Mutex also works on targets without atomic64.
// Only issued on the control path, never by the audio callback.
fn host_nonce() -> Option<u64> {
    static LAST: Mutex<u64> = Mutex::new(0);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    *last = last.checked_add(1)?;
    Some(*last)
}

/// Host-side identity including the restore epoch. Only deferred requests need a response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformTicket {
    epoch: u64,
    sequence: u64,
}

/// Drain after each advance, including startup. Payloads may contain private data.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum HostEvent {
    TextInputOpened {
        request_id: u64,
        input: crate::TextInput,
    },
    TextInputClosed {
        request_id: u64,
    },
    SetLights {
        light: u8,
        level: u8,
    },
    FlashLights {
        duration_ms: u64,
    },
    Vibrate {
        frequency: u8,
        duration_ms: u64,
    },
    StopVibration,
    CopyToClipboard(String),
    PlatformRequest {
        ticket: PlatformTicket,
        request: PlatformRequest,
    },
    CancelPlatformRequests,
    /// Discard outstanding host prompts and side effects from the previous session.
    Restored,
    Overflow {
        dropped: usize,
    },
}

#[derive(Default)]
struct Queue {
    items: Vec<HostEvent>,
    dropped: usize,
    cancel: bool,
    stop: bool,
    restored: bool,
    epoch: u64,
    announced: Option<u64>,
}
impl Queue {
    fn reject(&mut self) -> bool {
        self.dropped = self.dropped.saturating_add(1);
        false
    }
    fn push(&mut self, event: HostEvent) -> bool {
        if self.items.len() >= CAPACITY {
            return self.reject();
        }
        self.items.push(event);
        true
    }
}

#[derive(Clone)]
struct Sink(Arc<Mutex<Queue>>);
impl Default for Sink {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Queue {
            epoch: host_nonce().unwrap_or_default(),
            ..Default::default()
        })))
    }
}
impl Sink {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}
impl DeviceFeedback for Sink {
    fn set_lights(&self, light: u8, level: u8) {
        self.lock().push(HostEvent::SetLights { light, level });
    }
    fn flash_lights(&self, duration_ms: u64) {
        self.lock().push(HostEvent::FlashLights { duration_ms });
    }
    fn start_vibra(&self, frequency: u8, duration_ms: u64) -> bool {
        self.lock().push(HostEvent::Vibrate {
            frequency,
            duration_ms,
        })
    }
    fn stop_vibra(&self) {
        let mut q = self.lock();
        if !q.push(HostEvent::StopVibration) {
            q.stop = true;
        }
    }
}
impl HostClipboard for Sink {
    fn copy_text(&self, text: &str) {
        let mut q = self.lock();
        if text.len() > MAX_CLIPBOARD_BYTES || q.items.len() == CAPACITY {
            q.reject();
            return;
        }
        q.push(HostEvent::CopyToClipboard(text.to_owned()));
    }
}
struct Policy<F> {
    sink: Sink,
    classify: F,
}
impl<F: Fn(&[u16]) -> Option<PlatformRequestDisposition> + Send> PlatformRequestPolicy
    for Policy<F>
{
    fn classify(&self, url: &[u16]) -> Option<PlatformRequestDisposition> {
        (self.classify)(url)
    }
    fn submit_concurrent_request(&self, request: &PlatformRequest) -> bool {
        let mut q = self.sink.lock();
        let ticket = PlatformTicket {
            epoch: q.epoch,
            sequence: request.sequence,
        };
        q.push(HostEvent::PlatformRequest {
            ticket,
            request: request.clone(),
        })
    }
    fn cancel_pending_requests(&self) {
        let mut q = self.sink.lock();
        q.items
            .retain(|e| !matches!(e, HostEvent::PlatformRequest { .. }));
        if q.stop && q.items.len() < CAPACITY {
            q.items.push(HostEvent::StopVibration);
            q.stop = false;
        }
        q.cancel = true;
        q.announced = None;
        q.epoch = host_nonce().unwrap_or_default();
    }
}
#[derive(Default)]
pub(super) struct Events {
    editor: Option<(u64, crate::TextInput)>,
    pub(super) restored_once: bool,
    opened: bool,
    closed: Option<u64>,
    sink: Sink,
    pub(super) queued_platform: bool,
}
impl Events {
    pub(super) fn restored(&mut self) {
        self.restored_once = true;
        self.editor = None;
        self.closed = None;
        self.opened = false;
        let mut q = self.sink.lock();
        *q = Queue {
            epoch: host_nonce().unwrap_or_default(),
            restored: true,
            ..Default::default()
        };
    }
}

impl KiloxEngine {
    /// Poll editor availability without allocating labels or copying text.
    pub fn has_text_input(&self) -> bool {
        use kilox::execution::midp::DisplayInspectionExt;
        let screen = self.runtime.session().scheduler();
        self.runtime.state() == Some(crate::MidletState::Active)
            && (screen.visible_text_box().is_some()
                || screen.visible_text_fields().next().is_some())
    }

    /// Iterate foreground fields once. Private values are never prefilled.
    pub fn text_inputs(&self) -> impl Iterator<Item = crate::TextInput> + '_ {
        self.runtime.text_inputs()
    }

    /// Inspect one TextBox or Form field by slot. Stop enumeration at None.
    pub fn text_input(&self, slot: usize) -> Option<crate::TextInput> {
        self.runtime.text_input(slot)
    }

    /// One outstanding request per engine. Drain the previous close before reopening.
    pub fn open_text_input(&mut self, input: &crate::TextInput) -> Option<u64> {
        if self.runtime.session().is_paused()
            || !input.editable()
            || self.text_input(input.slot).as_ref() != Some(input)
            || self.events.editor.is_some()
            || self.events.closed.is_some()
        {
            return None;
        }
        let e = &mut self.events;
        let id = host_nonce()?;
        e.editor = Some((id, input.clone()));
        e.opened = true;
        Some(id)
    }

    fn close_editor(&mut self) {
        self.events.closed = self.events.editor.take().map(|(id, _)| id);
        self.events.opened = false;
    }

    pub(super) fn expire_editor(&mut self) {
        if self
            .events
            .editor
            .as_ref()
            .is_some_and(|(_, target)| self.text_input(target.slot).as_ref() != Some(target))
        {
            self.close_editor();
        }
    }

    /// None cancels. False means stale. Invalid text and pause errors keep
    /// the prompt open so the host may retry without losing the request.
    pub fn submit_text_input(
        &mut self,
        request_id: u64,
        text: Option<&str>,
    ) -> Result<bool, crate::FfiError> {
        self.expire_editor();
        let Some((id, target)) = &self.events.editor else {
            return Ok(false);
        };
        if *id != request_id {
            return Ok(false);
        }
        if let Some(value) = text {
            self.runtime
                .submit_text(target, value)
                .map_err(crate::FfiError::Midlet)?;
        }
        self.close_editor();
        Ok(true)
    }

    /// Replaces the feedback callback. Opt in only if the device supports
    /// feedback. A full queue refuses vibration synchronously.
    pub fn queue_device_feedback(&mut self) {
        self.runtime.set_device_feedback(self.events.sink.clone());
    }
    /// Replaces the clipboard callback. Copies above 8192 UTF-8 bytes report overflow.
    pub fn queue_clipboard(&mut self) {
        self.runtime.set_clipboard(self.events.sink.clone());
    }
    /// Installs a synchronous classifier. Return None for unsupported URLs.
    /// Concurrent submissions can be refused on overflow. Deferred requests
    /// stay in the runtime until acknowledged, superseded or cancelled.
    pub fn queue_platform_requests(
        &mut self,
        classify: impl Fn(&[u16]) -> Option<PlatformRequestDisposition> + Send + 'static,
    ) {
        self.runtime.set_platform_request_policy(Policy {
            sink: self.events.sink.clone(),
            classify,
        });
        self.events.queued_platform = true;
    }
    /// Capture a deferred request identity when polling instead of draining events.
    pub fn pending_platform_ticket(&self) -> Option<PlatformTicket> {
        let request = self.pending_platform_request()?;
        Some(PlatformTicket {
            epoch: self.events.sink.lock().epoch,
            sequence: request.sequence,
        })
    }

    /// Respond to the latest AfterMidletExit ticket. Concurrent events are
    /// already submitted and require host authorization before external action.
    pub fn respond_platform_request(
        &mut self,
        ticket: PlatformTicket,
        accepted: bool,
    ) -> Result<Option<PlatformRequest>, PlatformRequestError> {
        if ticket.epoch == 0 || self.events.sink.lock().epoch != ticket.epoch {
            return Err(PlatformRequestError::StaleRequest);
        }
        self.runtime
            .acknowledge_platform_request(ticket.sequence, accepted)
    }
    /// Appends up to 64 ordinary events plus bounded control notifications.
    /// Cancellation, restore and the latest deferred request bypass saturation.
    pub fn drain_events(&mut self, out: &mut Vec<HostEvent>) {
        let mut q = self.events.sink.lock();
        if std::mem::take(&mut q.restored) {
            out.push(HostEvent::Restored);
        }
        if std::mem::take(&mut q.cancel) {
            out.push(HostEvent::CancelPlatformRequests);
        }
        out.append(&mut q.items);
        if let Some(request_id) = self.events.closed.take() {
            out.push(HostEvent::TextInputClosed { request_id });
        }
        if std::mem::take(&mut self.events.opened) {
            if let Some((request_id, input)) = &self.events.editor {
                out.push(HostEvent::TextInputOpened {
                    request_id: *request_id,
                    input: input.clone(),
                });
            }
        }
        if std::mem::take(&mut q.stop) {
            out.push(HostEvent::StopVibration);
        }
        if q.dropped != 0 {
            out.push(HostEvent::Overflow {
                dropped: std::mem::take(&mut q.dropped),
            });
        }
        if self.events.queued_platform {
            if let Some(request) = self.pending_platform_request() {
                if q.announced != Some(request.sequence) {
                    q.announced = Some(request.sequence);
                    let ticket = PlatformTicket {
                        epoch: q.epoch,
                        sequence: request.sequence,
                    };
                    out.push(HostEvent::PlatformRequest {
                        ticket,
                        request: request.clone(),
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_feedback_and_clipboard_keep_stop_and_report_refusal() {
        let sink = Sink::default();
        sink.set_lights(1, 65);
        sink.flash_lights(22);
        assert!(sink.start_vibra(72, 400));
        sink.copy_text("OK");
        let q = sink.lock();
        assert!(
            matches!(&q.items[..],[HostEvent::SetLights{light:1,level:65},HostEvent::FlashLights{duration_ms:22},HostEvent::Vibrate{frequency:72,duration_ms:400},HostEvent::CopyToClipboard(t)] if t=="OK")
        );
        drop(q);
        sink.copy_text(&"a".repeat(MAX_CLIPBOARD_BYTES + 1));
        for _ in 4..CAPACITY {
            sink.flash_lights(1);
        }
        assert!(!sink.start_vibra(1, 2));
        sink.stop_vibra();
        let policy = Policy {
            sink: sink.clone(),
            classify: |_: &[u16]| None,
        };
        assert!(!policy.submit_concurrent_request(&PlatformRequest {
            sequence: 1,
            url: Box::new([65]),
            disposition: PlatformRequestDisposition::Concurrent
        }));
        let q = sink.lock();
        assert_eq!(q.items.len(), CAPACITY);
        assert_eq!(q.dropped, 4);
        assert!(q.stop);
    }
}
