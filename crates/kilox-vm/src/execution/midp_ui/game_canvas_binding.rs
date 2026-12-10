// SPDX-License-Identifier: GPL-3.0-only
//! MIDP 2.0 GameCanvas symbolic methods and prepared synthetic frames.

use super::ui;
use crate::execution::midp_profile::MidpOperand;
use crate::execution::vm::MidpClass;
use crate::execution::vm::{
    error, BundleMethodQueue, ClassEnvironment, ClassId, ClassInfo, Instruction, MethodDeclaration,
    MethodProgram, MidpCall, Op, PrepareError, PrepareErrorKind, ReturnType, ValueType,
};

pub(super) const CLASS_NAME: &[u8] = b"javax/microedition/lcdui/game/GameCanvas";
const CONSTRUCTOR: (&[u8], &[u8]) = (b"<init>", b"(Z)V");

const CALLS: &[GameCanvasCall] = &[
    GameCanvasCall::GetGraphics,
    GameCanvasCall::Flush,
    GameCanvasCall::FlushRegion,
    GameCanvasCall::GetKeyStates,
    GameCanvasCall::Paint,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum GameCanvasCall {
    GetGraphics,
    Flush,
    FlushRegion,
    GetKeyStates,
    Paint,
}

impl GameCanvasCall {
    pub(in crate::execution) fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::GetGraphics => (b"getGraphics", b"()Ljavax/microedition/lcdui/Graphics;"),
            Self::Flush => (b"flushGraphics", b"()V"),
            Self::FlushRegion => (b"flushGraphics", b"(IIII)V"),
            Self::GetKeyStates => (b"getKeyStates", b"()I"),
            Self::Paint => (b"paint", b"(Ljavax/microedition/lcdui/Graphics;)V"),
        }
    }

    pub(in crate::execution) fn parameters(self) -> &'static [MidpOperand] {
        use MidpOperand::Int;
        match self {
            Self::FlushRegion => &[Int, Int, Int, Int],
            Self::Paint => &[MidpOperand::ProfileReference(MidpClass::Graphics)],
            _ => &[],
        }
    }

    pub(in crate::execution) fn result(self, environment: &ClassEnvironment) -> Option<ValueType> {
        match self {
            Self::GetGraphics => Some(ValueType::Reference(
                environment.midp_id(MidpClass::Graphics),
            )),
            Self::GetKeyStates => Some(ValueType::Int),
            _ => None,
        }
    }

    fn access_flags(self) -> u16 {
        if self == Self::GetGraphics {
            0x0004
        } else {
            0x0001
        }
    }
}

pub(super) fn is_protected_get_graphics(name: &[u8], descriptor: &[u8]) -> bool {
    GameCanvasCall::GetGraphics.signature() == (name, descriptor)
}

pub(in crate::execution) fn permits_protected_get_graphics(
    environment: &ClassEnvironment,
    caller: ClassId,
    resolved_owner: ClassId,
    flags: u16,
    name: &[u8],
    descriptor: &[u8],
) -> bool {
    flags & 0x0004 != 0
        && is_protected_get_graphics(name, descriptor)
        && environment.is_class_assignable(caller, environment.midp_id(MidpClass::GameCanvas))
        && environment
            .is_class_assignable(resolved_owner, environment.midp_id(MidpClass::GameCanvas))
}

pub(super) fn register_methods(environment: &mut ClassEnvironment) {
    let Some(class) = environment.class_mut(environment.midp_id(MidpClass::GameCanvas)) else {
        return;
    };
    class.methods.push(MethodDeclaration {
        name: CONSTRUCTOR.0.to_vec(),
        descriptor: CONSTRUCTOR.1.to_vec(),
        access_flags: 0x0004,
        program_method: None,
    });
    for &call in CALLS {
        let (name, descriptor) = call.signature();
        class.methods.push(MethodDeclaration {
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            access_flags: call.access_flags(),
            program_method: None,
        });
    }
}

fn method_call(method: &MethodProgram, environment: &ClassEnvironment) -> Option<GameCanvasCall> {
    if method.owner != environment.midp_id(MidpClass::GameCanvas)
        || method.constructor
        || method.is_static
        || method.native_hook.is_some()
    {
        return None;
    }
    CALLS
        .iter()
        .copied()
        .find(|call| call.signature() == (method.name.as_slice(), method.descriptor.as_slice()))
}

pub(in crate::execution) fn is_default_paint(
    method: &MethodProgram,
    environment: &ClassEnvironment,
) -> bool {
    method_call(method, environment) == Some(GameCanvasCall::Paint)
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
    if let Some(id) = declaration.program_method {
        return Ok(id);
    }

    let method = if (
        declaration.name.as_slice(),
        declaration.descriptor.as_slice(),
    ) == CONSTRUCTOR
    {
        let canvas_constructor = queue
            .environment
            .class(queue.environment.midp_id(MidpClass::Canvas))
            .and_then(|class| {
                class
                    .methods
                    .iter()
                    .position(|method| method.name == b"<init>" && method.descriptor == b"()V")
            })
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        let canvas_constructor = ui::enqueue_builtin(
            queue.environment.midp_id(MidpClass::Canvas),
            canvas_constructor,
            queue,
            pc,
        )?;
        constructor_method(
            canvas_constructor,
            declaration.access_flags,
            MidpCall::GameCanvasInit.op(queue.environment, pc)?,
            queue.environment,
        )
    } else {
        let call = CALLS
            .iter()
            .copied()
            .find(|call| {
                call.signature()
                    == (
                        declaration.name.as_slice(),
                        declaration.descriptor.as_slice(),
                    )
            })
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        call_method(
            call,
            declaration.access_flags,
            MidpCall::GameCanvas(call).op(queue.environment, pc)?,
            queue.environment,
        )
    };

    let id = queue.methods.len();
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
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
    canvas_constructor: usize,
    access_flags: u16,
    profile_op: Op,
    environment: &ClassEnvironment,
) -> MethodProgram {
    let instructions = vec![
        Instruction {
            pc: 0,
            op: Op::LoadReference(0),
        },
        Instruction {
            pc: 1,
            op: Op::Call(canvas_constructor),
        },
        Instruction {
            pc: 2,
            op: profile_op,
        },
        Instruction {
            pc: 3,
            op: Op::ReturnVoid,
        },
    ];
    MethodProgram {
        instructions,
        code_len: 4,
        max_stack: 1,
        max_locals: 2,
        parameters: vec![ValueType::Int],
        return_type: ReturnType::Void,
        owner: environment.midp_id(MidpClass::GameCanvas),
        access_flags,
        is_static: false,
        constructor: true,
        name: CONSTRUCTOR.0.to_vec(),
        descriptor: CONSTRUCTOR.1.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}

fn call_method(
    call: GameCanvasCall,
    access_flags: u16,
    profile_op: Op,
    environment: &ClassEnvironment,
) -> MethodProgram {
    let (name, descriptor) = call.signature();
    let parameters: Vec<_> = call
        .parameters()
        .iter()
        .map(|arg| arg.resolve(environment))
        .collect();
    let mut instructions = Vec::new();
    instructions.push(Instruction {
        pc: 0,
        op: Op::LoadReference(0),
    });
    let mut local = 1;
    for &parameter in &parameters {
        instructions.push(Instruction {
            pc: instructions.len(),
            op: match parameter {
                ValueType::Int => Op::LoadInt(local),
                ValueType::Reference(_) => Op::LoadReference(local),
                ValueType::Long | ValueType::Float | ValueType::Double => {
                    unreachable!("GameCanvas parameters")
                }
            },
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
                unreachable!("GameCanvas result")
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
                unreachable!("GameCanvas result")
            }
        },
        owner: environment.midp_id(MidpClass::GameCanvas),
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

pub(super) fn register_class(environment: &mut ClassEnvironment) {
    environment.register_midp_class(
        MidpClass::GameCanvas,
        ClassInfo {
            id: ClassId::Object,
            name: CLASS_NAME.to_vec(),
            access_flags: 0x0401,
            superclass: Some(environment.midp_id(MidpClass::Canvas)),
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: true,
            profile_backed_fields: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        },
    );
}
