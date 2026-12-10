// SPDX-License-Identifier: GPL-3.0-only
//! CLDC System calls whose results follow from VM state and profile policy.

use super::strings::StringFault;
use crate::class_library::string::JavaString;
use crate::classfile::{ClassFile, Constant};
use crate::execution::vm::MidpClass;
use crate::execution::vm::{
    gc, heap_object, method_reference, trace, ClassEnvironment, ClassId, ExecutionError,
    IntMachine, SessionServiceHandler, TraceCategory, Value, ValueType, SYSTEM_CLASS_NAME,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::execution) enum SystemCall {
    GetProperty,
    IdentityHashCode,
    Exit,
}

impl SystemCall {
    pub(in crate::execution) fn resolve(
        owner: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Self> {
        if owner != SYSTEM_CLASS_NAME {
            return None;
        }
        match (name, descriptor) {
            (b"getProperty", b"(Ljava/lang/String;)Ljava/lang/String;") => Some(Self::GetProperty),
            (b"identityHashCode", b"(Ljava/lang/Object;)I") => Some(Self::IdentityHashCode),
            (b"exit", b"(I)V") => Some(Self::Exit),
            _ => None,
        }
    }

    pub(in crate::execution) fn argument(self) -> ValueType {
        match self {
            Self::GetProperty => ValueType::Reference(ClassId::String),
            Self::IdentityHashCode => ValueType::Reference(ClassId::Object),
            Self::Exit => ValueType::Int,
        }
    }

    pub(in crate::execution) fn result(self) -> Option<ValueType> {
        match self {
            Self::GetProperty => Some(ValueType::Reference(ClassId::String)),
            Self::IdentityHashCode => Some(ValueType::Int),
            Self::Exit => None,
        }
    }

    #[cfg(test)]
    pub(in crate::execution) fn can_throw(self, class: ClassId) -> bool {
        match self {
            Self::GetProperty => matches!(
                class,
                ClassId::NullPointerException | ClassId::IllegalArgumentException
            ),
            Self::Exit => class == ClassId::SecurityException,
            Self::IdentityHashCode => false,
        }
    }
}

pub(in crate::execution) fn exit_referenced(classes: &[ClassFile<'_>]) -> bool {
    classes.iter().any(|class| {
        class
            .constant_pool
            .iter()
            .enumerate()
            .any(|(index, entry)| {
                matches!(entry, Constant::Methodref { .. })
                    && method_reference(class, index as u16, 0).is_ok_and(|reference| {
                        reference == (SYSTEM_CLASS_NAME, b"exit".as_slice(), b"(I)V".as_slice())
                    })
            })
    })
}

fn property<'a>(
    environment: &ClassEnvironment,
    services: Option<&'a dyn SessionServiceHandler>,
    key: &[u16],
) -> Option<&'a [u8]> {
    if let Some(value) = services.and_then(|services| services.system_property(key)) {
        return Some(value);
    }
    let matches = |name: &[u8]| key.iter().copied().eq(name.iter().copied().map(u16::from));
    if matches(b"microedition.encoding") {
        Some(b"ISO-8859-1")
    } else if matches(b"microedition.configuration") {
        Some(b"CLDC-1.1")
    } else if matches(b"microedition.platform") {
        Some(b"Kilox")
    } else if matches(b"microedition.profiles")
        && environment
            .class(environment.midp_id(MidpClass::Midlet))
            .is_some()
    {
        Some(b"MIDP-2.1")
    } else if (matches(b"microedition.m3g.version") || matches(b"microedition.media.version"))
        && environment
            .class(environment.midp_id(MidpClass::Midlet))
            .is_some()
    {
        Some(b"1.1")
    } else if environment
        .class(environment.midp_id(MidpClass::Midlet))
        .is_some()
        && matches(b"supports.mixing")
    {
        Some(b"true")
    } else if environment
        .class(environment.midp_id(MidpClass::Midlet))
        .is_some()
        && matches(b"supports.audio.capture")
    {
        Some(
            if services.is_some_and(SessionServiceHandler::audio_capture_supported) {
                b"true"
            } else {
                b"false"
            },
        )
    } else if environment
        .class(environment.midp_id(MidpClass::Midlet))
        .is_some()
        && matches(b"supports.video.capture")
    {
        Some(
            if services.is_some_and(SessionServiceHandler::video_capture_supported) {
                b"true"
            } else {
                b"false"
            },
        )
    } else if environment
        .class(environment.midp_id(MidpClass::Midlet))
        .is_some()
        && matches(b"supports.recording")
    {
        Some(
            if services.is_some_and(SessionServiceHandler::media_recording_supported) {
                b"true"
            } else {
                b"false"
            },
        )
    } else {
        None
    }
}

pub(in crate::execution) fn property_allocation_need(
    machine: &IntMachine,
    key: Value,
    services: Option<&dyn SessionServiceHandler>,
) -> Option<gc::AllocationNeed> {
    match machine.string_value(key) {
        Ok(key) if !key.as_units().is_empty() => {
            property(&machine.program.class_environment, services, key.as_units())
                .map(|value| gc::AllocationNeed::String(value.len() * 2))
        }
        _ => Some(gc::AllocationNeed::Object),
    }
}

impl IntMachine {
    pub(in crate::execution) fn call_system(
        &mut self,
        call: SystemCall,
        argument: Value,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Result<Option<Value>, StringFault> {
        match call {
            SystemCall::GetProperty => {
                let trace_props = self.trace_enabled(TraceCategory::Property);
                let key_units = self.string_value(argument)?.as_units();
                if key_units.is_empty() {
                    if trace_props {
                        self.record_trace(
                            TraceCategory::Property,
                            None,
                            "System.getProperty(\"\") -> IllegalArgumentException".to_owned(),
                        );
                    }
                    return Err(StringFault::Guest(ClassId::IllegalArgumentException));
                }
                let trace_key = trace_props
                    .then(|| trace::truncate_preview(&String::from_utf16_lossy(key_units)));
                let Some(text) = property(&self.program.class_environment, services, key_units)
                else {
                    if let Some(key_text) = trace_key {
                        self.record_trace(
                            TraceCategory::Property,
                            None,
                            format!("System.getProperty(\"{key_text}\") -> null"),
                        );
                    }
                    return Ok(Some(Value::Null));
                };
                if let Some(key_text) = trace_key {
                    let val_text = trace::truncate_preview(&String::from_utf8_lossy(text));
                    self.record_trace(
                        TraceCategory::Property,
                        None,
                        format!("System.getProperty(\"{key_text}\") -> \"{val_text}\""),
                    );
                }
                self.string_budget(text.len() * 2)?;
                let value = JavaString::from_modified_utf8(text)?;
                self.allocate_string(value, false)
                    .map(|id| Some(Value::Object(id)))
            }
            SystemCall::IdentityHashCode => match argument {
                Value::Null => Ok(Some(Value::Int(0))),
                Value::Object(id) if heap_object(&self.objects, id).is_some() => {
                    // Heap compaction preserves guest ObjectId.
                    Ok(Some(Value::Int(id.0 as i32)))
                }
                _ => Err(ExecutionError::InvalidHeapState.into()),
            },
            SystemCall::Exit => Err(StringFault::Guest(ClassId::SecurityException)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_exit_maps_to_security_exception() {
        assert_eq!(
            SystemCall::resolve(b"java/lang/System", b"exit", b"(I)V"),
            Some(SystemCall::Exit)
        );
        assert_eq!(SystemCall::Exit.argument(), ValueType::Int);
        assert_eq!(SystemCall::Exit.result(), None);
        assert!(SystemCall::Exit.can_throw(ClassId::SecurityException));
        assert!(!SystemCall::Exit.can_throw(ClassId::NullPointerException));
    }
}
