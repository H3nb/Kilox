// SPDX-License-Identifier: GPL-3.0-only
//! VM-owned logical display state. Host presentation never owns these pixels.

use std::collections::VecDeque;

use super::{
    alert,
    choice::{self, ChoiceGroupKind},
    command, form, form_binding, form_items, form_render, game_canvas, game_canvas_binding,
    lcdui::{LcduiCall, LcduiFault},
    list, nokia_touch, text_field_value,
};
use crate::class_library::string::JavaString;
use crate::classfile::{ClassFile, Constant};
use crate::execution::cldc::strings;
use crate::execution::midp_media as media;
use crate::execution::natives;
use crate::execution::vm::{
    bootstrap_super_constructor, diagnostics, enqueue_bundle_method, error, gc, heap_object,
    select_class_implementation, vm_prepared_callback as prepared_callback,
    vm_program_references_class as program_references_class, BundleMethodQueue, ClassEnvironment,
    ClassId, ClassInfo, ExecutionError, GraphicsTarget, HostObjectHandle, Instruction, IntMachine,
    IntProgram, MethodDeclaration, MethodProgram, ObjectBody, ObjectId, ObjectRecord, Op,
    OwnedCallbackArgument, PrepareError, PrepareErrorKind, ReturnType, SchedulerActivationError,
    SchedulerMachine, SchedulerTerminalOutcome, SessionServiceHandler, TraceCategory, Value,
    ValueType,
};
use crate::execution::MAX_VIRTUAL_NANOS;
use crate::graphics::{image::RasterImage, GraphicsState};
use crate::surface::{Point, Rect, Surface};
use kilox_host::{InputEvent, KeyInput, PointerInput};

#[path = "ui_displayable.rs"]
pub(in crate::execution) mod displayable;

pub(in crate::execution) const CALLBACKS: &[(&[u8], &[u8])] = &[
    (b"sizeChanged", b"(II)V"),
    (b"showNotify", b"()V"),
    (b"paint", b"(Ljavax/microedition/lcdui/Graphics;)V"),
    (b"keyPressed", b"(I)V"),
    (b"keyReleased", b"(I)V"),
    (b"hideNotify", b"()V"),
    REPEAT_CALLBACK,
];
const REPEAT_CALLBACK: (&[u8], &[u8]) = (b"keyRepeated", b"(I)V");
const POINTER_CALLBACKS: &[(&[u8], &[u8])] = &[
    (b"pointerPressed", b"(II)V"),
    (b"pointerDragged", b"(II)V"),
    (b"pointerReleased", b"(II)V"),
];

const COMMAND_EVENT: u8 = 6;
pub(super) const ITEM_STATE_EVENT: u8 = 7;
const POINTER_PRESSED: u8 = 8;
const POINTER_DRAGGED: u8 = 9;
const POINTER_RELEASED: u8 = 10;
const SERIAL_RUNNABLE_EVENT: u8 = 11;
const KEY_REPEATED_EVENT: u8 = 12;
pub(super) const CUSTOM_ITEM_PAINT_EVENT: u8 = 13;
pub(super) const CUSTOM_ITEM_EVENT: u8 = 14;

pub(in crate::execution) fn references_call_serially(classes: &[ClassFile<'_>]) -> bool {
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

fn is_pointer(kind: u8) -> bool {
    matches!(kind, POINTER_PRESSED..=POINTER_RELEASED)
}

fn callback_signature(kind: u8) -> Option<(&'static [u8], &'static [u8])> {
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

pub(in crate::execution) fn is_canvas_callback(signature: (&[u8], &[u8])) -> bool {
    CALLBACKS.contains(&signature) || POINTER_CALLBACKS.contains(&signature)
}

pub(in crate::execution) fn prepare_pointer_callbacks(
    queue: &mut BundleMethodQueue<'_, '_>,
    canvases: &[ClassId],
) -> Result<(), PrepareError> {
    for &canvas in canvases {
        for &(name, descriptor) in POINTER_CALLBACKS {
            let (owner, index) =
                select_class_implementation(queue.environment, canvas, name, descriptor)
                    .ok_or_else(|| error(0, PrepareErrorKind::UnresolvedMethod))?;
            if owner != ClassId::Canvas {
                enqueue_bundle_method(owner, index, queue, 0)?;
            }
        }
    }
    Ok(())
}

pub(in crate::execution) fn is_listener_callback(method: &MethodProgram) -> bool {
    let signature = (method.name.as_slice(), method.descriptor.as_slice());
    signature == command::ACTION || signature == form_binding::ITEM_STATE_CHANGED
}

pub(in crate::execution) fn prepare_listeners(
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
        let declaration = &queue.environment.class(owner).expect("known owner").methods[index];
        if declaration.access_flags & (ACC_ABSTRACT | ACC_PUBLIC) != ACC_PUBLIC {
            return Err(error(0, PrepareErrorKind::InvalidMethodReference));
        }
        enqueue_bundle_method(owner, index, queue, 0)?;
    }
    Ok(())
}

pub(in crate::execution) fn is_ui_class(class: ClassId) -> bool {
    matches!(
        class,
        ClassId::Display | ClassId::Displayable | ClassId::Canvas | ClassId::GameCanvas
    ) || form_binding::is_class(class)
}

pub(in crate::execution) fn uses_ui(program: &IntProgram) -> bool {
    form::uses(program)
        || program_references_class(program, is_ui_class)
        || program.methods.iter().any(|m| is_ui_class(m.owner))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum UiCall {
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
}

impl UiCall {
    pub(super) fn owner(self) -> ClassId {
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
            | Self::GetColor => ClassId::Display,
            Self::Width
            | Self::Height
            | Self::IsShown
            | Self::GetTitle
            | Self::SetTitle
            | Self::GetTicker
            | Self::SetTicker
            | Self::AddCommand
            | Self::RemoveCommand
            | Self::SetCommandListener => ClassId::Displayable,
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
            | Self::GetKeyName => ClassId::Canvas,
        }
    }

    pub(super) fn parameters(self) -> &'static [ValueType] {
        use ValueType::{Int, Reference};
        match self {
            Self::GetDisplay => &[Reference(ClassId::Midlet)],
            Self::SetCurrent => &[Reference(ClassId::Displayable)],
            Self::SetAlert => &[Reference(ClassId::Screen), Reference(ClassId::Displayable)],
            Self::SetCurrentItem => &[Reference(ClassId::Item)],
            Self::CallSerially => &[Reference(ClassId::Runnable)],
            Self::RepaintRegion => &[Int, Int, Int, Int],
            Self::Vibrate
            | Self::FlashBacklight
            | Self::GetColor
            | Self::SetFullScreenMode
            | Self::GetGameAction
            | Self::GetKeyCode
            | Self::GetKeyName => &[Int],
            Self::SetTitle => &[Reference(ClassId::String)],
            Self::SetTicker => &[Reference(ClassId::Object)],
            Self::AddCommand | Self::RemoveCommand => &[Reference(ClassId::Command)],
            Self::SetCommandListener => &[Reference(ClassId::CommandListener)],
            _ => &[],
        }
    }

    pub(super) fn parameters_in(self, environment: &ClassEnvironment) -> Vec<ValueType> {
        if self == Self::SetTicker {
            if let Some(ticker) = displayable::ticker_class(environment) {
                return vec![ValueType::Reference(ticker)];
            }
        }
        if self == Self::SetAlert {
            if let Some(alert_class) = environment.id_for_name(alert::ALERT_NAME) {
                return vec![
                    ValueType::Reference(alert_class),
                    ValueType::Reference(ClassId::Displayable),
                ];
            }
        }
        self.parameters().to_vec()
    }

    pub(super) fn result(self) -> Option<ValueType> {
        match self {
            Self::GetDisplay => Some(ValueType::Reference(ClassId::Display)),
            Self::GetCurrent => Some(ValueType::Reference(ClassId::Displayable)),
            Self::GetTitle | Self::GetKeyName => Some(ValueType::Reference(ClassId::String)),
            Self::GetTicker => Some(ValueType::Reference(ClassId::Object)),
            Self::Vibrate
            | Self::FlashBacklight
            | Self::IsColor
            | Self::NumColors
            | Self::NumAlphaLevels
            | Self::GetColor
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

    pub(super) fn result_in(self, environment: &ClassEnvironment) -> Option<ValueType> {
        if self == Self::GetTicker {
            if let Some(ticker) = displayable::ticker_class(environment) {
                return Some(ValueType::Reference(ticker));
            }
        }
        self.result()
    }

    fn signature(self) -> (&'static [u8], &'static [u8]) {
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

impl ClassEnvironment {
    pub(in crate::execution) fn enable_ui(&mut self) {
        for (id, name, superclass, abstract_class) in [
            (
                ClassId::Display,
                b"javax/microedition/lcdui/Display".as_slice(),
                ClassId::Object,
                false,
            ),
            (
                ClassId::Displayable,
                b"javax/microedition/lcdui/Displayable",
                ClassId::Object,
                true,
            ),
            (
                ClassId::Canvas,
                b"javax/microedition/lcdui/Canvas",
                ClassId::Displayable,
                true,
            ),
        ] {
            self.by_name.insert(name.to_vec(), id);
            self.bootstrap.push(ClassInfo {
                id,
                name: name.to_vec(),
                access_flags: if abstract_class { 0x0401 } else { 1 },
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
];

// Account for both constructors, callback defaults, and non-command calls.

pub(in crate::execution) fn register_methods(environment: &mut ClassEnvironment) {
    if environment.class(ClassId::Canvas).is_none() {
        return;
    }
    let has_commands = environment.class(ClassId::Command).is_some();
    let has_alerts = environment.id_for_name(alert::ALERT_NAME).is_some();
    let has_items = environment.class(ClassId::Item).is_some();
    let has_ticker = displayable::ticker_class(environment).is_some();
    let mut declare = |owner, name: &[u8], descriptor: &[u8], access_flags| {
        environment
            .class_mut(owner)
            .expect("UI class")
            .methods
            .push(MethodDeclaration {
                name: name.to_vec(),
                descriptor: descriptor.to_vec(),
                access_flags,
                program_method: None,
            });
    };
    declare(ClassId::Displayable, b"<init>", b"()V", 0);
    declare(ClassId::Canvas, b"<init>", b"()V", 4);
    for &call in CALLS {
        if call == UiCall::SetAlert && !has_alerts {
            continue;
        }
        if call == UiCall::SetCurrentItem && !has_items {
            continue;
        }
        if matches!(call, UiCall::GetTicker | UiCall::SetTicker) && !has_ticker {
            continue;
        }
        if !has_commands
            && matches!(
                call,
                UiCall::AddCommand | UiCall::RemoveCommand | UiCall::SetCommandListener
            )
        {
            continue;
        }
        let (name, descriptor) = call.signature();
        declare(
            call.owner(),
            name,
            descriptor,
            if call == UiCall::GetDisplay {
                9
            } else if matches!(
                call,
                UiCall::Repaint | UiCall::RepaintRegion | UiCall::ServiceRepaints
            ) {
                17
            } else {
                1
            },
        );
    }
    for &(name, descriptor) in CALLBACKS.iter().chain(POINTER_CALLBACKS) {
        declare(
            ClassId::Canvas,
            name,
            descriptor,
            if name == b"paint" { 0x0404 } else { 4 },
        );
    }
    game_canvas_binding::register_methods(environment);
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
        let parent = if owner == ClassId::Canvas {
            let index = queue
                .environment
                .class(ClassId::Displayable)
                .expect("Displayable")
                .methods
                .iter()
                .position(|m| m.name == b"<init>")
                .expect("constructor");
            enqueue_builtin(ClassId::Displayable, index, queue, pc)?
        } else {
            1
        };
        let mut method = bootstrap_super_constructor(owner, parent);
        method.access_flags = declaration.access_flags;
        method
    } else if let Some(call) = CALLS.iter().copied().find(|c| {
        c.owner() == owner
            && c.signature()
                == (
                    declaration.name.as_slice(),
                    declaration.descriptor.as_slice(),
                )
    }) {
        native_method(call, declaration.access_flags, queue.environment)
    } else if owner == ClassId::Canvas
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
        .expect("UI owner")
        .methods[index]
        .program_method = Some(id);
    Ok(id)
}

fn native_method(call: UiCall, access_flags: u16, environment: &ClassEnvironment) -> MethodProgram {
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
        op: Op::Lcdui(LcduiCall::Ui(call)),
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
        owner: call.owner(),
        access_flags,
        is_static,
        constructor: false,
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
    }
}

pub(in crate::execution) fn builtin_call(method: &MethodProgram) -> Option<UiCall> {
    if !is_ui_class(method.owner) {
        return None;
    }
    method.instructions.iter().find_map(|i| match i.op {
        Op::Lcdui(LcduiCall::Ui(call)) => Some(call),
        _ => None,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct CanvasState {
    pub id: ObjectId,
    pub(in crate::execution) reported_height: Option<u32>,
    pub(in crate::execution) full_screen: bool,
    pub shown: bool,
    pub dirty: Option<Rect>,
    pub commands: Vec<ObjectId>,
    pub listener: Option<ObjectId>,
    pub game: Option<game_canvas::GameCanvasState>,
}

impl CanvasState {
    pub(in crate::execution) fn new(id: ObjectId) -> Self {
        Self {
            id,
            reported_height: None,
            full_screen: false,
            shown: false,
            dirty: None,
            commands: Vec::new(),
            listener: None,
            game: None,
        }
    }

    pub(super) fn dimensions(&self, display: (u32, u32)) -> (u32, u32) {
        let (width, height) = display;
        let content_height = if self.full_screen || self.commands.is_empty() {
            height
        } else {
            normal_height(height)
        };
        (width, content_height)
    }

    fn repaint_all(&mut self, display: (u32, u32)) {
        let (width, height) = self.dimensions(display);
        self.dirty = Some(Rect {
            origin: Point { x: 0, y: 0 },
            width,
            height,
        });
    }
}

fn normal_height(display_height: u32) -> u32 {
    let row = form_render::canvas_command_row_height();
    if display_height > row {
        display_height - row
    } else {
        display_height
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct ScreenState {
    pub id: ObjectId,
    pub commands: Vec<ObjectId>,
    pub listener: Option<ObjectId>,
    pub scroll: u32,
    pub dirty: bool,
    pub painted_key: Option<displayable::ScreenPaintKey>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct UiState {
    pub screen: Surface,
    pub(in crate::execution) raster: super::screen_raster::ScreenRaster,
    // Host presentation cache, separate from the VM raster.
    pub(in crate::execution) last_completed_screen: Option<Surface>,
    pub display: Option<ObjectId>,
    pub current: Option<ObjectId>,
    pub pending: Option<Option<ObjectId>>,
    pub foreground: bool,
    pub desired_foreground: bool,
    pub started: bool,
    pub canvases: Vec<CanvasState>,
    pub screens: Vec<ScreenState>,
    pub active: Option<UiActivation>,
    pub(in crate::execution) service_waiters: Vec<UiServiceWaiter>,
    pub(in crate::execution) service_batches: Vec<UiServiceBatch>,
    pub pending_alert_return: Option<ObjectId>,
    pub alert: Option<AlertPresentation>,
    pub serial_runnables: VecDeque<ObjectId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) struct AlertPresentation {
    pub return_to: Option<ObjectId>,
    pub(in crate::execution) timer: AlertTimer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum AlertTimer {
    Idle,
    Armed(u64),
    Modal,
    Fired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) struct UiActivation {
    pub context: u64,
    pub displayable: ObjectId,
    pub kind: u8,
    pub graphics: Option<ObjectId>,
    pub delivery: Option<UiDelivery>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) struct UiServiceWaiter {
    pub(in crate::execution) context: u64,
    pub(in crate::execution) canvas: ObjectId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct UiServiceBatch {
    pub(in crate::execution) paint_context: u64,
    pub(in crate::execution) parent: Option<UiActivation>,
    pub(in crate::execution) waiters: Vec<UiServiceWaiter>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) struct UiDelivery {
    pub receiver: ObjectId,
    pub argument: ObjectId,
}

impl UiState {
    pub(in crate::execution) fn new(screen: Surface) -> Self {
        Self {
            screen,
            last_completed_screen: None,
            raster: Default::default(),
            display: None,
            current: None,
            pending: None,
            foreground: false,
            desired_foreground: false,
            started: false,
            canvases: Vec::new(),
            screens: Vec::new(),
            active: None,
            service_waiters: Vec::new(),
            service_batches: Vec::new(),
            pending_alert_return: None,
            alert: None,
            serial_runnables: VecDeque::new(),
        }
    }

    pub(in crate::execution) fn is_painting(&self) -> bool {
        self.active
            .is_some_and(|active| active.kind == 2 || active.kind == CUSTOM_ITEM_PAINT_EVENT)
            || self
                .service_batches
                .iter()
                .any(|batch| batch.parent.is_some_and(|parent| parent.kind == 2))
    }

    pub(super) fn reset_alert_timer(&mut self, id: ObjectId) {
        if self.current == Some(id) {
            if let Some(alert) = &mut self.alert {
                alert.timer = AlertTimer::Idle;
            }
        }
    }

    fn apply_pending_selection(
        &mut self,
        environment: &ClassEnvironment,
        objects: &[ObjectRecord],
    ) {
        if let Some(next) = self.pending.take() {
            let return_to = self.pending_alert_return.take();
            if let Some(id) = next {
                self.current = Some(id);
                self.alert =
                    alert::is_alert(environment, objects, id).then_some(AlertPresentation {
                        return_to,
                        timer: AlertTimer::Idle,
                    });
            }
        }
    }

    fn schedule_alert_return(&mut self) {
        let presentation = self.alert.expect("current Alert");
        self.pending_alert_return = None;
        if let Some(next) = presentation.return_to {
            self.pending = Some(Some(next));
        } else {
            self.current = None;
            self.alert = None;
            self.foreground = false;
            self.screen.pixels_mut().fill(0xffff_ffff);
        }
    }

    fn knows_displayable(
        &self,
        environment: &ClassEnvironment,
        objects: &[ObjectRecord],
        id: ObjectId,
    ) -> bool {
        self.canvas(id).is_some()
            || form::get(objects, id).is_some()
            || displayable::is_screen_object(environment, objects, id)
    }

    fn can_show(&self, objects: &[ObjectRecord], target: ObjectId) -> bool {
        self.display
            .and_then(|id| heap_object(objects, id))
            .and_then(|object| match object.body {
                ObjectBody::Display { midlet } => heap_object(objects, midlet),
                _ => None,
            })
            .is_some_and(|owner| owner.construction_complete)
            && heap_object(objects, target).is_some_and(|object| object.construction_complete)
    }

    pub(in crate::execution) fn canvas(&self, id: ObjectId) -> Option<&CanvasState> {
        self.canvases.iter().find(|c| c.id == id)
    }

    pub(super) fn canvas_mut(&mut self, id: ObjectId) -> Option<&mut CanvasState> {
        self.canvases.iter_mut().find(|canvas| canvas.id == id)
    }

    pub(in crate::execution) fn screen_state(&self, id: ObjectId) -> Option<&ScreenState> {
        self.screens.iter().find(|screen| screen.id == id)
    }

    pub(super) fn screen_state_mut(&mut self, id: ObjectId) -> &mut ScreenState {
        if let Some(index) = self.screens.iter().position(|screen| screen.id == id) {
            return &mut self.screens[index];
        }
        self.screens.push(ScreenState {
            id,
            commands: Vec::new(),
            listener: None,
            scroll: 0,
            dirty: true,
            painted_key: None,
        });
        self.screens.last_mut().expect("pushed screen state")
    }
}

impl IntMachine {
    fn ui_object(&self, value: Value, class: ClassId) -> Result<ObjectId, LcduiFault> {
        if value == Value::Null {
            return Err(LcduiFault::Guest(ClassId::NullPointerException));
        }
        let Value::Object(id) = value else {
            return Err(ExecutionError::UnsupportedClassOperation.into());
        };
        let Some(object) = heap_object(&self.objects, id) else {
            return Err(ExecutionError::UnsupportedClassOperation.into());
        };
        if !self
            .program
            .class_environment
            .is_assignable(object.class, class)
        {
            return Err(ExecutionError::UnsupportedClassOperation.into());
        }
        Ok(id)
    }

    pub(super) fn call_ui(
        &mut self,
        call: UiCall,
        arguments: &[Value],
        services: Option<&dyn SessionServiceHandler>,
    ) -> Result<Option<Value>, LcduiFault> {
        let receiver = self.ui_object(
            arguments[0],
            if call == UiCall::GetDisplay {
                ClassId::Midlet
            } else {
                call.owner()
            },
        )?;
        let ui = self
            .ui
            .as_ref()
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        match call {
            UiCall::GetDisplay => {
                if let Some(id) = ui.display {
                    if heap_object(&self.objects, id).expect("live object").body
                        != (ObjectBody::Display { midlet: receiver })
                    {
                        return Err(ExecutionError::UnsupportedClassOperation.into());
                    }
                    return Ok(Some(Value::Object(id)));
                }
                if self.objects.len() >= self.heap_limits.object_records {
                    return Err(ExecutionError::ObjectLimitExceeded.into());
                }
                self.objects
                    .try_reserve(1)
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                let id = self.available_object_id()?;
                self.push_non_user_object(ObjectRecord {
                    id,
                    class: ClassId::Display,
                    construction_complete: true,
                    body: ObjectBody::Display { midlet: receiver },
                    throwable_trace: None,
                });
                self.ui.as_mut().expect("UI").display = Some(id);
                Ok(Some(Value::Object(id)))
            }
            UiCall::GetCurrent => Ok(Some(ui.current.map_or(Value::Null, Value::Object))),
            UiCall::SetCurrent | UiCall::SetAlert => {
                let next = if call == UiCall::SetAlert {
                    let alert_class = self
                        .program
                        .class_environment
                        .id_for_name(alert::ALERT_NAME)
                        .ok_or(ExecutionError::UnsupportedClassOperation)?;
                    Some(self.ui_object(arguments[1], alert_class)?)
                } else if arguments[1] == Value::Null {
                    None
                } else {
                    Some(self.ui_object(arguments[1], ClassId::Displayable)?)
                };
                if next.is_some_and(|id| {
                    !ui.knows_displayable(&self.program.class_environment, &self.objects, id)
                }) {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                }
                let return_to = if call == UiCall::SetAlert {
                    Some(self.ui_object(arguments[2], ClassId::Displayable)?)
                } else {
                    next.filter(|&id| {
                        alert::is_alert(&self.program.class_environment, &self.objects, id)
                    })
                    .and(ui.current)
                };
                if let Some(id) = return_to {
                    if alert::is_alert(&self.program.class_environment, &self.objects, id) {
                        return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
                    }
                    if !ui.knows_displayable(&self.program.class_environment, &self.objects, id) {
                        return Err(ExecutionError::UnsupportedClassOperation.into());
                    }
                }
                let ui = self.ui.as_mut().expect("UI");
                ui.pending = Some(next);
                ui.pending_alert_return = return_to;
                ui.desired_foreground = next.is_some();
                if self.trace_enabled(TraceCategory::Lcdui) {
                    let target = next
                        .map_or_else(|| "null".to_owned(), |id| self.trace_object_class_name(id));
                    let summary = if call == UiCall::SetAlert {
                        let ret = return_to.map_or_else(
                            || "null".to_owned(),
                            |id| self.trace_object_class_name(id),
                        );
                        format!("Display.setCurrent(alert={target}, next={ret})")
                    } else {
                        format!("Display.setCurrent({target})")
                    };
                    self.record_trace(TraceCategory::Lcdui, None, summary);
                }
                Ok(None)
            }
            UiCall::SetCurrentItem => {
                let item = self.ui_object(arguments[1], ClassId::Item)?;
                if let Some(owner) = form::item_owner(&self.objects, item) {
                    let ui = self.ui.as_mut().expect("UI");
                    ui.pending = Some(Some(owner));
                    ui.pending_alert_return = None;
                    ui.desired_foreground = true;
                    if self.trace_enabled(TraceCategory::Lcdui) {
                        let owner_name = self.trace_object_class_name(owner);
                        self.record_trace(
                            TraceCategory::Lcdui,
                            None,
                            format!("Display.setCurrentItem(form={owner_name})"),
                        );
                    }
                }
                Ok(None)
            }
            UiCall::Width | UiCall::Height => {
                let form = form::get(&self.objects, receiver);
                if !ui.knows_displayable(&self.program.class_environment, &self.objects, receiver) {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                }
                let (width, height) = ui.screen.dimensions();
                let size = if call == UiCall::Width {
                    width
                } else {
                    if let Some(form) = form {
                        form::content_height(&self.objects, form, &ui.screen)
                    } else if displayable::is_screen_object(
                        &self.program.class_environment,
                        &self.objects,
                        receiver,
                    ) {
                        let title = displayable::get_title(&self.program, &self.objects, receiver);
                        form_render::content_height(&ui.screen, form::string(&self.objects, title))
                    } else {
                        ui.canvas(receiver)
                            .map_or(height, |canvas| canvas.dimensions((width, height)).1)
                    }
                };
                Ok(Some(Value::Int(size as i32)))
            }
            UiCall::IsShown => Ok(Some(Value::Int(i32::from(
                ui.canvas(receiver).is_some_and(|c| c.shown)
                    || ui.foreground
                        && ui.current == Some(receiver)
                        && (form::get(&self.objects, receiver).is_some()
                            || displayable::is_screen_instance(
                                &self.program.class_environment,
                                &self.objects,
                                receiver,
                            )),
            )))),
            UiCall::GetTitle => {
                if !ui.knows_displayable(&self.program.class_environment, &self.objects, receiver) {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                }
                Ok(Some(
                    displayable::get_title(&self.program, &self.objects, receiver)
                        .map_or(Value::Null, Value::Object),
                ))
            }
            UiCall::SetTitle => {
                if !ui.knows_displayable(&self.program.class_environment, &self.objects, receiver) {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                }
                let title = if arguments[1] == Value::Null {
                    None
                } else {
                    Some(self.ui_object(arguments[1], ClassId::String)?)
                };
                displayable::set_title(&self.program, &mut self.objects, receiver, title);
                if displayable::is_screen_object(
                    &self.program.class_environment,
                    &self.objects,
                    receiver,
                ) {
                    if let Some(ui) = &mut self.ui {
                        let screen = ui.screen_state_mut(receiver);
                        screen.dirty = true;
                        screen.painted_key = None;
                    }
                }
                Ok(None)
            }
            UiCall::GetTicker => {
                if !ui.knows_displayable(&self.program.class_environment, &self.objects, receiver) {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                }
                Ok(Some(displayable::get_ticker(
                    &self.program,
                    &self.objects,
                    receiver,
                )))
            }
            UiCall::SetTicker => {
                if !ui.knows_displayable(&self.program.class_environment, &self.objects, receiver) {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                }
                let ticker = if arguments[1] == Value::Null {
                    Value::Null
                } else {
                    let ticker_class = displayable::ticker_class(&self.program.class_environment)
                        .ok_or(ExecutionError::UnsupportedClassOperation)?;
                    Value::Object(self.ui_object(arguments[1], ticker_class)?)
                };
                displayable::set_ticker(&self.program, &mut self.objects, receiver, ticker);
                Ok(None)
            }
            UiCall::AddCommand | UiCall::RemoveCommand | UiCall::SetCommandListener => {
                let argument = if arguments[1] == Value::Null && call != UiCall::AddCommand {
                    None
                } else {
                    Some(self.ui_object(
                        arguments[1],
                        if call == UiCall::SetCommandListener {
                            ClassId::CommandListener
                        } else {
                            ClassId::Command
                        },
                    )?)
                };
                if let Some(form) = form::get_mut(&mut self.objects, receiver) {
                    register_command(
                        call,
                        argument,
                        &mut form.commands,
                        &mut form.command_listener,
                    )?;
                } else if displayable::is_screen_object(
                    &self.program.class_environment,
                    &self.objects,
                    receiver,
                ) {
                    let is_alert =
                        alert::is_alert(&self.program.class_environment, &self.objects, receiver);
                    let dismiss = is_alert
                        .then(|| alert::dismiss_command_id(&self.program, &self.static_fields))
                        .flatten();
                    if !(is_alert && dismiss.is_some() && argument == dismiss) {
                        let screen = self.ui.as_mut().expect("UI").screen_state_mut(receiver);
                        let previous_modal = screen.commands.len() > 1;
                        register_command(
                            call,
                            argument,
                            &mut screen.commands,
                            &mut screen.listener,
                        )?;
                        if is_alert && previous_modal != (screen.commands.len() > 1) {
                            screen.dirty = true;
                        }
                    }
                } else {
                    let display = ui.screen.dimensions();
                    let canvas = self
                        .ui
                        .as_mut()
                        .expect("UI")
                        .canvas_mut(receiver)
                        .ok_or(ExecutionError::UnsupportedClassOperation)?;
                    let count = canvas.commands.len();
                    let had_row = canvas.dimensions(display) != display;
                    register_command(call, argument, &mut canvas.commands, &mut canvas.listener)?;
                    if canvas.shown
                        && canvas.commands.len() != count
                        && (had_row || canvas.dimensions(display) != display)
                    {
                        canvas.repaint_all(display);
                    }
                }
                Ok(None)
            }
            UiCall::GetGameAction | UiCall::GetKeyCode => {
                let Value::Int(code) = arguments[1] else {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                };
                let result = if call == UiCall::GetGameAction {
                    game_canvas::game_action(code)
                } else {
                    game_canvas::key_code(code)
                };
                result
                    .map(|value| Some(Value::Int(value)))
                    .ok_or(LcduiFault::Guest(ClassId::IllegalArgumentException))
            }
            UiCall::GetKeyName => {
                let Value::Int(code) = arguments[1] else {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                };
                let name = displayable::key_name(code)
                    .ok_or(LcduiFault::Guest(ClassId::IllegalArgumentException))?;
                let text = JavaString::from_modified_utf8(name.as_bytes())
                    .map_err(|_| ExecutionError::UnsupportedClassOperation)?;
                let id = self.allocate_string(text, false).map_err(|err| match err {
                    strings::StringFault::Guest(c) => LcduiFault::Guest(c),
                    strings::StringFault::Host(h) => LcduiFault::Host(h),
                })?;
                Ok(Some(Value::Object(id)))
            }
            UiCall::SetFullScreenMode => {
                let Value::Int(enabled) = arguments[1] else {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                };
                let ui = self.ui.as_mut().expect("UI");
                let display = ui.screen.dimensions();
                let canvas = ui
                    .canvas_mut(receiver)
                    .ok_or(ExecutionError::UnsupportedClassOperation)?;
                let previous = canvas.dimensions(display);
                canvas.full_screen = enabled != 0;
                if canvas.shown && canvas.dimensions(display) != previous {
                    canvas.repaint_all(display);
                }
                Ok(None)
            }
            UiCall::Vibrate | UiCall::FlashBacklight => {
                let Value::Int(duration) = arguments[1] else {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                };
                if duration < 0 {
                    return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
                }
                Ok(Some(Value::Int(0)))
            }
            UiCall::CallSerially => {
                if arguments[1] == Value::Null {
                    return Ok(None);
                }
                let runnable = self.ui_object(arguments[1], ClassId::Runnable)?;
                let ui = self.ui.as_mut().expect("UI");
                if ui.serial_runnables.len() >= 256 {
                    return Err(ExecutionError::AllocationFailed.into());
                }
                ui.serial_runnables.push_back(runnable);
                Ok(None)
            }
            UiCall::IsColor => Ok(Some(Value::Int(1))),
            UiCall::NumColors => Ok(Some(Value::Int(16_777_216))),
            UiCall::NumAlphaLevels => Ok(Some(Value::Int(256))),
            UiCall::GetColor => {
                let Value::Int(specifier) = arguments[1] else {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                };
                let color = match specifier {
                    0 => 0x00ff_ffff,
                    1 => 0x0000_0000,
                    2 => 0x0000_0080,
                    3 => 0x00ff_ffff,
                    4 => 0x0080_8080,
                    5 => 0x0000_0080,
                    _ => return Err(LcduiFault::Guest(ClassId::IllegalArgumentException)),
                };
                Ok(Some(Value::Int(color)))
            }
            UiCall::HasPointerEvents | UiCall::HasPointerMotionEvents => Ok(Some(Value::Int(
                i32::from(services.is_none_or(|service| service.pointer_supported())),
            ))),
            UiCall::IsDoubleBuffered => Ok(Some(Value::Int(1))),
            UiCall::HasRepeatEvents => Ok(Some(Value::Int(i32::from(
                services.is_some_and(|service| service.key_repeat_supported()),
            )))),
            UiCall::ServiceRepaints => Ok(None),
            UiCall::Repaint | UiCall::RepaintRegion => {
                let canvas = ui
                    .canvas(receiver)
                    .ok_or(ExecutionError::UnsupportedClassOperation)?;
                let (width, height) = canvas.dimensions(ui.screen.dimensions());
                let rect = if call == UiCall::Repaint {
                    Some(Rect {
                        origin: Point { x: 0, y: 0 },
                        width,
                        height,
                    })
                } else {
                    clipped_region(arguments, width, height)
                };
                let canvas = self
                    .ui
                    .as_mut()
                    .expect("UI")
                    .canvas_mut(receiver)
                    .expect("Canvas checked above");
                if canvas.shown {
                    canvas.dirty = union(canvas.dirty, rect);
                }
                Ok(None)
            }
        }
    }

    pub(in crate::execution) fn service_repaints_pending(
        &self,
        arguments: &[Value],
        context: Option<u64>,
    ) -> Result<Option<ObjectId>, LcduiFault> {
        let receiver = self.ui_object(arguments[0], ClassId::Canvas)?;
        let ui = self
            .ui
            .as_ref()
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        let canvas = ui
            .canvas(receiver)
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        let painting = ui
            .active
            .filter(|active| active.kind == 2 && active.displayable == receiver);
        if painting.is_some_and(|paint| Some(paint.context) == context) {
            // A paint cannot wait for another paint of the same Canvas. Leave
            // its repaint request queued until the current callback returns.
            return Ok(None);
        }
        Ok((canvas.shown && (canvas.dirty.is_some() || painting.is_some())).then_some(receiver))
    }

    pub(in crate::execution) fn queue_service_repaints(
        &mut self,
        context: u64,
        canvas: ObjectId,
    ) -> Result<(), ExecutionError> {
        let ui = self
            .ui
            .as_mut()
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        if ui
            .service_waiters
            .iter()
            .any(|waiter| waiter.context == context)
            || ui
                .service_batches
                .iter()
                .any(|batch| batch.waiters.iter().any(|waiter| waiter.context == context))
        {
            return Err(ExecutionError::InvalidHeapState);
        }
        let waiter = UiServiceWaiter { context, canvas };
        if ui
            .canvas(canvas)
            .is_some_and(|canvas| canvas.dirty.is_none())
        {
            let active = ui.active.ok_or(ExecutionError::InvalidHeapState)?;
            // The repaint was already dispatched. Wait for the outer paint to finish
            // without taking responsibility for any future repaint requests.
            let paint_context = ui.service_batches.first().map_or(active.context, |batch| {
                batch
                    .parent
                    .filter(|parent| parent.kind == 2 && parent.displayable == canvas)
                    .map_or(batch.paint_context, |parent| parent.context)
            });
            if let Some(batch) = ui
                .service_batches
                .iter_mut()
                .find(|batch| batch.paint_context == paint_context)
            {
                batch
                    .waiters
                    .try_reserve(1)
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                batch.waiters.push(waiter);
            } else {
                ui.service_batches
                    .try_reserve(1)
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                let mut waiters = Vec::new();
                waiters
                    .try_reserve(1)
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                waiters.push(waiter);
                ui.service_batches.insert(
                    0,
                    UiServiceBatch {
                        paint_context,
                        parent: None,
                        waiters,
                    },
                );
            }
            return Ok(());
        }
        ui.service_waiters
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        ui.service_waiters.push(waiter);
        Ok(())
    }

    pub(in crate::execution) fn pending_service_repaints_context(
        &self,
        context: u64,
    ) -> Option<ObjectId> {
        let ui = self.ui.as_ref()?;
        ui.service_waiters
            .iter()
            .chain(ui.service_batches.iter().flat_map(|batch| &batch.waiters))
            .find(|waiter| waiter.context == context)
            .map(|waiter| waiter.canvas)
    }
}

pub(super) fn register_command(
    call: UiCall,
    argument: Option<ObjectId>,
    commands: &mut Vec<ObjectId>,
    listener: &mut Option<ObjectId>,
) -> Result<(), LcduiFault> {
    match call {
        UiCall::AddCommand => {
            let command = argument.expect("non-null command");
            if !commands.contains(&command) {
                commands
                    .try_reserve(1)
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                commands.push(command);
            }
        }
        UiCall::RemoveCommand => commands.retain(|id| Some(*id) != argument),
        UiCall::SetCommandListener => *listener = argument,
        _ => unreachable!("command registration"),
    }
    Ok(())
}

impl IntMachine {
    pub(super) fn validate_screen_graphics(
        &self,
        index: usize,
        _context: Option<u64>,
    ) -> Result<(), ExecutionError> {
        let ObjectBody::Graphics {
            target: GraphicsTarget::Screen { .. },
            ..
        } = &self.objects[index].body
        else {
            return Ok(());
        };
        if self.ui.is_some() {
            Ok(())
        } else {
            Err(ExecutionError::UnsupportedClassOperation)
        }
    }
}

/// A registered command on the visible displayable. Labels borrow VM-owned UTF-16.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DisplayCommand<'a> {
    pub handle: HostObjectHandle,
    pub short_label: &'a [u16],
    pub long_label: Option<&'a [u16]>,
    pub command_type: i32,
    pub priority: i32,
}

/// Host presentation data for a TextField in the foreground Form.
pub struct DisplayTextField<'a> {
    pub handle: HostObjectHandle,
    pub label: Option<&'a [u16]>,
    /// Password fields omit their contents from host presentation metadata.
    pub text: Option<&'a [u16]>,
    pub max_size: usize,
    pub constraints: i32,
}

/// A ChoiceGroup in the foreground Form and its visual option data.
pub struct DisplayChoiceGroup<'a> {
    pub handle: HostObjectHandle,
    pub label: Option<&'a [u16]>,
    pub kind: ChoiceGroupKind,
    choices: choice::ChoiceView<'a>,
    objects: &'a [ObjectRecord],
}

impl<'a> DisplayChoiceGroup<'a> {
    pub fn elements(&self) -> impl Iterator<Item = DisplayChoiceElement<'a>> + '_ {
        display_choice_elements(self.choices, self.objects)
    }
}

fn display_choice_elements<'a>(
    choices: choice::ChoiceView<'a>,
    objects: &'a [ObjectRecord],
) -> impl Iterator<Item = DisplayChoiceElement<'a>> {
    (0..choices.len()).filter_map(move |index| {
        Some(DisplayChoiceElement {
            text: choices.element_text(objects, index)?,
            image: choices
                .element_image(objects, index)
                .map(RasterImage::surface),
            selected: choices.is_selected(index).unwrap_or(false),
        })
    })
}

/// A rendered choice label, its display image and selected state.
pub struct DisplayChoiceElement<'a> {
    pub text: &'a [u16],
    pub image: Option<&'a Surface>,
    pub selected: bool,
}

/// Selection behavior of a foreground MIDP List.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayListKind {
    Exclusive,
    Multiple,
    Implicit,
}

/// Presentation and input data for the foreground List.
pub struct DisplayList<'a> {
    pub handle: HostObjectHandle,
    pub title: Option<&'a [u16]>,
    pub kind: DisplayListKind,
    pub focus: Option<usize>,
    pub select_command: Option<HostObjectHandle>,
    choices: choice::ChoiceView<'a>,
    objects: &'a [ObjectRecord],
}

impl<'a> DisplayList<'a> {
    /// Lists elements in guest order with their rendered image snapshots.
    pub fn elements(&self) -> impl Iterator<Item = DisplayChoiceElement<'a>> + '_ {
        display_choice_elements(self.choices, self.objects)
    }
}

struct CommandTarget<'a> {
    id: ObjectId,
    commands: &'a [ObjectId],
    listener: Option<ObjectId>,
    implicit_dismiss: Option<ObjectId>,
}

impl SchedulerMachine {
    fn visible_displayable_for_input(&self) -> Option<ObjectId> {
        let ui = self.engine.ui.as_ref()?;
        if !ui.foreground
            || !ui.desired_foreground
            || !self.ui_foreground_override.unwrap_or(ui.started)
            || ui.pending.is_some()
        {
            return None;
        }
        ui.current
    }

    fn visible_command_target(&self) -> Option<CommandTarget<'_>> {
        let id = self.visible_displayable_for_input()?;
        if let Some(form) = form::get(&self.engine.objects, id) {
            return Some(CommandTarget {
                id,
                commands: &form.commands,
                listener: form.command_listener,
                implicit_dismiss: None,
            });
        }
        if displayable::is_screen_object(
            &self.engine.program.class_environment,
            &self.engine.objects,
            id,
        ) {
            let ui = self.engine.ui.as_ref()?;
            let (commands, listener) = ui
                .screen_state(id)
                .map_or((&[][..], None), |s| (s.commands.as_slice(), s.listener));
            let implicit_dismiss = (alert::is_alert(
                &self.engine.program.class_environment,
                &self.engine.objects,
                id,
            ) && commands.is_empty())
            .then(|| alert::dismiss_command_id(&self.engine.program, &self.engine.static_fields))
            .flatten();
            return Some(CommandTarget {
                id,
                commands,
                listener,
                implicit_dismiss,
            });
        }
        let ui = self.engine.ui.as_ref()?;
        let canvas = ui.canvas(id).filter(|canvas| canvas.shown)?;
        Some(CommandTarget {
            id,
            commands: &canvas.commands,
            listener: canvas.listener,
            implicit_dismiss: None,
        })
    }

    /// The current List while it accepts host input.
    pub fn visible_list(&self) -> Option<DisplayList<'_>> {
        let id = self.visible_displayable_for_input()?;
        let objects = &self.engine.objects;
        let state = list::view(&self.engine.program, objects, id)?;
        let kind = if state.implicit {
            DisplayListKind::Implicit
        } else if state.choices.kind == ChoiceGroupKind::Multiple {
            DisplayListKind::Multiple
        } else {
            DisplayListKind::Exclusive
        };
        Some(DisplayList {
            handle: self.engine.host_handle(id),
            title: state.title,
            kind,
            focus: (!state.choices.is_empty()).then_some(state.focus),
            select_command: state.visible_select().map(|id| self.engine.host_handle(id)),
            choices: state.choices,
            objects,
        })
    }

    pub fn select_list_element(
        &mut self,
        list: HostObjectHandle,
        index: usize,
    ) -> Result<(), SchedulerActivationError> {
        use SchedulerActivationError as Error;
        if self.failure.is_some() {
            return Err(Error::ExecutionFailed);
        }
        let id = self
            .engine
            .resolve_host_handle(list)
            .ok_or(Error::InvalidReceiver)?;
        if self.visible_displayable_for_input() != Some(id) {
            return Err(Error::InvalidContext);
        }
        let ui = self.engine.ui.as_ref().ok_or(Error::InvalidContext)?;
        if ui.active.is_some() {
            return Err(Error::ContextStillActive);
        }
        let listener = ui.screen_state(id).and_then(|s| s.listener);
        let activation = self.apply_list_selection(listener, id, index)?;
        if let Some(ui) = &mut self.engine.ui {
            ui.screen_state_mut(id).dirty = true;
            ui.active = activation;
        }
        Ok(())
    }

    fn apply_list_selection(
        &mut self,
        listener: Option<ObjectId>,
        id: ObjectId,
        index: usize,
    ) -> Result<Option<UiActivation>, SchedulerActivationError> {
        use SchedulerActivationError as Error;
        let (selected, implicit, len, command) = {
            let state = list::view(&self.engine.program, &self.engine.objects, id)
                .ok_or(Error::InvalidReceiver)?;
            let current = state
                .choices
                .is_selected(index)
                .ok_or(Error::InvalidArgument)?;
            let selected = state.choices.kind != ChoiceGroupKind::Multiple || !current;
            (
                selected,
                state.implicit,
                state.choices.len(),
                state.visible_select(),
            )
        };
        let callback = match command.zip(listener) {
            Some((command, listener)) => {
                Some(self.prepare_command_delivery(listener, command, id)?)
            }
            None => None,
        };
        choice::set_selection(
            &self.engine.program,
            &mut self.engine.objects,
            id,
            index,
            selected,
        );
        let next_focus = if implicit {
            choice::view(&self.engine.program, &self.engine.objects, id)
                .and_then(|c| c.selected_index())
                .unwrap_or(0)
        } else {
            index.min(len.saturating_sub(1))
        };
        list::set_focus(
            &self.engine.program,
            &mut self.engine.objects,
            id,
            next_focus,
        );
        Ok(callback)
    }

    /// Inspects the foreground TextBox when one is visible for input.
    pub fn visible_text_box(&self) -> Option<DisplayTextField<'_>> {
        let id = self.visible_displayable_for_input()?;
        let info = displayable::text_box_info(&self.engine.program, &self.engine.objects, id)?;
        let password = info.constraints & text_field_value::PASSWORD != 0;
        Some(DisplayTextField {
            handle: self.engine.host_handle(id),
            label: info.title,
            text: if password { None } else { info.text },
            max_size: info.max_size,
            constraints: info.constraints,
        })
    }

    /// Commits user text into the foreground TextBox.
    pub fn edit_text_box(
        &mut self,
        text_box: HostObjectHandle,
        text: &[u16],
    ) -> Result<bool, SchedulerActivationError> {
        use SchedulerActivationError as Error;

        if self.failure.is_some() {
            return Err(Error::ExecutionFailed);
        }
        let id = self
            .engine
            .resolve_host_handle(text_box)
            .ok_or(Error::InvalidReceiver)?;
        if self.visible_displayable_for_input() != Some(id) {
            return Err(Error::InvalidContext);
        }
        if self
            .engine
            .ui
            .as_ref()
            .is_some_and(|ui| ui.active.is_some())
        {
            return Err(Error::ContextStillActive);
        }
        let info = displayable::text_box_info(&self.engine.program, &self.engine.objects, id)
            .ok_or(Error::InvalidReceiver)?;
        if info.constraints & text_field_value::UNEDITABLE != 0
            || text.len() > info.max_size
            || !text_field_value::valid_text(info.constraints, text)
        {
            return Err(Error::InvalidArgument);
        }
        if info.text == Some(text) {
            return Ok(false);
        }
        let value = JavaString::from_units(text).map_err(|_| Error::AllocationFailed)?;
        let need = gc::AllocationNeed::String(text.len() * 2);
        if gc::under_pressure(&self.engine, need) {
            let plan = self
                .engine
                .plan_collection(&self.contexts, &self.monitors)
                .map_err(|_| Error::AllocationFailed)?;
            self.engine
                .apply_collection(plan, &mut self.monitors, Some(&mut self.active_monitors));
        }
        let value_id = self
            .engine
            .allocate_string(value, false)
            .map_err(|_| Error::AllocationFailed)?;
        if !displayable::write_text_box_string(
            &self.engine.program,
            &mut self.engine.objects,
            id,
            value_id,
        ) {
            return Err(Error::InvalidReceiver);
        }
        if let Some(ui) = &mut self.engine.ui {
            ui.screen_state_mut(id).painted_key = None;
        }
        Ok(true)
    }

    /// Lists TextFields in the foreground Form in item order.
    pub fn visible_text_fields(&self) -> impl Iterator<Item = DisplayTextField<'_>> {
        let program = &self.engine.program;
        let objects = &self.engine.objects;
        self.visible_displayable_for_input()
            .and_then(|id| form::get(objects, id))
            .into_iter()
            .flat_map(|form| form.items.iter().copied())
            .filter_map(|id| {
                let info = form_items::text_field_info(program, objects, id)?;
                let password = info.constraints & text_field_value::PASSWORD != 0;
                Some(DisplayTextField {
                    handle: self.engine.host_handle(id),
                    label: form::string(objects, form::item_label(objects, id)),
                    text: if password { None } else { info.text },
                    max_size: info.max_size,
                    constraints: info.constraints,
                })
            })
    }

    /// Lists ChoiceGroups in the foreground Form in guest item order.
    pub fn visible_choice_groups(&self) -> impl Iterator<Item = DisplayChoiceGroup<'_>> {
        let program = &self.engine.program;
        let objects = &self.engine.objects;
        self.visible_displayable_for_input()
            .and_then(|id| form::get(objects, id))
            .into_iter()
            .flat_map(|form| form.items.iter().copied())
            .filter_map(|id| {
                let choices = choice::group_view(program, objects, id)?;
                Some(DisplayChoiceGroup {
                    handle: self.engine.host_handle(id),
                    label: form::string(objects, form::item_label(objects, id)),
                    kind: choices.kind,
                    choices,
                    objects,
                })
            })
    }

    pub fn select_choice(
        &mut self,
        group: HostObjectHandle,
        index: usize,
        selected: bool,
    ) -> Result<bool, SchedulerActivationError> {
        use SchedulerActivationError as Error;
        if self.failure.is_some() {
            return Err(Error::ExecutionFailed);
        }
        let id = self
            .engine
            .resolve_host_handle(group)
            .ok_or(Error::InvalidReceiver)?;
        let choices = choice::group_view(&self.engine.program, &self.engine.objects, id)
            .ok_or(Error::InvalidReceiver)?;
        let owner = form::item_owner(&self.engine.objects, id);
        let displayable = self.visible_item_form(owner)?;
        if !choices
            .changes_selection(index, selected)
            .ok_or(Error::InvalidArgument)?
        {
            return Ok(false);
        }
        self.start_item_state_change(displayable, id)?;
        self.engine.update_choice_selection(id, index, selected);
        Ok(true)
    }

    pub(super) fn visible_item_form(
        &self,
        owner: Option<ObjectId>,
    ) -> Result<ObjectId, SchedulerActivationError> {
        use SchedulerActivationError as Error;
        let displayable = self
            .visible_displayable_for_input()
            .filter(|&displayable| owner == Some(displayable))
            .ok_or(Error::InvalidContext)?;
        if self
            .engine
            .ui
            .as_ref()
            .expect("foreground Form")
            .active
            .is_some()
        {
            return Err(Error::ContextStillActive);
        }
        Ok(displayable)
    }

    pub(super) fn start_item_state_change(
        &mut self,
        displayable: ObjectId,
        item: ObjectId,
    ) -> Result<(), SchedulerActivationError> {
        let Some(receiver) = form::get(&self.engine.objects, displayable)
            .expect("foreground Form")
            .listener
        else {
            return Ok(());
        };
        let context = self.spawn_callback_owned(
            receiver,
            form_binding::ITEM_STATE_CHANGED.0,
            OwnedCallbackArgument::Item(item),
        )?;
        self.engine.ui.as_mut().expect("foreground Form").active = Some(UiActivation {
            context,
            displayable,
            kind: ITEM_STATE_EVENT,
            graphics: None,
            delivery: Some(UiDelivery {
                receiver,
                argument: item,
            }),
        });
        Ok(())
    }

    pub fn edit_text_field(
        &mut self,
        field: HostObjectHandle,
        text: &[u16],
    ) -> Result<bool, SchedulerActivationError> {
        use SchedulerActivationError as Error;

        if self.failure.is_some() {
            return Err(Error::ExecutionFailed);
        }
        let id = self
            .engine
            .resolve_host_handle(field)
            .ok_or(Error::InvalidReceiver)?;
        let info = form_items::text_field_info(&self.engine.program, &self.engine.objects, id)
            .ok_or(Error::InvalidReceiver)?;
        let owner = form::item_owner(&self.engine.objects, id);
        let displayable = self.visible_item_form(owner)?;
        if info.constraints & text_field_value::UNEDITABLE != 0
            || text.len() > info.max_size
            || !text_field_value::valid_text(info.constraints, text)
        {
            return Err(Error::InvalidArgument);
        }
        if info.text == Some(text) {
            return Ok(false);
        }
        let value = JavaString::from_units(text).map_err(|_| Error::AllocationFailed)?;
        let need = gc::AllocationNeed::String(text.len() * 2);
        if gc::under_pressure(&self.engine, need) {
            let plan = self
                .engine
                .plan_collection(&self.contexts, &self.monitors)
                .map_err(|_| Error::AllocationFailed)?;
            self.engine
                .apply_collection(plan, &mut self.monitors, Some(&mut self.active_monitors));
        }
        let value = self
            .engine
            .allocate_string(value, false)
            .map_err(|_| Error::AllocationFailed)?;
        if let Err(error) = self.start_item_state_change(displayable, id) {
            let discarded = self.engine.objects.pop().expect("new String");
            debug_assert_eq!(discarded.id, value);
            self.engine.string_bytes -= discarded.string_bytes();
            self.engine.next_object_id = value.0;
            return Err(error);
        }
        form_items::write_text_field_string(
            &self.engine.program,
            &mut self.engine.objects,
            id,
            value,
        );
        Ok(true)
    }

    /// Lists commands in registration order. Presentation and placement are host policy.
    pub fn visible_commands(&self) -> impl Iterator<Item = DisplayCommand<'_>> {
        self.visible_command_target()
            .into_iter()
            .flat_map(|target| {
                let list = list::view(&self.engine.program, &self.engine.objects, target.id);
                let configured_select = list.as_ref().and_then(|l| l.select);
                let select = list.as_ref().and_then(list::ListView::visible_select);
                target
                    .commands
                    .iter()
                    .copied()
                    .filter(move |&command| {
                        !(configured_select == Some(command) && select.is_none())
                    })
                    .chain(select.filter(|id| !target.commands.contains(id)))
                    .chain(target.implicit_dismiss)
            })
            .filter_map(|id| {
                let data = self.engine.command_data(id)?;
                Some(DisplayCommand {
                    handle: self.engine.host_handle(id),
                    short_label: data.short_label,
                    long_label: data.long_label,
                    command_type: data.command_type,
                    priority: data.priority,
                })
            })
    }

    pub fn activate_command(
        &mut self,
        displayable: HostObjectHandle,
        command: HostObjectHandle,
    ) -> Result<(), SchedulerActivationError> {
        let displayable = self
            .engine
            .resolve_host_handle(displayable)
            .ok_or(SchedulerActivationError::InvalidReceiver)?;
        let command = self
            .engine
            .resolve_host_handle(command)
            .ok_or(SchedulerActivationError::InvalidArgument)?;
        let target = self
            .visible_command_target()
            .filter(|target| target.id == displayable)
            .ok_or(SchedulerActivationError::InvalidContext)?;
        let list = list::view(&self.engine.program, &self.engine.objects, displayable);
        let configured_select = list.as_ref().and_then(|l| l.select);
        let visible_select = list.as_ref().and_then(list::ListView::visible_select);
        if (configured_select == Some(command) && visible_select.is_none())
            || !target.commands.contains(&command)
                && target.implicit_dismiss != Some(command)
                && visible_select != Some(command)
        {
            return Err(SchedulerActivationError::InvalidArgument);
        }
        let ui = self.engine.ui.as_ref().expect("visible displayable");
        if ui.active.is_some() {
            return Err(SchedulerActivationError::ContextStillActive);
        }
        let activation = if let Some(receiver) = target.listener {
            Some(self.prepare_command_delivery(receiver, command, displayable)?)
        } else if ui.alert.is_some() {
            None
        } else {
            return Err(SchedulerActivationError::InvalidContext);
        };
        let ui = self.engine.ui.as_mut().expect("visible displayable");
        if let Some(alert) = &mut ui.alert {
            alert.timer = AlertTimer::Fired;
            if activation.is_none() {
                ui.schedule_alert_return();
            }
        }
        ui.active = activation;
        Ok(())
    }

    fn prepare_command_delivery(
        &mut self,
        receiver: ObjectId,
        command: ObjectId,
        displayable: ObjectId,
    ) -> Result<UiActivation, SchedulerActivationError> {
        let context = self.spawn_callback_owned(
            receiver,
            command::ACTION.0,
            OwnedCallbackArgument::Command(command, displayable),
        )?;
        Ok(UiActivation {
            context,
            displayable,
            kind: COMMAND_EVENT,
            graphics: None,
            delivery: Some(UiDelivery {
                receiver,
                argument: command,
            }),
        })
    }

    pub(in crate::execution) fn alert_deadline(&self) -> Option<u64> {
        let ui = self.engine.ui.as_ref()?;
        if !ui.foreground
            || ui.pending.is_some()
            || !ui.desired_foreground
            || !self.ui_foreground_override.unwrap_or(ui.started)
        {
            return None;
        }
        match ui.alert?.timer {
            AlertTimer::Armed(deadline) => Some(deadline),
            _ => None,
        }
    }

    pub fn configure_ui(&mut self, mut surface: Surface) -> Option<Surface> {
        if uses_ui(&self.engine.program) {
            for pixel in surface.pixels_mut() {
                *pixel |= 0xff00_0000;
            }
            self.engine.ui = Some(UiState::new(surface));
            None
        } else {
            Some(surface)
        }
    }

    pub fn ui_surface(&self) -> Option<&Surface> {
        self.engine.ui.as_ref().map(|ui| &ui.screen)
    }

    pub fn presented_ui_surface(&self) -> Option<&Surface> {
        let ui = self.engine.ui.as_ref()?;
        if ui.raster.published_gpu {
            None
        } else if ui.is_painting() {
            ui.last_completed_screen.as_ref()
        } else {
            Some(&ui.screen)
        }
    }

    pub fn has_active_pointer(&self) -> bool {
        self.engine
            .ui
            .as_ref()
            .and_then(|ui| ui.active)
            .is_some_and(|active| is_pointer(active.kind))
    }

    /// The single current Canvas, independently of the foreground grant.
    pub fn current_canvas(&self) -> Option<HostObjectHandle> {
        let ui = self.engine.ui.as_ref()?;
        let id = ui.current?;
        ui.canvas(id).map(|_| self.engine.host_handle(id))
    }

    /// The applied display selection, including a high-level screen.
    pub fn current_displayable(&self) -> Option<HostObjectHandle> {
        let id = self.engine.ui.as_ref()?.current?;
        Some(self.engine.host_handle(id))
    }
    pub fn display_object(&self) -> Option<HostObjectHandle> {
        self.engine
            .ui
            .as_ref()?
            .display
            .map(|id| self.engine.host_handle(id))
    }
    pub fn canvas_is_shown(&self, canvas: HostObjectHandle) -> bool {
        let Some(canvas) = self.engine.resolve_host_handle(canvas) else {
            return false;
        };
        self.engine
            .ui
            .as_ref()
            .and_then(|ui| ui.canvas(canvas))
            .is_some_and(|c| c.shown)
    }

    pub fn set_ui_foreground(&mut self, foreground: bool) -> Result<(), SchedulerActivationError> {
        if self.failure.is_some() {
            return Err(SchedulerActivationError::ExecutionFailed);
        }
        let ui = self
            .engine
            .ui
            .as_mut()
            .ok_or(SchedulerActivationError::InvalidContext)?;
        self.ui_foreground_override = Some(foreground);
        if foreground {
            ui.desired_foreground = true;
        }
        Ok(())
    }

    // Only the lifecycle controller may use the saved startup phase for AMS policy.
    pub fn enable_lifecycle_ui_control(&mut self) {
        self.ui_foreground_override = None;
    }

    pub fn ui_started(&self) -> Option<bool> {
        self.engine.ui.as_ref().map(|ui| ui.started)
    }

    pub fn mark_ui_started(&mut self) {
        if let Some(ui) = self.engine.ui.as_mut() {
            ui.started = true;
        }
    }

    pub(in crate::execution) fn initial_canvas_startup(&self, ui: &UiState) -> Option<u64> {
        if self.ui_foreground_override.is_some()
            || !ui.started
            || ui.foreground
            || !ui.desired_foreground
            || ui.active.is_some()
            || !ui.service_waiters.is_empty()
            || !ui.serial_runnables.is_empty()
            || !ui
                .pending
                .unwrap_or(ui.current)
                .is_some_and(|id| ui.canvas(id).is_some())
        {
            return None;
        }
        // Let runnable startup finish preparing its first Canvas. If startApp
        // blocks, the display can proceed and satisfy any dependency on paint.
        let id = self.thread_id_at(0)?;
        let root = self.context(id)?;
        (root.blocked.is_none()
            && root.terminal.is_none()
            && self.engine.program.methods[root.root_method].name == b"startApp")
            .then_some(id)
    }

    pub(in crate::execution) fn ui_work_ready(&self) -> bool {
        let Some(ui) = &self.engine.ui else {
            return false;
        };
        if self.initial_canvas_startup(ui).is_some() {
            return false;
        }
        if let Some(active) = ui.active {
            return ui
                .service_waiters
                .iter()
                .any(|waiter| waiter.context == active.context)
                || self.thread_terminal_outcome(active.context).is_some();
        }
        if !ui.service_waiters.is_empty() {
            return true;
        }
        if ui.pending.is_some() {
            return true;
        }
        let Some(id) = ui.current else {
            return false;
        };
        let allowed = self.ui_foreground_override.unwrap_or(ui.started);
        if alert::is_alert(
            &self.engine.program.class_environment,
            &self.engine.objects,
            id,
        ) || list::is_list(
            &self.engine.program.class_environment,
            &self.engine.objects,
            id,
        ) {
            let foreground =
                ui.desired_foreground && allowed && ui.can_show(&self.engine.objects, id);
            let dirty = ui.screen_state(id).is_none_or(|s| s.dirty);
            return foreground != ui.foreground || foreground && dirty;
        }
        if let Some(form) = form::get(&self.engine.objects, id) {
            let foreground =
                ui.desired_foreground && allowed && ui.can_show(&self.engine.objects, id);
            return foreground != ui.foreground || foreground && form.dirty;
        }
        if ui
            .canvases
            .iter()
            .any(|canvas| canvas.shown && (!ui.desired_foreground || !allowed))
        {
            return true;
        }
        let Some(current) = ui.canvas(id) else {
            return false;
        };
        if current.shown {
            return current.dirty.is_some()
                || current.reported_height != Some(current.dimensions(ui.screen.dimensions()).1);
        }
        ui.desired_foreground && allowed && ui.can_show(&self.engine.objects, current.id)
    }

    pub fn lifecycle_contexts_valid(&self) -> bool {
        let Some(ui) = self.engine.ui.as_ref() else {
            return self
                .contexts
                .iter()
                .skip(1)
                .find(|context| {
                    context.guest_thread.is_none()
                        && !media::owns_context(&self.engine.objects, context.id)
                })
                .is_none();
        };
        let ui_contexts = ui
            .service_batches
            .iter()
            .filter_map(|batch| batch.parent.map(|parent| parent.context))
            .chain(ui.active.map(|active| active.context));
        self.contexts
            .iter()
            .skip(1)
            .filter(|context| {
                context.guest_thread.is_none()
                    && !media::owns_context(&self.engine.objects, context.id)
            })
            .map(|context| context.id)
            .eq(ui_contexts)
    }

    pub(in crate::execution) fn pump_ui(
        &mut self,
        handler: &mut dyn SessionServiceHandler,
    ) -> Result<(), ExecutionError> {
        if let Some(ui) = &self.engine.ui {
            if self.initial_canvas_startup(ui).is_some() {
                // startApp may poll getCurrent before it can finish initializing the Canvas.
                // Apply the selection here while keeping the first presentation deferred.
                if let Some(ui) = &mut self.engine.ui {
                    ui.apply_pending_selection(
                        &self.engine.program.class_environment,
                        &self.engine.objects,
                    );
                }
                return Ok(());
            }
            // Fast path: when a UI callback (e.g. Canvas.paint) is actively executing
            // and no serviceRepaints waiter is attached, pumping UI is a no-op.
            if let Some(active) = ui.active {
                if ui.service_waiters.is_empty()
                    && self.thread_terminal_outcome(active.context).is_none()
                {
                    return Ok(());
                }
            } else if ui.service_waiters.is_empty()
                && ui.pending.is_none()
                && ui.serial_runnables.is_empty()
                && ui.alert.is_none()
                && handler.ui_input().is_none()
            {
                let allowed = self.ui_foreground_override.unwrap_or(ui.started);
                if ui.foreground && ui.desired_foreground && allowed {
                    if let Some(current) = ui.current {
                        if let Some(canvas) = ui.canvas(current) {
                            let dimensions = canvas.dimensions(ui.screen.dimensions());
                            if canvas.shown
                                && canvas.dirty.is_none()
                                && canvas.reported_height == Some(dimensions.1)
                                && !ui.canvases.iter().any(|c| c.shown && c.id != current)
                            {
                                return Ok(());
                            }
                        }
                    }
                }
            }
        } else {
            return Ok(());
        }
        let Some(mut ui) = self.engine.ui.take() else {
            return Ok(());
        };
        let mut result = self.pump_ui_inner(&mut ui, handler);
        if result.is_ok() && !ui.is_painting() {
            result = ui.publish_raster(self.engine.renderer_3d.as_deref_mut());
        }
        if result.is_ok() && ui.active.is_none() {
            if let Some(runnable) = ui.serial_runnables.pop_front() {
                result = self.start_serial_runnable(&mut ui, runnable);
            }
        }
        self.engine.ui = Some(ui);
        result
    }

    fn start_serial_runnable(
        &mut self,
        ui: &mut UiState,
        runnable: ObjectId,
    ) -> Result<(), ExecutionError> {
        let context = self
            .spawn_callback_owned(runnable, b"run", OwnedCallbackArgument::None)
            .map_err(|error| {
                diagnostics::record_runtime_detail(format!("start_serial_runnable: {error:?}"));
                match error {
                    SchedulerActivationError::AllocationFailed => ExecutionError::AllocationFailed,
                    _ => ExecutionError::UnsupportedClassOperation,
                }
            })?;
        ui.active = Some(UiActivation {
            context,
            displayable: runnable,
            kind: SERIAL_RUNNABLE_EVENT,
            graphics: None,
            delivery: None,
        });
        Ok(())
    }

    fn pump_alert_timer(&mut self, ui: &mut UiState, now: u64) -> Result<(), ExecutionError> {
        let Some(mut timer) = ui.alert.map(|presentation| presentation.timer) else {
            return Ok(());
        };
        if timer == AlertTimer::Fired {
            return Ok(());
        }
        if !ui.foreground
            || !ui.desired_foreground
            || !self.ui_foreground_override.unwrap_or(ui.started)
        {
            if let Some(presentation) = &mut ui.alert {
                presentation.timer = AlertTimer::Idle;
            }
            return Ok(());
        }
        if ui.pending.is_some() {
            return Ok(());
        }
        let id = ui.current.ok_or(ExecutionError::InvalidHeapState)?;
        let screen = ui.screen_state(id);
        let screen_dirty = screen.is_none_or(|s| s.dirty);
        let screen_listener = screen.and_then(|s| s.listener);
        let first_command = screen.and_then(|s| s.commands.first().copied());
        if timer == AlertTimer::Idle || screen_dirty {
            let timeout = alert::effective_timeout(
                &self.engine.program,
                &self.engine.objects,
                screen,
                id,
                &ui.screen,
            );
            if timeout == alert::FOREVER {
                if let Some(presentation) = &mut ui.alert {
                    presentation.timer = AlertTimer::Modal;
                }
                return Ok(());
            }
            if !matches!(timer, AlertTimer::Armed(_)) {
                let nanos = (timeout as u64) * 1_000_000;
                timer = AlertTimer::Armed(now.saturating_add(nanos).min(MAX_VIRTUAL_NANOS));
                if let Some(presentation) = &mut ui.alert {
                    presentation.timer = timer;
                }
            }
        }
        match timer {
            AlertTimer::Armed(deadline) if deadline <= now => {
                if let Some(presentation) = &mut ui.alert {
                    presentation.timer = AlertTimer::Fired;
                }
                if let Some(listener) = screen_listener {
                    let command = first_command
                        .or_else(|| {
                            alert::dismiss_command_id(
                                &self.engine.program,
                                &self.engine.static_fields,
                            )
                        })
                        .ok_or(ExecutionError::InvalidHeapState)?;
                    ui.active = Some(
                        self.prepare_command_delivery(listener, command, id)
                            .map_err(|_| ExecutionError::UnsupportedClassOperation)?,
                    );
                } else {
                    ui.schedule_alert_return();
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn pump_ui_inner(
        &mut self,
        ui: &mut UiState,
        handler: &mut dyn SessionServiceHandler,
    ) -> Result<(), ExecutionError> {
        let mut completed_input = false;
        let mut completed_nokia_touch = false;
        if let Some(active) = ui.active {
            let terminal = self.thread_terminal_outcome(active.context);
            let Some(terminal) = terminal else {
                if ui
                    .service_waiters
                    .iter()
                    .any(|waiter| waiter.context == active.context)
                {
                    self.start_pending_service_batch(ui)?;
                }
                return Ok(());
            };
            // The completion record also supplies the bounded input/paint alternation.
            completed_nokia_touch = active.kind == nokia_touch::NOKIA_TOUCH_EVENT;
            completed_input = matches!(
                active.kind,
                3 | 4 | COMMAND_EVENT | ITEM_STATE_EVENT | CUSTOM_ITEM_EVENT
            ) || is_pointer(active.kind);
            // Terminal contexts cannot reuse a lease, even on unsupported exits.
            ui.active = None;
            if !matches!(
                terminal,
                SchedulerTerminalOutcome::ReturnedVoid | SchedulerTerminalOutcome::Uncaught(_)
            ) {
                diagnostics::record_runtime_detail(format!(
                    "pump_ui active kind={} terminal={terminal:?}",
                    active.kind
                ));
                return Err(ExecutionError::UnsupportedClassOperation);
            }
            self.retire_callback(active.context).map_err(|e| {
                diagnostics::record_runtime_detail(format!("pump_ui retire_callback: {e:?}"));
                ExecutionError::UnsupportedClassOperation
            })?;
            if let Some(batch) = ui
                .service_batches
                .pop_if(|batch| batch.paint_context == active.context)
            {
                ui.active = batch.parent;
                self.wake_service_repaints(&batch.waiters)?;
                return Ok(());
            }
            if active.kind == 2 || active.kind == CUSTOM_ITEM_PAINT_EVENT {
                ui.publish_raster(self.engine.renderer_3d.as_deref_mut())?;
            }
            if active.kind == 1 {
                let display = ui.screen.dimensions();
                let canvas = ui
                    .canvases
                    .iter_mut()
                    .find(|c| c.id == active.displayable)
                    .ok_or(ExecutionError::UnsupportedClassOperation)?;
                canvas.shown = true;
                canvas.repaint_all(display);
            }
        }
        if self.start_pending_service_batch(ui)? {
            return Ok(());
        }
        self.pump_alert_timer(ui, handler.now_nanos())?;
        if ui.active.is_some() {
            return Ok(());
        }
        // AMS grants are host controls; application selection cannot undo a denial.
        // A pending setCurrent is a replacement request.
        let target = ui.pending.flatten().or(ui.current);
        let foreground = ui.desired_foreground
            && self.ui_foreground_override.unwrap_or(ui.started)
            && target.is_some_and(|id| ui.can_show(&self.engine.objects, id));
        if let Some(shown) = ui.canvases.iter().find(|c| c.shown).map(|c| c.id) {
            if Some(shown) != target || !foreground {
                self.start_ui_callback(ui, shown, 5, OwnedCallbackArgument::None)?;
                let hidden = ui
                    .canvases
                    .iter_mut()
                    .find(|c| c.id == shown)
                    .expect("shown Canvas");
                hidden.shown = false;
                hidden.dirty = None;
                if let Some(game) = &mut hidden.game {
                    game.clear_keys();
                }
                return Ok(());
            }
        }
        if self.pump_form_hide_custom_items(ui, target, foreground)? {
            return Ok(());
        }
        let previous_visible = ui.current.filter(|_| ui.foreground);
        ui.apply_pending_selection(&self.engine.program.class_environment, &self.engine.objects);
        ui.foreground = foreground;
        let Some(current) = ui.current.filter(|_| ui.foreground) else {
            while handler.ui_input().is_some() {
                handler.consume_ui_input();
            }
            return Ok(());
        };
        if alert::is_alert(
            &self.engine.program.class_environment,
            &self.engine.objects,
            current,
        ) {
            let (dirty, mut scroll) = ui
                .screen_state(current)
                .map_or((true, 0), |s| (s.dirty, s.scroll));
            if dirty || previous_visible != Some(current) {
                ui.cpu_write(self.engine.renderer_3d.as_deref_mut())?;
                scroll = alert::paint(
                    &self.engine.program,
                    &self.engine.objects,
                    current,
                    &mut ui.screen,
                    scroll,
                )?;
                let state = ui.screen_state_mut(current);
                state.scroll = scroll;
                state.dirty = false;
            }
            while let Some(event) = handler.ui_input() {
                if let InputEvent::Key(KeyInput::Pressed(code)) = event {
                    let requested = scroll_line(scroll, code);
                    if requested != scroll {
                        ui.cpu_write(self.engine.renderer_3d.as_deref_mut())?;
                        scroll = alert::paint(
                            &self.engine.program,
                            &self.engine.objects,
                            current,
                            &mut ui.screen,
                            requested,
                        )?;
                        let state = ui.screen_state_mut(current);
                        state.scroll = scroll;
                        state.dirty = false;
                    }
                }
                handler.consume_ui_input();
            }
            if ui
                .alert
                .is_some_and(|alert| alert.timer == AlertTimer::Idle)
            {
                self.pump_alert_timer(ui, handler.now_nanos())?;
            }
            return Ok(());
        }
        if list::is_list(
            &self.engine.program.class_environment,
            &self.engine.objects,
            current,
        ) {
            let (dirty, mut scroll) = ui
                .screen_state(current)
                .map_or((true, 0), |s| (s.dirty, s.scroll));
            if dirty || previous_visible != Some(current) {
                ui.cpu_write(self.engine.renderer_3d.as_deref_mut())?;
                scroll = list::paint(
                    &self.engine.program,
                    &self.engine.objects,
                    current,
                    &mut ui.screen,
                    scroll,
                )?;
                let state = ui.screen_state_mut(current);
                state.scroll = scroll;
                state.dirty = false;
            }
            while let Some(event) = handler.ui_input() {
                if let InputEvent::Key(KeyInput::Pressed(code)) = event {
                    let mut changed = false;
                    match code {
                        -1 | 50 => {
                            changed = list::move_focus(
                                &self.engine.program,
                                &mut self.engine.objects,
                                current,
                                false,
                            );
                        }
                        -2 | 56 => {
                            changed = list::move_focus(
                                &self.engine.program,
                                &mut self.engine.objects,
                                current,
                                true,
                            );
                        }
                        -5 | 53 => {
                            if let Some(lv) =
                                list::view(&self.engine.program, &self.engine.objects, current)
                            {
                                if !lv.choices.is_empty() {
                                    let index = lv.focus;
                                    let listener =
                                        ui.screen_state(current).and_then(|s| s.listener);
                                    ui.active = self
                                        .apply_list_selection(listener, current, index)
                                        .map_err(|_| ExecutionError::UnsupportedClassOperation)?;
                                    changed = true;
                                }
                            }
                        }
                        _ => {}
                    }
                    if changed {
                        ui.screen_state_mut(current).dirty = true;
                    }
                    if ui.screen_state(current).is_some_and(|s| s.dirty) {
                        ui.cpu_write(self.engine.renderer_3d.as_deref_mut())?;
                        scroll = list::paint(
                            &self.engine.program,
                            &self.engine.objects,
                            current,
                            &mut ui.screen,
                            scroll,
                        )?;
                        let state = ui.screen_state_mut(current);
                        state.scroll = scroll;
                        state.dirty = false;
                    }
                }
                handler.consume_ui_input();
                if ui.active.is_some() {
                    break;
                }
            }
            return Ok(());
        }
        if form::get(&self.engine.objects, current).is_some() {
            return self.pump_form_custom_items(ui, current, previous_visible, handler);
        }
        if displayable::is_screen_instance(
            &self.engine.program.class_environment,
            &self.engine.objects,
            current,
        ) {
            let mut scroll = ui.screen_state(current).map_or(0, |s| s.scroll);
            let key = displayable::screen_paint_key(
                &self.engine.program,
                &self.engine.objects,
                current,
                scroll,
            );
            let painted_key = ui.screen_state(current).and_then(|s| s.painted_key);
            if previous_visible != Some(current) || painted_key != Some(key) {
                ui.cpu_write(self.engine.renderer_3d.as_deref_mut())?;
                let (painted, clamped) = displayable::paint_screen_instance(
                    &self.engine.program,
                    &self.engine.objects,
                    current,
                    &mut ui.screen,
                    scroll,
                )?;
                let state = ui.screen_state_mut(current);
                state.scroll = clamped;
                state.painted_key = Some(painted);
                scroll = clamped;
            }
            while let Some(event) = handler.ui_input() {
                if let InputEvent::Key(KeyInput::Pressed(code) | KeyInput::Repeated(code)) = event {
                    let requested = scroll_line(scroll, code);
                    if requested != scroll {
                        ui.cpu_write(self.engine.renderer_3d.as_deref_mut())?;
                        let (painted, clamped) = displayable::paint_screen_instance(
                            &self.engine.program,
                            &self.engine.objects,
                            current,
                            &mut ui.screen,
                            requested,
                        )?;
                        let state = ui.screen_state_mut(current);
                        state.scroll = clamped;
                        state.painted_key = Some(painted);
                        scroll = clamped;
                    } else if let Some(next_units) = displayable::text_box_key_edit(
                        &self.engine.program,
                        &self.engine.objects,
                        current,
                        code,
                    ) {
                        if let Ok(value) = JavaString::from_units(&next_units) {
                            let need = gc::AllocationNeed::String(next_units.len() * 2);
                            if gc::under_pressure(&self.engine, need) {
                                if let Ok(plan) =
                                    self.engine.plan_collection(&self.contexts, &self.monitors)
                                {
                                    self.engine.apply_collection(
                                        plan,
                                        &mut self.monitors,
                                        Some(&mut self.active_monitors),
                                    );
                                }
                            }
                            if let Ok(value_id) = self.engine.allocate_string(value, false) {
                                if displayable::write_text_box_string(
                                    &self.engine.program,
                                    &mut self.engine.objects,
                                    current,
                                    value_id,
                                ) {
                                    ui.cpu_write(self.engine.renderer_3d.as_deref_mut())?;
                                    let (painted, clamped) = displayable::paint_screen_instance(
                                        &self.engine.program,
                                        &self.engine.objects,
                                        current,
                                        &mut ui.screen,
                                        scroll,
                                    )?;
                                    let state = ui.screen_state_mut(current);
                                    state.scroll = clamped;
                                    state.painted_key = Some(painted);
                                    scroll = clamped;
                                }
                            }
                        }
                    }
                }
                handler.consume_ui_input();
            }
            return Ok(());
        }
        let canvas = ui
            .canvas(current)
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        let dimensions = canvas.dimensions(ui.screen.dimensions());
        if canvas.reported_height != Some(dimensions.1) {
            self.start_ui_callback(
                ui,
                current,
                0,
                OwnedCallbackArgument::IntPair(dimensions.0 as i32, dimensions.1 as i32),
            )?;
            ui.canvas_mut(current)
                .expect("current Canvas")
                .reported_height = Some(dimensions.1);
            return Ok(());
        }
        if !canvas.shown {
            return self.start_ui_callback(ui, current, 1, OwnedCallbackArgument::None);
        }
        let dirty = canvas.dirty;
        while let Some(event) = handler.ui_input() {
            if completed_input && dirty.is_some() {
                break;
            }
            natives::record_user_activity(&mut self.engine, handler.now_nanos());
            let key = match event {
                InputEvent::Key(key) => key,
                InputEvent::Pointer(pointer) if handler.pointer_supported() => {
                    if !completed_nokia_touch
                        && handler.multitouch_supported()
                        && self.dispatch_nokia_touch(
                            ui,
                            current,
                            0,
                            pointer,
                            handler.now_nanos(),
                        )?
                    {
                        return Ok(());
                    }
                    completed_nokia_touch = false;
                    let (kind, point) = match pointer {
                        PointerInput::Pressed(point) => (POINTER_PRESSED, point),
                        PointerInput::Dragged(point) => (POINTER_DRAGGED, point),
                        PointerInput::Released(point) => (POINTER_RELEASED, point),
                        _ => {
                            handler.consume_ui_input();
                            continue;
                        }
                    };
                    let class = heap_object(&self.engine.objects, current)
                        .expect("live Canvas")
                        .class;
                    let (name, descriptor) = callback_signature(kind).expect("pointer signature");
                    if prepared_callback(&self.engine.program, class, name, descriptor).is_some() {
                        self.start_ui_callback(
                            ui,
                            current,
                            kind,
                            OwnedCallbackArgument::IntPair(point.x, point.y),
                        )?;
                        handler.consume_ui_input();
                        return Ok(());
                    }
                    handler.consume_ui_input();
                    continue;
                }
                InputEvent::MultiPointer(mp) if handler.pointer_supported() => {
                    if !completed_nokia_touch
                        && handler.multitouch_supported()
                        && self.dispatch_nokia_touch(
                            ui,
                            current,
                            mp.pointer_id,
                            mp.pointer,
                            handler.now_nanos(),
                        )?
                    {
                        if mp.pointer_id != 0 {
                            handler.consume_ui_input();
                        }
                        return Ok(());
                    }
                    completed_nokia_touch = false;
                    if mp.pointer_id != 0 {
                        handler.consume_ui_input();
                        continue;
                    }
                    let (kind, point) = match mp.pointer {
                        PointerInput::Pressed(point) => (POINTER_PRESSED, point),
                        PointerInput::Dragged(point) => (POINTER_DRAGGED, point),
                        PointerInput::Released(point) => (POINTER_RELEASED, point),
                        _ => {
                            handler.consume_ui_input();
                            continue;
                        }
                    };
                    let class = heap_object(&self.engine.objects, current)
                        .expect("live Canvas")
                        .class;
                    let (name, descriptor) = callback_signature(kind).expect("pointer signature");
                    if prepared_callback(&self.engine.program, class, name, descriptor).is_some() {
                        self.start_ui_callback(
                            ui,
                            current,
                            kind,
                            OwnedCallbackArgument::IntPair(point.x, point.y),
                        )?;
                        handler.consume_ui_input();
                        return Ok(());
                    }
                    handler.consume_ui_input();
                    continue;
                }
                _ => {
                    handler.consume_ui_input();
                    continue;
                }
            };
            let (kind, transition, code) = match key {
                KeyInput::Pressed(code) => (3, Some(true), code),
                KeyInput::Released(code) => (4, Some(false), code),
                KeyInput::Repeated(code) => (KEY_REPEATED_EVENT, None, code),
                _ => {
                    handler.consume_ui_input();
                    continue;
                }
            };
            let suppress = ui
                .canvas(current)
                .and_then(|canvas| canvas.game.as_ref())
                .is_some_and(|game| game.suppress && game_canvas::is_game_key(code));
            if !suppress {
                self.start_ui_callback(ui, current, kind, OwnedCallbackArgument::Int(code))?;
            }
            if let (Some(pressed), Some(game)) = (
                transition,
                ui.canvas_mut(current)
                    .and_then(|canvas| canvas.game.as_mut()),
            ) {
                game.note_key(pressed, code);
            }
            handler.consume_ui_input();
            if !suppress {
                return Ok(());
            }
        }
        if let Some(dirty) = dirty {
            self.start_canvas_paint(ui, current, dirty)?;
            return Ok(());
        }
        Ok(())
    }

    fn start_pending_service_batch(&mut self, ui: &mut UiState) -> Result<bool, ExecutionError> {
        if ui.service_waiters.is_empty() {
            return Ok(false);
        }
        let (parent, canvas) = match ui.active {
            Some(active) => match ui
                .service_waiters
                .iter()
                .find(|waiter| waiter.context == active.context)
            {
                Some(waiter) => (Some(active), waiter.canvas),
                None => return Ok(false),
            },
            None => (None, ui.service_waiters[0].canvas),
        };
        let mut waiters = Vec::new();
        let mut remaining = Vec::new();
        for waiter in std::mem::take(&mut ui.service_waiters) {
            if waiter.canvas == canvas {
                waiters.push(waiter);
            } else {
                remaining.push(waiter);
            }
        }
        ui.service_waiters = remaining;
        let pending = ui
            .canvas(canvas)
            .is_some_and(|canvas| canvas.shown && canvas.dirty.is_some());
        if !pending {
            self.wake_service_repaints(&waiters)?;
            return Ok(true);
        }
        ui.service_batches
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        let dirty = ui
            .canvas(canvas)
            .and_then(|canvas| canvas.dirty)
            .ok_or(ExecutionError::InvalidHeapState)?;
        let paint_context = self.start_canvas_paint(ui, canvas, dirty)?;
        ui.service_batches.push(UiServiceBatch {
            paint_context,
            parent,
            waiters,
        });
        Ok(true)
    }

    fn start_canvas_paint(
        &mut self,
        ui: &mut UiState,
        current: ObjectId,
        dirty: Rect,
    ) -> Result<u64, ExecutionError> {
        if self.engine.objects.len() >= self.engine.heap_limits.object_records {
            return Err(ExecutionError::ObjectLimitExceeded);
        }
        self.engine
            .objects
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        let graphics = self.engine.available_object_id()?;
        let dimensions = ui
            .canvas(current)
            .ok_or(ExecutionError::UnsupportedClassOperation)?
            .dimensions(ui.screen.dimensions());
        let state = GraphicsState::from_parts(dimensions, Point { x: 0, y: 0 }, dirty, 0xff00_0000)
            .map_err(|_| ExecutionError::UnsupportedClassOperation)?;
        if !ui.is_painting() && !ui.raster.published_gpu {
            let (width, height) = ui.screen.dimensions();
            let previous = match &mut ui.last_completed_screen {
                Some(previous) => previous,
                slot @ None => slot.insert(
                    Surface::new(width, height, 0).map_err(|_| ExecutionError::AllocationFailed)?,
                ),
            };
            previous.pixels_mut().copy_from_slice(ui.screen.pixels());
        }
        let lease = self.next_thread_id;
        self.engine.objects.push(ObjectRecord {
            id: graphics,
            class: ClassId::Graphics,
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::Graphics {
                target: GraphicsTarget::Screen {
                    canvas: current,
                    lease,
                },
                state,
                font: None,
            },
        });
        if let Err(error) =
            self.start_ui_callback(ui, current, 2, OwnedCallbackArgument::Graphics(graphics))
        {
            self.engine.objects.pop();
            return Err(error);
        }
        self.engine.consume_object_id(graphics);
        self.engine.record_non_user_heap_push();
        if self.engine.incomplete_scan_from == graphics.0 {
            self.engine.incomplete_scan_from = self.engine.next_object_id;
        }
        ui.canvas_mut(current)
            .ok_or(ExecutionError::InvalidHeapState)?
            .dirty = None;
        let active = ui.active.as_mut().expect("paint activation");
        debug_assert_eq!(active.context, lease);
        active.graphics = Some(graphics);
        if dimensions.1 < ui.screen.dimensions().1 {
            let label = ui
                .canvas(current)
                .expect("current Canvas")
                .commands
                .iter()
                .filter_map(|&id| {
                    super::command::command_data(&self.engine.program, &self.engine.objects, id)
                })
                .min_by_key(|data| data.priority)
                .ok_or_else(|| {
                    diagnostics::record_runtime_detail("start_canvas_paint: missing command_data");
                    ExecutionError::InvalidHeapState
                })?
                .short_label;
            form_render::paint_canvas_command_row(
                ui,
                self.engine.renderer_3d.as_deref_mut(),
                dimensions.1,
                label,
            )?;
        }
        Ok(lease)
    }

    fn start_ui_callback(
        &mut self,
        ui: &mut UiState,
        canvas: ObjectId,
        kind: u8,
        argument: OwnedCallbackArgument,
    ) -> Result<(), ExecutionError> {
        let (name, _) = callback_signature(kind).expect("Canvas callback kind");
        let context = self
            .spawn_callback_owned(canvas, name, argument)
            .map_err(|error| {
                diagnostics::record_runtime_detail(format!(
                    "start_ui_callback kind={kind} name={} err={error:?}",
                    diagnostics::fmt_name(name)
                ));
                match error {
                    SchedulerActivationError::AllocationFailed => ExecutionError::AllocationFailed,
                    _ => ExecutionError::UnsupportedClassOperation,
                }
            })?;
        ui.active = Some(UiActivation {
            context,
            displayable: canvas,
            kind,
            graphics: None,
            delivery: None,
        });
        // Visibility lifecycle callbacks (`sizeChanged`, `showNotify`, `hideNotify`)
        // must complete promptly before background worker threads observe a
        // half-transitioned `Canvas.isShown()` state.
        if matches!(kind, 0 | 1 | 5) {
            self.promote_ready_context(context);
        }
        Ok(())
    }
}

pub(super) fn scroll_line(current: u32, code: i32) -> u32 {
    match code {
        -1 | 50 => current.saturating_sub(1),
        -2 | 56 => current.saturating_add(1),
        _ => current,
    }
}

pub(super) fn clipped_region(arguments: &[Value], width: u32, height: u32) -> Option<Rect> {
    let [_, Value::Int(x), Value::Int(y), Value::Int(w), Value::Int(h)] = arguments else {
        unreachable!("verified UI region");
    };
    if *w <= 0 || *h <= 0 {
        return None;
    }
    let left = i64::from(*x).max(0);
    let top = i64::from(*y).max(0);
    let right = (i64::from(*x) + i64::from(*w)).min(i64::from(width));
    let bottom = (i64::from(*y) + i64::from(*h)).min(i64::from(height));
    (left < right && top < bottom).then_some(Rect {
        origin: Point {
            x: left as i32,
            y: top as i32,
        },
        width: (right - left) as u32,
        height: (bottom - top) as u32,
    })
}

pub(super) fn union(a: Option<Rect>, b: Option<Rect>) -> Option<Rect> {
    match (a, b) {
        (None, other) | (other, None) => other,
        (Some(a), Some(b)) => {
            let x = a.origin.x.min(b.origin.x);
            let y = a.origin.y.min(b.origin.y);
            let right = (a.origin.x as u32 + a.width).max(b.origin.x as u32 + b.width);
            let bottom = (a.origin.y as u32 + a.height).max(b.origin.y as u32 + b.height);
            Some(Rect {
                origin: Point { x, y },
                width: right - x as u32,
                height: bottom - y as u32,
            })
        }
    }
}
