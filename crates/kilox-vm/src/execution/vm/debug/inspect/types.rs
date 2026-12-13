// SPDX-License-Identifier: GPL-3.0-only
use std::fmt;

/// Stable logical address of a watchable or editable VM slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum WatchAddress {
    /// Index into the prepared program's field table (must be a static field).
    StaticField { field_index: usize },
    /// Live heap object logical ID and instance field slot index.
    InstanceField { object_id: u64, slot: usize },
    /// Live array object logical ID and element index.
    ArrayElement { object_id: u64, index: usize },
}

/// Typed primitive value exposed to RAM Watch, value scanners, and editors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PrimitiveValue {
    Boolean(bool),
    Byte(i8),
    Short(i16),
    Char(u16),
    Int(i32),
    Long(i64),
    /// IEEE 754 binary32 bits.
    FloatBits(u32),
    /// IEEE 754 binary64 bits.
    DoubleBits(u64),
}

impl PrimitiveValue {
    /// Returns the numeric value widened to `i64` for integer comparisons, or `None` for floats.
    pub fn as_i64(self) -> Option<i64> {
        match self {
            Self::Boolean(v) => Some(i64::from(v)),
            Self::Byte(v) => Some(i64::from(v)),
            Self::Short(v) => Some(i64::from(v)),
            Self::Char(v) => Some(i64::from(v)),
            Self::Int(v) => Some(i64::from(v)),
            Self::Long(v) => Some(v),
            Self::FloatBits(_) | Self::DoubleBits(_) => None,
        }
    }

    /// Returns the numeric value widened to `f64` for cross-type numeric comparisons.
    pub fn as_f64(self) -> f64 {
        match self {
            Self::Boolean(v) => f64::from(u8::from(v)),
            Self::Byte(v) => f64::from(v),
            Self::Short(v) => f64::from(v),
            Self::Char(v) => f64::from(v),
            Self::Int(v) => f64::from(v),
            Self::Long(v) => v as f64,
            Self::FloatBits(bits) => f64::from(f32::from_bits(bits)),
            Self::DoubleBits(bits) => f64::from_bits(bits),
        }
    }

    pub const fn type_label(self) -> &'static str {
        match self {
            Self::Boolean(_) => "boolean",
            Self::Byte(_) => "byte",
            Self::Short(_) => "short",
            Self::Char(_) => "char",
            Self::Int(_) => "int",
            Self::Long(_) => "long",
            Self::FloatBits(_) => "float",
            Self::DoubleBits(_) => "double",
        }
    }

    /// Formats the value in human-readable decimal form.
    pub fn format_decimal(self) -> String {
        match self {
            Self::Boolean(v) => v.to_string(),
            Self::Byte(v) => v.to_string(),
            Self::Short(v) => v.to_string(),
            Self::Char(v) => format!("{v} ('{}')", char::from_u32(u32::from(v)).unwrap_or('?')),
            Self::Int(v) => v.to_string(),
            Self::Long(v) => v.to_string(),
            Self::FloatBits(bits) => format!("{:.4}", f32::from_bits(bits)),
            Self::DoubleBits(bits) => format!("{:.4}", f64::from_bits(bits)),
        }
    }

    /// Formats the underlying integer or IEEE-754 bit pattern in hexadecimal.
    pub fn format_hex(self) -> String {
        match self {
            Self::Boolean(v) => format!("0x{:02X}", u8::from(v)),
            Self::Byte(v) => format!("0x{:02X}", v as u8),
            Self::Short(v) => format!("0x{:04X}", v as u16),
            Self::Char(v) => format!("0x{v:04X}"),
            Self::Int(v) => format!("0x{:08X}", v as u32),
            Self::Long(v) => format!("0x{:016X}", v as u64),
            Self::FloatBits(bits) => format!("0x{bits:08X}"),
            Self::DoubleBits(bits) => format!("0x{bits:016X}"),
        }
    }
}

/// Observed value of any static field, instance field, or array element.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum InspectedValue {
    Primitive(PrimitiveValue),
    Null,
    ObjectRef {
        object_id: u64,
        class_name: String,
        summary: Option<String>,
    },
}

/// Snapshot of one static field declaration and its current value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaticFieldEntry {
    pub field_index: usize,
    pub owner_class: String,
    pub name: String,
    pub descriptor: String,
    pub is_guest_class: bool,
    pub value: InspectedValue,
}

/// Classification of a live heap object for Heap Explorer listings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum HeapObjectKind {
    Instance { field_count: usize },
    PrimitiveArray { length: usize },
    ReferenceArray { length: usize },
    String { char_len: usize },
    Image { width: u32, height: u32 },
    NativeHandle,
}

/// Compact summary row for one live heap object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeapObjectSummary {
    pub object_id: u64,
    pub class_name: String,
    pub is_guest_class: bool,
    pub kind: HeapObjectKind,
    pub summary: String,
}

/// One instance field belonging to an inspected heap object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectedField {
    pub slot: usize,
    pub owner_class: String,
    pub name: String,
    pub descriptor: String,
    pub value: InspectedValue,
}

/// Detailed view of a single live heap object, including its fields or a bounded array slice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeapObjectDetail {
    pub object_id: u64,
    pub class_name: String,
    pub kind: HeapObjectKind,
    pub fields: Vec<InspectedField>,
    pub array_elements: Vec<(usize, InspectedValue)>,
    pub array_total_len: usize,
    pub string_value: Option<String>,
}

/// Scope and limits for a deterministic primitive scan across VM state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrimitiveScanQuery {
    pub include_static_fields: bool,
    pub include_instance_fields: bool,
    pub include_primitive_arrays: bool,
    pub guest_classes_only: bool,
    pub max_results: usize,
}

impl Default for PrimitiveScanQuery {
    fn default() -> Self {
        Self {
            include_static_fields: true,
            include_instance_fields: true,
            include_primitive_arrays: true,
            guest_classes_only: true,
            max_results: 20_000,
        }
    }
}

/// One candidate match produced by [`IntMachine::scan_primitives`](crate::execution::IntMachine::scan_primitives).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrimitiveScanHit {
    pub address: WatchAddress,
    pub label: String,
    pub value: PrimitiveValue,
}

/// Typed errors returned when reading or editing a watched VM slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum InspectError {
    InvalidFieldIndex,
    NotStaticField,
    ObjectNotFound,
    NotAnInstance,
    NotAnArray,
    IndexOutOfBounds,
    ReferenceWriteForbidden,
    TypeMismatch,
}

impl fmt::Display for InspectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::InvalidFieldIndex => "invalid field index",
            Self::NotStaticField => "field index does not refer to a static field",
            Self::ObjectNotFound => "object no longer exists (collected or invalid ID)",
            Self::NotAnInstance => "object is not a class instance",
            Self::NotAnArray => "object is not an array",
            Self::IndexOutOfBounds => "slot or array index is out of bounds",
            Self::ReferenceWriteForbidden => "overwriting object references is forbidden",
            Self::TypeMismatch => "primitive value type does not match target slot",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for InspectError {}
