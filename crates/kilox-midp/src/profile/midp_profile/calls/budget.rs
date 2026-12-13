// SPDX-License-Identifier: GPL-3.0-only

use super::MidpCall;
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::midp_media as media;
use crate::profile::midp_net_rms::{http_connection, rms, rms_binding};
use crate::profile::midp_ui::{image_stream, lcdui, ui, LcduiCall};
use crate::profile::vm::gc::AllocationNeed;
use crate::profile::vm::*;

pub(crate) fn allocation_need(
    id: ProfileCallId,
    machine: &IntMachine,
    frame: &IntFrame,
    services: Option<&dyn SessionServiceHandler>,
) -> Option<AllocationNeed> {
    let program = &machine.program;
    let objects = &machine.objects;
    match program
        .class_environment
        .profile_call(id)?
        .operation::<MidpCall>()?
    {
        MidpCall::HttpCall(call) => http_connection::allocation_need(machine, frame, call),
        MidpCall::MidletAppProperty(_) => {
            let start = frame.stack.len().checked_sub(2)?;
            let receiver = frame.stack[start];
            let key = frame.stack[start + 1];
            if receiver == Value::Null || key == Value::Null {
                return Some(AllocationNeed::Object);
            }
            let Ok(key) = machine.string_value(key) else {
                return Some(AllocationNeed::Object);
            };
            services
                .and_then(|services| services.app_property(key.as_units()))
                .map(|value| AllocationNeed::String(value.encode_utf16().count() * 2))
        }
        MidpCall::MidletPlatformRequest(_) => Some(AllocationNeed::Object),
        MidpCall::Media(call) => Some(media::allocation_need(call, frame, services, machine)),
        MidpCall::RmsCall(rms_binding::RmsCall::ListRecordStores) => {
            rms::native::store_names_allocation(services.and_then(rms::session_records))
        }
        MidpCall::RmsCall(rms_binding::RmsCall::GetName) => {
            Some(rms::native::store_name_allocation(
                frame,
                objects,
                machine.profile.arena(),
                services.and_then(rms::session_records),
            ))
        }
        MidpCall::RmsCall(rms_binding::RmsCall::GetRecord) => rms::record_read_allocation(
            frame,
            objects,
            machine.profile.arena(),
            services.and_then(rms::session_records),
        ),
        MidpCall::RmsCall(_) => Some(AllocationNeed::Object),
        MidpCall::GameCanvasInit => {
            let (width, height) = machine.profile.ui()?.screen.dimensions();
            Some(AllocationNeed::Image(width as usize * height as usize * 4))
        }
        MidpCall::GameCanvas(_) => Some(AllocationNeed::Object),
        MidpCall::Form(_) => Some(AllocationNeed::Object),
        MidpCall::Lcdui(call) => {
            if let LcduiCall::StreamImage(stream_call) = call {
                let count = call.parameters().len();
                let args = frame.stack.get(frame.stack.len().checked_sub(count)?..)?;
                return image_stream::allocation_need(stream_call, args, objects);
            }
            if call == LcduiCall::CreateEncodedImage {
                let count = call.parameters().len();
                let args = frame.stack.get(frame.stack.len().checked_sub(count)?..)?;
                return Some(lcdui::encoded_image_allocation(args, objects));
            }
            if call == LcduiCall::CreateNamedImage {
                let count = call.parameters().len();
                let args = frame.stack.get(frame.stack.len().checked_sub(count)?..)?;
                let caller = program.methods.get(frame.method)?.owner;
                return Some(lcdui::named_image_allocation(
                    machine, caller, args, services,
                ));
            }
            if call == LcduiCall::CreateImageCopy {
                let count = call.parameters().len();
                let args = frame.stack.get(frame.stack.len().checked_sub(count)?..)?;
                return Some(lcdui::copy_image_allocation(
                    args,
                    objects,
                    machine.profile.arena(),
                ));
            }
            if call == LcduiCall::CreateImageRegion {
                let count = call.parameters().len();
                let args = frame.stack.get(frame.stack.len().checked_sub(count)?..)?;
                return Some(lcdui::region_image_allocation(
                    args,
                    objects,
                    machine.profile.arena(),
                    program.class_environment.midp_id(MidpClass::Image),
                ));
            }
            if call == LcduiCall::Ui(ui::UiCall::GetKeyName) {
                return Some(AllocationNeed::String(32));
            }
            if matches!(call, LcduiCall::CreateImage | LcduiCall::CreateRgbImage) {
                let count = call.parameters().len();
                let args = frame.stack.get(frame.stack.len().checked_sub(count)?..)?;
                let first = usize::from(call == LcduiCall::CreateRgbImage);
                if let (Value::Int(width), Value::Int(height)) = (args[first], args[first + 1]) {
                    if width > 0 && height > 0 {
                        return Some(AllocationNeed::Image(
                            (width as usize)
                                .saturating_mul(height as usize)
                                .saturating_mul(4),
                        ));
                    }
                }
            }
            Some(AllocationNeed::Object)
        }
        MidpCall::MidletNotify(_, _) => Some(AllocationNeed::Object),
        MidpCall::CommandInit(_) | MidpCall::CommandCall(_) => None,
    }
}
