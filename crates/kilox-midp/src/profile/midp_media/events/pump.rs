// SPDX-License-Identifier: GPL-3.0-only
//! Delivers MMAPI events through the guest scheduler.

use super::super::{finish_due, player_mut, uses_listeners, UPDATE};
use super::Kind;
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::{
    diagnostics, ExecutionError, IntMachine, ObjectId, SchedulerActivationError, SchedulerMachine,
    Value, MAX_THREADS,
};
use kilox_vm::class_library::string::JavaString;
use kilox_vm::execution::cldc::strings::StringFault;

const ERROR_MESSAGE: &[u8; 32] = b"Compressed audio playback failed";

fn event_string(
    engine: &mut IntMachine,
    name: Option<ObjectId>,
    units: &[u16],
) -> Result<ObjectId, ExecutionError> {
    if let Some(id) = name {
        return Ok(id);
    }
    let text = JavaString::from_units(units).map_err(|_| ExecutionError::AllocationFailed)?;
    engine
        .allocate_string(text, true)
        .map_err(|fault| match fault {
            StringFault::Host(reason) => reason,
            StringFault::Guest(_) => ExecutionError::InvalidHeapState,
        })
}

pub(crate) trait MediaEventsExt {
    fn pump_media(&mut self, now: u64) -> Result<(), ExecutionError>;
}

impl MediaEventsExt for SchedulerMachine {
    fn pump_media(&mut self, now: u64) -> Result<(), ExecutionError> {
        if self.engine.profile.player_objects().is_empty() {
            return Ok(());
        }
        self.pump_failed_source_cleanup()?;
        if !uses_listeners(&self.engine.program.class_environment) {
            let profile = self
                .engine
                .profile
                .midp_mut()
                .ok_or(ExecutionError::InvalidHeapState)?;
            return finish_due(
                &mut self.engine.objects,
                &mut profile.arena,
                &profile.player_objects,
                now,
            );
        }
        while let Some((player, context)) =
            self.engine.profile.player_objects().iter().find_map(|&id| {
                let player = self.engine.profile_player(id)?;
                let active = player.events.active?;
                self.context(active)?.terminal.as_ref()?;
                Some((id, active))
            })
        {
            self.retire_callback(context).map_err(|e| {
                diagnostics::record_runtime_detail(format!("pump_media retire_callback: {e:?}"));
                ExecutionError::InvalidHeapState
            })?;
            let state = player_mut(
                &self.engine.objects,
                self.engine.profile.arena_mut()?,
                player,
            )?;
            state.events.pending.pop_front();
            state.events.active = None;
        }
        let profile = self
            .engine
            .profile
            .midp_mut()
            .ok_or(ExecutionError::InvalidHeapState)?;
        finish_due(
            &mut self.engine.objects,
            &mut profile.arena,
            &profile.player_objects,
            now,
        )?;
        if self.contexts.len() >= MAX_THREADS {
            return Ok(());
        }
        let Some((player, delivery)) =
            self.engine.profile.player_objects().iter().find_map(|&id| {
                let player = self.engine.profile_player(id)?;
                if player.events.active.is_some() {
                    return None;
                }
                player
                    .events
                    .pending
                    .front()
                    .filter(|delivery| {
                        delivery.kind != Kind::Error || player.events.source_cleanup.is_none()
                    })
                    .map(|&delivery| (id, delivery))
            })
        else {
            return Ok(());
        };
        let event_name = delivery.kind.name();
        const MAX_EVENT_NAME_LEN: usize = 16;
        let mut units = [0; MAX_EVENT_NAME_LEN];
        let units = &mut units[..event_name.len()];
        for (unit, &byte) in units.iter_mut().zip(event_name) {
            *unit = u16::from(byte);
        }
        let name = self.engine.canonical_string(units);
        let error_message = ERROR_MESSAGE.map(u16::from);
        let error_units = (delivery.kind == Kind::Error).then_some(error_message.as_slice());
        let error_text = error_units.and_then(|units| self.engine.canonical_string(units));
        let needs_error_text = error_units.is_some() && error_text.is_none();
        let timestamp = matches!(
            delivery.kind,
            Kind::Started | Kind::Stopped | Kind::End | Kind::StoppedAtTime
        );
        let needed =
            usize::from(name.is_none()) + usize::from(timestamp) + usize::from(needs_error_text);
        let string_bytes = 2
            * (units.len() * usize::from(name.is_none())
                + error_message.len() * usize::from(needs_error_text));
        if self.engine.objects.len() + needed > self.engine.heap_limits.object_records
            || self.engine.string_budget(string_bytes).is_err()
        {
            let plan = self
                .engine
                .plan_collection(&self.contexts, &self.monitors)?;
            self.engine
                .apply_collection(plan, &mut self.monitors, Some(&mut self.active_monitors));
        }
        if self.engine.objects.len() + needed > self.engine.heap_limits.object_records {
            return Err(ExecutionError::ObjectLimitExceeded);
        }
        let name = event_string(&mut self.engine, name, units)?;
        let data = match delivery.kind {
            Kind::Closed => Value::Null,
            Kind::Volume => Value::Object(player),
            Kind::Error => {
                Value::Object(event_string(&mut self.engine, error_text, &error_message)?)
            }
            Kind::Started | Kind::Stopped | Kind::End | Kind::StoppedAtTime => Value::Object(
                self.engine
                    .allocate_boxed_long((delivery.position / 1_000) as i64)?,
            ),
        };
        let id = self
            .spawn_callback_from_args(
                delivery.listener,
                UPDATE.0,
                UPDATE.1,
                &[Value::Object(player), Value::Object(name), data],
            )
            .map_err(|error| {
                diagnostics::record_runtime_detail(format!(
                    "pump_media spawn playerUpdate err={error:?}"
                ));
                match error {
                    SchedulerActivationError::AllocationFailed => ExecutionError::AllocationFailed,
                    _ => ExecutionError::InvalidHeapState,
                }
            })?;
        player_mut(
            &self.engine.objects,
            self.engine.profile.arena_mut()?,
            player,
        )?
        .events
        .active = Some(id);
        Ok(())
    }
}
