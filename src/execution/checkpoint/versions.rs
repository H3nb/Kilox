// SPDX-License-Identifier: GPL-3.0-only
//! Legacy per-feature checkpoint runtime version matrix (frozen).
//!
//! Do not add new `*_RUNTIME_VERSION` constants here; future save-state
//! work will replace this module with a single generic serializer.

use crate::execution::*;

pub(crate) const MAX_ARRAY_CHECKPOINT_BYTES: usize = 8 * 1024 * 1024;
pub(in crate::execution) const ARRAY_CHECKPOINT_FORMAT_VERSION: u16 = 8;
pub(in crate::execution) const ARRAY_CHECKPOINT_RUNTIME_VERSION: u16 = 8;
pub(in crate::execution) const SCHEDULER_ARRAY_RUNTIME_VERSION: u16 = 19;
pub(in crate::execution) const ARRAYCOPY_CHECKPOINT_RUNTIME_VERSION: u16 = 9;
pub(in crate::execution) const SCHEDULER_ARRAYCOPY_RUNTIME_VERSION: u16 = 20;
pub(in crate::execution) const LCDUI_CHECKPOINT_FORMAT_VERSION: u16 = 9;
pub(in crate::execution) const LCDUI_CHECKPOINT_RUNTIME_VERSION: u16 = 10;
pub(in crate::execution) const SCHEDULER_LCDUI_RUNTIME_VERSION: u16 = 21;
pub(in crate::execution) const UI_CHECKPOINT_FORMAT_VERSION: u16 = 10;
pub(in crate::execution) const UI_CHECKPOINT_RUNTIME_VERSION: u16 = 12;
pub(in crate::execution) const SCHEDULER_UI_RUNTIME_VERSION: u16 = 23;
pub(in crate::execution) const COMMAND_CHECKPOINT_RUNTIME_VERSION: u16 = 19;
pub(in crate::execution) const THREAD_CHECKPOINT_RUNTIME_VERSION: u16 = 20;
pub(in crate::execution) const FLOAT_CHECKPOINT_RUNTIME_VERSION: u16 = 21;
pub(in crate::execution) const TYPED_ARRAY_CHECKPOINT_RUNTIME_VERSION: u16 = 22;
pub(in crate::execution) const FORM_CHECKPOINT_RUNTIME_VERSION: u16 = 23;
pub(in crate::execution) const TEXT_FIELD_CHECKPOINT_RUNTIME_VERSION: u16 = 24;
pub(in crate::execution) const BOOLEAN_ARRAY_CHECKPOINT_RUNTIME_VERSION: u16 = 25;
pub(in crate::execution) const CHOICE_CHECKPOINT_RUNTIME_VERSION: u16 = 26;
pub(in crate::execution) const ALERT_CHECKPOINT_RUNTIME_VERSION: u16 = 27;
pub(in crate::execution) const DOUBLE_CHECKPOINT_RUNTIME_VERSION: u16 = 28;
pub(in crate::execution) const NUMBER_FORMAT_EXCEPTION_CHECKPOINT_RUNTIME_VERSION: u16 = 29;
pub(in crate::execution) const NUMBER_FORMAT_EXCEPTION_CONSTRUCTOR_METHOD_ALLOWANCE: usize = 2;
pub(in crate::execution) const STRING_BUFFER_CHECKPOINT_RUNTIME_VERSION: u16 = 30;
pub(in crate::execution) const SHORT_ARRAY_CHECKPOINT_RUNTIME_VERSION: u16 = 31;
pub(in crate::execution) const WIDE_ARRAY_CHECKPOINT_RUNTIME_VERSION: u16 = 32;
pub(in crate::execution) const FONT_CHECKPOINT_RUNTIME_VERSION: u16 = 33;
pub(in crate::execution) const CLASS_INITIALIZATION_CHECKPOINT_RUNTIME_VERSION: u16 = 34;
pub(in crate::execution) const RANDOM_CHECKPOINT_RUNTIME_VERSION: u16 = 35;
pub(in crate::execution) const RMS_ENUMERATION_CHECKPOINT_RUNTIME_VERSION: u16 = 37;
pub(in crate::execution) const SPRITE_COLLISION_CHECKPOINT_RUNTIME_VERSION: u16 = 36;
pub(crate) const MAX_UI_CHECKPOINT_BYTES: usize = 16 * 1024 * 1024;
pub(in crate::execution) const ARITHMETIC_CHECKPOINT_RUNTIME_VERSION: u16 = 11;
pub(in crate::execution) const SCHEDULER_ARITHMETIC_RUNTIME_VERSION: u16 = 22;
pub(in crate::execution) const STRING_RUNTIME_VERSION: u16 = 16;
pub(in crate::execution) const SCHEDULER_STRING_RUNTIME_VERSION: u16 = 27;
pub(in crate::execution) const BYTE_IO_RUNTIME_VERSION: u16 = 18;
pub(in crate::execution) const SCHEDULER_BYTE_IO_RUNTIME_VERSION: u16 = 29;
pub(in crate::execution) const SCHEDULER_COMMAND_RUNTIME_VERSION: u16 = 30;
pub(in crate::execution) const SCHEDULER_THREAD_RUNTIME_VERSION: u16 = 31;
pub(in crate::execution) const SCHEDULER_RMS_RUNTIME_VERSION: u16 = 32;
pub(in crate::execution) const SCHEDULER_GAME_CANVAS_RUNTIME_VERSION: u16 = 33;
pub(in crate::execution) const SCHEDULER_FLOAT_RUNTIME_VERSION: u16 = 34;
pub(in crate::execution) const SCHEDULER_TYPED_ARRAY_RUNTIME_VERSION: u16 = 35;
pub(in crate::execution) const SCHEDULER_FORM_RUNTIME_VERSION: u16 = 36;
pub(in crate::execution) const SCHEDULER_TEXT_FIELD_RUNTIME_VERSION: u16 = 37;
pub(in crate::execution) const SCHEDULER_BOOLEAN_ARRAY_RUNTIME_VERSION: u16 = 38;
pub(in crate::execution) const SCHEDULER_CHOICE_RUNTIME_VERSION: u16 = 39;
pub(in crate::execution) const SCHEDULER_ALERT_RUNTIME_VERSION: u16 = 40;
pub(in crate::execution) const SCHEDULER_DOUBLE_RUNTIME_VERSION: u16 = 41;
pub(in crate::execution) const SCHEDULER_NUMBER_FORMAT_EXCEPTION_RUNTIME_VERSION: u16 = 42;
pub(in crate::execution) const SCHEDULER_STRING_BUFFER_RUNTIME_VERSION: u16 = 43;
pub(in crate::execution) const SCHEDULER_SHORT_ARRAY_RUNTIME_VERSION: u16 = 44;
pub(in crate::execution) const SCHEDULER_WIDE_ARRAY_RUNTIME_VERSION: u16 = 45;
pub(in crate::execution) const SCHEDULER_FONT_RUNTIME_VERSION: u16 = 46;
pub(in crate::execution) const SCHEDULER_CLASS_INITIALIZATION_RUNTIME_VERSION: u16 = 47;
pub(in crate::execution) const SCHEDULER_CANVAS_VIEWPORT_RUNTIME_VERSION: u16 = 48;
pub(in crate::execution) const SCHEDULER_RANDOM_RUNTIME_VERSION: u16 = 49;
pub(in crate::execution) const SCHEDULER_PACKAGE_INPUT_RUNTIME_VERSION: u16 = 50;
pub(in crate::execution) const SCHEDULER_PACKAGE_INPUT_VIEWPORT_RUNTIME_VERSION: u16 = 52;
pub(in crate::execution) const SCHEDULER_HTTP_RUNTIME_VERSION: u16 = 54;
pub(in crate::execution) const SCHEDULER_HTTP_MIDLET_RUNTIME_VERSION: u16 = 55;
pub(in crate::execution) const SCHEDULER_HTTP_EXPANDED_MIDLET_RUNTIME_VERSION: u16 = 56;
pub(in crate::execution) const SCHEDULER_HTTP_LARGE_MIDLET_RUNTIME_VERSION: u16 = 57;
pub(in crate::execution) const SCHEDULER_SPRITE_COLLISION_RUNTIME_VERSION: u16 = 58;
pub(in crate::execution) const SCHEDULER_SPRITE_COLLISION_EXPANDED_HEAP_RUNTIME_VERSION: u16 = 61;
pub(in crate::execution) const SCHEDULER_SPRITE_COLLISION_LARGE_HEAP_RUNTIME_VERSION: u16 = 62;
pub(in crate::execution) const SCHEDULER_SPRITE_COLLISION_HTTP_RUNTIME_VERSION: u16 = 63;
pub(in crate::execution) const SCHEDULER_SPRITE_COLLISION_HTTP_MIDLET_RUNTIME_VERSION: u16 = 64;
pub(in crate::execution) const SCHEDULER_SPRITE_COLLISION_HTTP_EXPANDED_MIDLET_RUNTIME_VERSION:
    u16 = 65;
pub(in crate::execution) const SCHEDULER_SPRITE_COLLISION_HTTP_LARGE_MIDLET_RUNTIME_VERSION: u16 =
    66;
pub(in crate::execution) const SCHEDULER_RMS_ENUMERATION_RUNTIME_VERSION: u16 = 60;
pub(in crate::execution) const SCHEDULER_RMS_MIDLET_RUNTIME_VERSION: u16 = 67;
pub(in crate::execution) const SCHEDULER_RMS_EXPANDED_MIDLET_RUNTIME_VERSION: u16 = 68;
pub(in crate::execution) const SCHEDULER_RMS_LARGE_MIDLET_RUNTIME_VERSION: u16 = 69;
pub(in crate::execution) const OBJECT_ARRAY_RUNTIME_VERSION: u16 = 17;
pub(in crate::execution) const SCHEDULER_OBJECT_ARRAY_RUNTIME_VERSION: u16 = 28;
pub(in crate::execution) const CHAR_ARRAY_RUNTIME_VERSION: u16 = 15;
pub(in crate::execution) const SCHEDULER_CHAR_ARRAY_RUNTIME_VERSION: u16 = 26;
pub(in crate::execution) const EXPLICIT_HEAP_FORMAT_VERSION: u16 = 11;
pub(in crate::execution) const EXPLICIT_HEAP_RUNTIME_VERSION: u16 = 14;
pub(in crate::execution) const SCHEDULER_EXPLICIT_HEAP_RUNTIME_VERSION: u16 = 25;
pub(in crate::execution) const REFERENCE_CHECK_RUNTIME_VERSION: u16 = 13;
pub(in crate::execution) const SCHEDULER_REFERENCE_CHECK_RUNTIME_VERSION: u16 = 24;
pub(crate) const MAX_LCDUI_CHECKPOINT_BYTES: usize = 12 * 1024 * 1024;
pub(in crate::execution) const MAX_CHECKPOINT_CLASS_BYTES: usize = 512 * 1024;
pub(crate) const MAX_CHECKPOINT_BYTES: usize = 1024 * 1024;
pub(in crate::execution) const CHECKPOINT_FORMAT_VERSION: u16 = 7;
pub(in crate::execution) const CHECKPOINT_RUNTIME_SEMANTICS_VERSION: u16 = 7;
pub(in crate::execution) const CHECKPOINT_REFERENCE_PREPARATION_MODE: u8 = 1;
pub(in crate::execution) const CHECKPOINT_SCHEDULER_PREPARATION_MODE: u8 = 2;
pub(in crate::execution) const CHECKPOINT_MIDLET_PREPARATION_MODE: u8 = 3;
pub(in crate::execution) const SCHEDULER_CHECKPOINT_LEGACY_RUNTIME_VERSION: u16 = 7;
pub(in crate::execution) const SCHEDULER_CHECKPOINT_REACTIVATION_RUNTIME_VERSION: u16 = 8;
pub(in crate::execution) const SCHEDULER_CHECKPOINT_RUNTIME_SEMANTICS_VERSION: u16 = 9;
pub(in crate::execution) const SCHEDULER_CHECKPOINT_EXPLICIT_CALLBACK_RUNTIME_VERSION: u16 = 10;
pub(in crate::execution) const SCHEDULER_CHECKPOINT_CONSTRUCTOR_RUNTIME_VERSION: u16 = 11;
pub(in crate::execution) const SCHEDULER_CHECKPOINT_TIMER_RUNTIME_VERSION: u16 = 12;
pub(in crate::execution) const SCHEDULER_CHECKPOINT_HOST_RUNTIME_VERSION: u16 = 13;
pub(in crate::execution) const SCHEDULER_CHECKPOINT_HOST_TERMINATION_RUNTIME_VERSION: u16 = 14;
pub(in crate::execution) const SCHEDULER_CHECKPOINT_DYNAMIC_CALLBACK_RUNTIME_VERSION: u16 = 15;
pub(in crate::execution) const SCHEDULER_CHECKPOINT_MIDLET_RUNTIME_VERSION: u16 = 16;
pub(in crate::execution) const SCHEDULER_CHECKPOINT_MIDLET_REFUSAL_RUNTIME_VERSION: u16 = 17;
pub(in crate::execution) const SCHEDULER_CHECKPOINT_MIDLET_NOTIFICATION_RUNTIME_VERSION: u16 = 18;
pub(in crate::execution) const SCHEDULER_CHECKPOINT_EXPANDED_MIDLET_HEAP_RUNTIME_VERSION: u16 = 51;
pub(in crate::execution) const SCHEDULER_CHECKPOINT_LARGE_MIDLET_HEAP_RUNTIME_VERSION: u16 = 53;
pub(in crate::execution) const CHECKPOINT_MAGIC: &[u8; 8] = b"J2MECP\0\0";
pub(in crate::execution) const CHECKPOINT_HEADER_LEN: usize = 20;

pub(in crate::execution) fn uses_session_service(
    program: &IntProgram,
    service: SessionService,
) -> bool {
    program
        .methods
        .iter()
        .flat_map(|method| &method.instructions)
        .any(|instruction| instruction.op == Op::SessionCall(service))
}

pub(in crate::execution) fn uses_midlet_notifications(program: &IntProgram) -> bool {
    program
        .methods
        .iter()
        .flat_map(|method| &method.instructions)
        .any(|instruction| matches!(instruction.op, Op::MidletNotify(..)))
}

pub(in crate::execution) fn uses_midlet_app_property(program: &IntProgram) -> bool {
    program
        .methods
        .iter()
        .flat_map(|method| &method.instructions)
        .any(|instruction| matches!(instruction.op, Op::MidletAppProperty(..)))
}

pub(in crate::execution) fn uses_midlet_platform_request(program: &IntProgram) -> bool {
    program
        .methods
        .iter()
        .flat_map(|method| &method.instructions)
        .any(|instruction| matches!(instruction.op, Op::MidletPlatformRequest(..)))
}

pub(in crate::execution) fn program_references_class(
    program: &IntProgram,
    matches: fn(ClassId) -> bool,
) -> bool {
    let matches_type = |value_type| match value_type {
        ValueType::Reference(class) => matches(class),
        _ => false,
    };
    program
        .fields
        .iter()
        .any(|field| matches_type(field.value_type))
        || program.methods.iter().any(|method| {
            let matches_return = match method.return_type {
                ReturnType::Reference(class) => matches(class),
                _ => false,
            };
            matches(method.owner)
                || method.parameters.iter().copied().any(matches_type)
                || matches_return
                || method
                    .exception_handlers
                    .iter()
                    .any(|handler| handler.catch_class.is_some_and(matches))
                || method
                    .instructions
                    .iter()
                    .any(|instruction| match instruction.op {
                        Op::AllocateObject(class)
                        | Op::NewTypedArray(class)
                        | Op::CheckCast(class)
                        | Op::InstanceOf(class) => matches(class),
                        Op::NewMultiArray {
                            mut class,
                            dimensions,
                        } => {
                            for _ in 0..dimensions {
                                if matches(class) {
                                    return true;
                                }
                                class = match program.class_environment.reference_component(class) {
                                    Some(component) => component,
                                    None => return false,
                                };
                            }
                            false
                        }
                        Op::Media(call) => {
                            call.operands().iter().copied().any(matches_type)
                                || call
                                    .result(&program.class_environment)
                                    .is_some_and(matches_type)
                        }
                        Op::ClassCall(call) => {
                            call.parameters().iter().copied().any(matches_type)
                                || matches_type(call.result())
                        }
                        Op::RmsCall(call) => {
                            call.parameters().iter().copied().any(matches_type)
                                || call
                                    .result(&program.class_environment)
                                    .is_some_and(matches_type)
                        }
                        Op::RmsEnumeration(call) => {
                            call.parameters().iter().copied().any(matches_type)
                                || call.result().is_some_and(matches_type)
                                || matches_type(call.receiver())
                        }
                        _ => false,
                    })
        })
}

pub(in crate::execution) fn uses_arraycopy(program: &IntProgram) -> bool {
    program_references_class(program, |class| class == ClassId::ArrayStoreException)
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| instruction.op == Op::ArrayCopy)
}

pub(in crate::execution) fn uses_arrays(program: &IntProgram) -> bool {
    // Bootstrap metadata is always present; the wire profile follows prepared behavior.
    http_connection::uses(program)
        || byte_io::uses(program)
        || byte_input::uses(program)
        || program_references_class(program, |class| {
            is_array_class(class) || is_array_exception(class)
        })
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| {
                matches!(
                    instruction.op,
                    Op::StringCall(
                        StringCall::ToCharArray
                            | StringCall::GetChars
                            | StringCall::GetBytes
                            | StringCall::CharsValue
                            | StringCall::CharsRangeValue
                    ) | Op::NewArray(_)
                        | Op::StringBufferInit(string_buffer::Constructor::Capacity)
                        | Op::PrintEncode(_)
                        | Op::ArrayLength
                        | Op::ArrayLoad(_)
                        | Op::ArrayStore(_)
                        | Op::ArrayCopy
                        | Op::Lcdui(
                            LcduiCall::CreateEncodedImage
                                | LcduiCall::CreateRgbImage
                                | LcduiCall::GetRgb
                                | LcduiCall::Text(
                                    font::TextCall::DrawChars | font::TextCall::CharsWidth
                                )
                        )
                )
            })
}

pub(in crate::execution) fn is_division_or_remainder(op: Op) -> bool {
    matches!(
        op,
        Op::Divide | Op::Remainder | Op::DivideLong | Op::RemainderLong
    )
}

pub(in crate::execution) fn uses_arithmetic_exceptions(program: &IntProgram) -> bool {
    program_references_class(program, |class| class == ClassId::ArithmeticException)
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| is_division_or_remainder(instruction.op))
}

pub(in crate::execution) fn uses_reference_checks(program: &IntProgram) -> bool {
    program_references_class(program, |class| class == ClassId::ClassCastException)
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| matches!(instruction.op, Op::CheckCast(_) | Op::InstanceOf(_)))
}

pub(in crate::execution) fn uses_lcdui(program: &IntProgram) -> bool {
    layer_sprite::uses(program)
        || game_canvas_binding::uses(program)
        || form::uses_choice(program)
        || form::uses_alerts(program)
        || program_references_class(program, is_lcdui_class)
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| matches!(instruction.op, Op::Lcdui(_)))
}

pub(in crate::execution) fn uses_strings(program: &IntProgram) -> bool {
    http_connection::uses(program)
        || list::uses(program)
        || media::uses_listeners(&program.class_environment)
        || string_buffer::uses(program)
        || form::uses_text(program)
        || form::uses_choice(program)
        || form::uses_alerts(program)
        || program_references_class(program, |class| class == ClassId::String)
        || program
            .methods
            .iter()
            .flat_map(|m| &m.instructions)
            .any(|i| {
                matches!(
                    i.op,
                    Op::StringLiteral(_)
                        | Op::MidletAppProperty(..)
                        | Op::MidletPlatformRequest(..)
                        | Op::StringCall(_)
                        | Op::DoubleText(_)
                        | Op::FloatText(_)
                        | Op::SystemCall(SystemCall::GetProperty)
                        | Op::StringInit(_)
                )
                    || matches!(i.op, Op::BoxedIntegral(call) if call.result() == ValueType::Reference(ClassId::String))
            })
}

pub(in crate::execution) fn uses_char_arrays(program: &IntProgram) -> bool {
    program_references_class(program, |class| class == ClassId::CharArray)
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| {
                matches!(
                    instruction.op,
                    Op::StringCall(
                        StringCall::ToCharArray
                            | StringCall::GetChars
                            | StringCall::CharsValue
                            | StringCall::CharsRangeValue
                    ) | Op::NewArray(ArrayKind::Char)
                        | Op::ArrayLoad(ArrayKind::Char)
                        | Op::ArrayStore(ArrayKind::Char)
                ) || matches!(instruction.op, Op::StringBuffer(call) if call.uses_char_array())
            })
}

pub(in crate::execution) fn uses_short_arrays(program: &IntProgram) -> bool {
    program_references_class(program, |class| class == ClassId::ShortArray)
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| {
                matches!(
                    instruction.op,
                    Op::NewArray(ArrayKind::Short)
                        | Op::ArrayLoad(ArrayKind::Short)
                        | Op::ArrayStore(ArrayKind::Short)
                )
            })
}

pub(in crate::execution) fn is_wide_array(class: ClassId) -> bool {
    matches!(
        class,
        ClassId::LongArray | ClassId::FloatArray | ClassId::DoubleArray
    )
}

pub(in crate::execution) fn uses_wide_arrays(program: &IntProgram) -> bool {
    program_references_class(program, is_wide_array)
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| {
                matches!(
                    instruction.op,
                    Op::NewArray(ArrayKind::Long | ArrayKind::Float | ArrayKind::Double)
                        | Op::ArrayLoad(ArrayKind::Long | ArrayKind::Float | ArrayKind::Double)
                        | Op::ArrayStore(ArrayKind::Long | ArrayKind::Float | ArrayKind::Double)
                )
            })
}

pub(in crate::execution) fn uses_boolean_arrays(program: &IntProgram) -> bool {
    program_references_class(program, |class| class == ClassId::BooleanArray)
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| instruction.op == Op::NewArray(ArrayKind::Boolean))
}

pub(in crate::execution) fn uses_object_arrays(program: &IntProgram) -> bool {
    program_references_class(program, |class| class == ClassId::ObjectArray)
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| {
                matches!(
                    instruction.op,
                    Op::NewArray(ArrayKind::Reference)
                        | Op::ArrayLoad(ArrayKind::Reference)
                        | Op::ArrayStore(ArrayKind::Reference)
                )
            })
}

#[derive(Clone, Copy)]
pub(in crate::execution) struct HeapFeatures {
    pub(in crate::execution) floats: bool,
    pub(in crate::execution) doubles: bool,
    pub(in crate::execution) number_format_exceptions: bool,
    pub(in crate::execution) typed_arrays: bool,
    pub(in crate::execution) boolean_arrays: bool,
    pub(in crate::execution) forms: bool,
    pub(in crate::execution) text_fields: bool,
    pub(in crate::execution) choices: bool,
    pub(in crate::execution) alerts: bool,
    pub(in crate::execution) string_buffers: bool,
    pub(in crate::execution) random: bool,
    pub(in crate::execution) strings: bool,
    pub(in crate::execution) commands: bool,
    pub(in crate::execution) byte_io: bool,
    pub(in crate::execution) threads: bool,
    pub(in crate::execution) char_arrays: bool,
    pub(in crate::execution) short_arrays: bool,
    pub(in crate::execution) wide_arrays: bool,
    pub(in crate::execution) fonts: bool,
    pub(in crate::execution) class_initializers: bool,
    pub(in crate::execution) object_arrays: bool,
    pub(in crate::execution) reference_checks: bool,
    pub(in crate::execution) ui: bool,
    pub(in crate::execution) arithmetic_faults: bool,
    pub(in crate::execution) arrays: bool,
    pub(in crate::execution) arraycopy: bool,
    pub(in crate::execution) lcdui: bool,
    pub(in crate::execution) rms: bool,
    pub(in crate::execution) rms_enumerations: bool,
    pub(in crate::execution) timers: bool,
    pub(in crate::execution) device_lights: bool,
    pub(in crate::execution) media: bool,
    pub(in crate::execution) sprite_collisions: bool,
}

impl HeapFeatures {
    pub(in crate::execution) fn item_events(self) -> bool {
        self.text_fields || self.choices
    }

    pub(in crate::execution) fn allows_number_format_exception_objects(self) -> bool {
        self.doubles || self.number_format_exceptions
    }

    pub(in crate::execution) fn of(program: &IntProgram) -> Self {
        Self {
            floats: uses_floats(program),
            doubles: uses_doubles(program),
            number_format_exceptions: uses_number_format_exceptions(program),
            typed_arrays: uses_typed_arrays(program),
            boolean_arrays: uses_boolean_arrays(program),
            forms: form::uses(program),
            text_fields: form::uses_text(program),
            choices: form::uses_choice(program),
            alerts: form::uses_alerts(program),
            string_buffers: string_buffer::uses(program),
            random: random::uses(program) || random::has_state_field(&program.fields),
            strings: uses_strings(program),
            commands: command::uses(program),
            byte_io: byte_io::uses(program) || byte_input::uses(program),
            threads: java_thread::uses(program),
            char_arrays: uses_char_arrays(program),
            short_arrays: uses_short_arrays(program),
            wide_arrays: uses_wide_arrays(program),
            fonts: font::uses(program),
            class_initializers: class_init::uses(program),
            object_arrays: uses_object_arrays(program),
            reference_checks: uses_reference_checks(program),
            ui: ui::uses_ui(program),
            arithmetic_faults: uses_arithmetic_exceptions(program),
            arrays: uses_arrays(program),
            arraycopy: uses_arraycopy(program),
            lcdui: uses_lcdui(program),
            rms: rms_binding::uses(program),
            rms_enumerations: rms_enumeration::uses(program),
            timers: timer::uses(program),
            device_lights: device_control::uses(program),
            media: media::uses(program),
            sprite_collisions: layer_sprite::uses_sprite(program),
        }
    }
    pub(in crate::execution) fn format(self) -> u16 {
        if self.ui {
            UI_CHECKPOINT_FORMAT_VERSION
        } else if self.lcdui {
            LCDUI_CHECKPOINT_FORMAT_VERSION
        } else if self.arrays || self.boolean_arrays || self.strings || self.string_buffers {
            ARRAY_CHECKPOINT_FORMAT_VERSION
        } else {
            CHECKPOINT_FORMAT_VERSION
        }
    }
    pub(in crate::execution) fn runtime(self) -> u16 {
        if self.rms_enumerations {
            RMS_ENUMERATION_CHECKPOINT_RUNTIME_VERSION
        } else if self.sprite_collisions {
            SPRITE_COLLISION_CHECKPOINT_RUNTIME_VERSION
        } else if self.random {
            RANDOM_CHECKPOINT_RUNTIME_VERSION
        } else if self.class_initializers {
            CLASS_INITIALIZATION_CHECKPOINT_RUNTIME_VERSION
        } else if self.fonts {
            FONT_CHECKPOINT_RUNTIME_VERSION
        } else if self.wide_arrays {
            WIDE_ARRAY_CHECKPOINT_RUNTIME_VERSION
        } else if self.short_arrays {
            SHORT_ARRAY_CHECKPOINT_RUNTIME_VERSION
        } else if self.string_buffers {
            STRING_BUFFER_CHECKPOINT_RUNTIME_VERSION
        } else if self.number_format_exceptions {
            NUMBER_FORMAT_EXCEPTION_CHECKPOINT_RUNTIME_VERSION
        } else if self.doubles {
            DOUBLE_CHECKPOINT_RUNTIME_VERSION
        } else if self.alerts {
            ALERT_CHECKPOINT_RUNTIME_VERSION
        } else if self.choices {
            CHOICE_CHECKPOINT_RUNTIME_VERSION
        } else if self.boolean_arrays {
            BOOLEAN_ARRAY_CHECKPOINT_RUNTIME_VERSION
        } else if self.text_fields {
            TEXT_FIELD_CHECKPOINT_RUNTIME_VERSION
        } else if self.forms {
            FORM_CHECKPOINT_RUNTIME_VERSION
        } else if self.typed_arrays {
            TYPED_ARRAY_CHECKPOINT_RUNTIME_VERSION
        } else if self.floats {
            FLOAT_CHECKPOINT_RUNTIME_VERSION
        } else if self.threads {
            THREAD_CHECKPOINT_RUNTIME_VERSION
        } else if self.commands {
            COMMAND_CHECKPOINT_RUNTIME_VERSION
        } else if self.byte_io {
            BYTE_IO_RUNTIME_VERSION
        } else if self.object_arrays {
            OBJECT_ARRAY_RUNTIME_VERSION
        } else if self.strings {
            STRING_RUNTIME_VERSION
        } else if self.char_arrays {
            CHAR_ARRAY_RUNTIME_VERSION
        } else if self.reference_checks {
            REFERENCE_CHECK_RUNTIME_VERSION
        } else if self.ui {
            UI_CHECKPOINT_RUNTIME_VERSION
        } else if self.arithmetic_faults {
            ARITHMETIC_CHECKPOINT_RUNTIME_VERSION
        } else if self.lcdui {
            LCDUI_CHECKPOINT_RUNTIME_VERSION
        } else if self.arraycopy {
            ARRAYCOPY_CHECKPOINT_RUNTIME_VERSION
        } else if self.arrays {
            ARRAY_CHECKPOINT_RUNTIME_VERSION
        } else {
            CHECKPOINT_RUNTIME_SEMANTICS_VERSION
        }
    }
    pub(in crate::execution) fn limit(self, identity: &ProgramIdentity) -> usize {
        if self.ui || self.media || identity.is_midlet() {
            MAX_UI_CHECKPOINT_BYTES
        } else if self.lcdui {
            MAX_LCDUI_CHECKPOINT_BYTES
        } else if self.arrays || self.boolean_arrays || self.strings || self.string_buffers {
            MAX_ARRAY_CHECKPOINT_BYTES
        } else {
            MAX_CHECKPOINT_BYTES
        }
    }
}

pub(in crate::execution) struct HeapDecodeBudget {
    pub(in crate::execution) object_record_limit: usize,
    pub(in crate::execution) user_instance_field_slots: usize,
    pub(in crate::execution) array_bytes: usize,
    pub(in crate::execution) image_bytes: usize,
    pub(in crate::execution) string_bytes: usize,
    pub(in crate::execution) string_buffer_bytes: usize,
    pub(in crate::execution) audio_bytes: usize,
    pub(in crate::execution) rms_enumeration_bytes: usize,
}

impl Default for HeapDecodeBudget {
    fn default() -> Self {
        Self {
            object_record_limit: DEFAULT_HEAP_OBJECT_RECORDS,
            user_instance_field_slots: 0,
            array_bytes: 0,
            image_bytes: 0,
            string_bytes: 0,
            string_buffer_bytes: 0,
            audio_bytes: 0,
            rms_enumeration_bytes: 0,
        }
    }
}

pub(in crate::execution) fn uses_floats(program: &IntProgram) -> bool {
    program
        .fields
        .iter()
        .any(|field| field.value_type == ValueType::Float)
        || program.methods.iter().any(|method| {
            method.return_type == ReturnType::Float
                || method.parameters.contains(&ValueType::Float)
                || method.instructions.iter().any(|instruction| {
                    matches!(instruction.op, Op::Math(call) if call.value_type() == ValueType::Float)
                        || matches!(instruction.op, Op::BoxedIntegral(call) if call.result() == ValueType::Float)
                        || matches!(instruction.op, Op::ScalarBits(call) if call.uses_float())
                        || matches!(instruction.op, Op::FloatText(_))
                        || matches!(
                        instruction.op,
                        Op::PushFloat(_)
                            | Op::ArrayLoad(ArrayKind::Float)
                            | Op::ArrayStore(ArrayKind::Float)
                            | Op::LoadFloat(_)
                            | Op::StoreFloat(_)
                            | Op::AddFloat
                            | Op::SubtractFloat
                            | Op::MultiplyFloat
                            | Op::DivideFloat
                            | Op::RemainderFloat
                            | Op::NegateFloat
                            | Op::IntToFloat
                            | Op::LongToFloat
                            | Op::FloatToInt
                            | Op::FloatToLong
                            | Op::FloatToDouble
                            | Op::DoubleToFloat
                            | Op::CompareFloat { .. }
                            | Op::ReturnFloat
                    )
                })
        })
}

pub(in crate::execution) fn uses_doubles(program: &IntProgram) -> bool {
    program
        .fields
        .iter()
        .any(|field| field.value_type == ValueType::Double)
        || program.methods.iter().any(|method| {
            method.return_type == ReturnType::Double
                || method.parameters.contains(&ValueType::Double)
                || method.instructions.iter().any(|instruction| {
                    matches!(instruction.op, Op::Math(call) if call.value_type() == ValueType::Double)
                        || matches!(instruction.op, Op::BoxedIntegral(call) if call.result() == ValueType::Double)
                        || matches!(instruction.op, Op::ScalarBits(call) if call.uses_double())
                        || matches!(
                        instruction.op,
                        Op::PushDouble(_)
                            | Op::ArrayLoad(ArrayKind::Double)
                            | Op::ArrayStore(ArrayKind::Double)
                            | Op::LoadDouble(_)
                            | Op::StoreDouble(_)
                            | Op::AddDouble
                            | Op::SubtractDouble
                            | Op::MultiplyDouble
                            | Op::DivideDouble
                            | Op::RemainderDouble
                            | Op::NegateDouble
                            | Op::IntToDouble
                            | Op::LongToDouble
                            | Op::FloatToDouble
                            | Op::DoubleToInt
                            | Op::DoubleToLong
                            | Op::DoubleToFloat
                            | Op::CompareDouble { .. }
                            | Op::ReturnDouble
                            | Op::DoubleText(_)
                    )
                })
        })
}

pub(in crate::execution) fn uses_explicit_number_format_exception_constructor(
    program: &IntProgram,
) -> bool {
    program.methods.iter().any(|method| {
        method.owner == ClassId::NumberFormatException
            && method.constructor
            && method.name == b"<init>"
            && method.descriptor == b"()V"
    })
}

pub(in crate::execution) fn uses_number_format_exceptions(program: &IntProgram) -> bool {
    uses_explicit_number_format_exception_constructor(program)
        || boxed_integral::uses_parse(program)
}

pub(in crate::execution) fn uses_typed_arrays(program: &IntProgram) -> bool {
    program_references_class(program, |class| matches!(class, ClassId::TypedArray(_)))
}

pub(in crate::execution) fn scheduler_runtime_version(
    program: &IntProgram,
    identity: &ProgramIdentity,
) -> u16 {
    if rms_enumeration::uses(program) {
        return if program.class_environment.class(ClassId::Midlet).is_some() {
            SCHEDULER_RMS_MIDLET_RUNTIME_VERSION
        } else {
            SCHEDULER_RMS_ENUMERATION_RUNTIME_VERSION
        };
    }
    if http_connection::uses(program) {
        return if layer_sprite::uses_sprite(program) {
            if program.class_environment.class(ClassId::Midlet).is_some() {
                SCHEDULER_SPRITE_COLLISION_HTTP_MIDLET_RUNTIME_VERSION
            } else {
                SCHEDULER_SPRITE_COLLISION_HTTP_RUNTIME_VERSION
            }
        } else if program.class_environment.class(ClassId::Midlet).is_some() {
            SCHEDULER_HTTP_MIDLET_RUNTIME_VERSION
        } else {
            SCHEDULER_HTTP_RUNTIME_VERSION
        };
    }
    if layer_sprite::uses_sprite(program) {
        return SCHEDULER_SPRITE_COLLISION_RUNTIME_VERSION;
    }
    let package_input = program
        .class_environment
        .class(ClassId::PackageInputStream)
        .is_some();
    match (package_input, ui::uses_canvas_viewport(program)) {
        (true, true) => SCHEDULER_PACKAGE_INPUT_VIEWPORT_RUNTIME_VERSION,
        (true, false) => SCHEDULER_PACKAGE_INPUT_RUNTIME_VERSION,
        (false, true) => SCHEDULER_CANVAS_VIEWPORT_RUNTIME_VERSION,
        (false, false) => legacy_scheduler_runtime_version(program, identity),
    }
}

pub(in crate::execution) fn scheduler_checkpoint_has_canvas_viewport(
    program: &IntProgram,
    version: u16,
) -> bool {
    matches!(
        version,
        SCHEDULER_CANVAS_VIEWPORT_RUNTIME_VERSION
            | SCHEDULER_PACKAGE_INPUT_VIEWPORT_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_EXPANDED_MIDLET_HEAP_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_LARGE_MIDLET_HEAP_RUNTIME_VERSION
            | SCHEDULER_HTTP_RUNTIME_VERSION
            | SCHEDULER_HTTP_MIDLET_RUNTIME_VERSION
            | SCHEDULER_HTTP_EXPANDED_MIDLET_RUNTIME_VERSION
            | SCHEDULER_HTTP_LARGE_MIDLET_RUNTIME_VERSION
            | SCHEDULER_SPRITE_COLLISION_RUNTIME_VERSION
            | SCHEDULER_SPRITE_COLLISION_EXPANDED_HEAP_RUNTIME_VERSION
            | SCHEDULER_SPRITE_COLLISION_LARGE_HEAP_RUNTIME_VERSION
            | SCHEDULER_SPRITE_COLLISION_HTTP_RUNTIME_VERSION
            | SCHEDULER_SPRITE_COLLISION_HTTP_MIDLET_RUNTIME_VERSION
            | SCHEDULER_SPRITE_COLLISION_HTTP_EXPANDED_MIDLET_RUNTIME_VERSION
            | SCHEDULER_SPRITE_COLLISION_HTTP_LARGE_MIDLET_RUNTIME_VERSION
            | SCHEDULER_RMS_ENUMERATION_RUNTIME_VERSION
            | SCHEDULER_RMS_MIDLET_RUNTIME_VERSION
            | SCHEDULER_RMS_EXPANDED_MIDLET_RUNTIME_VERSION
            | SCHEDULER_RMS_LARGE_MIDLET_RUNTIME_VERSION
    ) && ui::uses_canvas_viewport(program)
}

pub(in crate::execution) fn scheduler_runtime_version_with_heap_limit(
    program: &IntProgram,
    identity: &ProgramIdentity,
    object_record_limit: usize,
) -> u16 {
    if rms_enumeration::uses(program) {
        return if program.class_environment.class(ClassId::Midlet).is_some() {
            match object_record_limit {
                EXPANDED_MIDLET_HEAP_OBJECT_RECORDS => {
                    SCHEDULER_RMS_EXPANDED_MIDLET_RUNTIME_VERSION
                }
                LARGE_MIDLET_HEAP_OBJECT_RECORDS => SCHEDULER_RMS_LARGE_MIDLET_RUNTIME_VERSION,
                _ => SCHEDULER_RMS_MIDLET_RUNTIME_VERSION,
            }
        } else {
            SCHEDULER_RMS_ENUMERATION_RUNTIME_VERSION
        };
    }
    if layer_sprite::uses_sprite(program) {
        return match (http_connection::uses(program), object_record_limit) {
            (true, EXPANDED_MIDLET_HEAP_OBJECT_RECORDS) => {
                SCHEDULER_SPRITE_COLLISION_HTTP_EXPANDED_MIDLET_RUNTIME_VERSION
            }
            (true, LARGE_MIDLET_HEAP_OBJECT_RECORDS) => {
                SCHEDULER_SPRITE_COLLISION_HTTP_LARGE_MIDLET_RUNTIME_VERSION
            }
            (true, _) if program.class_environment.class(ClassId::Midlet).is_some() => {
                SCHEDULER_SPRITE_COLLISION_HTTP_MIDLET_RUNTIME_VERSION
            }
            (true, _) => SCHEDULER_SPRITE_COLLISION_HTTP_RUNTIME_VERSION,
            (false, EXPANDED_MIDLET_HEAP_OBJECT_RECORDS) => {
                SCHEDULER_SPRITE_COLLISION_EXPANDED_HEAP_RUNTIME_VERSION
            }
            (false, LARGE_MIDLET_HEAP_OBJECT_RECORDS) => {
                SCHEDULER_SPRITE_COLLISION_LARGE_HEAP_RUNTIME_VERSION
            }
            (false, _) => SCHEDULER_SPRITE_COLLISION_RUNTIME_VERSION,
        };
    }
    if http_connection::uses(program) && program.class_environment.class(ClassId::Midlet).is_some()
    {
        return match object_record_limit {
            EXPANDED_MIDLET_HEAP_OBJECT_RECORDS => SCHEDULER_HTTP_EXPANDED_MIDLET_RUNTIME_VERSION,
            LARGE_MIDLET_HEAP_OBJECT_RECORDS => SCHEDULER_HTTP_LARGE_MIDLET_RUNTIME_VERSION,
            _ => SCHEDULER_HTTP_MIDLET_RUNTIME_VERSION,
        };
    }
    match object_record_limit {
        EXPANDED_MIDLET_HEAP_OBJECT_RECORDS => {
            SCHEDULER_CHECKPOINT_EXPANDED_MIDLET_HEAP_RUNTIME_VERSION
        }
        LARGE_MIDLET_HEAP_OBJECT_RECORDS => SCHEDULER_CHECKPOINT_LARGE_MIDLET_HEAP_RUNTIME_VERSION,
        _ => scheduler_runtime_version(program, identity),
    }
}

pub(in crate::execution) fn legacy_scheduler_runtime_version(
    program: &IntProgram,
    identity: &ProgramIdentity,
) -> u16 {
    if random::has_state_field(&program.fields) {
        SCHEDULER_RANDOM_RUNTIME_VERSION
    } else if class_init::uses(program) {
        SCHEDULER_CLASS_INITIALIZATION_RUNTIME_VERSION
    } else if font::uses(program) {
        SCHEDULER_FONT_RUNTIME_VERSION
    } else if uses_wide_arrays(program) {
        SCHEDULER_WIDE_ARRAY_RUNTIME_VERSION
    } else if uses_short_arrays(program) {
        SCHEDULER_SHORT_ARRAY_RUNTIME_VERSION
    } else if string_buffer::uses(program) {
        SCHEDULER_STRING_BUFFER_RUNTIME_VERSION
    } else if uses_number_format_exceptions(program) {
        SCHEDULER_NUMBER_FORMAT_EXCEPTION_RUNTIME_VERSION
    } else if uses_doubles(program) {
        SCHEDULER_DOUBLE_RUNTIME_VERSION
    } else if form::uses_alerts(program) {
        SCHEDULER_ALERT_RUNTIME_VERSION
    } else if form::uses_choice(program) {
        SCHEDULER_CHOICE_RUNTIME_VERSION
    } else if uses_boolean_arrays(program) {
        SCHEDULER_BOOLEAN_ARRAY_RUNTIME_VERSION
    } else if form::uses_text(program) {
        SCHEDULER_TEXT_FIELD_RUNTIME_VERSION
    } else if form::uses(program) {
        SCHEDULER_FORM_RUNTIME_VERSION
    } else if uses_typed_arrays(program) {
        SCHEDULER_TYPED_ARRAY_RUNTIME_VERSION
    } else if uses_floats(program) {
        SCHEDULER_FLOAT_RUNTIME_VERSION
    } else if game_canvas_binding::uses(program) {
        SCHEDULER_GAME_CANVAS_RUNTIME_VERSION
    } else if rms_binding::uses(program) {
        SCHEDULER_RMS_RUNTIME_VERSION
    } else if java_thread::uses(program) {
        SCHEDULER_THREAD_RUNTIME_VERSION
    } else if command::uses(program) {
        SCHEDULER_COMMAND_RUNTIME_VERSION
    } else if byte_io::uses(program) || byte_input::uses(program) {
        SCHEDULER_BYTE_IO_RUNTIME_VERSION
    } else if uses_object_arrays(program) {
        SCHEDULER_OBJECT_ARRAY_RUNTIME_VERSION
    } else if uses_strings(program) {
        SCHEDULER_STRING_RUNTIME_VERSION
    } else if uses_char_arrays(program) {
        SCHEDULER_CHAR_ARRAY_RUNTIME_VERSION
    } else if uses_reference_checks(program) {
        SCHEDULER_REFERENCE_CHECK_RUNTIME_VERSION
    } else if ui::uses_ui(program) {
        SCHEDULER_UI_RUNTIME_VERSION
    } else if uses_arithmetic_exceptions(program) {
        SCHEDULER_ARITHMETIC_RUNTIME_VERSION
    } else if uses_lcdui(program) {
        SCHEDULER_LCDUI_RUNTIME_VERSION
    } else if uses_arraycopy(program) {
        SCHEDULER_ARRAYCOPY_RUNTIME_VERSION
    } else if uses_arrays(program) {
        SCHEDULER_ARRAY_RUNTIME_VERSION
    } else if uses_midlet_notifications(program) {
        SCHEDULER_CHECKPOINT_MIDLET_NOTIFICATION_RUNTIME_VERSION
    } else if program
        .class_environment
        .class(ClassId::MidletStateChangeException)
        .is_some()
    {
        SCHEDULER_CHECKPOINT_MIDLET_REFUSAL_RUNTIME_VERSION
    } else if program.class_environment.class(ClassId::Midlet).is_some() {
        SCHEDULER_CHECKPOINT_MIDLET_RUNTIME_VERSION
    } else if uses_session_service(program, SessionService::HostEcho) {
        SCHEDULER_CHECKPOINT_HOST_TERMINATION_RUNTIME_VERSION
    } else if uses_session_service(program, SessionService::DelayNanos) || timer::uses(program) {
        SCHEDULER_CHECKPOINT_TIMER_RUNTIME_VERSION
    } else if program.launch_constructor().is_some() {
        SCHEDULER_CHECKPOINT_CONSTRUCTOR_RUNTIME_VERSION
    } else if !identity.callback_entries.is_empty() {
        SCHEDULER_CHECKPOINT_EXPLICIT_CALLBACK_RUNTIME_VERSION
    } else {
        SCHEDULER_CHECKPOINT_RUNTIME_SEMANTICS_VERSION
    }
}

pub(in crate::execution) fn is_midlet_runtime_version(program: &IntProgram, version: u16) -> bool {
    matches!(
        version,
        SCHEDULER_CHECKPOINT_MIDLET_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_MIDLET_REFUSAL_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_MIDLET_NOTIFICATION_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_EXPANDED_MIDLET_HEAP_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_LARGE_MIDLET_HEAP_RUNTIME_VERSION
            | SCHEDULER_HTTP_MIDLET_RUNTIME_VERSION
            | SCHEDULER_HTTP_EXPANDED_MIDLET_RUNTIME_VERSION
            | SCHEDULER_HTTP_LARGE_MIDLET_RUNTIME_VERSION
            | SCHEDULER_RMS_MIDLET_RUNTIME_VERSION
            | SCHEDULER_RMS_EXPANDED_MIDLET_RUNTIME_VERSION
            | SCHEDULER_RMS_LARGE_MIDLET_RUNTIME_VERSION
    ) || (program.class_environment.class(ClassId::Midlet).is_some()
        && matches!(
            version,
            SCHEDULER_SPRITE_COLLISION_RUNTIME_VERSION
                | SCHEDULER_SPRITE_COLLISION_EXPANDED_HEAP_RUNTIME_VERSION
                | SCHEDULER_SPRITE_COLLISION_LARGE_HEAP_RUNTIME_VERSION
                | SCHEDULER_SPRITE_COLLISION_HTTP_MIDLET_RUNTIME_VERSION
                | SCHEDULER_SPRITE_COLLISION_HTTP_EXPANDED_MIDLET_RUNTIME_VERSION
                | SCHEDULER_SPRITE_COLLISION_HTTP_LARGE_MIDLET_RUNTIME_VERSION
        ))
}

pub(in crate::execution) fn scheduler_preparation_mode(program: &IntProgram) -> u8 {
    if program.class_environment.class(ClassId::Midlet).is_some() {
        CHECKPOINT_MIDLET_PREPARATION_MODE
    } else {
        CHECKPOINT_SCHEDULER_PREPARATION_MODE
    }
}
