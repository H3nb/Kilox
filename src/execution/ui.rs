// SPDX-License-Identifier: GPL-3.0-only
//! VM-owned logical display state. Host presentation never owns these pixels.

use super::*;
use crate::session::{InputEvent, KeyInput, PointerInput};
use crate::surface::{Point, Rect, Surface};

#[path = "ui_displayable.rs"]
pub(super) mod displayable;

pub(super) const CALLBACKS: &[(&[u8], &[u8])] = &[
    (b"sizeChanged", b"(II)V"),
    (b"showNotify", b"()V"),
    (b"paint", b"(Ljavax/microedition/lcdui/Graphics;)V"),
    (b"keyPressed", b"(I)V"),
    (b"keyReleased", b"(I)V"),
    (b"hideNotify", b"()V"),
];
const POINTER_CALLBACKS: &[(&[u8], &[u8])] = &[
    (b"pointerPressed", b"(II)V"),
    (b"pointerDragged", b"(II)V"),
    (b"pointerReleased", b"(II)V"),
];

pub(super) const COMMAND_METHOD_ALLOWANCE: usize = 3;
const COMMAND_EVENT: u8 = 6;
const ITEM_STATE_EVENT: u8 = 7;
const POINTER_PRESSED: u8 = 8;
const POINTER_DRAGGED: u8 = 9;
const POINTER_RELEASED: u8 = 10;
const SERIAL_RUNNABLE_EVENT: u8 = 11;

pub(super) fn references_call_serially(classes: &[ClassFile<'_>]) -> bool {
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
    } else {
        CALLBACKS.get(usize::from(kind)).copied()
    }
}

pub(super) fn is_canvas_callback(signature: (&[u8], &[u8])) -> bool {
    CALLBACKS.contains(&signature) || POINTER_CALLBACKS.contains(&signature)
}

pub(super) fn prepare_pointer_callbacks(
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

pub(super) fn is_listener_callback(method: &MethodProgram) -> bool {
    let signature = (method.name.as_slice(), method.descriptor.as_slice());
    signature == command::ACTION || signature == form_binding::ITEM_STATE_CHANGED
}

pub(super) fn prepare_listeners(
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

pub(super) fn is_ui_class(class: ClassId) -> bool {
    matches!(
        class,
        ClassId::Display | ClassId::Displayable | ClassId::Canvas | ClassId::GameCanvas
    ) || form_binding::is_class(class)
}

pub(super) fn uses_ui(program: &IntProgram) -> bool {
    form::uses(program)
        || program_references_class(program, is_ui_class)
        || program.methods.iter().any(|m| is_ui_class(m.owner))
}

pub(super) fn uses_service_repaints(program: &IntProgram) -> bool {
    program.methods.iter().any(|method| {
        method
            .instructions
            .iter()
            .any(|instruction| instruction.op == Op::Lcdui(LcduiCall::Ui(UiCall::ServiceRepaints)))
    })
}

pub(super) fn uses_canvas_viewport(program: &IntProgram) -> bool {
    program.methods.iter().any(|method| {
        builtin_call(method) == Some(UiCall::SetFullScreenMode)
            || method.instructions.iter().any(|instruction| {
                instruction.op == Op::Lcdui(LcduiCall::Ui(UiCall::SetFullScreenMode))
            })
    }) || program.class_environment.users.iter().any(|info| {
        program
            .class_environment
            .is_class_assignable(info.id, ClassId::Canvas)
    }) && command::uses(program)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UiCall {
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
            Self::SetAlert => &[Reference(ClassId::Alert), Reference(ClassId::Displayable)],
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
    pub(super) fn enable_ui(&mut self) {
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
pub(super) const BASE_METHOD_ALLOWANCE: usize =
    2 + CALLBACKS.len() + POINTER_CALLBACKS.len() + CALLS.len() - COMMAND_METHOD_ALLOWANCE;

pub(super) fn register_methods(environment: &mut ClassEnvironment) {
    if environment.class(ClassId::Canvas).is_none() {
        return;
    }
    let has_commands = environment.class(ClassId::Command).is_some();
    let has_alerts = environment.class(ClassId::Alert).is_some();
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

pub(super) fn enqueue_builtin(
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

pub(super) fn builtin_call(method: &MethodProgram) -> Option<UiCall> {
    if !is_ui_class(method.owner) {
        return None;
    }
    method.instructions.iter().find_map(|i| match i.op {
        Op::Lcdui(LcduiCall::Ui(call)) => Some(call),
        _ => None,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CanvasState {
    pub id: ObjectId,
    reported_height: Option<u32>,
    full_screen: bool,
    pub shown: bool,
    pub dirty: Option<Rect>,
    pub commands: Vec<ObjectId>,
    pub listener: Option<ObjectId>,
    pub game: Option<game_canvas::GameCanvasState>,
}

impl CanvasState {
    pub(super) fn new(id: ObjectId) -> Self {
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
pub(super) struct ScreenState {
    pub id: ObjectId,
    pub commands: Vec<ObjectId>,
    pub listener: Option<ObjectId>,
    pub painted_key: Option<(Option<ObjectId>, Option<ObjectId>)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct UiState {
    pub screen: Surface,
    // Host presentation cache. The checkpoint continues to carry the VM raster.
    pub(super) last_completed_screen: Option<Surface>,
    pub display: Option<ObjectId>,
    pub current: Option<ObjectId>,
    pub pending: Option<Option<ObjectId>>,
    pub foreground: bool,
    pub desired_foreground: bool,
    pub started: bool,
    pub canvases: Vec<CanvasState>,
    pub screens: Vec<ScreenState>,
    pub active: Option<UiActivation>,
    pub(super) service_waiters: Vec<UiServiceWaiter>,
    pub(super) service_batches: Vec<UiServiceBatch>,
    pub pending_alert_return: Option<ObjectId>,
    pub alert: Option<AlertPresentation>,
    pub serial_runnables: VecDeque<ObjectId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct AlertPresentation {
    pub return_to: Option<ObjectId>,
    timer: AlertTimer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AlertTimer {
    Idle,
    Armed(u64),
    Modal,
    Fired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct UiActivation {
    pub context: u64,
    pub displayable: ObjectId,
    pub kind: u8,
    pub graphics: Option<ObjectId>,
    pub delivery: Option<UiDelivery>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct UiServiceWaiter {
    pub(super) context: u64,
    pub(super) canvas: ObjectId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct UiServiceBatch {
    pub(super) paint_context: u64,
    pub(super) parent: Option<UiActivation>,
    pub(super) waiters: Vec<UiServiceWaiter>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct UiDelivery {
    pub receiver: ObjectId,
    pub argument: ObjectId,
}

impl UiState {
    pub(super) fn new(screen: Surface) -> Self {
        Self {
            screen,
            last_completed_screen: None,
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

    pub(super) fn is_painting(&self) -> bool {
        self.active.is_some_and(|active| active.kind == 2)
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
            || alert::get(objects, id).is_some()
            || list::get(objects, id).is_some()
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

    pub(super) fn canvas(&self, id: ObjectId) -> Option<&CanvasState> {
        self.canvases.iter().find(|c| c.id == id)
    }

    pub(super) fn canvas_mut(&mut self, id: ObjectId) -> Option<&mut CanvasState> {
        self.canvases.iter_mut().find(|canvas| canvas.id == id)
    }

    pub(super) fn screen_state(&self, id: ObjectId) -> Option<&ScreenState> {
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
                    Some(self.ui_object(arguments[1], ClassId::Alert)?)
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
                    next.filter(|&id| alert::get(&self.objects, id).is_some())
                        .and(ui.current)
                };
                if let Some(id) = return_to {
                    if alert::get(&self.objects, id).is_some() {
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
                Ok(None)
            }
            UiCall::SetCurrentItem => {
                let item = self.ui_object(arguments[1], ClassId::Item)?;
                if let Some(owner) = form::item_owner(&self.objects, item) {
                    let ui = self.ui.as_mut().expect("UI");
                    ui.pending = Some(Some(owner));
                    ui.pending_alert_return = None;
                    ui.desired_foreground = true;
                }
                Ok(None)
            }
            UiCall::Width | UiCall::Height => {
                let form = form::get(&self.objects, receiver);
                let alert = alert::get(&self.objects, receiver);
                if !ui.knows_displayable(&self.program.class_environment, &self.objects, receiver) {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                }
                let (width, height) = ui.screen.dimensions();
                let size = if call == UiCall::Width {
                    width
                } else {
                    if let Some(form) = form {
                        form::content_height(&self.objects, form, &ui.screen)
                    } else if let Some(alert) = alert {
                        form_render::content_height(
                            &ui.screen,
                            form::string(&self.objects, alert.title),
                        )
                    } else if let Some(list) = list::get(&self.objects, receiver) {
                        form_render::content_height(
                            &ui.screen,
                            form::string(&self.objects, list.title),
                        )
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
                            || alert::get(&self.objects, receiver).is_some()
                            || list::get(&self.objects, receiver).is_some()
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
                if let Some(alert) = alert::get_mut(&mut self.objects, receiver) {
                    if argument != Some(alert_constants::DISMISS_COMMAND) {
                        let previous_modal = alert.commands.len() > 1;
                        register_command(call, argument, &mut alert.commands, &mut alert.listener)?;
                        alert.dirty |= previous_modal != (alert.commands.len() > 1);
                    }
                } else if let Some(list) = list::get_mut(&mut self.objects, receiver) {
                    register_command(call, argument, &mut list.commands, &mut list.listener)?;
                    if call == UiCall::RemoveCommand && list.select == argument {
                        list.select = None;
                    }
                } else if let Some(form) = form::get_mut(&mut self.objects, receiver) {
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
                    let screen = self.ui.as_mut().expect("UI").screen_state_mut(receiver);
                    register_command(call, argument, &mut screen.commands, &mut screen.listener)?;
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
            UiCall::HasPointerEvents
            | UiCall::HasPointerMotionEvents
            | UiCall::IsDoubleBuffered => Ok(Some(Value::Int(1))),
            UiCall::HasRepeatEvents => Ok(Some(Value::Int(0))),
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

    pub(super) fn service_repaints_pending(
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

    pub(super) fn queue_service_repaints(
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

    pub(super) fn pending_service_repaints_context(&self, context: u64) -> Option<ObjectId> {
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
    group: &'a choice::State,
    objects: &'a [ObjectRecord],
}

impl<'a> DisplayChoiceGroup<'a> {
    pub fn elements(&self) -> impl Iterator<Item = DisplayChoiceElement<'a>> + '_ {
        display_choice_elements(self.group, self.objects)
    }
}

fn display_choice_elements<'a>(
    choices: &'a choice::State,
    objects: &'a [ObjectRecord],
) -> impl Iterator<Item = DisplayChoiceElement<'a>> {
    choices.elements.iter().filter_map(move |element| {
        Some(DisplayChoiceElement {
            text: form::string(objects, Some(element.text))?,
            image: element.display_image(objects).map(RasterImage::surface),
            selected: element.selected,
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
    state: &'a list::State,
    objects: &'a [ObjectRecord],
}

impl<'a> DisplayList<'a> {
    /// Lists elements in guest order with their rendered image snapshots.
    pub fn elements(&self) -> impl Iterator<Item = DisplayChoiceElement<'a>> + '_ {
        display_choice_elements(&self.state.choices, self.objects)
    }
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

    fn visible_command_target(&self) -> Option<(ObjectId, &[ObjectId], Option<ObjectId>)> {
        let id = self.visible_displayable_for_input()?;
        if let Some(alert) = alert::get(&self.engine.objects, id) {
            let commands = if alert.commands.is_empty() {
                std::slice::from_ref(&alert_constants::DISMISS_COMMAND)
            } else {
                &alert.commands
            };
            return Some((id, commands, alert.listener));
        }
        if let Some(form) = form::get(&self.engine.objects, id) {
            return Some((id, &form.commands, form.command_listener));
        }
        if let Some(list) = list::get(&self.engine.objects, id) {
            return Some((id, &list.commands, list.listener));
        }
        let ui = self.engine.ui.as_ref()?;
        if let Some(screen) = ui.screen_state(id) {
            return Some((id, &screen.commands, screen.listener));
        }
        let canvas = ui.canvas(id).filter(|canvas| canvas.shown)?;
        Some((id, &canvas.commands, canvas.listener))
    }

    /// The current List while it accepts host input.
    pub fn visible_list(&self) -> Option<DisplayList<'_>> {
        let id = self.visible_displayable_for_input()?;
        let objects = &self.engine.objects;
        let state = list::get(objects, id)?;
        let kind = if state.implicit {
            DisplayListKind::Implicit
        } else if state.choices.kind == ChoiceGroupKind::Multiple {
            DisplayListKind::Multiple
        } else {
            DisplayListKind::Exclusive
        };
        Some(DisplayList {
            handle: self.engine.host_handle(id),
            title: form::string(objects, state.title),
            kind,
            focus: (!state.choices.elements.is_empty()).then_some(state.focus),
            select_command: state.visible_select().map(|id| self.engine.host_handle(id)),
            state,
            objects,
        })
    }

    pub(crate) fn select_list_element(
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
        let activation = self.apply_list_selection(id, index)?;
        self.engine.ui.as_mut().expect("foreground List").active = activation;
        Ok(())
    }

    fn apply_list_selection(
        &mut self,
        id: ObjectId,
        index: usize,
    ) -> Result<Option<UiActivation>, SchedulerActivationError> {
        use SchedulerActivationError as Error;
        let state = list::get(&self.engine.objects, id).ok_or(Error::InvalidReceiver)?;
        let row = state
            .choices
            .elements
            .get(index)
            .ok_or(Error::InvalidArgument)?;
        let selected = state.choices.kind != ChoiceGroupKind::Multiple || !row.selected;
        let callback = match state.visible_select().zip(state.listener) {
            Some((command, listener)) => {
                Some(self.prepare_command_delivery(listener, command, id)?)
            }
            None => None,
        };
        let state = list::get_mut(&mut self.engine.objects, id).expect("live List");
        state.focus = index;
        state.choices.set_selection(index, selected);
        state.choices_changed();
        Ok(callback)
    }

    /// Lists TextFields in the foreground Form in item order.
    pub fn visible_text_fields(&self) -> impl Iterator<Item = DisplayTextField<'_>> {
        let objects = &self.engine.objects;
        self.visible_displayable_for_input()
            .and_then(|id| form::get(objects, id))
            .into_iter()
            .flat_map(|form| form.items.iter().copied())
            .filter_map(|id| {
                let field = form::field(objects, id)?;
                let password = field.constraints & text_field_value::PASSWORD != 0;
                Some(DisplayTextField {
                    handle: self.engine.host_handle(id),
                    label: form::string(objects, field.item.label),
                    text: if password {
                        None
                    } else {
                        form::string(objects, field.item.text)
                    },
                    max_size: field.max_size,
                    constraints: field.constraints,
                })
            })
    }

    /// Lists ChoiceGroups in the foreground Form in guest item order.
    pub fn visible_choice_groups(&self) -> impl Iterator<Item = DisplayChoiceGroup<'_>> {
        let objects = &self.engine.objects;
        self.visible_displayable_for_input()
            .and_then(|id| form::get(objects, id))
            .into_iter()
            .flat_map(|form| form.items.iter().copied())
            .filter_map(|id| {
                let group = choice::group(objects, id)?;
                Some(DisplayChoiceGroup {
                    handle: self.engine.host_handle(id),
                    label: form::string(objects, group.item.label),
                    kind: group.choices.kind,
                    group: &group.choices,
                    objects,
                })
            })
    }

    pub(crate) fn select_choice(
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
        let group = choice::group(&self.engine.objects, id).ok_or(Error::InvalidReceiver)?;
        let displayable = self.visible_item_form(group.item.owner)?;
        if !group
            .choices
            .changes_selection(index, selected)
            .ok_or(Error::InvalidArgument)?
        {
            return Ok(false);
        }
        self.start_item_state_change(displayable, id)?;
        self.engine.update_choice_selection(id, index, selected);
        Ok(true)
    }

    fn visible_item_form(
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

    fn start_item_state_change(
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

    pub(crate) fn edit_text_field(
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
        let field = form::field(&self.engine.objects, id).ok_or(Error::InvalidReceiver)?;
        let displayable = self.visible_item_form(field.item.owner)?;
        if field.constraints & text_field_value::UNEDITABLE != 0
            || text.len() > field.max_size
            || !text_field_value::valid_text(field.constraints, text)
        {
            return Err(Error::InvalidArgument);
        }
        if form::string(&self.engine.objects, field.item.text) == Some(text) {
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
        self.engine.update_text_field(id, value);
        Ok(true)
    }

    /// Lists commands in registration order. Presentation and placement are host policy.
    pub fn visible_commands(&self) -> impl Iterator<Item = DisplayCommand<'_>> {
        self.visible_command_target()
            .into_iter()
            .flat_map(|(id, commands, _)| {
                let list = list::get(&self.engine.objects, id);
                let select = list.and_then(list::State::visible_select);
                commands
                    .iter()
                    .copied()
                    .filter(move |&command| {
                        !list.is_some_and(|list| list.select == Some(command) && select.is_none())
                    })
                    .chain(select.filter(|id| !commands.contains(id)))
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

    pub(crate) fn activate_command(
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
        let (_, commands, listener) = self
            .visible_command_target()
            .filter(|(id, _, _)| *id == displayable)
            .ok_or(SchedulerActivationError::InvalidContext)?;
        let list = list::get(&self.engine.objects, displayable);
        if list.is_some_and(|list| list.select == Some(command) && list.visible_select().is_none())
            || !commands.contains(&command)
                && list.and_then(list::State::visible_select) != Some(command)
        {
            return Err(SchedulerActivationError::InvalidArgument);
        }
        let ui = self.engine.ui.as_ref().expect("visible displayable");
        if ui.active.is_some() {
            return Err(SchedulerActivationError::ContextStillActive);
        }
        let activation = if let Some(receiver) = listener {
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

    pub(super) fn alert_deadline(&self) -> Option<u64> {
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

    pub(crate) fn configure_ui(&mut self, mut surface: Surface) -> Option<Surface> {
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

    pub(crate) fn ui_surface(&self) -> Option<&Surface> {
        self.engine.ui.as_ref().map(|ui| &ui.screen)
    }

    pub(crate) fn presented_ui_surface(&self) -> Option<&Surface> {
        let ui = self.engine.ui.as_ref()?;
        if ui.is_painting() {
            ui.last_completed_screen.as_ref()
        } else {
            Some(&ui.screen)
        }
    }

    pub(crate) fn has_active_pointer(&self) -> bool {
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

    pub(crate) fn set_ui_foreground(
        &mut self,
        foreground: bool,
    ) -> Result<(), SchedulerActivationError> {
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
    pub(crate) fn enable_lifecycle_ui_control(&mut self) {
        self.ui_foreground_override = None;
    }

    pub(crate) fn ui_started(&self) -> Option<bool> {
        self.engine.ui.as_ref().map(|ui| ui.started)
    }

    pub(crate) fn mark_ui_started(&mut self) {
        if let Some(ui) = self.engine.ui.as_mut() {
            ui.started = true;
        }
    }

    pub(crate) fn preserve_ui_host_control(&mut self, target: &Self) {
        self.ui_foreground_override = target.ui_foreground_override;
    }

    pub(super) fn initial_canvas_startup(&self, ui: &UiState) -> Option<u64> {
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

    pub(super) fn ui_work_ready(&self) -> bool {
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
        if let Some(alert) = alert::get(&self.engine.objects, id) {
            let foreground =
                ui.desired_foreground && allowed && ui.can_show(&self.engine.objects, id);
            return foreground != ui.foreground || foreground && alert.dirty;
        }
        if let Some(list) = list::get(&self.engine.objects, id) {
            let foreground =
                ui.desired_foreground && allowed && ui.can_show(&self.engine.objects, id);
            return foreground != ui.foreground || foreground && list.dirty;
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

    pub(crate) fn lifecycle_contexts_valid(&self) -> bool {
        let Some(ui) = self.engine.ui.as_ref() else {
            return self
                .contexts
                .iter()
                .skip(1)
                .find(|context| {
                    context.guest_thread.is_none()
                        && !timer::is_worker(&self.engine.program.methods[context.root_method])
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
                    && !timer::is_worker(&self.engine.program.methods[context.root_method])
                    && !media::owns_context(&self.engine.objects, context.id)
            })
            .map(|context| context.id)
            .eq(ui_contexts)
    }

    pub(super) fn pump_ui(
        &mut self,
        handler: &mut dyn SessionServiceHandler,
    ) -> Result<(), ExecutionError> {
        if let Some(ui) = &self.engine.ui {
            if self.initial_canvas_startup(ui).is_some() {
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
        let Some(presentation) = &mut ui.alert else {
            return Ok(());
        };
        if presentation.timer == AlertTimer::Fired {
            return Ok(());
        }
        if !ui.foreground
            || !ui.desired_foreground
            || !self.ui_foreground_override.unwrap_or(ui.started)
        {
            presentation.timer = AlertTimer::Idle;
            return Ok(());
        }
        if ui.pending.is_some() {
            return Ok(());
        }
        let id = ui.current.expect("presented Alert");
        let state = alert::get(&self.engine.objects, id).expect("live Alert");
        if presentation.timer == AlertTimer::Idle || state.dirty {
            let timeout = alert::effective_timeout(&self.engine.objects, id, &ui.screen);
            if timeout == alert::FOREVER {
                presentation.timer = AlertTimer::Modal;
                return Ok(());
            }
            if !matches!(presentation.timer, AlertTimer::Armed(_)) {
                let nanos = (timeout as u64) * 1_000_000;
                presentation.timer =
                    AlertTimer::Armed(now.saturating_add(nanos).min(MAX_VIRTUAL_NANOS));
            }
        }
        match presentation.timer {
            AlertTimer::Armed(deadline) if deadline <= now => {
                presentation.timer = AlertTimer::Fired;
                if let Some(listener) = state.listener {
                    let command = state
                        .commands
                        .first()
                        .copied()
                        .unwrap_or(alert_constants::DISMISS_COMMAND);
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
            completed_input = matches!(active.kind, 3 | 4 | COMMAND_EVENT | ITEM_STATE_EVENT)
                || is_pointer(active.kind);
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
        let previous_visible = ui.current.filter(|_| ui.foreground);
        if let Some(next) = ui.pending.take() {
            let return_to = ui.pending_alert_return.take();
            if let Some(id) = next {
                ui.current = Some(id);
                ui.alert = alert::get(&self.engine.objects, id).map(|_| AlertPresentation {
                    return_to,
                    timer: AlertTimer::Idle,
                });
            }
        }
        ui.foreground = foreground;
        let Some(current) = ui.current.filter(|_| ui.foreground) else {
            while handler.ui_input().is_some() {
                handler.consume_ui_input();
            }
            return Ok(());
        };
        if let Some(state) = alert::get(&self.engine.objects, current) {
            if state.dirty || previous_visible != Some(current) {
                let scroll = state.scroll;
                alert::paint(&mut self.engine.objects, current, &mut ui.screen, scroll)?;
            }
            while let Some(event) = handler.ui_input() {
                if let InputEvent::Key(KeyInput::Pressed(code)) = event {
                    let scroll = alert::get(&self.engine.objects, current)
                        .expect("live Alert")
                        .scroll;
                    let requested = scroll_line(scroll, code);
                    if requested != scroll {
                        alert::paint(&mut self.engine.objects, current, &mut ui.screen, requested)?;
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
        if let Some(list) = list::get(&self.engine.objects, current) {
            if list.dirty || previous_visible != Some(current) {
                list::paint(&mut self.engine.objects, current, &mut ui.screen)?;
            }
            while let Some(event) = handler.ui_input() {
                if let InputEvent::Key(KeyInput::Pressed(code)) = event {
                    let state =
                        list::get_mut(&mut self.engine.objects, current).expect("live List");
                    match code {
                        -1 | 50 => state.move_focus(false),
                        -2 | 56 => state.move_focus(true),
                        -5 | 53 if !state.choices.elements.is_empty() => {
                            let index = state.focus;
                            ui.active = self
                                .apply_list_selection(current, index)
                                .map_err(|_| ExecutionError::UnsupportedClassOperation)?;
                        }
                        _ => {}
                    }
                    if list::get(&self.engine.objects, current).is_some_and(|list| list.dirty) {
                        list::paint(&mut self.engine.objects, current, &mut ui.screen)?;
                    }
                }
                handler.consume_ui_input();
                if ui.active.is_some() {
                    break;
                }
            }
            return Ok(());
        }
        if let Some(form) = form::get(&self.engine.objects, current) {
            if form.dirty || previous_visible != Some(current) {
                let scroll = form.scroll;
                form::paint(&mut self.engine.objects, current, &mut ui.screen, scroll)?;
            }
            while let Some(event) = handler.ui_input() {
                if let InputEvent::Key(KeyInput::Pressed(code)) = event {
                    let current_scroll = form::get(&self.engine.objects, current)
                        .expect("live Form")
                        .scroll;
                    let requested = scroll_line(current_scroll, code);
                    if requested != current_scroll {
                        form::paint(&mut self.engine.objects, current, &mut ui.screen, requested)?;
                    }
                }
                handler.consume_ui_input();
            }
            return Ok(());
        }
        if displayable::is_screen_instance(
            &self.engine.program.class_environment,
            &self.engine.objects,
            current,
        ) {
            let key =
                displayable::screen_paint_key(&self.engine.program, &self.engine.objects, current);
            let painted_key = ui.screen_state(current).and_then(|s| s.painted_key);
            if previous_visible != Some(current) || painted_key != Some(key) {
                let painted = displayable::paint_screen_instance(
                    &self.engine.program,
                    &self.engine.objects,
                    current,
                    &mut ui.screen,
                )?;
                ui.screen_state_mut(current).painted_key = Some(painted);
            }
            while handler.ui_input().is_some() {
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
            let key = match event {
                InputEvent::Key(key) => key,
                InputEvent::Pointer(pointer) => {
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
            };
            let (pressed, code) = match key {
                KeyInput::Pressed(code) => (true, code),
                KeyInput::Released(code) => (false, code),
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
                self.start_ui_callback(
                    ui,
                    current,
                    if pressed { 3 } else { 4 },
                    OwnedCallbackArgument::Int(code),
                )?;
            }
            if let Some(game) = ui
                .canvas_mut(current)
                .and_then(|canvas| canvas.game.as_mut())
            {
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
        if !ui.is_painting() {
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
                .filter_map(|&id| self.engine.command_data(id))
                .min_by_key(|data| data.priority)
                .ok_or_else(|| {
                    diagnostics::record_runtime_detail("start_canvas_paint: missing command_data");
                    ExecutionError::InvalidHeapState
                })?
                .short_label;
            form_render::paint_canvas_command_row(&mut ui.screen, dimensions.1, label)?;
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
        Ok(())
    }
}

fn scroll_line(current: u32, code: i32) -> u32 {
    match code {
        -1 | 50 => current.saturating_sub(1),
        -2 | 56 => current.saturating_add(1),
        _ => current,
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct CheckpointFeatures {
    pub(super) commands: bool,
    pub(super) game_canvas: bool,
    pub(super) item_events: bool,
    pub(super) alerts: bool,
    pub(super) canvas_viewport: bool,
    pub(super) service_repaints: bool,
}

#[cfg(feature = "legacy-checkpoint")]
pub(super) fn encode(
    writer: &mut CheckpointWriter,
    ui: &UiState,
    features: CheckpointFeatures,
) -> Result<(), CheckpointError> {
    let (width, height) = ui.screen.dimensions();
    writer.u32(width as usize)?;
    writer.u32(height as usize)?;
    writer.u32(ui.screen.pixels().len())?;
    for pixel in ui.screen.pixels() {
        writer.push(&pixel.to_be_bytes())?;
    }
    writer.object_id(ui.display.unwrap_or(ObjectId(0)))?;
    writer.object_id(ui.current.unwrap_or(ObjectId(0)))?;
    match ui.pending {
        None => writer.u8(0)?,
        Some(None) => writer.u8(1)?,
        Some(Some(id)) => {
            writer.u8(2)?;
            writer.object_id(id)?;
        }
    }
    writer.u8(u8::from(ui.foreground))?;
    writer.u8(u8::from(ui.desired_foreground))?;
    writer.u16(ui.canvases.len())?;
    for canvas in &ui.canvases {
        writer.object_id(canvas.id)?;
        if features.canvas_viewport {
            writer.u8(u8::from(canvas.full_screen))?;
            writer.u32(canvas.reported_height.unwrap_or(0) as usize)?;
        } else {
            let sizing = ui
                .active
                .is_some_and(|event| event.kind == 0 && event.displayable == canvas.id);
            writer.u8(u8::from(canvas.reported_height.is_some() && !sizing))?;
        }
        writer.u8(u8::from(canvas.shown))?;
        writer.u8(u8::from(canvas.dirty.is_some()))?;
        if let Some(rect) = canvas.dirty {
            writer.i32(rect.origin.x)?;
            writer.i32(rect.origin.y)?;
            writer.u32(rect.width as usize)?;
            writer.u32(rect.height as usize)?;
        }
        if features.commands {
            writer.u16(canvas.commands.len())?;
            for command in &canvas.commands {
                writer.object_id(*command)?;
            }
            writer.object_id(canvas.listener.unwrap_or(ObjectId(0)))?;
        }
        if features.game_canvas {
            writer.u8(u8::from(canvas.game.is_some()))?;
            if let Some(game) = &canvas.game {
                writer.object_id(game.buffer)?;
                writer.u8(u8::from(game.suppress))?;
                writer.u16(usize::from(game.held))?;
                writer.u16(usize::from(game.latched))?;
            }
        }
    }
    writer.u8(u8::from(ui.active.is_some()))?;
    if let Some(active) = ui.active {
        writer.u64(active.context)?;
        writer.object_id(active.displayable)?;
        writer.u8(active.kind)?;
        writer.object_id(active.graphics.unwrap_or(ObjectId(0)))?;
        if active.kind == ITEM_STATE_EVENT && !features.item_events {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if let Some(delivery) = active.delivery {
            writer.object_id(delivery.receiver)?;
            writer.object_id(delivery.argument)?;
        }
    }
    if features.service_repaints {
        if ui.service_waiters.len() > super::MAX_THREADS
            || ui.service_batches.len() > super::MAX_THREADS
        {
            return Err(CheckpointError::InputTooLarge);
        }
        writer.u16(ui.service_waiters.len())?;
        for waiter in &ui.service_waiters {
            writer.u64(waiter.context)?;
            writer.object_id(waiter.canvas)?;
        }
        writer.u16(ui.service_batches.len())?;
        for batch in &ui.service_batches {
            writer.u64(batch.paint_context)?;
            match batch.parent {
                Some(parent) => {
                    writer.u8(1)?;
                    writer.u64(parent.context)?;
                    writer.object_id(parent.displayable)?;
                    writer.u8(parent.kind)?;
                    writer.object_id(parent.graphics.unwrap_or(ObjectId(0)))?;
                    if parent.kind == ITEM_STATE_EVENT && !features.item_events {
                        return Err(CheckpointError::InvalidObjectGraph);
                    }
                    if let Some(delivery) = parent.delivery {
                        writer.object_id(delivery.receiver)?;
                        writer.object_id(delivery.argument)?;
                    }
                }
                None => writer.u8(0)?,
            }
            if batch.waiters.is_empty() || batch.waiters.len() > super::MAX_THREADS {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            writer.u16(batch.waiters.len())?;
            for waiter in &batch.waiters {
                writer.u64(waiter.context)?;
                writer.object_id(waiter.canvas)?;
            }
        }
    } else if !ui.service_waiters.is_empty() || !ui.service_batches.is_empty() {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    writer.u8(u8::from(ui.started))?;
    if features.alerts {
        writer.object_id(ui.pending_alert_return.unwrap_or(ObjectId(0)))?;
        writer.u8(u8::from(ui.alert.is_some()))?;
        if let Some(alert) = ui.alert {
            writer.object_id(alert.return_to.unwrap_or(ObjectId(0)))?;
            match alert.timer {
                AlertTimer::Idle => writer.u8(0)?,
                AlertTimer::Armed(deadline) => {
                    writer.u8(1)?;
                    writer.u64(deadline)?;
                }
                AlertTimer::Fired => writer.u8(2)?,
                AlertTimer::Modal => writer.u8(3)?,
            }
        }
    } else if ui.alert.is_some() || ui.pending_alert_return.is_some() {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    Ok(())
}

#[cfg(feature = "legacy-checkpoint")]
fn boolean(reader: &mut CheckpointReader<'_>) -> Result<bool, CheckpointError> {
    match reader.u8()? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(CheckpointError::InvalidEncoding),
    }
}
#[cfg(feature = "legacy-checkpoint")]
fn optional_id(reader: &mut CheckpointReader<'_>) -> Result<Option<ObjectId>, CheckpointError> {
    Ok(match reader.object_id()? {
        ObjectId(0) => None,
        id => Some(id),
    })
}

#[cfg(feature = "legacy-checkpoint")]
pub(super) fn decode(
    reader: &mut CheckpointReader<'_>,
    features: CheckpointFeatures,
    object_record_limit: usize,
) -> Result<UiState, CheckpointError> {
    let width = reader.u32()?;
    let height = reader.u32()?;
    let expected = crate::surface::pixel_count(width as u32, height as u32)
        .map_err(|_| CheckpointError::InvalidObjectGraph)?;
    if reader.u32()? != expected {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    let bytes = reader.take(
        expected
            .checked_mul(4)
            .ok_or(CheckpointError::InputTooLarge)?,
    )?;
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(expected)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    for pixel in bytes.as_chunks::<4>().0 {
        pixels.push(u32::from_be_bytes(*pixel));
    }
    let screen = Surface::from_pixels(width as u32, height as u32, pixels.into_boxed_slice())
        .map_err(|_| CheckpointError::InvalidObjectGraph)?;
    let display = optional_id(reader)?;
    let current = optional_id(reader)?;
    let pending = match reader.u8()? {
        0 => None,
        1 => Some(None),
        2 => Some(Some(reader.object_id()?)),
        _ => return Err(CheckpointError::InvalidEncoding),
    };
    let foreground = boolean(reader)?;
    let desired_foreground = boolean(reader)?;
    let count = bounded_count(reader.u16()?, object_record_limit)?;
    let mut canvases = Vec::new();
    canvases
        .try_reserve_exact(count)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    for _ in 0..count {
        let id = reader.object_id()?;
        let (full_screen, reported_height) = if features.canvas_viewport {
            let full_screen = boolean(reader)?;
            let reported = reader.u32()? as u32;
            (full_screen, (reported != 0).then_some(reported))
        } else {
            (false, boolean(reader)?.then_some(height as u32))
        };
        let shown = boolean(reader)?;
        let dirty = if boolean(reader)? {
            Some(Rect {
                origin: Point {
                    x: reader.i32()?,
                    y: reader.i32()?,
                },
                width: reader.u32()? as u32,
                height: reader.u32()? as u32,
            })
        } else {
            None
        };
        let mut canvas = CanvasState::new(id);
        canvas.reported_height = reported_height;
        canvas.full_screen = full_screen;
        canvas.shown = shown;
        canvas.dirty = dirty;
        if features.commands {
            let count = bounded_count(reader.u16()?, object_record_limit)?;
            canvas
                .commands
                .try_reserve_exact(count)
                .map_err(|_| CheckpointError::AllocationFailed)?;
            for _ in 0..count {
                canvas.commands.push(reader.object_id()?);
            }
            canvas.listener = optional_id(reader)?;
        }
        if features.game_canvas && boolean(reader)? {
            canvas.game = Some(game_canvas::GameCanvasState {
                buffer: reader.object_id()?,
                suppress: boolean(reader)?,
                held: reader.u16()? as u16,
                latched: reader.u16()? as u16,
            });
        }
        canvases.push(canvas);
    }
    let active = if boolean(reader)? {
        let context = reader.u64()?;
        let displayable = reader.object_id()?;
        let kind = reader.u8()?;
        let graphics = optional_id(reader)?;
        let delivery = if features.commands && kind == COMMAND_EVENT
            || features.item_events && kind == ITEM_STATE_EVENT
        {
            Some(UiDelivery {
                receiver: reader.object_id()?,
                argument: reader.object_id()?,
            })
        } else {
            None
        };
        Some(UiActivation {
            context,
            displayable,
            kind,
            graphics,
            delivery,
        })
    } else {
        None
    };
    let (service_waiters, service_batches) = if features.service_repaints {
        let waiter_count = bounded_count(reader.u16()?, super::MAX_THREADS)?;
        let mut service_waiters = Vec::new();
        service_waiters
            .try_reserve_exact(waiter_count)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        for _ in 0..waiter_count {
            service_waiters.push(UiServiceWaiter {
                context: reader.u64()?,
                canvas: reader.object_id()?,
            });
        }
        let batch_count = bounded_count(reader.u16()?, super::MAX_THREADS)?;
        let mut service_batches = Vec::new();
        service_batches
            .try_reserve_exact(batch_count)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        for _ in 0..batch_count {
            let paint_context = reader.u64()?;
            let parent = if boolean(reader)? {
                let context = reader.u64()?;
                let displayable = reader.object_id()?;
                let kind = reader.u8()?;
                let graphics = optional_id(reader)?;
                let delivery = if features.commands && kind == COMMAND_EVENT
                    || features.item_events && kind == ITEM_STATE_EVENT
                {
                    Some(UiDelivery {
                        receiver: reader.object_id()?,
                        argument: reader.object_id()?,
                    })
                } else {
                    None
                };
                Some(UiActivation {
                    context,
                    displayable,
                    kind,
                    graphics,
                    delivery,
                })
            } else {
                None
            };
            let waiter_count = bounded_count(reader.u16()?, super::MAX_THREADS)?;
            if waiter_count == 0 {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            let mut waiters = Vec::new();
            waiters
                .try_reserve_exact(waiter_count)
                .map_err(|_| CheckpointError::AllocationFailed)?;
            for _ in 0..waiter_count {
                waiters.push(UiServiceWaiter {
                    context: reader.u64()?,
                    canvas: reader.object_id()?,
                });
            }
            service_batches.push(UiServiceBatch {
                paint_context,
                parent,
                waiters,
            });
        }
        (service_waiters, service_batches)
    } else {
        (Vec::new(), Vec::new())
    };
    if !features.canvas_viewport {
        for canvas in &mut canvases {
            let sizing =
                active.is_some_and(|event| event.kind == 0 && event.displayable == canvas.id);
            if sizing {
                if canvas.shown || canvas.reported_height.is_some() {
                    return Err(CheckpointError::InvalidObjectGraph);
                }
                canvas.reported_height = Some(height as u32);
            }
            let dims = screen.dimensions();
            if canvas
                .dirty
                .is_some_and(|rect| !valid_dirty_rect(rect, dims) || !canvas.shown)
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            if canvas.shown && canvas.dimensions(dims) != dims {
                canvas.repaint_all(dims);
            }
        }
    }
    let started = boolean(reader)?;
    let pending_alert_return = if features.alerts {
        optional_id(reader)?
    } else {
        None
    };
    let alert = if features.alerts && boolean(reader)? {
        let return_to = optional_id(reader)?;
        let timer = match reader.u8()? {
            0 => AlertTimer::Idle,
            1 => AlertTimer::Armed(reader.u64()?),
            2 => AlertTimer::Fired,
            3 => AlertTimer::Modal,
            _ => return Err(CheckpointError::InvalidEncoding),
        };
        Some(AlertPresentation { return_to, timer })
    } else {
        None
    };
    Ok(UiState {
        started,
        screen,
        last_completed_screen: None,
        display,
        current,
        pending,
        foreground,
        desired_foreground,
        canvases,
        screens: Vec::new(),
        active,
        service_waiters,
        service_batches,
        pending_alert_return,
        alert,
        serial_runnables: VecDeque::new(),
    })
}

pub(super) fn validate(
    ui: Option<&UiState>,
    program: &IntProgram,
    objects: &[ObjectRecord],
    contexts: &[SchedulerContext],
    next_thread_id: u64,
) -> Result<(), CheckpointError> {
    if uses_ui(program) != ui.is_some() {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    let Some(ui) = ui else {
        return Ok(());
    };
    let invalid = CheckpointError::InvalidObjectGraph;
    let (width, height) = ui.screen.dimensions();
    let min_height = normal_height(height);
    if ui.screen.pixels().iter().any(|pixel| pixel >> 24 != 255) {
        return Err(invalid);
    }
    let object = |id: ObjectId| heap_object(objects, id);
    let is_instance = |id: ObjectId, class| {
        object(id).is_some_and(|o| {
            o.construction_complete && program.class_environment.is_assignable(o.class, class)
        })
    };
    let is_canvas = |id| is_instance(id, ClassId::Canvas);
    let commands = command::uses(program);
    let displays = objects
        .iter()
        .enumerate()
        .filter(|(_, o)| o.class == ClassId::Display)
        .map(|(_, object)| object.id)
        .collect::<Vec<_>>();
    if displays.as_slice() != ui.display.as_slice() || ui.canvases.len() > objects.len() {
        return Err(invalid);
    }
    if ui.display.is_none() && (ui.current.is_some() || ui.pending.is_some()) {
        return Err(invalid);
    }
    for (i, canvas) in ui.canvases.iter().enumerate() {
        if !is_canvas(canvas.id)
            || ui.canvases[..i].iter().any(|other| other.id == canvas.id)
            || canvas
                .reported_height
                .is_some_and(|reported| reported != height && reported != min_height)
            || canvas.shown
                && (canvas.reported_height.is_none()
                    || ui.current != Some(canvas.id)
                    || !ui.foreground)
            || !canvas.shown && canvas.dirty.is_some()
        {
            return Err(invalid);
        }
        if canvas.game.is_some() != is_instance(canvas.id, ClassId::GameCanvas) {
            return Err(invalid);
        }
        if let Some(game) = &canvas.game {
            if !game.valid(objects, (width, height), canvas.shown)
                || ui.canvases[..i].iter().any(|other| {
                    other
                        .game
                        .as_ref()
                        .is_some_and(|other| other.buffer == game.buffer)
                })
            {
                return Err(invalid);
            }
        }
        if (!commands && (!canvas.commands.is_empty() || canvas.listener.is_some()))
            || canvas.commands.len() > objects.len()
            || canvas.commands.iter().enumerate().any(|(index, &id)| {
                !is_instance(id, ClassId::Command) || canvas.commands[..index].contains(&id)
            })
            || canvas
                .listener
                .is_some_and(|id| !is_instance(id, ClassId::CommandListener))
        {
            return Err(invalid);
        }
        if canvas
            .dirty
            .is_some_and(|rect| !valid_dirty_rect(rect, canvas.dimensions((width, height))))
        {
            return Err(invalid);
        }
    }
    let is_displayable = |id| {
        ui.canvas(id).is_some()
            || is_instance(id, ClassId::Form) && form::get(objects, id).is_some()
            || is_instance(id, ClassId::Alert) && alert::get(objects, id).is_some()
            || is_instance(id, ClassId::List) && list::get(objects, id).is_some()
    };
    if objects.iter().any(|o| {
        program
            .class_environment
            .is_assignable(o.class, ClassId::Canvas)
            && ui.canvas(o.id).is_none()
    }) || ui.current.is_some_and(|id| !is_displayable(id))
        || ui.pending.flatten().is_some_and(|id| !is_displayable(id))
    {
        return Err(invalid);
    }
    let is_alert = |id| is_instance(id, ClassId::Alert);
    let ordinary_target = |id| is_displayable(id) && !is_alert(id);
    if ui.current.is_some_and(is_alert) != ui.alert.is_some()
        || ui
            .pending_alert_return
            .is_some_and(|id| !ui.pending.flatten().is_some_and(is_alert) || !ordinary_target(id))
        || ui.alert.is_some_and(|state| {
            state.return_to.is_some_and(|id| !ordinary_target(id))
                || matches!(state.timer, AlertTimer::Armed(deadline)
                    if !ui.foreground || !(1..=MAX_VIRTUAL_NANOS).contains(&deadline))
                || state.timer == AlertTimer::Modal && !ui.foreground
        })
    {
        return Err(invalid);
    }
    if let Some(presentation) = ui.alert {
        let id = ui.current.ok_or(invalid)?;
        let state = alert::get(objects, id).ok_or(invalid)?;
        if !state.dirty && matches!(presentation.timer, AlertTimer::Armed(_) | AlertTimer::Modal) {
            let modal = alert::effective_timeout(objects, id, &ui.screen) == alert::FOREVER;
            if modal != (presentation.timer == AlertTimer::Modal) {
                return Err(invalid);
            }
        }
    }
    let service_repaints = uses_service_repaints(program);
    let service_waiter_count = ui
        .service_waiters
        .len()
        .checked_add(
            ui.service_batches
                .iter()
                .map(|batch| batch.waiters.len())
                .sum::<usize>(),
        )
        .ok_or(invalid)?;
    if (!service_repaints && (!ui.service_waiters.is_empty() || !ui.service_batches.is_empty()))
        || service_waiter_count > super::MAX_THREADS
        || ui.service_batches.len() > super::MAX_THREADS
    {
        return Err(invalid);
    }
    let validate_waiter = |waiter: UiServiceWaiter| {
        is_canvas(waiter.canvas)
            && ui.current == Some(waiter.canvas)
            && ui.canvas(waiter.canvas).is_some_and(|canvas| canvas.shown)
            && contexts.iter().any(|context| {
                context.id == waiter.context
                    && context.terminal.is_none()
                    && context.blocked
                        == Some(super::SchedulerBlock::ServiceRepaints(waiter.canvas))
            })
    };
    for (index, waiter) in ui.service_waiters.iter().copied().enumerate() {
        if !validate_waiter(waiter)
            || ui.service_waiters[..index]
                .iter()
                .any(|prior| prior.context == waiter.context)
        {
            return Err(invalid);
        }
        if ui.service_batches.iter().any(|batch| {
            batch
                .waiters
                .iter()
                .any(|prior| prior.context == waiter.context)
        }) {
            return Err(invalid);
        }
    }
    for (index, batch) in ui.service_batches.iter().enumerate() {
        if batch.waiters.is_empty()
            || batch.waiters.len() > super::MAX_THREADS
            || batch
                .waiters
                .iter()
                .any(|waiter| !validate_waiter(*waiter) || waiter.canvas != batch.waiters[0].canvas)
            || batch.waiters[..]
                .iter()
                .enumerate()
                .any(|(waiter_index, waiter)| {
                    batch.waiters[..waiter_index]
                        .iter()
                        .any(|prior| prior.context == waiter.context)
                })
            || ui.service_waiters.iter().any(|pending| {
                batch
                    .waiters
                    .iter()
                    .any(|waiter| waiter.context == pending.context)
            })
            || ui.service_batches[..index].iter().any(|prior| {
                prior.waiters.iter().any(|prior_waiter| {
                    batch
                        .waiters
                        .iter()
                        .any(|waiter| waiter.context == prior_waiter.context)
                })
            })
        {
            return Err(invalid);
        }
        let paint_context = contexts
            .iter()
            .find(|context| context.id == batch.paint_context)
            .ok_or(invalid)?;
        if paint_context.terminal.is_some_and(|terminal| {
            !matches!(
                terminal,
                SchedulerTerminalOutcome::ReturnedVoid | SchedulerTerminalOutcome::Uncaught(_)
            )
        }) {
            return Err(invalid);
        }
        if let Some(parent) = batch.parent {
            if !batch
                .waiters
                .iter()
                .any(|waiter| waiter.context == parent.context)
            {
                return Err(invalid);
            }
        }
        if index > 0
            && batch.parent.map(|parent| parent.context)
                != Some(ui.service_batches[index - 1].paint_context)
        {
            return Err(invalid);
        }
    }
    if ui.service_batches.last().is_some_and(|batch| {
        ui.active.is_none_or(|active| {
            active.context != batch.paint_context
                || active.kind != 2
                || active.displayable != batch.waiters[0].canvas
        })
    }) {
        return Err(invalid);
    }
    if ui.service_waiters.iter().any(|waiter| {
        ui.active
            .is_some_and(|active| active.context == waiter.context)
            && !contexts.iter().any(|context| {
                context.id == waiter.context
                    && context.blocked
                        == Some(super::SchedulerBlock::ServiceRepaints(waiter.canvas))
            })
    }) {
        return Err(invalid);
    }
    for (i, item) in objects.iter().enumerate() {
        if let ObjectBody::Graphics {
            target: GraphicsTarget::Screen { canvas, lease },
            state,
            ..
        } = &item.body
        {
            let target = ui.canvas(*canvas).ok_or(invalid)?;
            let (paint_width, paint_height) = state.target_dimensions();
            if !is_canvas(*canvas)
                || *lease <= program.entries.len() as u64
                || *lease >= next_thread_id
                || paint_width != width
                || (paint_height != height && paint_height != min_height)
                || state.alpha() != 255
            {
                return Err(invalid);
            }
            let authorized = ui
                .active
                .is_some_and(|active| active.kind == 2 && active.context == *lease)
                || ui.service_batches.iter().any(|batch| {
                    batch
                        .parent
                        .is_some_and(|active| active.kind == 2 && active.context == *lease)
                });
            if objects[..i].iter().any(|other| matches!(other.body, ObjectBody::Graphics { target: GraphicsTarget::Screen { lease: previous, .. }, .. } if previous == *lease))
                || contexts.iter().any(|context| context.id == *lease && !authorized) {
                return Err(invalid);
            }
            if ui.active.is_some_and(|a| {
                a.context == *lease
                    && (a.kind != 2
                        || a.displayable != *canvas
                        || a.graphics != Some(item.id)
                        || target.reported_height != Some(paint_height))
            }) {
                return Err(invalid);
            }
        }
    }
    let is_ui_activation = |context| {
        ui.active.is_some_and(|active| active.context == context)
            || ui
                .service_batches
                .iter()
                .any(|batch| batch.parent.is_some_and(|parent| parent.context == context))
    };
    for context in contexts.iter().skip(program.entries.len()) {
        let root = program.methods.get(context.root_method).ok_or(invalid)?;
        if program
            .class_environment
            .is_assignable(root.owner, ClassId::Canvas)
            && is_canvas_callback((root.name.as_slice(), root.descriptor.as_slice()))
            && !is_ui_activation(context.id)
        {
            return Err(invalid);
        }
    }
    for active in ui
        .active
        .into_iter()
        .chain(ui.service_batches.iter().filter_map(|batch| batch.parent))
    {
        if active.kind > POINTER_RELEASED
            || matches!(active.kind, COMMAND_EVENT | ITEM_STATE_EVENT) != active.delivery.is_some()
            || ui.current != Some(active.displayable)
            || !ui.foreground
            || active.context >= next_thread_id
            || active.context <= program.entries.len() as u64
        {
            return Err(invalid);
        }
        if active.kind == ITEM_STATE_EVENT {
            if !is_instance(active.displayable, ClassId::Form) {
                return Err(invalid);
            }
        } else if !(active.kind == COMMAND_EVENT
            && (is_alert(active.displayable)
                || is_instance(active.displayable, ClassId::Form)
                || is_instance(active.displayable, ClassId::List)))
        {
            let canvas = ui.canvas(active.displayable).ok_or(invalid)?;
            if match active.kind {
                0 => canvas.reported_height.is_none(),
                1 => canvas.reported_height.is_none() || canvas.shown,
                2..=4 | COMMAND_EVENT | POINTER_PRESSED..=POINTER_RELEASED => !canvas.shown,
                5 => canvas.shown,
                _ => true,
            } {
                return Err(invalid);
            }
        }
        let context = contexts
            .iter()
            .skip(program.entries.len())
            .find(|c| c.id == active.context)
            .ok_or(invalid)?;
        let (receiver, (name, descriptor)) = if let Some(delivery) = active.delivery {
            let signature = if active.kind == ITEM_STATE_EVENT {
                if !(form::uses_text(program) || form::uses_choice(program))
                    || !is_instance(delivery.receiver, ClassId::ItemStateListener)
                    || !(is_instance(delivery.argument, ClassId::TextField)
                        || is_instance(delivery.argument, ClassId::ChoiceGroup))
                {
                    return Err(invalid);
                }
                form_binding::ITEM_STATE_CHANGED
            } else {
                if !commands
                    || !is_instance(delivery.receiver, ClassId::CommandListener)
                    || !is_instance(delivery.argument, ClassId::Command)
                {
                    return Err(invalid);
                }
                command::ACTION
            };
            (delivery.receiver, signature)
        } else {
            (
                active.displayable,
                callback_signature(active.kind).ok_or(invalid)?,
            )
        };
        if prepared_callback(
            program,
            object(receiver).ok_or(invalid)?.class,
            name,
            descriptor,
        ) != Some(context.root_method)
            || context
                .frames
                .first()
                .is_some_and(|f| f.invocation_receiver != Some(receiver))
            || context
                .terminal
                .is_some_and(|terminal| terminal != SchedulerTerminalOutcome::ReturnedVoid)
        {
            return Err(invalid);
        }
        if active.kind == 2 {
            let graphics = active.graphics.and_then(object).ok_or(invalid)?;
            if !matches!(graphics.body, ObjectBody::Graphics { target: GraphicsTarget::Screen { canvas, lease }, .. } if canvas == active.displayable && lease == active.context)
            {
                return Err(invalid);
            }
        } else if active.graphics.is_some() {
            return Err(invalid);
        }
    }
    Ok(())
}

pub(super) fn validate_alert_clock(
    ui: Option<&UiState>,
    objects: &[ObjectRecord],
    now: u64,
) -> Result<(), CheckpointError> {
    let Some(ui) = ui else {
        return Ok(());
    };
    let Some(AlertPresentation {
        timer: AlertTimer::Armed(deadline),
        ..
    }) = ui.alert
    else {
        return Ok(());
    };
    let state = ui
        .current
        .and_then(|id| alert::get(objects, id))
        .ok_or(CheckpointError::InvalidObjectGraph)?;
    if state.timeout <= 0 || deadline.saturating_sub(now) > state.timeout as u64 * 1_000_000 {
        return Err(CheckpointError::InvalidEncoding);
    }
    Ok(())
}

fn valid_dirty_rect(rect: Rect, (width, height): (u32, u32)) -> bool {
    rect.origin.x >= 0
        && rect.origin.y >= 0
        && rect.width != 0
        && rect.height != 0
        && i64::from(rect.origin.x) + i64::from(rect.width) <= i64::from(width)
        && i64::from(rect.origin.y) + i64::from(rect.height) <= i64::from(height)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::MidletRuntime;

    struct NoServices;
    impl SessionServiceHandler for NoServices {
        fn now_nanos(&self) -> u64 {
            10
        }
        fn call(
            &mut self,
            _: SessionService,
            _: [i32; 3],
        ) -> Result<SessionCallOutcome, ExecutionError> {
            Err(ExecutionError::SessionServiceUnavailable)
        }
    }

    #[test]
    fn display_identity_current_and_latest_request_are_independent_of_visibility() {
        let mut vm = MidletRuntime::new(
            include_bytes!("../../tests/fixtures/canvas-scene-45_3.jar"),
            b"CanvasSceneMidlet",
            Surface::new(3, 2, 0).unwrap(),
        )
        .unwrap();
        vm.run(1_000).unwrap();
        vm.request_start().unwrap();
        vm.run(1_000).unwrap();
        vm.drive(10, 1_000).unwrap();
        let mut scheduler =
            SchedulerMachine::new(vm.session().scheduler().engine.program.clone()).unwrap();
        scheduler
            .restore_checkpoint(&vm.session().scheduler().checkpoint().unwrap())
            .unwrap();
        scheduler.set_ui_foreground(true).unwrap();
        let midlet = scheduler.launch_receiver().unwrap();
        let display = scheduler.display_object().unwrap();
        let canvas = scheduler.current_canvas().unwrap();
        assert_eq!(
            scheduler
                .engine
                .call_ui(UiCall::GetDisplay, &[Value::Object(midlet.object_id)])
                .ok(),
            Some(Some(Value::Object(display.object_id)))
        );
        for values in [
            [Value::Null, Value::Object(canvas.object_id)],
            [Value::Object(canvas.object_id), Value::Null],
        ] {
            for value in values {
                assert!(scheduler
                    .engine
                    .call_ui(
                        UiCall::SetCurrent,
                        &[Value::Object(display.object_id), value]
                    )
                    .is_ok());
                assert_eq!(
                    scheduler
                        .engine
                        .call_ui(UiCall::GetCurrent, &[Value::Object(display.object_id)])
                        .ok(),
                    Some(Some(Value::Object(canvas.object_id)))
                );
            }
            assert_eq!(
                scheduler.run_with_session(1_000, &mut NoServices),
                SchedulerRunStop::Complete
            );
            assert_eq!(scheduler.canvas_is_shown(canvas), values[1] != Value::Null);
            assert_eq!(scheduler.current_canvas(), Some(canvas));
        }
        scheduler.set_ui_foreground(false).unwrap();
        assert!(scheduler
            .engine
            .call_ui(
                UiCall::SetCurrent,
                &[
                    Value::Object(display.object_id),
                    Value::Object(canvas.object_id)
                ]
            )
            .is_ok());
        assert_eq!(
            scheduler.run_with_session(1_000, &mut NoServices),
            SchedulerRunStop::Complete
        );
        assert!(!scheduler.canvas_is_shown(canvas));
    }
}
