// SPDX-License-Identifier: GPL-3.0-only
//! MIDP Form and StringItem symbolic methods and prepared synthetic frames.

use super::*;

const SCREEN_NAME: &[u8] = b"javax/microedition/lcdui/Screen";
const FORM_NAME: &[u8] = b"javax/microedition/lcdui/Form";
const ITEM_NAME: &[u8] = b"javax/microedition/lcdui/Item";
const STRING_ITEM_NAME: &[u8] = b"javax/microedition/lcdui/StringItem";

const FORM_INIT: (&[u8], &[u8]) = (b"<init>", b"(Ljava/lang/String;)V");
const STRING_ITEM_INIT: (&[u8], &[u8]) = (b"<init>", b"(Ljava/lang/String;Ljava/lang/String;)V");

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
            | Self::Get
            | Self::Delete
            | Self::DeleteAll => ClassId::Form,
            Self::StringItemInit | Self::GetText | Self::SetText => ClassId::StringItem,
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
        }
    }

    pub(super) fn parameters(self) -> &'static [ValueType] {
        use ValueType::{Int, Reference};
        match self {
            Self::FormInit => &[Reference(ClassId::String)],
            Self::StringItemInit => &[Reference(ClassId::String), Reference(ClassId::String)],
            Self::AppendItem => &[Reference(ClassId::Item)],
            Self::AppendString | Self::SetLabel | Self::SetText => &[Reference(ClassId::String)],
            Self::Insert | Self::Set => &[Int, Reference(ClassId::Item)],
            Self::Get | Self::Delete => &[Int],
            Self::Size | Self::DeleteAll | Self::GetLabel | Self::GetText | Self::GetTitle => &[],
        }
    }

    pub(super) fn result(self) -> Option<ValueType> {
        match self {
            Self::AppendItem | Self::AppendString | Self::Size => Some(ValueType::Int),
            Self::Get => Some(ValueType::Reference(ClassId::Item)),
            Self::GetLabel | Self::GetText | Self::GetTitle => {
                Some(ValueType::Reference(ClassId::String))
            }
            Self::FormInit
            | Self::StringItemInit
            | Self::Insert
            | Self::Set
            | Self::Delete
            | Self::DeleteAll
            | Self::SetLabel
            | Self::SetText => None,
        }
    }

    pub(super) fn is_constructor(self) -> bool {
        matches!(self, Self::FormInit | Self::StringItemInit)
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
            Self::FormInit
            | Self::StringItemInit
            | Self::Size
            | Self::DeleteAll
            | Self::GetLabel
            | Self::SetLabel
            | Self::GetText
            | Self::SetText
            | Self::GetTitle => false,
        }
    }
}

pub(super) fn is_class(class: ClassId) -> bool {
    matches!(
        class,
        ClassId::Screen | ClassId::Form | ClassId::Item | ClassId::StringItem
    )
}

pub(super) fn register_classes(environment: &mut ClassEnvironment) {
    for (id, name, superclass, abstract_class) in [
        (ClassId::Screen, SCREEN_NAME, ClassId::Displayable, true),
        (ClassId::Form, FORM_NAME, ClassId::Screen, false),
        (ClassId::Item, ITEM_NAME, ClassId::Object, true),
        (ClassId::StringItem, STRING_ITEM_NAME, ClassId::Item, false),
    ] {
        environment.by_name.insert(name.to_vec(), id);
        environment.bootstrap.push(ClassInfo {
            id,
            name: name.to_vec(),
            access_flags: if abstract_class { 0x0401 } else { 0x0001 },
            superclass: Some(superclass),
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: abstract_class,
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
    for &call in CALLS {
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
    } else if owner == ClassId::Form
        && declaration.name == FORM_INIT.0
        && declaration.descriptor == FORM_INIT.1
    {
        let parent = queue
            .environment
            .class(ClassId::Screen)
            .and_then(|class| {
                class
                    .methods
                    .iter()
                    .position(|method| method.name == b"<init>" && method.descriptor == b"()V")
            })
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        let parent = enqueue_builtin(ClassId::Screen, parent, queue, pc)?;
        constructor_method(Call::FormInit, parent, declaration.access_flags)
    } else if owner == ClassId::StringItem
        && declaration.name == STRING_ITEM_INIT.0
        && declaration.descriptor == STRING_ITEM_INIT.1
    {
        let parent = queue
            .environment
            .class(ClassId::Item)
            .and_then(|class| {
                class
                    .methods
                    .iter()
                    .position(|method| method.name == b"<init>" && method.descriptor == b"()V")
            })
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        let parent = enqueue_builtin(ClassId::Item, parent, queue, pc)?;
        constructor_method(Call::StringItemInit, parent, declaration.access_flags)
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
                    && !call.is_constructor()
            })
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        call_method(call, declaration.access_flags)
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
