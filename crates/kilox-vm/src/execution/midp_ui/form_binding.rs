// SPDX-License-Identifier: GPL-3.0-only
//! MIDP Form and item declarations and their prepared synthetic frames.

use super::ui;
use crate::execution::vm::MidpClass;
use crate::execution::vm::{
    bootstrap_super_constructor, error, parse_reference_descriptor_in, rebuild_instance_layouts,
    BundleMethodQueue, ClassEnvironment, ClassId, ClassInfo, FieldProgram, Instruction,
    MethodDeclaration, MethodProgram, MidpCall, Op, PrepareError, PrepareErrorKind, ReturnType,
    ValueType,
};

const SCREEN_NAME: &[u8] = b"javax/microedition/lcdui/Screen";
const FORM_NAME: &[u8] = b"javax/microedition/lcdui/Form";
const ITEM_NAME: &[u8] = b"javax/microedition/lcdui/Item";
const ITEM_STATE_LISTENER_NAME: &[u8] = b"javax/microedition/lcdui/ItemStateListener";

const FORM_INIT: (&[u8], &[u8]) = (b"<init>", b"(Ljava/lang/String;)V");
pub(in crate::execution) const ITEM_STATE_CHANGED: (&[u8], &[u8]) =
    (b"itemStateChanged", b"(Ljavax/microedition/lcdui/Item;)V");

const CALLS: &[Call] = &[
    Call::FormInit,
    Call::FormInitItems,
    Call::AppendItem,
    Call::AppendString,
    Call::AppendImage,
    Call::Insert,
    Call::Set,
    Call::Size,
    Call::Get,
    Call::Delete,
    Call::DeleteAll,
    Call::GetLabel,
    Call::SetLabel,
    Call::ItemGetLayout,
    Call::ItemSetLayout,
    Call::ItemSetPreferredSize,
    Call::ItemGetPreferredWidth,
    Call::ItemGetPreferredHeight,
    Call::ItemGetMinimumWidth,
    Call::ItemGetMinimumHeight,
    Call::ItemAddCommand,
    Call::ItemRemoveCommand,
    Call::ItemSetDefaultCommand,
    Call::SetItemCommandListener,
    Call::ItemNotifyStateChanged,
    Call::SetItemStateListener,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum Call {
    FormInit,
    FormInitItems,
    AppendItem,
    AppendString,
    AppendImage,
    Insert,
    Set,
    Size,
    Get,
    Delete,
    DeleteAll,
    GetLabel,
    SetLabel,
    ItemGetLayout,
    ItemSetLayout,
    ItemSetPreferredSize,
    ItemGetPreferredWidth,
    ItemGetPreferredHeight,
    ItemGetMinimumWidth,
    ItemGetMinimumHeight,
    ItemAddCommand,
    ItemRemoveCommand,
    ItemSetDefaultCommand,
    SetItemCommandListener,
    ItemNotifyStateChanged,
    SetItemStateListener,
}

impl Call {
    pub(in crate::execution) fn owner(self, environment: &ClassEnvironment) -> ClassId {
        match self {
            Self::FormInit
            | Self::FormInitItems
            | Self::AppendItem
            | Self::AppendString
            | Self::AppendImage
            | Self::Insert
            | Self::Set
            | Self::Size
            | Self::SetItemStateListener
            | Self::Get
            | Self::Delete
            | Self::DeleteAll => environment.midp_id(MidpClass::Form),
            Self::GetLabel
            | Self::SetLabel
            | Self::ItemGetLayout
            | Self::ItemSetLayout
            | Self::ItemSetPreferredSize
            | Self::ItemGetPreferredWidth
            | Self::ItemGetPreferredHeight
            | Self::ItemGetMinimumWidth
            | Self::ItemGetMinimumHeight
            | Self::ItemAddCommand
            | Self::ItemRemoveCommand
            | Self::ItemSetDefaultCommand
            | Self::SetItemCommandListener
            | Self::ItemNotifyStateChanged => environment.midp_id(MidpClass::Item),
        }
    }

    pub(in crate::execution) fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::FormInit => FORM_INIT,
            Self::FormInitItems => (
                b"<init>",
                b"(Ljava/lang/String;[Ljavax/microedition/lcdui/Item;)V",
            ),
            Self::AppendItem => (b"append", b"(Ljavax/microedition/lcdui/Item;)I"),
            Self::AppendString => (b"append", b"(Ljava/lang/String;)I"),
            Self::AppendImage => (b"append", b"(Ljavax/microedition/lcdui/Image;)I"),
            Self::Insert => (b"insert", b"(ILjavax/microedition/lcdui/Item;)V"),
            Self::Set => (b"set", b"(ILjavax/microedition/lcdui/Item;)V"),
            Self::Size => (b"size", b"()I"),
            Self::Get => (b"get", b"(I)Ljavax/microedition/lcdui/Item;"),
            Self::Delete => (b"delete", b"(I)V"),
            Self::DeleteAll => (b"deleteAll", b"()V"),
            Self::GetLabel => (b"getLabel", b"()Ljava/lang/String;"),
            Self::SetLabel => (b"setLabel", b"(Ljava/lang/String;)V"),
            Self::ItemGetLayout => (b"getLayout", b"()I"),
            Self::ItemSetLayout => (b"setLayout", b"(I)V"),
            Self::ItemSetPreferredSize => (b"setPreferredSize", b"(II)V"),
            Self::ItemGetPreferredWidth => (b"getPreferredWidth", b"()I"),
            Self::ItemGetPreferredHeight => (b"getPreferredHeight", b"()I"),
            Self::ItemGetMinimumWidth => (b"getMinimumWidth", b"()I"),
            Self::ItemGetMinimumHeight => (b"getMinimumHeight", b"()I"),
            Self::ItemAddCommand => (b"addCommand", b"(Ljavax/microedition/lcdui/Command;)V"),
            Self::ItemRemoveCommand => (b"removeCommand", b"(Ljavax/microedition/lcdui/Command;)V"),
            Self::ItemSetDefaultCommand => (
                b"setDefaultCommand",
                b"(Ljavax/microedition/lcdui/Command;)V",
            ),
            Self::SetItemCommandListener => (
                b"setItemCommandListener",
                b"(Ljavax/microedition/lcdui/ItemCommandListener;)V",
            ),
            Self::ItemNotifyStateChanged => (b"notifyStateChanged", b"()V"),
            Self::SetItemStateListener => (
                b"setItemStateListener",
                b"(Ljavax/microedition/lcdui/ItemStateListener;)V",
            ),
        }
    }

    pub(in crate::execution) fn parameters(
        self,
        environment: &ClassEnvironment,
    ) -> Option<Vec<ValueType>> {
        parse_reference_descriptor_in(self.signature().1, environment)
            .map(|(parameters, _)| parameters)
    }

    pub(in crate::execution) fn result(self, environment: &ClassEnvironment) -> Option<ValueType> {
        match self {
            Self::AppendItem
            | Self::AppendString
            | Self::AppendImage
            | Self::Size
            | Self::ItemGetLayout
            | Self::ItemGetPreferredWidth
            | Self::ItemGetPreferredHeight
            | Self::ItemGetMinimumWidth
            | Self::ItemGetMinimumHeight => Some(ValueType::Int),
            Self::Get => Some(ValueType::Reference(environment.midp_id(MidpClass::Item))),
            Self::GetLabel => Some(ValueType::Reference(ClassId::String)),
            Self::FormInit
            | Self::FormInitItems
            | Self::Insert
            | Self::Set
            | Self::Delete
            | Self::DeleteAll
            | Self::SetLabel
            | Self::ItemSetLayout
            | Self::ItemSetPreferredSize
            | Self::ItemAddCommand
            | Self::ItemRemoveCommand
            | Self::ItemSetDefaultCommand
            | Self::SetItemCommandListener
            | Self::ItemNotifyStateChanged
            | Self::SetItemStateListener => None,
        }
    }

    pub(in crate::execution) fn belongs_to(
        self,
        owner: ClassId,
        environment: &ClassEnvironment,
    ) -> bool {
        self.owner(environment) == owner
    }

    pub(in crate::execution) fn is_constructor(self) -> bool {
        matches!(self, Self::FormInit | Self::FormInitItems)
    }
}

pub(in crate::execution) fn is_class(class: ClassId, environment: &ClassEnvironment) -> bool {
    [
        environment.midp_id(MidpClass::Screen),
        environment.midp_id(MidpClass::Form),
        environment.midp_id(MidpClass::Item),
        environment.midp_id(MidpClass::ItemStateListener),
    ]
    .contains(&class)
}

pub(in crate::execution) fn register_classes(
    environment: &mut ClassEnvironment,
    item_state_listener: bool,
) {
    let screen = environment.register_midp_class(
        MidpClass::Screen,
        ClassInfo::profile(
            SCREEN_NAME,
            0x0401,
            environment.midp_classes().get(MidpClass::Displayable),
        ),
    );
    for (id, name, superclass, access_flags) in [
        (MidpClass::Form, FORM_NAME, screen, 0x0001),
        (MidpClass::Item, ITEM_NAME, ClassId::Object, 0x0401),
        (
            MidpClass::ItemStateListener,
            ITEM_STATE_LISTENER_NAME,
            ClassId::Object,
            0x0601,
        ),
    ] {
        if !item_state_listener && id == MidpClass::ItemStateListener {
            continue;
        }
        environment.register_midp_class(
            id,
            ClassInfo {
                id: ClassId::Object,
                name: name.to_vec(),
                access_flags,
                superclass: Some(superclass),
                interfaces: Vec::new(),
                is_interface: access_flags & 0x0200 != 0,
                is_abstract: access_flags & 0x0400 != 0,
                profile_backed_fields: id == MidpClass::Form,
                instance_field_count: 0,
                instance_layout: Vec::new(),
                declared_fields: Vec::new(),
                methods: Vec::new(),
            },
        );
    }
}

pub(in crate::execution) fn register_methods(
    environment: &mut ClassEnvironment,
) -> Result<(), PrepareError> {
    if environment
        .class(environment.midp_id(MidpClass::Form))
        .is_none()
    {
        return Ok(());
    }
    for (owner, name, descriptor, access_flags) in [
        (
            environment.midp_id(MidpClass::Screen),
            b"<init>".as_slice(),
            b"()V".as_slice(),
            0x0004,
        ),
        (
            environment.midp_id(MidpClass::Item),
            b"<init>",
            b"()V",
            0x0004,
        ),
    ] {
        declare(environment, owner, name, descriptor, access_flags)?;
    }
    if environment
        .class(environment.midp_id(MidpClass::ItemStateListener))
        .is_some()
    {
        declare(
            environment,
            environment.midp_id(MidpClass::ItemStateListener),
            ITEM_STATE_CHANGED.0,
            ITEM_STATE_CHANGED.1,
            0x0401,
        )?;
    }
    for &call in CALLS {
        if environment.class(call.owner(environment)).is_none()
            || call == Call::SetItemStateListener
                && environment
                    .class(environment.midp_id(MidpClass::ItemStateListener))
                    .is_none()
            || matches!(
                call,
                Call::ItemAddCommand | Call::ItemRemoveCommand | Call::ItemSetDefaultCommand
            ) && environment
                .class(environment.midp_id(MidpClass::Command))
                .is_none()
            || call == Call::SetItemCommandListener
                && environment
                    .id_for_name(b"javax/microedition/lcdui/ItemCommandListener")
                    .is_none()
        {
            continue;
        }
        let (name, descriptor) = call.signature();
        declare(
            environment,
            call.owner(environment),
            name,
            descriptor,
            0x0001,
        )?;
    }
    Ok(())
}

pub(in crate::execution) fn install_item_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
) -> Result<(), PrepareError> {
    if environment
        .class(environment.midp_id(MidpClass::Item))
        .is_none()
        || !environment.users.iter().any(|class| {
            environment.is_class_assignable(class.id, environment.midp_id(MidpClass::Item))
        })
    {
        return Ok(());
    }
    let specs: &[(&[u8], &[u8], ValueType)] = &[
        (
            b"vm$owner",
            b"Ljavax/microedition/lcdui/Form;",
            ValueType::Reference(environment.midp_id(MidpClass::Form)),
        ),
        (
            b"vm$label",
            b"Ljava/lang/String;",
            ValueType::Reference(ClassId::String),
        ),
        (b"vm$layout", b"I", ValueType::Int),
    ];
    if fields.len() + specs.len() > environment.bundle_limits().fields {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(specs.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    for &(name, descriptor, value_type) in specs {
        let slot = environment
            .class(environment.midp_id(MidpClass::Item))
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?
            .instance_field_count;
        let id = fields.len();
        fields.push(FieldProgram {
            owner: environment.midp_id(MidpClass::Item),
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            value_type,
            constant_value: None,
            access_flags: 0x0002,
            is_static: false,
            slot,
        });
        let item = environment
            .class_mut(environment.midp_id(MidpClass::Item))
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
        item.declared_fields.push(id);
        item.instance_layout.push(id);
        item.instance_field_count += 1;
    }
    rebuild_instance_layouts(environment, fields)
}

fn declare(
    environment: &mut ClassEnvironment,
    owner: ClassId,
    name: &[u8],
    descriptor: &[u8],
    access_flags: u16,
) -> Result<(), PrepareError> {
    environment
        .class_mut(owner)
        .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?
        .methods
        .push(MethodDeclaration {
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            access_flags,
            program_method: None,
        });
    Ok(())
}

pub(in crate::execution) fn enqueue_builtin(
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
            class if class == queue.environment.midp_id(MidpClass::Screen) => {
                let index = queue
                    .environment
                    .class(queue.environment.midp_id(MidpClass::Displayable))
                    .and_then(|class| {
                        class.methods.iter().position(|method| {
                            method.name == b"<init>" && method.descriptor == b"()V"
                        })
                    })
                    .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
                ui::enqueue_builtin(
                    queue.environment.midp_id(MidpClass::Displayable),
                    index,
                    queue,
                    pc,
                )?
            }
            class if class == queue.environment.midp_id(MidpClass::Item) => 1,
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
                call.belongs_to(owner, queue.environment)
                    && call.signature()
                        == (
                            declaration.name.as_slice(),
                            declaration.descriptor.as_slice(),
                        )
            })
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        if call.is_constructor() {
            let parent_owner = match call {
                Call::FormInit | Call::FormInitItems => {
                    queue.environment.midp_id(MidpClass::Screen)
                }
                _ => return Err(error(pc, PrepareErrorKind::UnresolvedMethod)),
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
            let parameters = call
                .parameters(queue.environment)
                .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
            constructor_method(
                owner,
                call,
                parent,
                declaration.access_flags,
                parameters,
                MidpCall::Form(call).op(queue.environment, pc)?,
            )
        } else {
            let parameters = call
                .parameters(queue.environment)
                .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
            call_method(
                owner,
                call,
                declaration.access_flags,
                parameters,
                MidpCall::Form(call).op(queue.environment, pc)?,
                queue.environment,
            )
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
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))?
        .methods[index]
        .program_method = Some(id);
    Ok(id)
}

fn constructor_method(
    owner: ClassId,
    call: Call,
    parent: usize,
    access_flags: u16,
    parameters: Vec<ValueType>,
    profile_op: Op,
) -> MethodProgram {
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
    for &parameter in &parameters {
        instructions.push(Instruction {
            pc: instructions.len(),
            op: load_op(parameter, local),
        });
        local += parameter.local_slots();
    }
    instructions.push(Instruction {
        pc: instructions.len(),
        op: profile_op,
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
        parameters,
        return_type: ReturnType::Void,
        owner,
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

fn call_method(
    owner: ClassId,
    call: Call,
    access_flags: u16,
    parameters: Vec<ValueType>,
    profile_op: Op,
    environment: &ClassEnvironment,
) -> MethodProgram {
    let (name, descriptor) = call.signature();
    let mut instructions = vec![Instruction {
        pc: 0,
        op: Op::LoadReference(0),
    }];
    let mut local = 1;
    for &parameter in &parameters {
        instructions.push(Instruction {
            pc: instructions.len(),
            op: load_op(parameter, local),
        });
        local += parameter.local_slots();
    }
    instructions.push(Instruction {
        pc: instructions.len(),
        op: profile_op,
    });
    let result = call.result(environment);
    instructions.push(Instruction {
        pc: instructions.len(),
        op: match result {
            None => Op::ReturnVoid,
            Some(ValueType::Int) => Op::ReturnInt,
            Some(ValueType::Reference(_)) => Op::ReturnReference,
            Some(ValueType::Long | ValueType::Float | ValueType::Double) => {
                unreachable!("Form result")
            }
        },
    });
    MethodProgram {
        code_len: instructions.len(),
        instructions,
        max_stack: local,
        max_locals: local,
        parameters,
        return_type: match result {
            None => ReturnType::Void,
            Some(ValueType::Int) => ReturnType::Int,
            Some(ValueType::Reference(class)) => ReturnType::Reference(class),
            Some(ValueType::Long | ValueType::Float | ValueType::Double) => {
                unreachable!("Form result")
            }
        },
        owner,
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
        ValueType::Long | ValueType::Float | ValueType::Double => unreachable!("Form parameter"),
    }
}
