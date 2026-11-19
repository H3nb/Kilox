// SPDX-License-Identifier: GPL-3.0-only
//! MIDP Form and item declarations and their prepared synthetic frames.

use super::*;

const SCREEN_NAME: &[u8] = b"javax/microedition/lcdui/Screen";
const FORM_NAME: &[u8] = b"javax/microedition/lcdui/Form";
const ITEM_NAME: &[u8] = b"javax/microedition/lcdui/Item";
const STRING_ITEM_NAME: &[u8] = b"javax/microedition/lcdui/StringItem";
const TEXT_FIELD_NAME: &[u8] = b"javax/microedition/lcdui/TextField";
const ITEM_STATE_LISTENER_NAME: &[u8] = b"javax/microedition/lcdui/ItemStateListener";

const FORM_INIT: (&[u8], &[u8]) = (b"<init>", b"(Ljava/lang/String;)V");
const STRING_ITEM_INIT: (&[u8], &[u8]) = (b"<init>", b"(Ljava/lang/String;Ljava/lang/String;)V");
const TEXT_FIELD_INIT: (&[u8], &[u8]) = (b"<init>", b"(Ljava/lang/String;Ljava/lang/String;II)V");
pub(super) const ITEM_STATE_CHANGED: (&[u8], &[u8]) =
    (b"itemStateChanged", b"(Ljavax/microedition/lcdui/Item;)V");

const CALLS: &[Call] = &[
    Call::FormInit,
    Call::StringItemInit,
    Call::AppendItem,
    Call::AppendString,
    Call::Insert,
    Call::Set,
    Call::Size,
    Call::Get,
    Call::Delete,
    Call::DeleteAll,
    Call::GetLabel,
    Call::SetLabel,
    Call::GetText,
    Call::SetText,
    Call::GetTitle,
    Call::TextFieldInit,
    Call::GetString,
    Call::SetString,
    Call::GetMaxSize,
    Call::SetMaxSize,
    Call::TextSize,
    Call::GetConstraints,
    Call::SetConstraints,
    Call::SetItemStateListener,
];

pub(super) const METHOD_ALLOWANCE: usize = CALLS.len() + 2;

pub(super) fn resumable_frame(method: &MethodProgram) -> bool {
    !method.constructor
        && method
            .instructions
            .iter()
            .any(|instruction| matches!(instruction.op, Op::Form(_)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Call {
    FormInit,
    StringItemInit,
    AppendItem,
    AppendString,
    Insert,
    Set,
    Size,
    Get,
    Delete,
    DeleteAll,
    GetLabel,
    SetLabel,
    GetText,
    SetText,
    GetTitle,
    TextFieldInit,
    GetString,
    SetString,
    GetMaxSize,
    SetMaxSize,
    TextSize,
    GetConstraints,
    SetConstraints,
    SetItemStateListener,
}

impl Call {
    pub(super) fn owner(self) -> ClassId {
        match self {
            Self::FormInit
            | Self::AppendItem
            | Self::AppendString
            | Self::Insert
            | Self::Set
            | Self::Size
            | Self::SetItemStateListener
            | Self::Get
            | Self::Delete
            | Self::DeleteAll => ClassId::Form,
            Self::StringItemInit | Self::GetText | Self::SetText => ClassId::StringItem,
            Self::TextFieldInit
            | Self::GetString
            | Self::SetString
            | Self::GetMaxSize
            | Self::SetMaxSize
            | Self::TextSize
            | Self::GetConstraints
            | Self::SetConstraints => ClassId::TextField,
            Self::GetLabel | Self::SetLabel => ClassId::Item,
            Self::GetTitle => ClassId::Displayable,
        }
    }

    pub(super) fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::FormInit => FORM_INIT,
            Self::StringItemInit => STRING_ITEM_INIT,
            Self::AppendItem => (b"append", b"(Ljavax/microedition/lcdui/Item;)I"),
            Self::AppendString => (b"append", b"(Ljava/lang/String;)I"),
            Self::Insert => (b"insert", b"(ILjavax/microedition/lcdui/Item;)V"),
            Self::Set => (b"set", b"(ILjavax/microedition/lcdui/Item;)V"),
            Self::Size => (b"size", b"()I"),
            Self::Get => (b"get", b"(I)Ljavax/microedition/lcdui/Item;"),
            Self::Delete => (b"delete", b"(I)V"),
            Self::DeleteAll => (b"deleteAll", b"()V"),
            Self::GetLabel => (b"getLabel", b"()Ljava/lang/String;"),
            Self::SetLabel => (b"setLabel", b"(Ljava/lang/String;)V"),
            Self::GetText => (b"getText", b"()Ljava/lang/String;"),
            Self::SetText => (b"setText", b"(Ljava/lang/String;)V"),
            Self::GetTitle => (b"getTitle", b"()Ljava/lang/String;"),
            Self::TextFieldInit => TEXT_FIELD_INIT,
            Self::GetString => (b"getString", b"()Ljava/lang/String;"),
            Self::SetString => (b"setString", b"(Ljava/lang/String;)V"),
            Self::GetMaxSize => (b"getMaxSize", b"()I"),
            Self::SetMaxSize => (b"setMaxSize", b"(I)I"),
            Self::TextSize => (b"size", b"()I"),
            Self::GetConstraints => (b"getConstraints", b"()I"),
            Self::SetConstraints => (b"setConstraints", b"(I)V"),
            Self::SetItemStateListener => (
                b"setItemStateListener",
                b"(Ljavax/microedition/lcdui/ItemStateListener;)V",
            ),
        }
    }

    pub(super) fn parameters(self) -> &'static [ValueType] {
        use ValueType::{Int, Reference};
        match self {
            Self::FormInit => &[Reference(ClassId::String)],
            Self::StringItemInit => &[Reference(ClassId::String), Reference(ClassId::String)],
            Self::TextFieldInit => &[
                Reference(ClassId::String),
                Reference(ClassId::String),
                Int,
                Int,
            ],
            Self::AppendItem => &[Reference(ClassId::Item)],
            Self::AppendString | Self::SetLabel | Self::SetText | Self::SetString => {
                &[Reference(ClassId::String)]
            }
            Self::Insert | Self::Set => &[Int, Reference(ClassId::Item)],
            Self::SetMaxSize | Self::SetConstraints => &[Int],
            Self::SetItemStateListener => &[Reference(ClassId::ItemStateListener)],
            Self::Get | Self::Delete => &[Int],
            Self::Size
            | Self::DeleteAll
            | Self::GetLabel
            | Self::GetText
            | Self::GetTitle
            | Self::GetString
            | Self::GetMaxSize
            | Self::TextSize
            | Self::GetConstraints => &[],
        }
    }

    pub(super) fn result(self) -> Option<ValueType> {
        match self {
            Self::AppendItem | Self::AppendString | Self::Size => Some(ValueType::Int),
            Self::Get => Some(ValueType::Reference(ClassId::Item)),
            Self::GetLabel | Self::GetText | Self::GetTitle | Self::GetString => {
                Some(ValueType::Reference(ClassId::String))
            }
            Self::GetMaxSize | Self::SetMaxSize | Self::TextSize | Self::GetConstraints => {
                Some(ValueType::Int)
            }
            Self::FormInit
            | Self::StringItemInit
            | Self::TextFieldInit
            | Self::Insert
            | Self::Set
            | Self::Delete
            | Self::DeleteAll
            | Self::SetLabel
            | Self::SetText
            | Self::SetString
            | Self::SetConstraints
            | Self::SetItemStateListener => None,
        }
    }

    pub(super) fn is_constructor(self) -> bool {
        matches!(
            self,
            Self::FormInit | Self::StringItemInit | Self::TextFieldInit
        )
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        match self {
            Self::AppendItem => matches!(
                class,
                ClassId::NullPointerException | ClassId::IllegalStateException
            ),
            Self::AppendString => class == ClassId::NullPointerException,
            Self::Insert | Self::Set => matches!(
                class,
                ClassId::IndexOutOfBoundsException
                    | ClassId::NullPointerException
                    | ClassId::IllegalStateException
            ),
            Self::Get | Self::Delete => class == ClassId::IndexOutOfBoundsException,
            Self::TextFieldInit | Self::SetString | Self::SetMaxSize | Self::SetConstraints => {
                class == ClassId::IllegalArgumentException
            }
            Self::FormInit
            | Self::StringItemInit
            | Self::Size
            | Self::DeleteAll
            | Self::GetLabel
            | Self::SetLabel
            | Self::GetText
            | Self::SetText
            | Self::GetTitle
            | Self::GetString
            | Self::GetMaxSize
            | Self::TextSize
            | Self::GetConstraints
            | Self::SetItemStateListener => false,
        }
    }
}

pub(super) fn is_class(class: ClassId) -> bool {
    matches!(
        class,
        ClassId::Screen
            | ClassId::Form
            | ClassId::Item
            | ClassId::StringItem
            | ClassId::TextField
            | ClassId::ItemStateListener
    )
}

pub(super) fn register_classes(environment: &mut ClassEnvironment, text_fields: bool) {
    for (id, name, superclass, access_flags) in [
        (ClassId::Screen, SCREEN_NAME, ClassId::Displayable, 0x0401),
        (ClassId::Form, FORM_NAME, ClassId::Screen, 0x0001),
        (ClassId::Item, ITEM_NAME, ClassId::Object, 0x0401),
        (ClassId::StringItem, STRING_ITEM_NAME, ClassId::Item, 0x0001),
        (ClassId::TextField, TEXT_FIELD_NAME, ClassId::Item, 0x0001),
        (
            ClassId::ItemStateListener,
            ITEM_STATE_LISTENER_NAME,
            ClassId::Object,
            0x0601,
        ),
    ] {
        if !text_fields && matches!(id, ClassId::TextField | ClassId::ItemStateListener) {
            continue;
        }
        environment.by_name.insert(name.to_vec(), id);
        environment.bootstrap.push(ClassInfo {
            id,
            name: name.to_vec(),
            access_flags,
            superclass: Some(superclass),
            interfaces: Vec::new(),
            is_interface: access_flags & 0x0200 != 0,
            is_abstract: access_flags & 0x0400 != 0,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        });
    }
}

pub(super) fn register_methods(environment: &mut ClassEnvironment) {
    if environment.class(ClassId::Form).is_none()
        || environment.class(ClassId::StringItem).is_none()
    {
        return;
    }
    for (owner, name, descriptor, access_flags) in [
        (
            ClassId::Screen,
            b"<init>".as_slice(),
            b"()V".as_slice(),
            0x0004,
        ),
        (ClassId::Item, b"<init>", b"()V", 0x0004),
    ] {
        declare(environment, owner, name, descriptor, access_flags);
    }
    if environment.class(ClassId::ItemStateListener).is_some() {
        declare(
            environment,
            ClassId::ItemStateListener,
            ITEM_STATE_CHANGED.0,
            ITEM_STATE_CHANGED.1,
            0x0401,
        );
    }
    for &call in CALLS {
        if environment.class(call.owner()).is_none()
            || call == Call::SetItemStateListener
                && environment.class(ClassId::ItemStateListener).is_none()
        {
            continue;
        }
        let (name, descriptor) = call.signature();
        declare(environment, call.owner(), name, descriptor, 0x0001);
    }
}

fn declare(
    environment: &mut ClassEnvironment,
    owner: ClassId,
    name: &[u8],
    descriptor: &[u8],
    access_flags: u16,
) {
    environment
        .class_mut(owner)
        .expect("Form binding class")
        .methods
        .push(MethodDeclaration {
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            access_flags,
            program_method: None,
        });
}

pub(super) fn enqueue_builtin(
    owner: ClassId,
    index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let declaration = queue
        .environment
        .class(owner)
        .and_then(|class| class.methods.get(index))
        .cloned()
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if declaration.access_flags & 0x0400 != 0 {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
    }
    if let Some(id) = declaration.program_method {
        return Ok(id);
    }

    let method = if declaration.name == b"<init>" && declaration.descriptor == b"()V" {
        let parent = match owner {
            ClassId::Screen => {
                let index = queue
                    .environment
                    .class(ClassId::Displayable)
                    .and_then(|class| {
                        class.methods.iter().position(|method| {
                            method.name == b"<init>" && method.descriptor == b"()V"
                        })
                    })
                    .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
                ui::enqueue_builtin(ClassId::Displayable, index, queue, pc)?
            }
            ClassId::Item => 1,
            _ => return Err(error(pc, PrepareErrorKind::UnresolvedMethod)),
        };
        let mut method = bootstrap_super_constructor(owner, parent);
        method.access_flags = declaration.access_flags;
        method
    } else {
        let call = CALLS
            .iter()
            .copied()
            .find(|call| {
                call.owner() == owner
                    && call.signature()
                        == (
                            declaration.name.as_slice(),
                            declaration.descriptor.as_slice(),
                        )
            })
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        if call.is_constructor() {
            let parent_owner = match call {
                Call::FormInit => ClassId::Screen,
                Call::StringItemInit | Call::TextFieldInit => ClassId::Item,
                _ => unreachable!("non-constructor Form call"),
            };
            let parent = queue
                .environment
                .class(parent_owner)
                .and_then(|class| {
                    class
                        .methods
                        .iter()
                        .position(|method| method.name == b"<init>" && method.descriptor == b"()V")
                })
                .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
            let parent = enqueue_builtin(parent_owner, parent, queue, pc)?;
            constructor_method(call, parent, declaration.access_flags)
        } else {
            call_method(call, declaration.access_flags)
        }
    };

    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue.methods.push(Some(method));
    queue
        .environment
        .class_mut(owner)
        .expect("Form binding owner")
        .methods[index]
        .program_method = Some(id);
    Ok(id)
}

fn constructor_method(call: Call, parent: usize, access_flags: u16) -> MethodProgram {
    let parameters = call.parameters();
    let mut instructions = vec![
        Instruction {
            pc: 0,
            op: Op::LoadReference(0),
        },
        Instruction {
            pc: 1,
            op: Op::Call(parent),
        },
        Instruction {
            pc: 2,
            op: Op::LoadReference(0),
        },
    ];
    let mut local = 1;
    for &parameter in parameters {
        instructions.push(Instruction {
            pc: instructions.len(),
            op: load_op(parameter, local),
        });
        local += parameter.local_slots();
    }
    instructions.push(Instruction {
        pc: instructions.len(),
        op: Op::Form(call),
    });
    instructions.push(Instruction {
        pc: instructions.len(),
        op: Op::ReturnVoid,
    });
    MethodProgram {
        code_len: instructions.len(),
        instructions,
        max_stack: local,
        max_locals: local,
        parameters: parameters.to_vec(),
        return_type: ReturnType::Void,
        owner: call.owner(),
        access_flags,
        is_static: false,
        constructor: true,
        name: b"<init>".to_vec(),
        descriptor: call.signature().1.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}

fn call_method(call: Call, access_flags: u16) -> MethodProgram {
    let (name, descriptor) = call.signature();
    let parameters = call.parameters();
    let mut instructions = vec![Instruction {
        pc: 0,
        op: Op::LoadReference(0),
    }];
    let mut local = 1;
    for &parameter in parameters {
        instructions.push(Instruction {
            pc: instructions.len(),
            op: load_op(parameter, local),
        });
        local += parameter.local_slots();
    }
    instructions.push(Instruction {
        pc: instructions.len(),
        op: Op::Form(call),
    });
    let result = call.result();
    instructions.push(Instruction {
        pc: instructions.len(),
        op: match result {
            None => Op::ReturnVoid,
            Some(ValueType::Int) => Op::ReturnInt,
            Some(ValueType::Reference(_)) => Op::ReturnReference,
            Some(ValueType::Long | ValueType::Float) => unreachable!("Form result"),
        },
    });
    MethodProgram {
        code_len: instructions.len(),
        instructions,
        max_stack: local,
        max_locals: local,
        parameters: parameters.to_vec(),
        return_type: match result {
            None => ReturnType::Void,
            Some(ValueType::Int) => ReturnType::Int,
            Some(ValueType::Reference(class)) => ReturnType::Reference(class),
            Some(ValueType::Long | ValueType::Float) => unreachable!("Form result"),
        },
        owner: call.owner(),
        access_flags,
        is_static: false,
        constructor: false,
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}

fn load_op(value_type: ValueType, local: usize) -> Op {
    match value_type {
        ValueType::Int => Op::LoadInt(local),
        ValueType::Reference(_) => Op::LoadReference(local),
        ValueType::Long | ValueType::Float => unreachable!("Form parameter"),
    }
}
