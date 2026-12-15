// SPDX-License-Identifier: GPL-3.0-only
//! Host-initiated edits for `Gauge` and `DateField` items on a foreground `Form`.

use super::super::form;
use super::widgets::{
    allocate_date_object, date_field_info, gauge_info, write_date_field_object, write_gauge_value,
};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::{gc, HostObjectHandle, SchedulerActivationError, SchedulerMachine};

pub trait FormItemEditExt {
    fn set_gauge_value(
        &mut self,
        gauge: HostObjectHandle,
        value: i32,
    ) -> Result<bool, SchedulerActivationError>;
    fn edit_date_field(
        &mut self,
        date_field: HostObjectHandle,
        millis: Option<i64>,
    ) -> Result<bool, SchedulerActivationError>;
}

impl FormItemEditExt for SchedulerMachine {
    fn set_gauge_value(
        &mut self,
        gauge: HostObjectHandle,
        value: i32,
    ) -> Result<bool, SchedulerActivationError> {
        use SchedulerActivationError as Error;

        if self.failure.is_some() {
            return Err(Error::ExecutionFailed);
        }
        let id = self
            .engine
            .resolve_host_handle(gauge)
            .ok_or(Error::InvalidReceiver)?;
        let info = gauge_info(&self.engine.program, &self.engine.objects, id)
            .ok_or(Error::InvalidReceiver)?;
        if !info.interactive || info.max_value <= 0 {
            return Err(Error::InvalidArgument);
        }
        let owner = form::item_owner(&self.engine.objects, id);
        let displayable = self.visible_item_form(owner)?;
        let clamped = value.clamp(0, info.max_value);
        if clamped == info.value {
            return Ok(false);
        }
        self.start_item_state_change(displayable, id)?;
        write_gauge_value(
            &self.engine.program,
            &mut self.engine.objects,
            self.engine
                .profile
                .arena_mut()
                .map_err(|_| SchedulerActivationError::ExecutionFailed)?,
            id,
            clamped,
        );
        Ok(true)
    }

    fn edit_date_field(
        &mut self,
        date_field: HostObjectHandle,
        millis: Option<i64>,
    ) -> Result<bool, SchedulerActivationError> {
        use SchedulerActivationError as Error;

        if self.failure.is_some() {
            return Err(Error::ExecutionFailed);
        }
        let id = self
            .engine
            .resolve_host_handle(date_field)
            .ok_or(Error::InvalidReceiver)?;
        let info = date_field_info(&self.engine.program, &self.engine.objects, id)
            .ok_or(Error::InvalidReceiver)?;
        let owner = form::item_owner(&self.engine.objects, id);
        let displayable = self.visible_item_form(owner)?;
        if info.millis == millis {
            return Ok(false);
        }
        let date_obj = match millis {
            Some(ms) => {
                let need = gc::AllocationNeed::Object;
                if gc::under_pressure(&self.engine, need) {
                    let plan = self
                        .engine
                        .plan_collection(&self.contexts, &self.monitors)
                        .map_err(|_| Error::AllocationFailed)?;
                    self.engine.apply_collection(
                        plan,
                        &mut self.monitors,
                        Some(&mut self.active_monitors),
                    );
                }
                Some(
                    allocate_date_object(&mut self.engine, ms)
                        .map_err(|_| Error::AllocationFailed)?,
                )
            }
            None => None,
        };
        if let Err(error) = self.start_item_state_change(displayable, id) {
            if let Some(allocated) = date_obj {
                if self
                    .engine
                    .objects
                    .last()
                    .is_some_and(|obj| obj.id == allocated)
                {
                    self.engine.objects.pop();
                    self.engine.next_object_id = allocated.0;
                }
            }
            return Err(error);
        }
        write_date_field_object(
            &self.engine.program,
            &mut self.engine.objects,
            self.engine
                .profile
                .arena_mut()
                .map_err(|_| SchedulerActivationError::ExecutionFailed)?,
            id,
            date_obj,
        );
        Ok(true)
    }
}
