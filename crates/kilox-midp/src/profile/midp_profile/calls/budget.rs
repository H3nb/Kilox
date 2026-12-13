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
    stack: &ThreadStack,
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
        MidpCall::HttpCall(call) => http_connection::allocation_need(machine, stack, frame, call),
        MidpCall::MidletAppProperty(_) => {
            let mut args = [Value::Null; 2];
            stack.peek_logical_args_opt(frame, 2, &mut args)?;
            let [receiver, key] = args;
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
        MidpCall::Media(call) => Some(media::allocation_need(
            call, stack, frame, services, machine,
        )),
        MidpCall::RmsCall(rms_binding::RmsCall::ListRecordStores) => {
            rms::native::store_names_allocation(services.and_then(rms::session_records))
        }
        MidpCall::RmsCall(rms_binding::RmsCall::GetName) => {
            Some(rms::native::store_name_allocation(
                stack,
                frame,
                objects,
                machine.profile.arena(),
                services.and_then(rms::session_records),
            ))
        }
        MidpCall::RmsCall(rms_binding::RmsCall::GetRecord) => rms::record_read_allocation(
            stack,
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
            let mut args_buf = [Value::Null; 16];
            if let LcduiCall::StreamImage(stream_call) = call {
                let count = call.parameters().len();
                stack.peek_logical_args_opt(frame, count, &mut args_buf)?;
                return image_stream::allocation_need(stream_call, &args_buf[..count], objects);
            }
            if call == LcduiCall::CreateEncodedImage {
                let count = call.parameters().len();
                stack.peek_logical_args_opt(frame, count, &mut args_buf)?;
                return Some(lcdui::encoded_image_allocation(&args_buf[..count], objects));
            }
            if call == LcduiCall::CreateNamedImage {
                let count = call.parameters().len();
                stack.peek_logical_args_opt(frame, count, &mut args_buf)?;
                let caller = program.methods.get(frame.method)?.owner;
                return Some(lcdui::named_image_allocation(
                    machine,
                    caller,
                    &args_buf[..count],
                    services,
                ));
            }
            if call == LcduiCall::CreateImageCopy {
                let count = call.parameters().len();
                stack.peek_logical_args_opt(frame, count, &mut args_buf)?;
                return Some(lcdui::copy_image_allocation(
                    &args_buf[..count],
                    objects,
                    machine.profile.arena(),
                ));
            }
            if call == LcduiCall::CreateImageRegion {
                let count = call.parameters().len();
                stack.peek_logical_args_opt(frame, count, &mut args_buf)?;
                return Some(lcdui::region_image_allocation(
                    &args_buf[..count],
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
                stack.peek_logical_args_opt(frame, count, &mut args_buf)?;
                let first = usize::from(call == LcduiCall::CreateRgbImage);
                if let (Value::Int(width), Value::Int(height)) =
                    (args_buf[first], args_buf[first + 1])
                {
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
