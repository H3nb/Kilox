// SPDX-License-Identifier: GPL-3.0-only

use super::super::{alert, command, form, form_binding, game_canvas_binding, lcdui::LcduiCall};
use super::displayable;
use super::{
    CALLBACKS, KEY_REPEATED_EVENT, POINTER_CALLBACKS, POINTER_PRESSED, POINTER_RELEASED,
    REPEAT_CALLBACK,
};
use crate::classfile::{ClassFile, Constant};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::midp_profile::MidpOperand;
use crate::profile::vm::MidpClass;
use crate::profile::vm::{
    bootstrap_super_constructor, enqueue_bundle_method, error, select_class_implementation,
    vm_program_references_class as program_references_class, BundleMethodQueue, ClassEnvironment,
    ClassId, ClassInfo, Instruction, IntProgram, MethodDeclaration, MethodProgram, MidpCall, Op,
    PrepareError, PrepareErrorKind, ReturnType, ValueType,
};

pub(crate) fn references_call_serially(classes: &[ClassFile<'_>]) -> bool {
    classes.iter().any(|class| {
        class.constant_pool.iter().any(|constant| {
            let Constant::NameAndType {
                name_index,
                descriptor_index,
            } = constant
            else {
                return false;
            };
            class.utf8_bytes(*name_index) == Some(b"callSerially")
                && class.utf8_bytes(*descriptor_index) == Some(b"(Ljava/lang/Runnable;)V")
        })
    })
}

pub(super) fn is_pointer(kind: u8) -> bool {
    matches!(kind, POINTER_PRESSED..=POINTER_RELEASED)
}

pub(super) fn callback_signature(kind: u8) -> Option<(&'static [u8], &'static [u8])> {
    if is_pointer(kind) {
        POINTER_CALLBACKS
            .get(usize::from(kind - POINTER_PRESSED))
            .copied()
    } else if kind == KEY_REPEATED_EVENT {
        Some(REPEAT_CALLBACK)
    } else {
        CALLBACKS.get(usize::from(kind)).copied()
    }
}

pub(crate) fn is_canvas_callback(signature: (&[u8], &[u8])) -> bool {
    CALLBACKS.contains(&signature) || POINTER_CALLBACKS.contains(&signature)
}

pub(crate) fn prepare_pointer_callbacks(
    queue: &mut BundleMethodQueue<'_, '_>,
    canvases: &[ClassId],
) -> Result<(), PrepareError> {
    for &canvas in canvases {
        for &(name, descriptor) in POINTER_CALLBACKS {
            let (owner, index) =
                select_class_implementation(queue.environment, canvas, name, descriptor)
                    .ok_or_else(|| error(0, PrepareErrorKind::UnresolvedMethod))?;
            if owner != queue.environment.midp_id(MidpClass::Canvas) {
                enqueue_bundle_method(owner, index, queue, 0)?;
            }
        }
    }
    Ok(())
}

pub(crate) fn is_listener_callback(method: &MethodProgram) -> bool {
    let signature = (method.name.as_slice(), method.descriptor.as_slice());
    signature == command::ACTION || signature == form_binding::ITEM_STATE_CHANGED
}

pub(crate) fn prepare_listeners(
    queue: &mut BundleMethodQueue<'_, '_>,
    listener: ClassId,
    (name, descriptor): (&[u8], &[u8]),
) -> Result<(), PrepareError> {
    const ACC_PUBLIC: u16 = 0x0001;
    const ACC_ABSTRACT: u16 = 0x0400;
    if queue.environment.class(listener).is_none() {
        return Ok(());
    }
    for class_index in 0..queue.environment.users.len() {
        let class = &queue.environment.users[class_index];
        if class.is_abstract
            || class.is_interface
            || !queue.environment.is_assignable(class.id, listener)
        {
            continue;
        }
        let (owner, index) =
            select_class_implementation(queue.environment, class.id, name, descriptor)
                .ok_or_else(|| error(0, PrepareErrorKind::UnresolvedMethod))?;
        let declaration = queue
            .environment
            .class(owner)
            .and_then(|class| class.methods.get(index))
            .ok_or_else(|| error(0, PrepareErrorKind::UnresolvedMethod))?;
        if declaration.access_flags & (ACC_ABSTRACT | ACC_PUBLIC) != ACC_PUBLIC {
            return Err(error(0, PrepareErrorKind::InvalidMethodReference));
        }
        enqueue_bundle_method(owner, index, queue, 0)?;
    }
    Ok(())
}

pub(crate) fn is_ui_class(class: ClassId, environment: &ClassEnvironment) -> bool {
    [
        environment.midp_id(MidpClass::Display),
        environment.midp_id(MidpClass::Displayable),
        environment.midp_id(MidpClass::Canvas),
        environment.midp_id(MidpClass::GameCanvas),
    ]
    .contains(&class)
        || form_binding::is_class(class, environment)
}

pub(crate) fn uses_ui(program: &IntProgram) -> bool {
    form::uses(program)
        || program_references_class(program, |class| {
            is_ui_class(class, &program.class_environment)
        })
        || program
            .methods
            .iter()
            .any(|m| is_ui_class(m.owner, &program.class_environment))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UiCall {
    GetDisplay,
    GetCurrent,
    SetCurrent,
    SetAlert,
    SetCurrentItem,
    Vibrate,
    FlashBacklight,
    CallSerially,
    IsColor,
    NumColors,
    NumAlphaLevels,
    GetColor,
    Width,
    Height,
    IsShown,
    GetTitle,
    SetTitle,
    GetTicker,
    SetTicker,
    Repaint,
    RepaintRegion,
    ServiceRepaints,
    SetFullScreenMode,
    HasPointerEvents,
    HasPointerMotionEvents,
    HasRepeatEvents,
    IsDoubleBuffered,
    GetGameAction,
    GetKeyCode,
    GetKeyName,
    AddCommand,
    RemoveCommand,
    SetCommandListener,
    GetBestImageWidth,
    GetBestImageHeight,
}

impl UiCall {
    pub(crate) fn owner(self, environment: &ClassEnvironment) -> ClassId {
        match self {
            Self::GetDisplay
            | Self::GetCurrent
            | Self::SetCurrent
            | Self::SetAlert
            | Self::SetCurrentItem
            | Self::Vibrate
            | Self::FlashBacklight
            | Self::CallSerially
            | Self::IsColor
            | Self::NumColors
            | Self::NumAlphaLevels
            | Self::GetColor
            | Self::GetBestImageWidth
            | Self::GetBestImageHeight => environment.midp_id(MidpClass::Display),
            Self::Width
            | Self::Height
            | Self::IsShown
            | Self::GetTitle
            | Self::SetTitle
            | Self::GetTicker
            | Self::SetTicker
            | Self::AddCommand
            | Self::RemoveCommand
            | Self::SetCommandListener => environment.midp_id(MidpClass::Displayable),
            Self::Repaint
            | Self::RepaintRegion
            | Self::ServiceRepaints
            | Self::SetFullScreenMode
            | Self::HasPointerEvents
            | Self::HasPointerMotionEvents
            | Self::HasRepeatEvents
            | Self::IsDoubleBuffered
            | Self::GetGameAction
            | Self::GetKeyCode
            | Self::GetKeyName => environment.midp_id(MidpClass::Canvas),
        }
    }

    pub(crate) fn parameters(self) -> &'static [MidpOperand] {
        use MidpOperand::{Int, Reference};
        match self {
            Self::GetDisplay => &[MidpOperand::ProfileReference(MidpClass::Midlet)],
            Self::SetCurrent => &[MidpOperand::ProfileReference(MidpClass::Displayable)],
            Self::SetAlert => &[
                MidpOperand::ProfileReference(MidpClass::Screen),
                MidpOperand::ProfileReference(MidpClass::Displayable),
            ],
            Self::SetCurrentItem => &[MidpOperand::ProfileReference(MidpClass::Item)],
            Self::CallSerially => &[Reference(ClassId::Runnable)],
            Self::RepaintRegion => &[Int, Int, Int, Int],
            Self::Vibrate
            | Self::FlashBacklight
            | Self::GetColor
            | Self::GetBestImageWidth
            | Self::GetBestImageHeight
            | Self::SetFullScreenMode
            | Self::GetGameAction
            | Self::GetKeyCode
            | Self::GetKeyName => &[Int],
            Self::SetTitle => &[Reference(ClassId::String)],
            Self::SetTicker => &[Reference(ClassId::Object)],
            Self::AddCommand | Self::RemoveCommand => {
                &[MidpOperand::ProfileReference(MidpClass::Command)]
            }
            Self::SetCommandListener => {
                &[MidpOperand::ProfileReference(MidpClass::CommandListener)]
            }
            _ => &[],
        }
    }

    pub(crate) fn parameters_in(self, environment: &ClassEnvironment) -> Vec<ValueType> {
        if self == Self::SetTicker {
            if let Some(ticker) = displayable::ticker_class(environment) {
                return vec![ValueType::Reference(ticker)];
            }
        }
        if self == Self::SetAlert {
            if let Some(alert_class) = environment.id_for_name(alert::ALERT_NAME) {
                return vec![
                    ValueType::Reference(alert_class),
                    ValueType::Reference(environment.midp_id(MidpClass::Displayable)),
                ];
            }
        }
        self.parameters()
            .iter()
            .map(|operand| operand.resolve(environment))
            .collect()
    }

    pub(crate) fn result(self, environment: &ClassEnvironment) -> Option<ValueType> {
        match self {
            Self::GetDisplay => Some(ValueType::Reference(
                environment.midp_id(MidpClass::Display),
            )),
            Self::GetCurrent => Some(ValueType::Reference(
                environment.midp_id(MidpClass::Displayable),
            )),
            Self::GetTitle | Self::GetKeyName => Some(ValueType::Reference(ClassId::String)),
            Self::GetTicker => Some(ValueType::Reference(ClassId::Object)),
            Self::Vibrate
            | Self::FlashBacklight
            | Self::IsColor
            | Self::NumColors
            | Self::NumAlphaLevels
            | Self::GetColor
            | Self::GetBestImageWidth
            | Self::GetBestImageHeight
            | Self::Width
            | Self::Height
            | Self::IsShown
            | Self::GetGameAction
            | Self::GetKeyCode
            | Self::HasPointerEvents
            | Self::HasPointerMotionEvents
            | Self::HasRepeatEvents
            | Self::IsDoubleBuffered => Some(ValueType::Int),
            _ => None,
        }
    }

    pub(crate) fn result_in(self, environment: &ClassEnvironment) -> Option<ValueType> {
        if self == Self::GetTicker {
            if let Some(ticker) = displayable::ticker_class(environment) {
                return Some(ValueType::Reference(ticker));
            }
        }
        self.result(environment)
    }

    pub(super) fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::GetDisplay => (
                b"getDisplay",
                b"(Ljavax/microedition/midlet/MIDlet;)Ljavax/microedition/lcdui/Display;",
            ),
            Self::GetCurrent => (b"getCurrent", b"()Ljavax/microedition/lcdui/Displayable;"),
            Self::SetCurrent => (b"setCurrent", b"(Ljavax/microedition/lcdui/Displayable;)V"),
            Self::SetAlert => (
                b"setCurrent",
                b"(Ljavax/microedition/lcdui/Alert;Ljavax/microedition/lcdui/Displayable;)V",
            ),
            Self::SetCurrentItem => (b"setCurrentItem", b"(Ljavax/microedition/lcdui/Item;)V"),
            Self::Vibrate => (b"vibrate", b"(I)Z"),
            Self::FlashBacklight => (b"flashBacklight", b"(I)Z"),
            Self::CallSerially => (b"callSerially", b"(Ljava/lang/Runnable;)V"),
            Self::IsColor => (b"isColor", b"()Z"),
            Self::NumColors => (b"numColors", b"()I"),
            Self::NumAlphaLevels => (b"numAlphaLevels", b"()I"),
            Self::GetColor => (b"getColor", b"(I)I"),
            Self::GetBestImageWidth => (b"getBestImageWidth", b"(I)I"),
            Self::GetBestImageHeight => (b"getBestImageHeight", b"(I)I"),
            Self::Width => (b"getWidth", b"()I"),
            Self::Height => (b"getHeight", b"()I"),
            Self::IsShown => (b"isShown", b"()Z"),
            Self::GetTitle => (b"getTitle", b"()Ljava/lang/String;"),
            Self::SetTitle => (b"setTitle", b"(Ljava/lang/String;)V"),
            Self::GetTicker => (b"getTicker", b"()Ljavax/microedition/lcdui/Ticker;"),
            Self::SetTicker => (b"setTicker", b"(Ljavax/microedition/lcdui/Ticker;)V"),
            Self::Repaint => (b"repaint", b"()V"),
            Self::RepaintRegion => (b"repaint", b"(IIII)V"),
            Self::ServiceRepaints => (b"serviceRepaints", b"()V"),
            Self::SetFullScreenMode => (b"setFullScreenMode", b"(Z)V"),
            Self::HasPointerEvents => (b"hasPointerEvents", b"()Z"),
            Self::HasPointerMotionEvents => (b"hasPointerMotionEvents", b"()Z"),
            Self::HasRepeatEvents => (b"hasRepeatEvents", b"()Z"),
            Self::IsDoubleBuffered => (b"isDoubleBuffered", b"()Z"),
            Self::GetGameAction => (b"getGameAction", b"(I)I"),
            Self::GetKeyCode => (b"getKeyCode", b"(I)I"),
            Self::GetKeyName => (b"getKeyName", b"(I)Ljava/lang/String;"),
            Self::AddCommand => (b"addCommand", b"(Ljavax/microedition/lcdui/Command;)V"),
            Self::RemoveCommand => (b"removeCommand", b"(Ljavax/microedition/lcdui/Command;)V"),
            Self::SetCommandListener => (
                b"setCommandListener",
                b"(Ljavax/microedition/lcdui/CommandListener;)V",
            ),
        }
    }
}

pub(crate) trait DisplayClassRegistrationExt {
    fn enable_ui(&mut self);
}

impl DisplayClassRegistrationExt for ClassEnvironment {
    fn enable_ui(&mut self) {
        let displayable = self.register_midp_class(
            MidpClass::Displayable,
            ClassInfo::profile(
                b"javax/microedition/lcdui/Displayable",
                0x0401,
                Some(ClassId::Object),
            ),
        );
        self.register_midp_class(
            MidpClass::Display,
            ClassInfo::profile(
                b"javax/microedition/lcdui/Display",
                0x0001,
                Some(ClassId::Object),
            ),
        );
        self.register_midp_class(
            MidpClass::Canvas,
            ClassInfo::profile(
                b"javax/microedition/lcdui/Canvas",
                0x0401,
                Some(displayable),
            ),
        );
        game_canvas_binding::register_class(self);
    }
}

const CALLS: &[UiCall] = &[
    UiCall::GetDisplay,
    UiCall::GetCurrent,
    UiCall::SetCurrent,
    UiCall::SetAlert,
    UiCall::SetCurrentItem,
    UiCall::Vibrate,
    UiCall::FlashBacklight,
    UiCall::CallSerially,
    UiCall::IsColor,
    UiCall::NumColors,
    UiCall::NumAlphaLevels,
    UiCall::GetColor,
    UiCall::Width,
    UiCall::Height,
    UiCall::IsShown,
    UiCall::GetTitle,
    UiCall::SetTitle,
    UiCall::GetTicker,
    UiCall::SetTicker,
    UiCall::Repaint,
    UiCall::RepaintRegion,
    UiCall::ServiceRepaints,
    UiCall::SetFullScreenMode,
    UiCall::HasPointerEvents,
    UiCall::HasPointerMotionEvents,
    UiCall::HasRepeatEvents,
    UiCall::IsDoubleBuffered,
    UiCall::GetGameAction,
    UiCall::GetKeyCode,
    UiCall::GetKeyName,
    UiCall::AddCommand,
    UiCall::RemoveCommand,
    UiCall::SetCommandListener,
    UiCall::GetBestImageWidth,
    UiCall::GetBestImageHeight,
];

pub(crate) fn register_methods(environment: &mut ClassEnvironment) -> Result<(), PrepareError> {
    let canvas = environment.midp_id(MidpClass::Canvas);
    if environment.class(canvas).is_none() {
        return Ok(());
    }
    let has_commands = environment
        .class(environment.midp_id(MidpClass::Command))
        .is_some();
    let has_alerts = environment.id_for_name(alert::ALERT_NAME).is_some();
    let has_items = environment
        .class(environment.midp_id(MidpClass::Item))
        .is_some();
    let has_ticker = displayable::ticker_class(environment).is_some();
    let displayable = environment.midp_id(MidpClass::Displayable);
    let declare = |environment: &mut ClassEnvironment,
                   owner,
                   name: &[u8],
                   descriptor: &[u8],
                   access_flags|
     -> Result<(), PrepareError> {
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
    };
    declare(environment, displayable, b"<init>", b"()V", 0)?;
    declare(environment, canvas, b"<init>", b"()V", 4)?;
    for &call in CALLS {
        let skip = (call == UiCall::SetAlert && !has_alerts)
            || (call == UiCall::SetCurrentItem && !has_items)
            || (matches!(call, UiCall::GetTicker | UiCall::SetTicker) && !has_ticker)
            || (!has_commands
                && matches!(
                    call,
                    UiCall::AddCommand | UiCall::RemoveCommand | UiCall::SetCommandListener
                ));
        if skip {
            continue;
        }
        let (name, descriptor) = call.signature();
        let owner = call.owner(environment);
        let flags = match call {
            UiCall::GetDisplay => 9,
            UiCall::Repaint | UiCall::RepaintRegion | UiCall::ServiceRepaints => 17,
            _ => 1,
        };
        declare(environment, owner, name, descriptor, flags)?;
    }
    for &(name, descriptor) in CALLBACKS.iter().chain(POINTER_CALLBACKS) {
        declare(
            environment,
            canvas,
            name,
            descriptor,
            if name == b"paint" { 0x0404 } else { 4 },
        )?;
    }
    game_canvas_binding::register_methods(environment);
    Ok(())
}

pub(crate) fn enqueue_builtin(
    owner: ClassId,
    index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let declaration = queue
        .environment
        .class(owner)
        .and_then(|c| c.methods.get(index))
        .cloned()
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if let Some(id) = declaration.program_method {
        return Ok(id);
    }
    if declaration.access_flags & 0x0400 != 0 {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
    }
    let method = if declaration.name == b"<init>" {
        let parent = if owner == queue.environment.midp_id(MidpClass::Canvas) {
            let index = queue
                .environment
                .class(queue.environment.midp_id(MidpClass::Displayable))
                .and_then(|class| {
                    class
                        .methods
                        .iter()
                        .position(|method| method.name == b"<init>")
                })
                .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
            enqueue_builtin(
                queue.environment.midp_id(MidpClass::Displayable),
                index,
                queue,
                pc,
            )?
        } else {
            1
        };
        let mut method = bootstrap_super_constructor(owner, parent);
        method.access_flags = declaration.access_flags;
        method
    } else if let Some(call) = CALLS.iter().copied().find(|c| {
        c.owner(queue.environment) == owner
            && c.signature()
                == (
                    declaration.name.as_slice(),
                    declaration.descriptor.as_slice(),
                )
    }) {
        native_method(
            call,
            declaration.access_flags,
            MidpCall::Lcdui(LcduiCall::Ui(call)).op(queue.environment, pc)?,
            queue.environment,
        )
    } else if owner == queue.environment.midp_id(MidpClass::Canvas)
        && is_canvas_callback((
            declaration.name.as_slice(),
            declaration.descriptor.as_slice(),
        ))
    {
        let parameters = if declaration.descriptor == b"(II)V" {
            vec![ValueType::Int, ValueType::Int]
        } else if declaration.descriptor == b"(I)V" {
            vec![ValueType::Int]
        } else {
            Vec::new()
        };
        MethodProgram {
            switches: Vec::new(),
            instructions: vec![Instruction {
                pc: 0,
                op: Op::ReturnVoid,
            }],
            code_len: 1,
            max_stack: 0,
            max_locals: parameters.len() + 1,
            parameters,
            return_type: ReturnType::Void,
            owner,
            access_flags: 4,
            is_static: false,
            constructor: false,
            name: declaration.name,
            descriptor: declaration.descriptor,
            exception_handlers: Vec::new(),
            native_hook: None,
        }
    } else {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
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

fn native_method(
    call: UiCall,
    access_flags: u16,
    profile_op: Op,
    environment: &ClassEnvironment,
) -> MethodProgram {
    let (name, descriptor) = call.signature();
    let is_static = call == UiCall::GetDisplay;
    let parameters = call.parameters_in(environment);
    let mut instructions = Vec::new();
    let mut local = 0;
    if !is_static {
        instructions.push(Instruction {
            pc: 0,
            op: Op::LoadReference(0),
        });
        local = 1;
    }
    for parameter in &parameters {
        instructions.push(Instruction {
            pc: instructions.len(),
            op: match parameter {
                ValueType::Int => Op::LoadInt(local),
                ValueType::Reference(_) => Op::LoadReference(local),
                ValueType::Long | ValueType::Float | ValueType::Double => {
                    unreachable!("UI parameters")
                }
            },
        });
        local += 1;
    }
    instructions.push(Instruction {
        pc: instructions.len(),
        op: profile_op,
    });
    let result = call.result_in(environment);
    instructions.push(Instruction {
        pc: instructions.len(),
        op: match result {
            None => Op::ReturnVoid,
            Some(ValueType::Int) => Op::ReturnInt,
            Some(ValueType::Reference(_)) => Op::ReturnReference,
            _ => unreachable!("UI result"),
        },
    });
    MethodProgram {
        switches: Vec::new(),
        code_len: instructions.len(),
        instructions,
        max_stack: local.max(1),
        max_locals: local,
        parameters,
        return_type: match result {
            None => ReturnType::Void,
            Some(ValueType::Int) => ReturnType::Int,
            Some(ValueType::Reference(class)) => ReturnType::Reference(class),
            _ => unreachable!("UI result"),
        },
        owner: call.owner(environment),
        access_flags,
        is_static,
        constructor: false,
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
    }
}

pub(crate) fn builtin_call(
    method: &MethodProgram,
    environment: &ClassEnvironment,
) -> Option<UiCall> {
    if !is_ui_class(method.owner, environment) {
        return None;
    }
    method
        .instructions
        .iter()
        .find_map(|i| match MidpCall::resolve(i.op, environment) {
            Some(MidpCall::Lcdui(LcduiCall::Ui(call))) => Some(call),
            _ => None,
        })
}
