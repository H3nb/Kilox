// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum Comparison {
    Equal,
    NotEqual,
    Less,
    GreaterOrEqual,
    Greater,
    LessOrEqual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum DoubleTextCall {
    ParseDouble,
    ToString,
}

impl DoubleTextCall {
    pub(in crate::execution) fn resolve(
        owner: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Self> {
        match (owner, name, descriptor) {
            (DOUBLE_CLASS_NAME, b"parseDouble", b"(Ljava/lang/String;)D") => {
                Some(Self::ParseDouble)
            }
            (DOUBLE_CLASS_NAME, b"toString", b"(D)Ljava/lang/String;")
            | (b"java/lang/String", b"valueOf", b"(D)Ljava/lang/String;") => Some(Self::ToString),
            _ => None,
        }
    }

    pub(in crate::execution) fn parameters(self) -> &'static [ValueType] {
        match self {
            Self::ParseDouble => &[ValueType::Reference(ClassId::String)],
            Self::ToString => &[ValueType::Double],
        }
    }

    pub(in crate::execution) fn result(self) -> ValueType {
        match self {
            Self::ParseDouble => ValueType::Double,
            Self::ToString => ValueType::Reference(ClassId::String),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum FloatTextCall {
    ToString,
}

impl FloatTextCall {
    pub(in crate::execution) fn resolve(
        owner: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Self> {
        match (owner, name, descriptor) {
            (FLOAT_CLASS_NAME, b"toString", b"(F)Ljava/lang/String;")
            | (b"java/lang/String", b"valueOf", b"(F)Ljava/lang/String;") => Some(Self::ToString),
            _ => None,
        }
    }

    pub(in crate::execution) fn parameters(self) -> &'static [ValueType] {
        match self {
            Self::ToString => &[ValueType::Float],
        }
    }

    pub(in crate::execution) fn result(self) -> ValueType {
        match self {
            Self::ToString => ValueType::Reference(ClassId::String),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum ScalarBitsCall {
    FloatToIntBits,
    IntBitsToFloat,
    DoubleToLongBits,
    LongBitsToDouble,
}

impl ScalarBitsCall {
    pub(in crate::execution) fn resolve(
        owner: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Self> {
        match (owner, name, descriptor) {
            (FLOAT_CLASS_NAME, b"floatToIntBits", b"(F)I") => Some(Self::FloatToIntBits),
            (FLOAT_CLASS_NAME, b"intBitsToFloat", b"(I)F") => Some(Self::IntBitsToFloat),
            (DOUBLE_CLASS_NAME, b"doubleToLongBits", b"(D)J") => Some(Self::DoubleToLongBits),
            (DOUBLE_CLASS_NAME, b"longBitsToDouble", b"(J)D") => Some(Self::LongBitsToDouble),
            _ => None,
        }
    }

    pub(in crate::execution) fn parameter(self) -> ValueType {
        match self {
            Self::FloatToIntBits => ValueType::Float,
            Self::IntBitsToFloat => ValueType::Int,
            Self::DoubleToLongBits => ValueType::Double,
            Self::LongBitsToDouble => ValueType::Long,
        }
    }

    pub(in crate::execution) fn result(self) -> ValueType {
        match self {
            Self::FloatToIntBits => ValueType::Int,
            Self::IntBitsToFloat => ValueType::Float,
            Self::DoubleToLongBits => ValueType::Long,
            Self::LongBitsToDouble => ValueType::Double,
        }
    }
}

impl Comparison {
    pub(in crate::execution) fn test(self, lhs: i32, rhs: i32) -> bool {
        match self {
            Self::Equal => lhs == rhs,
            Self::NotEqual => lhs != rhs,
            Self::Less => lhs < rhs,
            Self::GreaterOrEqual => lhs >= rhs,
            Self::Greater => lhs > rhs,
            Self::LessOrEqual => lhs <= rhs,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum ObjectMonitorCall {
    Wait,
    WaitTimeout,
    WaitTimeoutNanos,
    Notify,
    NotifyAll,
}

impl ObjectMonitorCall {
    pub(in crate::execution) fn resolve(name: &[u8], descriptor: &[u8]) -> Option<Self> {
        match (name, descriptor) {
            (b"wait", b"()V") => Some(Self::Wait),
            (b"wait", b"(J)V") => Some(Self::WaitTimeout),
            (b"wait", b"(JI)V") => Some(Self::WaitTimeoutNanos),
            (b"notify", b"()V") => Some(Self::Notify),
            (b"notifyAll", b"()V") => Some(Self::NotifyAll),
            _ => None,
        }
    }

    pub(in crate::execution) fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::Wait => (b"wait", b"()V"),
            Self::WaitTimeout => (b"wait", b"(J)V"),
            Self::WaitTimeoutNanos => (b"wait", b"(JI)V"),
            Self::Notify => (b"notify", b"()V"),
            Self::NotifyAll => (b"notifyAll", b"()V"),
        }
    }

    pub(in crate::execution) fn parameters(self) -> &'static [ValueType] {
        match self {
            Self::Wait | Self::Notify | Self::NotifyAll => &[],
            Self::WaitTimeout => &[ValueType::Long],
            Self::WaitTimeoutNanos => &[ValueType::Long, ValueType::Int],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum Op {
    Nop,
    Push(i32),
    PushLong(i64),
    PushFloat(u32),
    PushDouble(u64),
    WideConstant(u16),
    LoadConstant(u16),
    StringLiteral(usize),
    StringCall(StringCall),
    DoubleText(DoubleTextCall),
    FloatText(FloatTextCall),
    ScalarBits(ScalarBitsCall),
    BoxedIntegral(boxed_integral::Call),
    Math(MathCall),
    CurrentTimeMillis,
    SystemGc,
    NativeCall(natives::NativeId),
    ProfileCall(ProfileCallId),
    SystemCall(SystemCall),
    StringInit(StringConstructor),
    ByteIo(IoCall),
    ThrowableTraceLength,
    ThrowableTraceFrame,
    JavaThread(ThreadCall),
    ThreadInit(ThreadConstructor),
    LoadInt(usize),
    StoreInt(usize),
    LoadLong(usize),
    StoreLong(usize),
    LoadDouble(usize),
    StoreDouble(usize),
    LoadFloat(usize),
    StoreFloat(usize),
    LoadReference(usize),
    StoreReference(usize),
    Increment(usize, i32),
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Negate,
    And,
    Or,
    Xor,
    ShiftLeft,
    ShiftRight,
    UnsignedShiftRight,
    IntToByte,
    IntToChar,
    IntToShort,
    NewArray(ArrayKind),
    NewReferenceArrayConstant(u16),
    NewTypedArray(ClassId),
    NewMultiArrayConstant { index: u16, dimensions: u8 },
    NewMultiArray { class: ClassId, dimensions: u8 },
    ArrayLength,
    ArrayLoad(ArrayKind),
    ArrayStore(ArrayKind),
    ArrayCopy,
    ClassCall(ClassCall),
    AddLong,
    SubtractLong,
    MultiplyLong,
    DivideLong,
    RemainderLong,
    AndLong,
    OrLong,
    XorLong,
    ShiftLeftLong,
    ShiftRightLong,
    UnsignedShiftRightLong,
    NegateLong,
    IntToLong,
    LongToInt,
    CompareLong,
    AddFloat,
    SubtractFloat,
    MultiplyFloat,
    DivideFloat,
    RemainderFloat,
    NegateFloat,
    IntToFloat,
    LongToFloat,
    FloatToInt,
    FloatToLong,
    CompareFloat { nan_result: i32 },
    AddDouble,
    SubtractDouble,
    MultiplyDouble,
    DivideDouble,
    RemainderDouble,
    NegateDouble,
    IntToDouble,
    LongToDouble,
    FloatToDouble,
    DoubleToInt,
    DoubleToLong,
    DoubleToFloat,
    CompareDouble { nan_result: i32 },
    CompareBranch(Comparison, usize),
    ZeroBranch(Comparison, usize),
    ReferenceCompareBranch(Comparison, usize),
    NullBranch(bool, usize),
    Goto(usize),
    Switch(usize),
    ReturnInt,
    ReturnLong,
    ReturnFloat,
    ReturnDouble,
    ReturnReference,
    ReturnVoid,
    Invoke(u16),
    InvokeSpecial(u16),
    InvokeVirtual(u16),
    InvokeInterface { index: u16, count: u8, reserved: u8 },
    New(u16),
    GetField(usize, ClassId),
    PutField(usize, ClassId),
    GetStatic(usize),
    PutStatic(usize),
    MonitorEnter,
    MonitorExit,
    ObjectMonitor(ObjectMonitorCall),
    Throw,
    AllocateObject(ClassId),
    Pop,
    Duplicate,
    Duplicate2,
    DuplicateUnder { words: u8, beneath: u8 },
    Swap,
    Pop2,
    PushNull,
    Call(usize),
    SessionCall(SessionService),
    CallInstance(usize),
    InitializeClass(ClassId),
    InitializeConstants(ClassId),
    CheckCastConstant(u16),
    InstanceOfConstant(u16),
    CheckCast(ClassId),
    InstanceOf(ClassId),
    InstanceOfMissing,
    LinkageError,
}

/// Stable MIDP profile class ids (`ClassId::User`), pinned to legacy wire tags.
pub(in crate::execution) const MIDP_MEDIA_MANAGER: ClassId = ClassId::User(10);
pub(in crate::execution) const MIDP_PLAYER: ClassId = ClassId::User(11);
pub(in crate::execution) const MIDP_PCM_PLAYER: ClassId = ClassId::User(12);
pub(in crate::execution) const MIDP_PLAYER_LISTENER: ClassId = ClassId::User(13);
pub(in crate::execution) const MIDP_MEDIA_EXCEPTION: ClassId = ClassId::User(14);
pub(in crate::execution) const MIDP_CONTROLLABLE: ClassId = ClassId::User(15);
pub(in crate::execution) const MIDP_MEDIA_CONTROL: ClassId = ClassId::User(16);
pub(in crate::execution) const MIDP_VOLUME_CONTROL: ClassId = ClassId::User(17);
pub(in crate::execution) const MIDP_MIDLET: ClassId = ClassId::User(29);
pub(in crate::execution) const MIDP_MIDLET_STATE_CHANGE_EXCEPTION: ClassId = ClassId::User(30);
pub(in crate::execution) const MIDP_IMAGE: ClassId = ClassId::User(45);
pub(in crate::execution) const MIDP_GRAPHICS: ClassId = ClassId::User(46);
pub(in crate::execution) const MIDP_FONT: ClassId = ClassId::User(47);
pub(in crate::execution) const MIDP_DISPLAY: ClassId = ClassId::User(56);
pub(in crate::execution) const MIDP_DISPLAYABLE: ClassId = ClassId::User(57);
pub(in crate::execution) const MIDP_CANVAS: ClassId = ClassId::User(58);
pub(in crate::execution) const MIDP_GAME_CANVAS: ClassId = ClassId::User(59);
pub(in crate::execution) const MIDP_SCREEN: ClassId = ClassId::User(60);
pub(in crate::execution) const MIDP_FORM: ClassId = ClassId::User(61);
pub(in crate::execution) const MIDP_ITEM: ClassId = ClassId::User(62);
pub(in crate::execution) const MIDP_ITEM_STATE_LISTENER: ClassId = ClassId::User(63);
pub(in crate::execution) const MIDP_COMMAND: ClassId = ClassId::User(64);
pub(in crate::execution) const MIDP_COMMAND_LISTENER: ClassId = ClassId::User(65);
pub(in crate::execution) const MIDP_RECORD_STORE: ClassId = ClassId::User(72);
pub(in crate::execution) const MIDP_RECORD_STORE_EXCEPTION: ClassId = ClassId::User(73);
pub(in crate::execution) const MIDP_RECORD_STORE_NOT_FOUND_EXCEPTION: ClassId = ClassId::User(74);
pub(in crate::execution) const MIDP_RECORD_STORE_NOT_OPEN_EXCEPTION: ClassId = ClassId::User(75);
pub(in crate::execution) const MIDP_RECORD_STORE_FULL_EXCEPTION: ClassId = ClassId::User(76);
pub(in crate::execution) const MIDP_INVALID_RECORD_ID_EXCEPTION: ClassId = ClassId::User(77);
pub(in crate::execution) const MIDP_CONNECTION: ClassId = ClassId::User(84);
pub(in crate::execution) const MIDP_INPUT_CONNECTION: ClassId = ClassId::User(85);
pub(in crate::execution) const MIDP_OUTPUT_CONNECTION: ClassId = ClassId::User(86);
pub(in crate::execution) const MIDP_STREAM_CONNECTION: ClassId = ClassId::User(87);
pub(in crate::execution) const MIDP_CONTENT_CONNECTION: ClassId = ClassId::User(88);
pub(in crate::execution) const MIDP_HTTP_CONNECTION: ClassId = ClassId::User(89);
pub(in crate::execution) const MIDP_HTTP_CONNECTION_IMPL: ClassId = ClassId::User(90);
pub(in crate::execution) const MIDP_CONNECTOR: ClassId = ClassId::User(91);
pub(in crate::execution) const MIDP_HTTP_INPUT_STREAM: ClassId = ClassId::User(92);
pub(in crate::execution) const MIDP_CONNECTION_NOT_FOUND_EXCEPTION: ClassId = ClassId::User(94);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(in crate::execution) enum ClassId {
    BoxedByte,
    BoxedLong,
    Object,
    Runnable,
    Class,
    ClassNotFoundException,
    Math,
    InstantiationException,
    IllegalAccessException,
    Thread,
    String,
    Throwable,
    Exception,
    RuntimeException,
    Error,
    NoClassDefFoundError,
    NullPointerException,
    IllegalMonitorStateException,
    IllegalThreadStateException,
    InterruptedException,
    IntArray,
    ByteArray,
    BooleanArray,
    CharArray,
    ShortArray,
    LongArray,
    FloatArray,
    DoubleArray,
    ObjectArray,
    IndexOutOfBoundsException,
    ArrayIndexOutOfBoundsException,
    StringIndexOutOfBoundsException,
    NegativeArraySizeException,
    ArrayStoreException,
    IllegalArgumentException,
    IllegalStateException,
    ArithmeticException,
    ClassCastException,
    NumberFormatException,
    IoException,
    EofException,
    UtfDataFormatException,
    OutputStream,
    StandardOutputSink,
    InputStream,
    PackageInputStream,
    Reader,
    Writer,
    User(u16),
    TypedArray(u16),
    BoxedInteger,
    System,
    Enumeration,
    NoSuchElementException,
    Reference,
    WeakReference,
    SecurityException,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum ArrayKind {
    Int,
    Byte,
    Boolean,
    Char,
    Short,
    Long,
    Float,
    Double,
    Reference,
}

impl ArrayKind {
    pub(in crate::execution) fn of_class(class: ClassId) -> Option<Self> {
        Some(match class {
            ClassId::IntArray => Self::Int,
            ClassId::ByteArray => Self::Byte,
            ClassId::BooleanArray => Self::Boolean,
            ClassId::CharArray => Self::Char,
            ClassId::ShortArray => Self::Short,
            ClassId::LongArray => Self::Long,
            ClassId::FloatArray => Self::Float,
            ClassId::DoubleArray => Self::Double,
            ClassId::ObjectArray | ClassId::TypedArray(_) => Self::Reference,
            _ => return None,
        })
    }

    pub(in crate::execution) fn class(self) -> ClassId {
        match self {
            Self::Int => ClassId::IntArray,
            Self::Byte => ClassId::ByteArray,
            Self::Boolean => ClassId::BooleanArray,
            Self::Char => ClassId::CharArray,
            Self::Short => ClassId::ShortArray,
            Self::Long => ClassId::LongArray,
            Self::Float => ClassId::FloatArray,
            Self::Double => ClassId::DoubleArray,
            Self::Reference => ClassId::ObjectArray,
        }
    }
    pub(in crate::execution) fn stack_type(self) -> ValueType {
        match self {
            Self::Long => ValueType::Long,
            Self::Float => ValueType::Float,
            Self::Double => ValueType::Double,
            Self::Reference => ValueType::Reference(ClassId::Object),
            _ => ValueType::Int,
        }
    }

    pub(in crate::execution) fn element_bytes(self) -> usize {
        match self {
            Self::Int | Self::Float => 4,
            Self::Byte | Self::Boolean => 1,
            Self::Char | Self::Short => 2,
            Self::Long | Self::Double | Self::Reference => 8,
        }
    }

    pub(in crate::execution) fn element_limit(self, limits: MidletHeapLimits) -> usize {
        (limits.array_bytes / self.element_bytes()).min(i32::MAX as usize)
    }
}

pub(in crate::execution) fn is_array_class(class: ClassId) -> bool {
    matches!(
        class,
        ClassId::IntArray
            | ClassId::ByteArray
            | ClassId::BooleanArray
            | ClassId::CharArray
            | ClassId::ShortArray
            | ClassId::LongArray
            | ClassId::FloatArray
            | ClassId::DoubleArray
            | ClassId::ObjectArray
            | ClassId::TypedArray(_)
    )
}

// The closed bundle has one application definition context, distinct from
// VM library definitions (JVMS Second Edition Â§Â§5.3, 5.4.4).
pub(in crate::execution) fn same_runtime_package(
    environment: &ClassEnvironment,
    left: ClassId,
    right: ClassId,
) -> bool {
    if environment.is_bootstrap_class(left) != environment.is_bootstrap_class(right) {
        return false;
    }
    let package = |class| {
        environment.class(class).map(|info| {
            info.name
                .iter()
                .rposition(|byte| *byte == b'/')
                .map_or(&[][..], |end| &info.name[..end])
        })
    };
    package(left)
        .zip(package(right))
        .is_some_and(|(left, right)| left == right)
}

pub(in crate::execution) fn class_is_accessible_from(
    environment: &ClassEnvironment,
    mut target: ClassId,
    caller: ClassId,
) -> bool {
    while let Some(component) = environment.reference_component(target) {
        target = component;
    }
    environment.class(target).is_some_and(|class| {
        class.access_flags & 0x0001 != 0 || same_runtime_package(environment, target, caller)
    })
}

pub(in crate::execution) fn member_is_accessible_from(
    environment: &ClassEnvironment,
    owner: ClassId,
    access_flags: u16,
    caller: ClassId,
) -> bool {
    match access_flags & 0x0007 {
        0x0001 => true,
        0x0002 => owner == caller,
        0x0004 => {
            same_runtime_package(environment, owner, caller)
                || environment.is_class_assignable(caller, owner)
        }
        0 => same_runtime_package(environment, owner, caller),
        _ => false,
    }
}

pub(in crate::execution) fn protected_field_receiver(
    environment: &ClassEnvironment,
    field: &FieldProgram,
    caller: ClassId,
    receiver: ClassId,
) -> bool {
    field.access_flags & 4 == 0
        || same_runtime_package(environment, field.owner, caller)
        || environment.is_class_assignable(caller, field.owner)
            && environment.is_class_assignable(receiver, caller)
}

pub(in crate::execution) fn is_protected_method(flags: u16) -> bool {
    flags & 0x0007 == 0x0004
}

pub(in crate::execution) fn is_package_private_method(flags: u16) -> bool {
    flags & 0x0007 == 0
}

pub(in crate::execution) fn check_guest_method_access(
    environment: &ClassEnvironment,
    declaring_owner: ClassId,
    declaration: &MethodDeclaration,
    caller: ClassId,
    pc: usize,
) -> Result<bool, PrepareError> {
    let flags = declaration.access_flags;
    if !member_is_accessible_from(environment, declaring_owner, flags, caller) {
        return Err(error(pc, PrepareErrorKind::InvalidMethodReference));
    }
    Ok(is_protected_method(flags))
}

pub(in crate::execution) fn protected_receiver_owner(
    environment: &ClassEnvironment,
    declaring_owner: ClassId,
    symbolic_owner: ClassId,
    caller: ClassId,
) -> Option<ClassId> {
    if same_runtime_package(environment, declaring_owner, caller) {
        return Some(symbolic_owner);
    }
    if !environment.is_class_assignable(caller, declaring_owner) {
        return None;
    }

    // A cross-package protected invocation must satisfy both the symbolic
    // receiver type and the caller-subclass restriction. The hierarchy makes
    // legal intersections comparable, so the more specific class expresses
    // both checks in the call site's existing receiver constraint.
    if environment.is_class_assignable(symbolic_owner, caller) {
        Some(symbolic_owner)
    } else if environment.is_class_assignable(caller, symbolic_owner) {
        Some(caller)
    } else {
        None
    }
}
