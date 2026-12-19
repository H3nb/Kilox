// SPDX-License-Identifier: MPL-2.0

#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::records::{RecordError, RecordLimits};
use kilox_host::{
    HttpTransport, KeyInput, MultiPointerInput, PlatformRequest, PlatformRequestDisposition,
    PlatformRequestError, PlatformRequestPolicy, PointerInput, SocketTransport, TimedInput,
};

use crate::execution::{
    CallbackArgument, HostBindingError, HostEventError, HostIdentityProvider, HostObjectHandle,
    HostTerminalOutcome, HostToken, SchedulerActivationError,
};

use super::headless::HeadlessSession;
use super::pacing::SpeedError;
use super::timeline::{SessionTimeline, TimelineError};
use super::wall_clock::WallClock;

/// Installed adapters. Presence does not imply permission for a given request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct HostServices {
    pub record_storage: bool,
    pub http_transport: bool,
    pub socket_transport: bool,
    pub platform_request_policy: bool,
    pub device_feedback: bool,
    pub clipboard: bool,
    pub vfs: bool,
}

impl HeadlessSession {
    /// Reads live attachments, including changes after preparation.
    pub fn host_services(&self) -> HostServices {
        HostServices {
            record_storage: self.record_storage.is_some(),
            http_transport: self.http_transport.is_some(),
            socket_transport: self.socket_transport.is_some(),
            platform_request_policy: self.platform_request_policy.is_some(),
            device_feedback: self.device_feedback.is_some(),
            clipboard: self.host_clipboard.is_some(),
            vfs: self.vfs.is_some(),
        }
    }

    /// Updates the session's RMS quota ceilings if all currently stored records fit.
    pub fn set_record_limits(&mut self, limits: RecordLimits) -> Result<(), RecordError> {
        self.records.set_limits(limits)
    }

    /// Attaches an explicit HTTP adapter. No transport is used
    /// unless the embedding calls this method.
    pub fn set_http_transport<T: HttpTransport + 'static>(&mut self, transport: T) {
        self.cancel_pending_http();
        self.http_transport = Some(Box::new(transport));
    }

    /// Attaches a boxed explicit HTTP adapter.
    pub fn set_http_transport_box(&mut self, transport: Box<dyn HttpTransport + Send>) {
        self.cancel_pending_http();
        self.http_transport = Some(transport);
    }

    /// Removes the explicit HTTP adapter. Buffered guest responses remain
    /// usable; an unopened HTTP connection will be denied when it first sends.
    pub fn clear_http_transport(&mut self) {
        self.cancel_pending_http();
        self.http_transport = None;
    }

    fn cancel_pending_http(&mut self) {
        if let Some(transport) = self.http_transport.as_deref_mut() {
            for handle in self.pending_http.values().copied() {
                transport.cancel(handle);
            }
        }
        self.pending_http.clear();
    }

    /// Attaches an explicit host-provided socket transport for `socket://host:port`.
    pub fn set_socket_transport<T: SocketTransport + 'static>(&mut self, transport: T) {
        self.socket_transport = Some(Box::new(transport));
    }

    /// Attaches a boxed host-provided socket transport for `socket://host:port`.
    pub fn set_socket_transport_box(&mut self, transport: Box<dyn SocketTransport>) {
        self.socket_transport = Some(transport);
    }

    /// Removes the explicit socket transport. New `socket://` connections will be denied.
    pub fn clear_socket_transport(&mut self) {
        self.socket_transport = None;
    }

    /// Sets the nonblocking classifier and concurrent-request ingress adapter.
    pub fn set_platform_request_policy<P: PlatformRequestPolicy + 'static>(&mut self, policy: P) {
        if let Some(current) = self.platform_request_policy.as_deref() {
            current.cancel_pending_requests();
        }
        self.platform_request_policy = Some(Box::new(policy));
    }

    /// Removes the platform adapter and cancels unaccepted concurrent prompts.
    /// A deferred after-exit request remains visible and can be declined.
    pub fn clear_platform_request_policy(&mut self) {
        if let Some(policy) = self.platform_request_policy.as_deref() {
            policy.cancel_pending_requests();
        }
        self.platform_request_policy = None;
    }

    /// Attaches an optional host callback for Nokia `DeviceControl` light/vibra feedback.
    pub fn set_device_feedback<F: kilox_host::DeviceFeedback + 'static>(&mut self, feedback: F) {
        self.device_feedback = Some(Box::new(feedback));
    }
    /// Attaches a boxed host callback for Nokia `DeviceControl` light/vibra feedback.
    pub fn set_device_feedback_box(&mut self, feedback: Box<dyn kilox_host::DeviceFeedback>) {
        self.device_feedback = Some(feedback);
    }
    /// Removes the attached device feedback callback.
    pub fn clear_device_feedback(&mut self) {
        self.device_feedback = None;
    }
    /// Attaches an optional host callback for Nokia `Clipboard.copyToClipboard`.
    pub fn set_clipboard<C: kilox_host::HostClipboard + 'static>(&mut self, clipboard: C) {
        self.host_clipboard = Some(Box::new(clipboard));
    }
    /// Attaches a boxed host callback for Nokia `Clipboard.copyToClipboard`.
    pub fn set_clipboard_box(&mut self, clipboard: Box<dyn kilox_host::HostClipboard>) {
        self.host_clipboard = Some(clipboard);
    }
    /// Removes the attached host clipboard callback.
    pub fn clear_clipboard(&mut self) {
        self.host_clipboard = None;
    }

    /// Returns the latest request waiting for MIDlet-suite exit.
    pub fn pending_platform_request(&self) -> Option<&PlatformRequest> {
        self.pending_platform_request.as_ref()
    }

    /// Acknowledges or declines the current request. An accepted request that
    /// must wait for suite exit is retained until the MIDlet has finished.
    pub(crate) fn acknowledge_platform_request(
        &mut self,
        sequence: u64,
        accepted: bool,
        midlet_exited: bool,
    ) -> Result<Option<PlatformRequest>, PlatformRequestError> {
        let Some(pending) = self.pending_platform_request.take() else {
            return Err(PlatformRequestError::NoPendingRequest);
        };
        if pending.sequence != sequence {
            self.pending_platform_request = Some(pending);
            return Err(PlatformRequestError::StaleRequest);
        }
        if accepted
            && pending.disposition == PlatformRequestDisposition::AfterMidletExit
            && !midlet_exited
        {
            self.pending_platform_request = Some(pending);
            return Err(PlatformRequestError::MidletNotExited);
        }
        Ok(accepted.then_some(pending))
    }

    /// Activates a visible Canvas, Form, List or Alert command (default Alert returns to previous screen).
    /// Both handles belong to this session; a busy UI reports `ContextStillActive`.
    pub fn activate_command(
        &mut self,
        displayable: HostObjectHandle,
        command: HostObjectHandle,
    ) -> Result<(), SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        self.scheduler.activate_command(displayable, command)
    }

    /// Commits user text in a TextField on the foreground Form.
    ///
    /// Returns true for a change and false if the edit leaves the value intact.
    /// A registered ItemStateListener runs through the same UI lane as other
    /// callbacks. ContextStillActive allows retry at the next UI boundary.
    pub fn edit_text_field(
        &mut self,
        field: HostObjectHandle,
        text: &[u16],
    ) -> Result<bool, SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        self.scheduler.edit_text_field(field, text)
    }

    /// Commits user text into the foreground TextBox.
    pub fn edit_text_box(
        &mut self,
        text_box: HostObjectHandle,
        text: &[u16],
    ) -> Result<bool, SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        self.scheduler.edit_text_box(text_box, text)
    }

    /// Updates an interactive definite Gauge on the foreground Form.
    pub fn set_gauge_value(
        &mut self,
        gauge: HostObjectHandle,
        value: i32,
    ) -> Result<bool, SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        self.scheduler.set_gauge_value(gauge, value)
    }

    /// Updates a DateField on the foreground Form (`None` clears the date).
    pub fn edit_date_field(
        &mut self,
        date_field: HostObjectHandle,
        millis: Option<i64>,
    ) -> Result<bool, SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        self.scheduler.edit_date_field(date_field, millis)
    }

    /// Commits the user's selected state for an option in a foreground ChoiceGroup.
    ///
    /// Returns true when the option state changes. Exclusive and popup groups
    /// keep one selected element while nonempty. A busy UI allows retry.
    pub fn select_choice(
        &mut self,
        group: HostObjectHandle,
        index: usize,
        selected: bool,
    ) -> Result<bool, SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        self.scheduler.select_choice(group, index, selected)
    }

    /// Performs the select action on an element in the foreground List.
    pub fn select_list_element(
        &mut self,
        list: HostObjectHandle,
        index: usize,
    ) -> Result<(), SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        self.scheduler.select_list_element(list, index)
    }

    /// Sets the host foreground grant at the next UI callback boundary.
    /// A denial remains binding across guest requests. Pausing defers delivery.
    pub fn set_foreground(&mut self, foreground: bool) -> Result<(), SchedulerActivationError> {
        self.scheduler.set_ui_foreground(foreground)
    }

    /// Binds callback authority to identities supplied by the embedding.
    pub fn bind_host<P: HostIdentityProvider>(
        &mut self,
        provider: &mut P,
    ) -> Result<(), HostBindingError> {
        self.scheduler.bind_host(provider)
    }

    /// Permanently revokes callback delivery to this session.
    pub fn retire_host(&mut self) -> Result<(), HostBindingError> {
        self.scheduler.retire_host()
    }

    /// Delivers a result to the one context awaiting this request token.
    pub fn complete_host_request(
        &mut self,
        token: HostToken,
        result: i32,
    ) -> Result<(), HostEventError> {
        if self.is_paused() {
            return Err(HostEventError::Paused);
        }
        self.scheduler.complete_host_request(token, result)
    }

    /// Terminates the context that owns this pending request.
    pub fn cancel_host_request(&mut self, token: HostToken) -> Result<(), HostEventError> {
        self.terminate_host_request(token, HostTerminalOutcome::Cancelled)
    }

    /// Records a host failure and terminates the context waiting for the request.
    pub fn fail_host_request(&mut self, token: HostToken, code: u16) -> Result<(), HostEventError> {
        self.terminate_host_request(token, HostTerminalOutcome::Failed(code))
    }

    fn terminate_host_request(
        &mut self,
        token: HostToken,
        outcome: HostTerminalOutcome,
    ) -> Result<(), HostEventError> {
        if self.is_paused() {
            return Err(HostEventError::Paused);
        }
        self.scheduler.terminate_host_request(token, outcome)
    }

    pub fn timeline(&self) -> &SessionTimeline {
        &self.timeline
    }

    /// Returns the guest Unix wall time when present.
    pub fn wall_clock_millis(&self) -> Option<i64> {
        self.wall_clock.map(WallClock::millis)
    }

    /// Sets the guest Unix wall time without moving the timer or input clock.
    /// The new sample replaces any fractional millisecond carried by the prior one.
    pub fn set_wall_clock_millis(&mut self, unix_millis: i64) {
        self.wall_clock = Some(WallClock::at(unix_millis));
    }

    /// Advances both clocks by an explicit, unscaled delta.
    pub fn advance_time(&mut self, delta_nanos: u64) -> Result<(), TimelineError> {
        if self.paused {
            return Err(TimelineError::Paused);
        }
        self.advance_clocks(delta_nanos, delta_nanos)
    }

    pub(super) fn advance_clocks(
        &mut self,
        timeline_delta: u64,
        wall_delta: u64,
    ) -> Result<(), TimelineError> {
        let wall_clock = self
            .wall_clock
            .map(|clock| clock.advanced(wall_delta))
            .transpose()?;
        self.timeline.advance(timeline_delta)?;
        self.wall_clock = wall_clock;
        Ok(())
    }

    pub fn enqueue_input(&mut self, input: TimedInput) -> Result<(), TimelineError> {
        self.timeline.enqueue(input)
    }

    /// Queues a pointer event for the visible Canvas at its due time. The host
    /// supplies Canvas-relative logical coordinates and the gesture phase.
    pub fn enqueue_pointer(
        &mut self,
        at_nanos: u64,
        input: PointerInput,
    ) -> Result<(), TimelineError> {
        if self.surface.is_some() {
            return Err(TimelineError::PointerUnavailable);
        }
        self.timeline.enqueue_pointer(at_nanos, input)
    }

    /// Queues a multi-touch pointer event on the same virtual timeline as keys and pointers.
    pub fn enqueue_multi_pointer(
        &mut self,
        at_nanos: u64,
        input: MultiPointerInput,
    ) -> Result<(), TimelineError> {
        if self.surface.is_some() {
            return Err(TimelineError::PointerUnavailable);
        }
        self.timeline.enqueue_multi_pointer(at_nanos, input)
    }

    /// Takes one due input, leaving it queued while paused.
    pub fn pop_ready_input(&mut self) -> Option<TimedInput> {
        if self.paused {
            return None;
        }
        self.timeline.pop_ready()
    }

    /// Stops guest steps, timer and input clock advancement, and event delivery.
    pub fn pause(&mut self) {
        self.paused = true;
    }

    pub fn resume(&mut self) {
        self.paused = false;
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn speed_percent(&self) -> u16 {
        self.pacing.percent()
    }

    /// Sets the rate for `drive` from 1% to 1600%. Manual steps and budgets
    /// remain explicit. Changing the rate retains earned fractional credit.
    pub fn set_speed_percent(&mut self, percent: u16) -> Result<(), SpeedError> {
        self.pacing.set_percent(percent)
    }

    /// Dispatches the earliest due input to a host-selected prepared root.
    /// An activation error leaves the input queued. The host can inspect the
    /// key with `ready_input` before selecting a root.
    pub fn dispatch_ready_input(
        &mut self,
        launch_index: usize,
    ) -> Result<Option<(TimedInput, u64)>, SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        let Some(input) = self.timeline.ready_input() else {
            return Ok(None);
        };
        let id = self.scheduler.reactivate_root(launch_index)?;
        self.timeline.pop_ready();
        Ok(Some((input, id)))
    }

    /// Starts a prepared instance callback on a completed scheduler slot.
    pub fn activate_callback(
        &mut self,
        launch_index: usize,
        receiver: HostObjectHandle,
        name: &[u8],
        argument: Option<i32>,
    ) -> Result<u64, SchedulerActivationError> {
        self.activate_typed_callback(
            launch_index,
            receiver,
            name,
            argument.map_or(CallbackArgument::None, CallbackArgument::Int),
        )
    }

    /// Selects an exact callback overload from the admitted argument shapes.
    pub fn activate_typed_callback(
        &mut self,
        launch_index: usize,
        receiver: HostObjectHandle,
        name: &[u8],
        argument: CallbackArgument,
    ) -> Result<u64, SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        self.scheduler
            .activate_typed_callback(launch_index, receiver, name, argument)
    }

    /// Starts a prepared callback in its own scheduler context on the shared heap.
    /// A finished independent context retains its outcome until retired.
    pub fn spawn_callback(
        &mut self,
        receiver: HostObjectHandle,
        name: &[u8],
        argument: Option<i32>,
    ) -> Result<u64, SchedulerActivationError> {
        self.spawn_typed_callback(
            receiver,
            name,
            argument.map_or(CallbackArgument::None, CallbackArgument::Int),
        )
    }

    /// Starts an exact callback overload in an independent scheduler context.
    pub fn spawn_typed_callback(
        &mut self,
        receiver: HostObjectHandle,
        name: &[u8],
        argument: CallbackArgument,
    ) -> Result<u64, SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        self.scheduler.spawn_callback(receiver, name, argument)
    }

    /// Removes a finished independent context. Its activation ID remains spent.
    pub fn retire_callback(&mut self, thread_id: u64) -> Result<(), SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        self.scheduler.retire_callback(thread_id)
    }

    /// Passes the due key code to the host-selected press or release method.
    /// An activation error preserves the queued input.
    pub fn dispatch_ready_input_to_callback(
        &mut self,
        launch_index: usize,
        receiver: HostObjectHandle,
        pressed: &[u8],
        released: &[u8],
    ) -> Result<Option<(TimedInput, u64)>, SchedulerActivationError> {
        if self.is_paused() {
            return Err(SchedulerActivationError::Paused);
        }
        let Some(input) = self.timeline.ready_input() else {
            return Ok(None);
        };
        let (name, code) = match input.key {
            KeyInput::Pressed(code) => (pressed, code),
            KeyInput::Released(code) => (released, code),
            _ => {
                self.timeline.pop_ready();
                return Ok(None);
            }
        };
        let id = self.activate_callback(launch_index, receiver, name, Some(code))?;
        self.timeline.pop_ready();
        Ok(Some((input, id)))
    }
}
