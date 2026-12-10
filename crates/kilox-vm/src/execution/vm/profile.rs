// SPDX-License-Identifier: GPL-3.0-only
//! Profile state and its VM-facing lifecycle.

use std::any::{Any, TypeId};
use std::fmt::{self, Debug};

use super::{ClassEnvironment, ClassId, IntProgram, ObjectBody, ObjectId, Value};

/// The machine owns one profile for its entire lifetime.
pub(in crate::execution) trait VmProfile: Send + Any + Debug {
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;

    fn uses_media_flag(&self) -> bool {
        false
    }

    fn foreground_override(&self) -> Option<bool> {
        None
    }

    fn set_foreground_override(&mut self, _value: Option<bool>) {}

    fn initialize_instance(
        &mut self,
        _id: ObjectId,
        _class: ClassId,
        fields: Vec<Value>,
        _environment: &ClassEnvironment,
    ) -> ObjectBody {
        ObjectBody::Instance(fields)
    }

    fn fork_detached(&self) -> Box<dyn VmProfile>;
    fn state_eq(&self, other: &dyn VmProfile) -> bool;
}

/// Prepared programs carry a factory so construction never infers a profile from class indices.
#[derive(Clone, Copy)]
pub(in crate::execution) struct ProfileFactory {
    name: &'static str,
    create: fn(&IntProgram) -> Box<dyn VmProfile>,
}

impl ProfileFactory {
    pub(in crate::execution) const fn new(
        name: &'static str,
        create: fn(&IntProgram) -> Box<dyn VmProfile>,
    ) -> Self {
        Self { name, create }
    }

    pub(in crate::execution) fn create(self, program: &IntProgram) -> Box<dyn VmProfile> {
        (self.create)(program)
    }
}

impl Default for ProfileFactory {
    fn default() -> Self {
        Self::new("cldc", |_| Box::new(NoProfile))
    }
}

impl Debug for ProfileFactory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}

impl PartialEq for ProfileFactory {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl Eq for ProfileFactory {}

/// Zero-state profile for pure CLDC programs.
#[derive(Debug, Default)]
pub(in crate::execution) struct NoProfile;

impl VmProfile for NoProfile {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn fork_detached(&self) -> Box<dyn VmProfile> {
        Box::new(Self)
    }

    fn state_eq(&self, other: &dyn VmProfile) -> bool {
        other.type_id() == TypeId::of::<Self>()
    }
}
