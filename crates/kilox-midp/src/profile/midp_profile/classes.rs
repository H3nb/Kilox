// SPDX-License-Identifier: GPL-3.0-only
use crate::profile::midp_net_rms::http_connection;

#[allow(unused_imports)]
use crate::profile::extensions::*;
pub(crate) const MIDLET_STATE_CHANGE_EXCEPTION: &[u8] =
    b"javax/microedition/midlet/MIDletStateChangeException";
use crate::profile::vm::{ClassEnvironment, ClassId, ClassInfo, MethodDeclaration, ValueType};

/// MIDP declaration keys. Concrete class IDs are assigned by each environment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum MidpClass {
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

pub(crate) struct MidpClassIds<'a>(pub(crate) &'a [Option<ClassId>]);

impl MidpClassIds<'_> {
    pub(crate) fn get(&self, class: MidpClass) -> Option<ClassId> {
        self.0.get(class as usize).copied().flatten()
    }

    pub(crate) fn id(&self, class: MidpClass) -> ClassId {
        self.get(class).unwrap_or(ClassId::User(u16::MAX))
    }
}

pub(crate) trait MidpClassRegistryExt {
    fn midp_classes(&self) -> MidpClassIds<'_>;
    fn midp_id(&self, class: MidpClass) -> ClassId;
    fn register_midp_class(&mut self, class: MidpClass, info: ClassInfo) -> ClassId;
}

impl MidpClassRegistryExt for ClassEnvironment {
    fn midp_classes(&self) -> MidpClassIds<'_> {
        MidpClassIds(&self.profile_classes)
    }
    fn midp_id(&self, class: MidpClass) -> ClassId {
        self.midp_classes().id(class)
    }
    fn register_midp_class(&mut self, class: MidpClass, info: ClassInfo) -> ClassId {
        let id = self.register_profile_class(info);
        let slot = class as usize;
        if self.profile_classes.len() <= slot {
            self.profile_classes.resize(slot + 1, None);
        }
        self.profile_classes[slot] = Some(id);
        id
    }
}

pub(crate) trait MidpClassLookupExt {
    fn midp_id(&self, class: MidpClass) -> ClassId;
}

impl MidpClassLookupExt for crate::profile::vm::IntMachine {
    fn midp_id(&self, class: MidpClass) -> ClassId {
        self.program.class_environment.midp_id(class)
    }
}

pub(crate) trait LcduiClassRegistrationExt {
    fn enable_lcdui_objects(&mut self);
}

impl LcduiClassRegistrationExt for ClassEnvironment {
    fn enable_lcdui_objects(&mut self) {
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
pub(crate) enum MidpOperand {
    Int,
    Long,
    Reference(ClassId),
    ProfileReference(MidpClass),
}

impl MidpOperand {
    pub(crate) fn resolve(self, environment: &ClassEnvironment) -> ValueType {
        match self {
            Self::Int => ValueType::Int,
            Self::Long => ValueType::Long,
            Self::Reference(class) => ValueType::Reference(class),
            Self::ProfileReference(class) => {
                ValueType::Reference(environment.midp_classes().id(class))
            }
        }
    }
}

pub(crate) fn reserved_reference_class_name(name: &[u8]) -> bool {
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

impl MidpClassIds<'_> {
    pub(crate) fn exception_name(&self, class: ClassId) -> Option<&'static str> {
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

pub(crate) trait MidpClassRegistrationExt {
    fn enable_midlet(&mut self);
    fn enable_connection_not_found_exception(&mut self);
    fn enable_midlet_state_change_exception(&mut self);
}

impl MidpClassRegistrationExt for ClassEnvironment {
    fn enable_midlet(&mut self) {
        let name = b"javax/microedition/midlet/MIDlet".to_vec();
        let application_base = self.register_midp_class(
            MidpClass::Midlet,
            ClassInfo {
                id: ClassId::Object,
                name,
                access_flags: 0x0401,
                superclass: Some(ClassId::Object),
                interfaces: Vec::new(),
                is_interface: false,
                is_abstract: true,
                profile_backed_fields: false,
                instance_field_count: 0,
                instance_layout: Vec::new(),
                declared_fields: Vec::new(),
                methods: [
                    (b"startApp".as_slice(), b"()V".as_slice(), 0x0404),
                    (b"pauseApp", b"()V", 0x0404),
                    (b"destroyApp", b"(Z)V", 0x0404),
                    (
                        b"getAppProperty",
                        b"(Ljava/lang/String;)Ljava/lang/String;",
                        0x0011,
                    ),
                    (b"platformRequest", b"(Ljava/lang/String;)Z", 0x0011),
                    (b"notifyPaused", b"()V", 0x0011),
                    (b"notifyDestroyed", b"()V", 0x0011),
                    (b"resumeRequest", b"()V", 0x0011),
                ]
                .into_iter()
                .map(|(name, descriptor, access_flags)| MethodDeclaration {
                    name: name.to_vec(),
                    descriptor: descriptor.to_vec(),
                    access_flags,
                    program_method: None,
                })
                .collect(),
            },
        );
        self.application_base = Some(application_base);
    }
    fn enable_connection_not_found_exception(&mut self) {
        let name = http_connection::NOT_FOUND_NAME.to_vec();
        self.register_midp_class(
            MidpClass::ConnectionNotFoundException,
            ClassInfo {
                id: ClassId::Object,
                name,
                access_flags: 0x0001,
                superclass: Some(ClassId::IoException),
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
    fn enable_midlet_state_change_exception(&mut self) {
        self.register_midp_class(
            MidpClass::MidletStateChangeException,
            ClassInfo {
                id: ClassId::Object,
                name: MIDLET_STATE_CHANGE_EXCEPTION.to_vec(),
                access_flags: 0x0001,
                superclass: Some(ClassId::Exception),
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
