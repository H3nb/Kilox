// SPDX-License-Identifier: GPL-3.0-only
//! MIDP 2.0 RecordStore symbols and typed call metadata.

use super::*;

const RECORD_STORE_NAME: &[u8] = b"javax/microedition/rms/RecordStore";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RmsCall {
    OpenRecordStore,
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
}

impl RmsCall {
    pub(super) fn resolve(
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
            (b"closeRecordStore", b"()V", false) => Self::CloseRecordStore,
            (b"addRecord", b"([BII)I", false) => Self::AddRecord,
            (b"getRecord", b"(I)[B", false) => Self::GetRecord,
            (b"getRecord", b"(I[BI)I", false) => Self::ReadRecordInto,
            (b"getRecordSize", b"(I)I", false) => Self::GetRecordSize,
            (b"setRecord", b"(I[BII)V", false) => Self::SetRecord,
            (b"deleteRecord", b"(I)V", false) => Self::DeleteRecord,
            (b"getNumRecords", b"()I", false) => Self::GetNumRecords,
            (b"deleteRecordStore", b"(Ljava/lang/String;)V", true) => Self::DeleteRecordStore,
            (
                b"enumerateRecords",
                b"(Ljavax/microedition/rms/RecordFilter;Ljavax/microedition/rms/RecordComparator;Z)Ljavax/microedition/rms/RecordEnumeration;",
                false,
            ) => Self::EnumerateRecords,
            _ => return None,
        })
    }

    pub(super) fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::OpenRecordStore => (
                b"openRecordStore",
                b"(Ljava/lang/String;Z)Ljavax/microedition/rms/RecordStore;",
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
            Self::EnumerateRecords => (
                b"enumerateRecords",
                b"(Ljavax/microedition/rms/RecordFilter;Ljavax/microedition/rms/RecordComparator;Z)Ljavax/microedition/rms/RecordEnumeration;",
            ),
        }
    }

    pub(super) fn is_static(self) -> bool {
        matches!(self, Self::OpenRecordStore | Self::DeleteRecordStore)
    }

    pub(super) fn parameters(self) -> &'static [ValueType] {
        use ValueType::{Int, Reference};
        match self {
            Self::OpenRecordStore => &[Reference(ClassId::String), Int],
            Self::CloseRecordStore | Self::GetNumRecords => &[],
            Self::AddRecord => &[Reference(ClassId::ByteArray), Int, Int],
            Self::GetRecord | Self::GetRecordSize | Self::DeleteRecord => &[Int],
            Self::ReadRecordInto => &[Int, Reference(ClassId::ByteArray), Int],
            Self::SetRecord => &[Int, Reference(ClassId::ByteArray), Int, Int],
            Self::DeleteRecordStore => &[Reference(ClassId::String)],
            Self::EnumerateRecords => &[
                Reference(ClassId::RecordFilter),
                Reference(ClassId::RecordComparator),
                Int,
            ],
        }
    }

    pub(super) fn result(self) -> Option<ValueType> {
        match self {
            Self::OpenRecordStore => Some(ValueType::Reference(ClassId::RecordStore)),
            Self::AddRecord | Self::ReadRecordInto | Self::GetRecordSize | Self::GetNumRecords => {
                Some(ValueType::Int)
            }
            Self::GetRecord => Some(ValueType::Reference(ClassId::ByteArray)),
            Self::EnumerateRecords => Some(ValueType::Reference(ClassId::RecordEnumeration)),
            Self::CloseRecordStore
            | Self::SetRecord
            | Self::DeleteRecord
            | Self::DeleteRecordStore => None,
        }
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        match class {
            ClassId::NullPointerException => {
                !self.is_static() || matches!(self, Self::AddRecord | Self::SetRecord)
            }
            ClassId::ArrayIndexOutOfBoundsException => {
                matches!(
                    self,
                    Self::AddRecord | Self::SetRecord | Self::ReadRecordInto
                )
            }
            ClassId::IllegalArgumentException => {
                matches!(self, Self::OpenRecordStore | Self::DeleteRecordStore)
            }
            ClassId::RecordStoreException => true,
            ClassId::RecordStoreNotFoundException => {
                matches!(self, Self::OpenRecordStore | Self::DeleteRecordStore)
            }
            ClassId::RecordStoreNotOpenException => matches!(
                self,
                Self::CloseRecordStore
                    | Self::AddRecord
                    | Self::GetRecord
                    | Self::ReadRecordInto
                    | Self::GetRecordSize
                    | Self::SetRecord
                    | Self::DeleteRecord
                    | Self::GetNumRecords
                    | Self::EnumerateRecords
            ),
            ClassId::RecordStoreFullException => {
                matches!(
                    self,
                    Self::OpenRecordStore | Self::AddRecord | Self::SetRecord
                )
            }
            ClassId::InvalidRecordIdException => {
                matches!(
                    self,
                    Self::GetRecord
                        | Self::ReadRecordInto
                        | Self::GetRecordSize
                        | Self::SetRecord
                        | Self::DeleteRecord
                )
            }
            _ => false,
        }
    }
}

pub(super) fn register_classes(environment: &mut ClassEnvironment) {
    let classes = [
        (
            ClassId::RecordStore,
            RECORD_STORE_NAME,
            Some(ClassId::Object),
        ),
        (
            ClassId::RecordStoreException,
            b"javax/microedition/rms/RecordStoreException".as_slice(),
            Some(ClassId::Exception),
        ),
        (
            ClassId::RecordStoreNotFoundException,
            b"javax/microedition/rms/RecordStoreNotFoundException".as_slice(),
            Some(ClassId::RecordStoreException),
        ),
        (
            ClassId::RecordStoreNotOpenException,
            b"javax/microedition/rms/RecordStoreNotOpenException".as_slice(),
            Some(ClassId::RecordStoreException),
        ),
        (
            ClassId::RecordStoreFullException,
            b"javax/microedition/rms/RecordStoreFullException".as_slice(),
            Some(ClassId::RecordStoreException),
        ),
        (
            ClassId::InvalidRecordIdException,
            b"javax/microedition/rms/InvalidRecordIDException".as_slice(),
            Some(ClassId::RecordStoreException),
        ),
    ];
    for (id, name, superclass) in classes {
        environment.by_name.insert(name.to_vec(), id);
        environment.bootstrap.push(ClassInfo {
            id,
            name: name.to_vec(),
            access_flags: 0x0001,
            superclass,
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        });
    }
    let store = environment
        .class_mut(ClassId::RecordStore)
        .expect("registered RecordStore class");
    store.methods = [
        (RmsCall::OpenRecordStore, 0x0009),
        (RmsCall::CloseRecordStore, 0x0001),
        (RmsCall::AddRecord, 0x0001),
        (RmsCall::GetRecord, 0x0001),
        (RmsCall::ReadRecordInto, 0x0001),
        (RmsCall::GetRecordSize, 0x0001),
        (RmsCall::SetRecord, 0x0001),
        (RmsCall::DeleteRecord, 0x0001),
        (RmsCall::GetNumRecords, 0x0001),
        (RmsCall::DeleteRecordStore, 0x0009),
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

pub(super) fn uses(program: &IntProgram) -> bool {
    program_references_class(program, |class| {
        matches!(
            class,
            ClassId::RecordStore
                | ClassId::RecordStoreException
                | ClassId::RecordStoreNotFoundException
                | ClassId::RecordStoreNotOpenException
                | ClassId::RecordStoreFullException
                | ClassId::InvalidRecordIdException
                | ClassId::RecordEnumeration
                | ClassId::RecordEnumerationImpl
                | ClassId::RecordFilter
                | ClassId::RecordComparator
        )
    }) || program
        .methods
        .iter()
        .flat_map(|method| &method.instructions)
        .any(|instruction| matches!(instruction.op, Op::RmsCall(_) | Op::RmsEnumeration(_)))
}
