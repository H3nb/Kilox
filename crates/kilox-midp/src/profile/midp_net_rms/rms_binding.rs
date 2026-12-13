// SPDX-License-Identifier: GPL-3.0-only
//! MIDP 2.0 RecordStore symbols and typed call metadata.

#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::MidpClass;
use crate::profile::vm::{
    enqueue_bundle_method, error, BundleMethodQueue, ClassEnvironment, ClassId, ClassInfo,
    MethodDeclaration, PrepareError, PrepareErrorKind, ValueType,
};

const RECORD_STORE_NAME: &[u8] = b"javax/microedition/rms/RecordStore";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RmsCall {
    OpenRecordStore,
    OpenRecordStoreAuth,
    OpenRecordStoreShared,
    CloseRecordStore,
    AddRecord,
    GetRecord,
    ReadRecordInto,
    GetRecordSize,
    SetRecord,
    DeleteRecord,
    GetNumRecords,
    DeleteRecordStore,
    EnumerateRecords,
    ListRecordStores,
    GetSizeAvailable,
    GetNextRecordId,
    GetSize,
    GetVersion,
    GetLastModified,
    GetName,
    SetMode,
    AddRecordListener,
    RemoveRecordListener,
}

impl RmsCall {
    pub(crate) fn resolve(
        owner: &[u8],
        name: &[u8],
        descriptor: &[u8],
        is_static: bool,
    ) -> Option<Self> {
        if owner != RECORD_STORE_NAME {
            return None;
        }
        Some(match (name, descriptor, is_static) {
            (
                b"openRecordStore",
                b"(Ljava/lang/String;Z)Ljavax/microedition/rms/RecordStore;",
                true,
            ) => Self::OpenRecordStore,
            (
                b"openRecordStore",
                b"(Ljava/lang/String;ZIZ)Ljavax/microedition/rms/RecordStore;",
                true,
            ) => Self::OpenRecordStoreAuth,
            (
                b"openRecordStore",
                b"(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljavax/microedition/rms/RecordStore;",
                true,
            ) => Self::OpenRecordStoreShared,
            (b"closeRecordStore", b"()V", false) => Self::CloseRecordStore,
            (b"addRecord", b"([BII)I", false) => Self::AddRecord,
            (b"getRecord", b"(I)[B", false) => Self::GetRecord,
            (b"getRecord", b"(I[BI)I", false) => Self::ReadRecordInto,
            (b"getRecordSize", b"(I)I", false) => Self::GetRecordSize,
            (b"setRecord", b"(I[BII)V", false) => Self::SetRecord,
            (b"deleteRecord", b"(I)V", false) => Self::DeleteRecord,
            (b"getNumRecords", b"()I", false) => Self::GetNumRecords,
            (b"deleteRecordStore", b"(Ljava/lang/String;)V", true) => Self::DeleteRecordStore,
            (b"listRecordStores", b"()[Ljava/lang/String;", true) => Self::ListRecordStores,
            (b"getSizeAvailable", b"()I", false) => Self::GetSizeAvailable,
            (b"getNextRecordID", b"()I", false) => Self::GetNextRecordId,
            (b"getSize", b"()I", false) => Self::GetSize,
            (b"getVersion", b"()I", false) => Self::GetVersion,
            (b"getLastModified", b"()J", false) => Self::GetLastModified,
            (b"getName", b"()Ljava/lang/String;", false) => Self::GetName,
            (b"setMode", b"(IZ)V", false) => Self::SetMode,
            (
                b"addRecordListener",
                b"(Ljavax/microedition/rms/RecordListener;)V",
                false,
            ) => Self::AddRecordListener,
            (
                b"removeRecordListener",
                b"(Ljavax/microedition/rms/RecordListener;)V",
                false,
            ) => Self::RemoveRecordListener,
            (
                b"enumerateRecords",
                b"(Ljavax/microedition/rms/RecordFilter;Ljavax/microedition/rms/RecordComparator;Z)Ljavax/microedition/rms/RecordEnumeration;",
                false,
            ) => Self::EnumerateRecords,
            _ => return None,
        })
    }

    fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::OpenRecordStore => (
                b"openRecordStore",
                b"(Ljava/lang/String;Z)Ljavax/microedition/rms/RecordStore;",
            ),
            Self::OpenRecordStoreAuth => (
                b"openRecordStore",
                b"(Ljava/lang/String;ZIZ)Ljavax/microedition/rms/RecordStore;",
            ),
            Self::OpenRecordStoreShared => (
                b"openRecordStore",
                b"(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljavax/microedition/rms/RecordStore;",
            ),
            Self::CloseRecordStore => (b"closeRecordStore", b"()V"),
            Self::AddRecord => (b"addRecord", b"([BII)I"),
            Self::GetRecord => (b"getRecord", b"(I)[B"),
            Self::ReadRecordInto => (b"getRecord", b"(I[BI)I"),
            Self::GetRecordSize => (b"getRecordSize", b"(I)I"),
            Self::SetRecord => (b"setRecord", b"(I[BII)V"),
            Self::DeleteRecord => (b"deleteRecord", b"(I)V"),
            Self::GetNumRecords => (b"getNumRecords", b"()I"),
            Self::DeleteRecordStore => (b"deleteRecordStore", b"(Ljava/lang/String;)V"),
            Self::ListRecordStores => (b"listRecordStores", b"()[Ljava/lang/String;"),
            Self::GetSizeAvailable => (b"getSizeAvailable", b"()I"),
            Self::GetNextRecordId => (b"getNextRecordID", b"()I"),
            Self::GetSize => (b"getSize", b"()I"),
            Self::GetVersion => (b"getVersion", b"()I"),
            Self::GetLastModified => (b"getLastModified", b"()J"),
            Self::GetName => (b"getName", b"()Ljava/lang/String;"),
            Self::SetMode => (b"setMode", b"(IZ)V"),
            Self::AddRecordListener => (
                b"addRecordListener",
                b"(Ljavax/microedition/rms/RecordListener;)V",
            ),
            Self::RemoveRecordListener => (
                b"removeRecordListener",
                b"(Ljavax/microedition/rms/RecordListener;)V",
            ),
            Self::EnumerateRecords => (
                b"enumerateRecords",
                b"(Ljavax/microedition/rms/RecordFilter;Ljavax/microedition/rms/RecordComparator;Z)Ljavax/microedition/rms/RecordEnumeration;",
            ),
        }
    }

    pub(crate) fn is_static(self) -> bool {
        matches!(
            self,
            Self::OpenRecordStore
                | Self::OpenRecordStoreAuth
                | Self::OpenRecordStoreShared
                | Self::DeleteRecordStore
                | Self::ListRecordStores
        )
    }

    pub(super) fn parameters(self) -> &'static [ValueType] {
        use ValueType::{Int, Reference};
        match self {
            Self::OpenRecordStore => &[Reference(ClassId::String), Int],
            Self::OpenRecordStoreAuth => &[Reference(ClassId::String), Int, Int, Int],
            Self::OpenRecordStoreShared => &[
                Reference(ClassId::String),
                Reference(ClassId::String),
                Reference(ClassId::String),
            ],
            Self::CloseRecordStore
            | Self::GetNumRecords
            | Self::ListRecordStores
            | Self::GetSizeAvailable
            | Self::GetNextRecordId
            | Self::GetSize
            | Self::GetVersion
            | Self::GetLastModified
            | Self::GetName => &[],
            Self::AddRecord => &[Reference(ClassId::ByteArray), Int, Int],
            Self::GetRecord | Self::GetRecordSize | Self::DeleteRecord => &[Int],
            Self::SetMode => &[Int, Int],
            Self::ReadRecordInto => &[Int, Reference(ClassId::ByteArray), Int],
            Self::SetRecord => &[Int, Reference(ClassId::ByteArray), Int, Int],
            Self::DeleteRecordStore => &[Reference(ClassId::String)],
            Self::EnumerateRecords => {
                &[Reference(ClassId::Object), Reference(ClassId::Object), Int]
            }
            Self::AddRecordListener | Self::RemoveRecordListener => &[Reference(ClassId::Object)],
        }
    }

    pub(crate) fn parameters_in(self, environment: &ClassEnvironment) -> Vec<ValueType> {
        if matches!(self, Self::AddRecordListener | Self::RemoveRecordListener) {
            let listener = environment
                .id_for_name(b"javax/microedition/rms/RecordListener")
                .unwrap_or(ClassId::Object);
            return vec![ValueType::Reference(listener)];
        }
        if self == Self::EnumerateRecords {
            let filter = environment
                .id_for_name(b"javax/microedition/rms/RecordFilter")
                .unwrap_or(ClassId::Object);
            let comparator = environment
                .id_for_name(b"javax/microedition/rms/RecordComparator")
                .unwrap_or(ClassId::Object);
            return vec![
                ValueType::Reference(filter),
                ValueType::Reference(comparator),
                ValueType::Int,
            ];
        }
        self.parameters().to_vec()
    }

    pub(crate) fn result(self, environment: &ClassEnvironment) -> Option<ValueType> {
        match self {
            Self::OpenRecordStore | Self::OpenRecordStoreAuth | Self::OpenRecordStoreShared => {
                Some(ValueType::Reference(
                    environment.midp_id(MidpClass::RecordStore),
                ))
            }
            Self::AddRecord
            | Self::ReadRecordInto
            | Self::GetRecordSize
            | Self::GetNumRecords
            | Self::GetSizeAvailable
            | Self::GetNextRecordId
            | Self::GetSize
            | Self::GetVersion => Some(ValueType::Int),
            Self::GetLastModified => Some(ValueType::Long),
            Self::GetName => Some(ValueType::Reference(ClassId::String)),
            Self::ListRecordStores => environment
                .id_for_name(b"[Ljava/lang/String;")
                .map(ValueType::Reference),
            Self::GetRecord => Some(ValueType::Reference(ClassId::ByteArray)),
            Self::EnumerateRecords => environment
                .id_for_name(b"javax/microedition/rms/RecordEnumeration")
                .map(ValueType::Reference),
            Self::CloseRecordStore
            | Self::SetRecord
            | Self::DeleteRecord
            | Self::DeleteRecordStore
            | Self::SetMode
            | Self::AddRecordListener
            | Self::RemoveRecordListener => None,
        }
    }
}

pub(crate) fn register_classes(environment: &mut ClassEnvironment) {
    let store = environment.register_midp_class(
        MidpClass::RecordStore,
        ClassInfo::profile(RECORD_STORE_NAME, 0x0001, Some(ClassId::Object)),
    );
    let store_exception = environment.register_midp_class(
        MidpClass::RecordStoreException,
        ClassInfo::profile(
            b"javax/microedition/rms/RecordStoreException",
            0x0001,
            Some(ClassId::Exception),
        ),
    );
    let classes = [
        (
            MidpClass::RecordStoreNotFoundException,
            b"javax/microedition/rms/RecordStoreNotFoundException".as_slice(),
            Some(store_exception),
        ),
        (
            MidpClass::RecordStoreNotOpenException,
            b"javax/microedition/rms/RecordStoreNotOpenException".as_slice(),
            Some(store_exception),
        ),
        (
            MidpClass::RecordStoreFullException,
            b"javax/microedition/rms/RecordStoreFullException".as_slice(),
            Some(store_exception),
        ),
        (
            MidpClass::InvalidRecordIdException,
            b"javax/microedition/rms/InvalidRecordIDException".as_slice(),
            Some(store_exception),
        ),
    ];
    for (id, name, superclass) in classes {
        environment.register_midp_class(
            id,
            ClassInfo {
                id: ClassId::Object,
                name: name.to_vec(),
                access_flags: 0x0001,
                superclass,
                interfaces: Vec::new(),
                is_interface: false,
                is_abstract: false,
                profile_backed_fields: false,
                instance_field_count: 0,
                instance_layout: Vec::new(),
                ref_slots: Box::default(),
                declared_fields: Vec::new(),
                methods: Vec::new(),
            },
        );
    }
    if let Some(store) = environment.class_mut(store) {
        store.methods = [
            (RmsCall::OpenRecordStore, 0x0009),
            (RmsCall::OpenRecordStoreAuth, 0x0009),
            (RmsCall::OpenRecordStoreShared, 0x0009),
            (RmsCall::CloseRecordStore, 0x0001),
            (RmsCall::AddRecord, 0x0001),
            (RmsCall::GetRecord, 0x0001),
            (RmsCall::ReadRecordInto, 0x0001),
            (RmsCall::GetRecordSize, 0x0001),
            (RmsCall::SetRecord, 0x0001),
            (RmsCall::DeleteRecord, 0x0001),
            (RmsCall::GetNumRecords, 0x0001),
            (RmsCall::DeleteRecordStore, 0x0009),
            (RmsCall::ListRecordStores, 0x0009),
            (RmsCall::GetSizeAvailable, 0x0001),
            (RmsCall::GetNextRecordId, 0x0001),
            (RmsCall::GetSize, 0x0001),
            (RmsCall::GetVersion, 0x0001),
            (RmsCall::GetLastModified, 0x0001),
            (RmsCall::GetName, 0x0001),
            (RmsCall::SetMode, 0x0001),
            (RmsCall::AddRecordListener, 0x0001),
            (RmsCall::RemoveRecordListener, 0x0001),
            (RmsCall::EnumerateRecords, 0x0001),
        ]
        .into_iter()
        .map(|(call, access_flags)| {
            let (name, descriptor) = call.signature();
            MethodDeclaration {
                name: name.to_vec(),
                descriptor: descriptor.to_vec(),
                access_flags,
                program_method: None,
            }
        })
        .collect();
    }
}

const ENUMERATION_IMPL_NAME: &[u8] = b"javax/microedition/rms/RecordEnumerationImpl";
pub(super) const EVENTS_CLASS_NAME: &[u8] = b"javax/microedition/rms/RecordStoreEvents";
const CREATE_DESCRIPTOR: &[u8] = b"(Ljavax/microedition/rms/RecordStore;Ljavax/microedition/rms/RecordFilter;Ljavax/microedition/rms/RecordComparator;Z)Ljavax/microedition/rms/RecordEnumeration;";
const DISPATCH_DESCRIPTOR: &[u8] = b"(Ljavax/microedition/rms/RecordStore;II)V";

fn enqueue_classlib_static(
    queue: &mut BundleMethodQueue<'_, '_>,
    class_name: &[u8],
    method_name: &[u8],
    descriptor: &[u8],
    pc: usize,
) -> Result<Option<usize>, PrepareError> {
    let Some(owner) = queue.environment.id_for_name(class_name) else {
        return Ok(None);
    };
    let Some(member_index) = queue.environment.class(owner).and_then(|info| {
        info.methods
            .iter()
            .position(|method| method.name == method_name && method.descriptor == descriptor)
    }) else {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
    };
    enqueue_bundle_method(owner, member_index, queue, pc).map(Some)
}

pub(crate) fn enqueue_enumeration_factory(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    enqueue_classlib_static(
        queue,
        ENUMERATION_IMPL_NAME,
        b"create",
        CREATE_DESCRIPTOR,
        pc,
    )?
    .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))
}

pub(crate) fn enqueue_event_dispatch(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<Option<usize>, PrepareError> {
    enqueue_classlib_static(
        queue,
        EVENTS_CLASS_NAME,
        b"dispatch",
        DISPATCH_DESCRIPTOR,
        pc,
    )
}
