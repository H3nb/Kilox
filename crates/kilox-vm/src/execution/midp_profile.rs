// SPDX-License-Identifier: GPL-3.0-only
//! MIDP profile state hosted behind `vm::VmProfile` (L3.4b1: state move).
//!
//! Holds every MIDP-typed field that used to live directly on `IntMachine`
//! and `SchedulerMachine`: the UI session, media player registry, media
//! usage flag, M3G runtime, the host 3D renderer slot, the scheduler UI
//! foreground override, and the deterministic profile object arena.

pub(in crate::execution) mod calls;

mod access;

use crate::execution::midp_arena::MidpObjectArena;
use crate::execution::midp_ui::ui::UiState;
use crate::execution::natives::{m3g::M3gRuntime, Renderer3dSlot};
use crate::execution::vm::{
    ClassEnvironment, ClassId, ClassInfo, IntProgram, ObjectBody, ObjectId, ProfileFactory, Value,
    ValueType, VmProfile,
};

#[derive(Debug, Default)]
pub(in crate::execution) struct MidpProfileState {
    pub(in crate::execution) ui: Option<UiState>,
    pub(in crate::execution) player_objects: Vec<ObjectId>,
    pub(in crate::execution) uses_media: bool,
    pub(in crate::execution) m3g_runtime: Option<M3gRuntime>,
    pub(in crate::execution) renderer_3d: Option<Renderer3dSlot>,
    pub(in crate::execution) ui_foreground_override: Option<bool>,
    pub(in crate::execution) arena: MidpObjectArena,
}

impl VmProfile for MidpProfileState {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn uses_media_flag(&self) -> bool {
        self.uses_media
    }

    fn foreground_override(&self) -> Option<bool> {
        self.ui_foreground_override
    }

    fn set_foreground_override(&mut self, value: Option<bool>) {
        self.ui_foreground_override = value;
    }

    fn initialize_instance(
        &mut self,
        id: ObjectId,
        class: ClassId,
        fields: Vec<Value>,
        environment: &ClassEnvironment,
    ) -> ObjectBody {
        let body = crate::execution::midp_ui::ui::displayable::init_object_body(
            environment,
            class,
            fields,
            &mut self.arena,
        );
        if let Some(ui) = self.ui.as_mut() {
            ui.register_if_form(id, &body);
        }
        body
    }

    fn fork_detached(&self) -> Box<dyn VmProfile> {
        Box::new(Self {
            ui: self.ui.clone(),
            player_objects: self.player_objects.clone(),
            uses_media: self.uses_media,
            // Detached forks start without a bound 3D runtime or renderer,
            // matching the pre-trait `fork_detached` field resets.
            m3g_runtime: None,
            renderer_3d: None,
            ui_foreground_override: self.ui_foreground_override,
            arena: self.arena.clone(),
        })
    }

    fn state_eq(&self, other: &dyn VmProfile) -> bool {
        match other.as_any().downcast_ref::<Self>() {
            Some(other) => self.ui == other.ui && self.arena == other.arena,
            None => false,
        }
    }
}

/// MIDP declaration keys. Concrete class IDs are assigned by each environment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::execution) enum MidpClass {
    MediaManager,
    Player,
    PcmPlayer,
    PlayerListener,
    MediaException,
    Controllable,
    MediaControl,
    VolumeControl,
    Midlet,
    MidletStateChangeException,
    Image,
    Graphics,
    Font,
    Display,
    Displayable,
    Canvas,
    GameCanvas,
    Screen,
    Form,
    Item,
    ItemStateListener,
    Command,
    CommandListener,
    RecordStore,
    RecordStoreException,
    RecordStoreNotFoundException,
    RecordStoreNotOpenException,
    RecordStoreFullException,
    InvalidRecordIdException,
    Connection,
    InputConnection,
    OutputConnection,
    StreamConnection,
    ContentConnection,
    HttpConnection,
    HttpConnectionImpl,
    Connector,
    HttpInputStream,
    ConnectionNotFoundException,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::execution) struct MidpClassIds {
    ids: [Option<ClassId>; MidpClass::ConnectionNotFoundException as usize + 1],
}

impl Default for MidpClassIds {
    fn default() -> Self {
        Self {
            ids: [None; MidpClass::ConnectionNotFoundException as usize + 1],
        }
    }
}

impl MidpClassIds {
    pub(in crate::execution) fn get(&self, class: MidpClass) -> Option<ClassId> {
        self.ids[class as usize]
    }

    pub(in crate::execution) fn id(&self, class: MidpClass) -> ClassId {
        // An unavailable declaration must never alias an actual class.
        self.get(class).unwrap_or(ClassId::User(u16::MAX))
    }
}

impl ClassEnvironment {
    pub(in crate::execution) fn midp_id(&self, class: MidpClass) -> ClassId {
        self.midp_classes.id(class)
    }

    pub(in crate::execution) fn register_midp_class(
        &mut self,
        class: MidpClass,
        info: ClassInfo,
    ) -> ClassId {
        self.profile_factory = ProfileFactory::new("midp", create_midp_profile);
        let id = self.register_profile_class(info);
        self.midp_classes.ids[class as usize] = Some(id);
        id
    }
}

impl crate::execution::vm::IntMachine {
    pub(in crate::execution) fn midp_id(&self, class: MidpClass) -> ClassId {
        self.program.class_environment.midp_id(class)
    }
}

impl ClassEnvironment {
    pub(in crate::execution) fn enable_lcdui_objects(&mut self) {
        for (class, name, access_flags) in [
            (
                MidpClass::Image,
                b"javax/microedition/lcdui/Image".as_slice(),
                0x0001,
            ),
            (
                MidpClass::Graphics,
                b"javax/microedition/lcdui/Graphics",
                0x0001,
            ),
            (MidpClass::Font, b"javax/microedition/lcdui/Font", 0x0011),
        ] {
            self.register_midp_class(
                class,
                ClassInfo {
                    id: ClassId::Object,
                    name: name.to_vec(),
                    access_flags,
                    superclass: Some(ClassId::Object),
                    interfaces: Vec::new(),
                    is_interface: false,
                    is_abstract: false,
                    profile_backed_fields: false,
                    instance_field_count: 0,
                    instance_layout: Vec::new(),
                    declared_fields: Vec::new(),
                    methods: Vec::new(),
                },
            );
        }
    }
}

/// Operand descriptors used by MIDP bindings before IDs are known.
#[derive(Clone, Copy)]
pub(in crate::execution) enum MidpOperand {
    Int,
    Long,
    Reference(ClassId),
    ProfileReference(MidpClass),
}

impl MidpOperand {
    pub(in crate::execution) fn resolve(self, environment: &ClassEnvironment) -> ValueType {
        match self {
            Self::Int => ValueType::Int,
            Self::Long => ValueType::Long,
            Self::Reference(class) => ValueType::Reference(class),
            Self::ProfileReference(class) => {
                ValueType::Reference(environment.midp_classes.id(class))
            }
        }
    }
}

pub(in crate::execution) fn reserved_reference_class_name(name: &[u8]) -> bool {
    matches!(
        name,
        b"javax/microedition/io/Connection"
            | b"javax/microedition/io/InputConnection"
            | b"javax/microedition/io/OutputConnection"
            | b"javax/microedition/io/StreamConnection"
            | b"javax/microedition/io/ContentConnection"
            | b"javax/microedition/io/HttpConnection"
            | b"javax/microedition/io/Connector"
            | b"javax/microedition/io/ConnectionNotFoundException"
            | b"javax/microedition/lcdui/Image"
            | b"javax/microedition/lcdui/Graphics"
            | b"javax/microedition/lcdui/Font"
            | b"javax/microedition/lcdui/game/GameCanvas"
            | b"javax/microedition/lcdui/Command"
            | b"javax/microedition/lcdui/CommandListener"
            | b"javax/microedition/rms/RecordStore"
            | b"javax/microedition/rms/RecordStoreException"
            | b"javax/microedition/rms/RecordStoreNotFoundException"
            | b"javax/microedition/rms/RecordStoreNotOpenException"
            | b"javax/microedition/rms/RecordStoreFullException"
            | b"javax/microedition/rms/InvalidRecordIDException"
    )
}

impl MidpClassIds {
    pub(in crate::execution) fn exception_name(&self, class: ClassId) -> Option<&'static str> {
        [
            (
                MidpClass::ConnectionNotFoundException,
                "javax.microedition.io.ConnectionNotFoundException",
            ),
            (
                MidpClass::MediaException,
                "javax.microedition.media.MediaException",
            ),
            (
                MidpClass::MidletStateChangeException,
                "javax.microedition.midlet.MIDletStateChangeException",
            ),
            (
                MidpClass::RecordStoreException,
                "javax.microedition.rms.RecordStoreException",
            ),
            (
                MidpClass::RecordStoreNotFoundException,
                "javax.microedition.rms.RecordStoreNotFoundException",
            ),
            (
                MidpClass::RecordStoreNotOpenException,
                "javax.microedition.rms.RecordStoreNotOpenException",
            ),
            (
                MidpClass::RecordStoreFullException,
                "javax.microedition.rms.RecordStoreFullException",
            ),
            (
                MidpClass::InvalidRecordIdException,
                "javax.microedition.rms.InvalidRecordIDException",
            ),
        ]
        .into_iter()
        .find_map(|(key, name)| (self.get(key) == Some(class)).then_some(name))
    }
}

fn create_midp_profile(program: &IntProgram) -> Box<dyn VmProfile> {
    Box::new(MidpProfileState {
        uses_media: crate::execution::midp_media::uses(program),
        ..MidpProfileState::default()
    })
}
