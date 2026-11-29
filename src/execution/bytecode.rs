// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Comparison {
    Equal,
    NotEqual,
    Less,
    GreaterOrEqual,
    Greater,
    LessOrEqual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DoubleTextCall {
    ParseDouble,
    ToString,
}

impl DoubleTextCall {
    pub(super) fn resolve(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<Self> {
        match (owner, name, descriptor) {
            (DOUBLE_CLASS_NAME, b"parseDouble", b"(Ljava/lang/String;)D") => {
                Some(Self::ParseDouble)
            }
            (DOUBLE_CLASS_NAME, b"toString", b"(D)Ljava/lang/String;")
            | (b"java/lang/String", b"valueOf", b"(D)Ljava/lang/String;") => Some(Self::ToString),
            _ => None,
        }
    }

    pub(super) fn parameters(self) -> &'static [ValueType] {
        match self {
            Self::ParseDouble => &[ValueType::Reference(ClassId::String)],
            Self::ToString => &[ValueType::Double],
        }
    }

    pub(super) fn result(self) -> ValueType {
        match self {
            Self::ParseDouble => ValueType::Double,
            Self::ToString => ValueType::Reference(ClassId::String),
        }
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        match self {
            Self::ParseDouble => matches!(
                class,
                ClassId::NullPointerException | ClassId::NumberFormatException
            ),
            Self::ToString => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FloatTextCall {
    ToString,
}

impl FloatTextCall {
    pub(super) fn resolve(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<Self> {
        match (owner, name, descriptor) {
            (FLOAT_CLASS_NAME, b"toString", b"(F)Ljava/lang/String;")
            | (b"java/lang/String", b"valueOf", b"(F)Ljava/lang/String;") => Some(Self::ToString),
            _ => None,
        }
    }

    pub(super) fn parameters(self) -> &'static [ValueType] {
        match self {
            Self::ToString => &[ValueType::Float],
        }
    }

    pub(super) fn result(self) -> ValueType {
        match self {
            Self::ToString => ValueType::Reference(ClassId::String),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ScalarBitsCall {
    FloatToIntBits,
    IntBitsToFloat,
    DoubleToLongBits,
    LongBitsToDouble,
}

impl ScalarBitsCall {
    pub(super) fn resolve(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<Self> {
        match (owner, name, descriptor) {
            (FLOAT_CLASS_NAME, b"floatToIntBits", b"(F)I") => Some(Self::FloatToIntBits),
            (FLOAT_CLASS_NAME, b"intBitsToFloat", b"(I)F") => Some(Self::IntBitsToFloat),
            (DOUBLE_CLASS_NAME, b"doubleToLongBits", b"(D)J") => Some(Self::DoubleToLongBits),
            (DOUBLE_CLASS_NAME, b"longBitsToDouble", b"(J)D") => Some(Self::LongBitsToDouble),
            _ => None,
        }
    }

    pub(super) fn parameter(self) -> ValueType {
        match self {
            Self::FloatToIntBits => ValueType::Float,
            Self::IntBitsToFloat => ValueType::Int,
            Self::DoubleToLongBits => ValueType::Double,
            Self::LongBitsToDouble => ValueType::Long,
        }
    }

    pub(super) fn result(self) -> ValueType {
        match self {
            Self::FloatToIntBits => ValueType::Int,
            Self::IntBitsToFloat => ValueType::Float,
            Self::DoubleToLongBits => ValueType::Long,
            Self::LongBitsToDouble => ValueType::Double,
        }
    }

    pub(super) fn uses_float(self) -> bool {
        matches!(self, Self::FloatToIntBits | Self::IntBitsToFloat)
    }

    pub(super) fn uses_double(self) -> bool {
        matches!(self, Self::DoubleToLongBits | Self::LongBitsToDouble)
    }
}

impl Comparison {
    pub(super) fn test(self, lhs: i32, rhs: i32) -> bool {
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
pub(super) enum ObjectMonitorCall {
    Wait,
    WaitTimeout,
    WaitTimeoutNanos,
    Notify,
    NotifyAll,
}

impl ObjectMonitorCall {
    pub(super) fn resolve(name: &[u8], descriptor: &[u8]) -> Option<Self> {
        match (name, descriptor) {
            (b"wait", b"()V") => Some(Self::Wait),
            (b"wait", b"(J)V") => Some(Self::WaitTimeout),
            (b"wait", b"(JI)V") => Some(Self::WaitTimeoutNanos),
            (b"notify", b"()V") => Some(Self::Notify),
            (b"notifyAll", b"()V") => Some(Self::NotifyAll),
            _ => None,
        }
    }

    pub(super) fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::Wait => (b"wait", b"()V"),
            Self::WaitTimeout => (b"wait", b"(J)V"),
            Self::WaitTimeoutNanos => (b"wait", b"(JI)V"),
            Self::Notify => (b"notify", b"()V"),
            Self::NotifyAll => (b"notifyAll", b"()V"),
        }
    }

    pub(super) fn parameters(self) -> &'static [ValueType] {
        match self {
            Self::Wait | Self::Notify | Self::NotifyAll => &[],
            Self::WaitTimeout => &[ValueType::Long],
            Self::WaitTimeoutNanos => &[ValueType::Long, ValueType::Int],
        }
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        match class {
            ClassId::NullPointerException | ClassId::IllegalMonitorStateException => true,
            ClassId::InterruptedException => {
                matches!(
                    self,
                    Self::Wait | Self::WaitTimeout | Self::WaitTimeoutNanos
                )
            }
            ClassId::IllegalArgumentException => {
                matches!(self, Self::WaitTimeout | Self::WaitTimeoutNanos)
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Op {
    Nop,
    Push(i32),
    PushLong(i64),
    PushFloat(u32),
    PushDouble(u64),
    WideConstant(u16),
    LoadConstant(u16),
    StringLiteral(usize),
    StringCall(StringCall),
    StringBuffer(string_buffer::Call),
    Random(random::Primitive),
    RandomBoundCheck,
    DoubleText(DoubleTextCall),
    FloatText(FloatTextCall),
    ScalarBits(ScalarBitsCall),
    BoxedIntegral(boxed_integral::Call),
    Math(MathCall),
    CurrentTimeMillis,
    SystemGc,
    NativeCall(natives::NativeId),
    SystemCall(SystemCall),
    StringInit(StringConstructor),
    StringBufferInit(string_buffer::Constructor),
    Vector(vector::Call),
    VectorInit,
    Hashtable(hashtable::Action),
    CommandCall(CommandCall),
    CommandInit(CommandConstructor),
    ByteIo(IoCall),
    HttpCall(http_connection::Call),
    ByteIoInit(IoMethod),
    ByteInputInit(byte_input::Constructor),
    DataInputDecode(data_input::Decode),
    DataOutputEncode(data_output::Encode),
    PrintEncode(print_stream::Encoding),
    ThrowableTraceLength,
    ThrowableTraceFrame,
    JavaThread(ThreadCall),
    ThreadInit(ThreadConstructor),
    GameCanvas(GameCanvasCall),
    GameCanvasInit,
    LayerSprite(LayerSpriteCall),
    LayerSpriteInit(LayerSpriteInit),
    Form(form_binding::Call),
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
    Lcdui(LcduiCall),
    RmsCall(RmsCall),
    RmsEnumeration(rms_enumeration::Call),
    ClassCall(ClassCall),
    TimerCall(timer::Call),
    Media(media::Call),
    TimerPoll,
    TimerFinish,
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
    MidletNotify(MidletNotification, ClassId),
    MidletAppProperty(ClassId),
    SetBacklight(usize),
    MidletPlatformRequest(ClassId),
    CallInstance(usize),
    InitializeClass(ClassId),
    InitializeConstants(ClassId),
    CheckCastConstant(u16),
    InstanceOfConstant(u16),
    CheckCast(ClassId),
    InstanceOf(ClassId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum ClassId {
    BoxedByte,
    BoxedLong,
    Object,
    Runnable,
    Class,
    ClassNotFoundException,
    Math,
    InstantiationException,
    IllegalAccessException,
    Timer,
    TimerTask,
    MediaManager,
    Player,
    PcmPlayer,
    PlayerListener,
    MediaException,
    Controllable,
    MediaControl,
    VolumeControl,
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
    Midlet,
    MidletStateChangeException,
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
    Image,
    Graphics,
    Font,
    IllegalArgumentException,
    IllegalStateException,
    ArithmeticException,
    ClassCastException,
    NumberFormatException,
    IoException,
    EofException,
    UtfDataFormatException,
    Display,
    Displayable,
    Canvas,
    GameCanvas,
    Layer,
    Sprite,
    Screen,
    Form,
    Item,
    StringItem,
    TextField,
    ChoiceGroup,
    List,
    Choice,
    Alert,
    AlertType,
    ItemStateListener,
    Command,
    CommandListener,
    OutputStream,
    ByteArrayOutputStream,
    InputStream,
    ByteArrayInputStream,
    PackageInputStream,
    Reader,
    InputStreamReader,
    Writer,
    DataInput,
    DataInputStream,
    DataOutput,
    DataOutputStream,
    RecordStore,
    RecordStoreException,
    RecordStoreNotFoundException,
    RecordStoreNotOpenException,
    RecordStoreFullException,
    InvalidRecordIdException,
    RecordEnumeration,
    RecordEnumerationImpl,
    RecordFilter,
    RecordComparator,
    User(u16),
    TypedArray(u16),
    StringBuffer,
    BoxedInteger,
    PrintStream,
    System,
    Random,
    Enumeration,
    NoSuchElementException,
    Vector,
    Reference,
    WeakReference,
    Stack,
    EmptyStackException,
    VectorEnumeration,
    Hashtable,
    Connection,
    InputConnection,
    OutputConnection,
    StreamConnection,
    ContentConnection,
    HttpConnection,
    HttpConnectionImpl,
    Connector,
    HttpInputStream,
    SecurityException,
    ConnectionNotFoundException,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ArrayKind {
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
    pub(super) fn of_class(class: ClassId) -> Option<Self> {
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

    pub(super) fn class(self) -> ClassId {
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
    pub(super) fn stack_type(self) -> ValueType {
        match self {
            Self::Long => ValueType::Long,
            Self::Float => ValueType::Float,
            Self::Double => ValueType::Double,
            Self::Reference => ValueType::Reference(ClassId::Object),
            _ => ValueType::Int,
        }
    }

    pub(super) fn element_bytes(self) -> usize {
        match self {
            Self::Int | Self::Float => 4,
            Self::Byte | Self::Boolean => 1,
            Self::Char | Self::Short => 2,
            Self::Long | Self::Double | Self::Reference => 8,
        }
    }

    pub(super) fn element_limit(self, object_record_limit: usize) -> usize {
        if self == Self::Byte
            && matches!(
                object_record_limit,
                EXPANDED_MIDLET_HEAP_OBJECT_RECORDS | LARGE_MIDLET_HEAP_OBJECT_RECORDS
            )
        {
            MAX_ARRAY_PAYLOAD_BYTES
        } else {
            MAX_ARRAY_ELEMENTS
        }
    }
}

pub(super) fn is_array_class(class: ClassId) -> bool {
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

pub(super) fn is_reference_array_class(class: ClassId) -> bool {
    matches!(class, ClassId::ObjectArray | ClassId::TypedArray(_))
}

pub(super) fn is_array_exception(class: ClassId) -> bool {
    matches!(
        class,
        ClassId::IndexOutOfBoundsException
            | ClassId::ArrayIndexOutOfBoundsException
            | ClassId::NegativeArraySizeException
            | ClassId::ArrayStoreException
    )
}

// The closed bundle has one application definition context, distinct from
// VM library definitions (JVMS Second Edition Â§Â§5.3, 5.4.4).
pub(super) fn same_runtime_package(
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

pub(super) fn class_is_accessible_from(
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

pub(super) fn member_is_accessible_from(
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

pub(super) fn protected_field_receiver(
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

pub(super) fn is_protected_method(flags: u16) -> bool {
    flags & 0x0007 == 0x0004
}

pub(super) fn is_package_private_method(flags: u16) -> bool {
    flags & 0x0007 == 0
}

pub(super) fn check_guest_method_access(
    environment: &ClassEnvironment,
    declaring_owner: ClassId,
    declaration: &MethodDeclaration,
    caller: ClassId,
    pc: usize,
) -> Result<bool, PrepareError> {
    let flags = declaration.access_flags;
    let canvas_default = declaring_owner == ClassId::Canvas
        && flags & 0x0400 == 0
        && ui::is_canvas_callback((&declaration.name, &declaration.descriptor));
    if !matches!(
        declaring_owner,
        ClassId::User(_) | ClassId::PrintStream | ClassId::Hashtable
    ) && !canvas_default
    {
        reject_protected_guest_call(flags, pc)?;
    }
    if !member_is_accessible_from(environment, declaring_owner, flags, caller) {
        return Err(error(pc, PrepareErrorKind::InvalidMethodReference));
    }
    Ok(is_protected_method(flags))
}

pub(super) fn protected_receiver_owner(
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
