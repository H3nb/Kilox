// SPDX-License-Identifier: GPL-3.0-only
//! CLDC System calls whose results follow from VM state and profile policy.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SystemCall {
    GetProperty,
    IdentityHashCode,
}

impl SystemCall {
    pub(super) fn resolve(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<Self> {
        if owner != SYSTEM_CLASS_NAME {
            return None;
        }
        match (name, descriptor) {
            (b"getProperty", b"(Ljava/lang/String;)Ljava/lang/String;") => Some(Self::GetProperty),
            (b"identityHashCode", b"(Ljava/lang/Object;)I") => Some(Self::IdentityHashCode),
            _ => None,
        }
    }

    pub(super) fn argument(self) -> ValueType {
        ValueType::Reference(match self {
            Self::GetProperty => ClassId::String,
            Self::IdentityHashCode => ClassId::Object,
        })
    }

    pub(super) fn result(self) -> ValueType {
        match self {
            Self::GetProperty => ValueType::Reference(ClassId::String),
            Self::IdentityHashCode => ValueType::Int,
        }
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        self == Self::GetProperty
            && matches!(
                class,
                ClassId::NullPointerException | ClassId::IllegalArgumentException
            )
    }
}

fn property(environment: &ClassEnvironment, key: &[u16]) -> Option<&'static [u8]> {
    let matches = |name: &[u8]| key.iter().copied().eq(name.iter().copied().map(u16::from));
    if matches(b"microedition.encoding") {
        Some(b"ISO-8859-1")
    } else if matches(b"microedition.configuration") {
        Some(b"CLDC-1.1")
    } else if matches(b"microedition.platform") {
        Some(b"Kilox")
    } else if matches(b"microedition.profiles") && environment.class(ClassId::Midlet).is_some() {
        Some(b"MIDP-2.1")
    } else {
        None
    }
}

pub(super) fn property_allocation_need(
    machine: &IntMachine,
    key: Value,
) -> Option<gc::AllocationNeed> {
    match machine.string_value(key) {
        Ok(key) if !key.as_units().is_empty() => {
            property(&machine.program.class_environment, key.as_units())
                .map(|value| gc::AllocationNeed::String(value.len() * 2))
        }
        _ => Some(gc::AllocationNeed::Object),
    }
}

impl IntMachine {
    pub(super) fn call_system(
        &mut self,
        call: SystemCall,
        argument: Value,
    ) -> Result<Value, StringFault> {
        match call {
            SystemCall::GetProperty => {
                let key = self.string_value(argument)?.as_units();
                if key.is_empty() {
                    return Err(StringFault::Guest(ClassId::IllegalArgumentException));
                }
                let Some(text) = property(&self.program.class_environment, key) else {
                    return Ok(Value::Null);
                };
                self.string_budget(text.len() * 2)?;
                let value = JavaString::from_modified_utf8(text)?;
                self.allocate_string(value, false).map(Value::Object)
            }
            SystemCall::IdentityHashCode => match argument {
                Value::Null => Ok(Value::Int(0)),
                Value::Object(id) if heap_object(&self.objects, id).is_some() => {
                    // Heap compaction and fresh-process restore preserve guest ObjectId.
                    Ok(Value::Int(id.0 as i32))
                }
                _ => Err(ExecutionError::InvalidHeapState.into()),
            },
        }
    }
}
