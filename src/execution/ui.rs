// SPDX-License-Identifier: GPL-3.0-only
//! VM-owned logical display state. Host presentation never owns these pixels.

use super::*;
use crate::surface::{Point, Rect, Surface};

pub(super) const CALLBACKS: &[(&[u8], &[u8])] = &[
    (b"sizeChanged", b"(II)V"),
    (b"showNotify", b"()V"),
    (b"paint", b"(Ljavax/microedition/lcdui/Graphics;)V"),
    (b"keyPressed", b"(I)V"),
    (b"keyReleased", b"(I)V"),
    (b"hideNotify", b"()V"),
];

pub(super) fn is_ui_class(class: ClassId) -> bool {
    matches!(
        class,
        ClassId::Display | ClassId::Displayable | ClassId::Canvas
    )
}

pub(super) fn uses_ui(program: &IntProgram) -> bool {
    program_references_class(program, is_ui_class)
        || program.methods.iter().any(|m| is_ui_class(m.owner))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UiCall {
    GetDisplay,
    GetCurrent,
    SetCurrent,
    Width,
    Height,
    IsShown,
    Repaint,
    RepaintRegion,
}

impl UiCall {
    pub(super) fn owner(self) -> ClassId {
        match self {
            Self::GetDisplay | Self::GetCurrent | Self::SetCurrent => ClassId::Display,
            Self::Width | Self::Height | Self::IsShown => ClassId::Displayable,
            Self::Repaint | Self::RepaintRegion => ClassId::Canvas,
        }
    }

    pub(super) fn parameters(self) -> &'static [ValueType] {
        use ValueType::{Int, Reference};
        match self {
            Self::GetDisplay => &[Reference(ClassId::Midlet)],
            Self::SetCurrent => &[Reference(ClassId::Displayable)],
            Self::RepaintRegion => &[Int, Int, Int, Int],
            _ => &[],
        }
    }

    pub(super) fn result(self) -> Option<ValueType> {
        match self {
            Self::GetDisplay => Some(ValueType::Reference(ClassId::Display)),
            Self::GetCurrent => Some(ValueType::Reference(ClassId::Displayable)),
            Self::Width | Self::Height | Self::IsShown => Some(ValueType::Int),
            _ => None,
        }
    }

    fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::GetDisplay => (
                b"getDisplay",
                b"(Ljavax/microedition/midlet/MIDlet;)Ljavax/microedition/lcdui/Display;",
            ),
            Self::GetCurrent => (b"getCurrent", b"()Ljavax/microedition/lcdui/Displayable;"),
            Self::SetCurrent => (b"setCurrent", b"(Ljavax/microedition/lcdui/Displayable;)V"),
            Self::Width => (b"getWidth", b"()I"),
            Self::Height => (b"getHeight", b"()I"),
            Self::IsShown => (b"isShown", b"()Z"),
            Self::Repaint => (b"repaint", b"()V"),
            Self::RepaintRegion => (b"repaint", b"(IIII)V"),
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
    }
}

const CALLS: &[UiCall] = &[
    UiCall::GetDisplay,
    UiCall::GetCurrent,
    UiCall::SetCurrent,
    UiCall::Width,
    UiCall::Height,
    UiCall::IsShown,
    UiCall::Repaint,
    UiCall::RepaintRegion,
];

pub(super) fn register_methods(environment: &mut ClassEnvironment) {
    if environment.class(ClassId::Canvas).is_none() {
        return;
    }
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
        let (name, descriptor) = call.signature();
        declare(
            call.owner(),
            name,
            descriptor,
            if call == UiCall::GetDisplay {
                9
            } else if matches!(call, UiCall::Repaint | UiCall::RepaintRegion) {
                17
            } else {
                1
            },
        );
    }
    for &(name, descriptor) in CALLBACKS {
        declare(
            ClassId::Canvas,
            name,
            descriptor,
            if name == b"paint" { 0x0404 } else { 4 },
        );
    }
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
        native_method(call, declaration.access_flags)
    } else if owner == ClassId::Canvas
        && CALLBACKS.contains(&(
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

fn native_method(call: UiCall, access_flags: u16) -> MethodProgram {
    let (name, descriptor) = call.signature();
    let is_static = call == UiCall::GetDisplay;
    let parameters = call.parameters().to_vec();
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
                ValueType::Long => unreachable!("UI parameters"),
            },
        });
        local += 1;
    }
    instructions.push(Instruction {
        pc: instructions.len(),
        op: Op::Lcdui(LcduiCall::Ui(call)),
    });
    let result = call.result();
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
    pub sized: bool,
    pub shown: bool,
    pub dirty: Option<Rect>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct UiState {
    pub screen: Surface,
    pub display: Option<ObjectId>,
    pub current: Option<ObjectId>,
    pub pending: Option<Option<ObjectId>>,
    pub foreground: bool,
    pub desired_foreground: bool,
    pub started: bool,
    pub canvases: Vec<CanvasState>,
    pub active: Option<UiActivation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct UiActivation {
    pub context: u64,
    pub canvas: ObjectId,
    pub kind: u8,
    pub graphics: Option<ObjectId>,
}

impl UiState {
    pub(super) fn new(screen: Surface) -> Self {
        Self {
            screen,
            display: None,
            current: None,
            pending: None,
            foreground: false,
            desired_foreground: false,
            started: false,
            canvases: Vec::new(),
            active: None,
        }
    }

    fn canvas(&self, id: ObjectId) -> Option<&CanvasState> {
        self.canvases.iter().find(|c| c.id == id)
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
                if self.objects.len() >= MAX_OBJECTS {
                    return Err(ExecutionError::ObjectLimitExceeded.into());
                }
                self.objects
                    .try_reserve(1)
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                let id = self.available_object_id()?;
                self.objects.push(ObjectRecord {
                    id,
                    class: ClassId::Display,
                    construction_complete: true,
                    body: ObjectBody::Display { midlet: receiver },
                    throwable_trace: None,
                });
                self.consume_object_id(id);
                self.ui.as_mut().expect("UI").display = Some(id);
                Ok(Some(Value::Object(id)))
            }
            UiCall::GetCurrent => Ok(Some(ui.current.map_or(Value::Null, Value::Object))),
            UiCall::SetCurrent => {
                let next = if arguments[1] == Value::Null {
                    None
                } else {
                    Some(self.ui_object(arguments[1], ClassId::Canvas)?)
                };
                if next.is_some_and(|id| self.ui.as_ref().expect("UI").canvas(id).is_none()) {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                }
                self.ui.as_mut().expect("UI").pending = Some(next);
                self.ui.as_mut().expect("UI").desired_foreground = next.is_some();
                Ok(None)
            }
            UiCall::Width | UiCall::Height => {
                if ui.canvas(receiver).is_none() {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                }
                let (width, height) = ui.screen.dimensions();
                Ok(Some(Value::Int(
                    if call == UiCall::Width { width } else { height } as i32,
                )))
            }
            UiCall::IsShown => Ok(Some(Value::Int(i32::from(
                ui.canvas(receiver).is_some_and(|c| c.shown),
            )))),
            UiCall::Repaint | UiCall::RepaintRegion => {
                let (width, height) = ui.screen.dimensions();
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
                    .canvases
                    .iter_mut()
                    .find(|c| c.id == receiver)
                    .ok_or(ExecutionError::UnsupportedClassOperation)?;
                if canvas.shown {
                    canvas.dirty = union(canvas.dirty, rect);
                }
                Ok(None)
            }
        }
    }
}

impl IntMachine {
    pub(super) fn validate_screen_graphics(
        &self,
        index: usize,
        context: Option<u64>,
    ) -> Result<(), ExecutionError> {
        let ObjectBody::Graphics {
            target: GraphicsTarget::Screen { canvas, lease },
            ..
        } = &self.objects[index].body
        else {
            return Ok(());
        };
        let valid = self.ui.as_ref().is_some_and(|ui| {
            ui.active.is_some_and(|active| {
                active.kind == 2
                    && active.canvas == *canvas
                    && active.context == *lease
                    && context == Some(*lease)
                    && active.graphics == Some(self.objects[index].id)
                    && ui.canvas(*canvas).is_some_and(|c| c.shown)
            })
        });
        if valid {
            Ok(())
        } else {
            Err(ExecutionError::UnsupportedClassOperation)
        }
    }
}

impl SchedulerMachine {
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

    /// The single current Canvas, independently of the foreground grant.
    pub fn current_canvas(&self) -> Option<HostObjectHandle> {
        self.engine
            .ui
            .as_ref()?
            .current
            .map(|id| self.engine.host_handle(id))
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

    pub(super) fn ui_work_ready(&self) -> bool {
        let Some(ui) = &self.engine.ui else {
            return false;
        };
        if let Some(active) = ui.active {
            return self.thread_terminal_outcome(active.context).is_some();
        }
        if ui.pending.is_some() {
            return true;
        }
        let allowed = self.ui_foreground_override.unwrap_or(ui.started);
        if ui
            .canvases
            .iter()
            .any(|canvas| canvas.shown && (!ui.desired_foreground || !allowed))
        {
            return true;
        }
        let Some(current) = ui.current.and_then(|id| ui.canvas(id)) else {
            return false;
        };
        if current.shown {
            return current.dirty.is_some();
        }
        ui.desired_foreground
            && allowed
            && ui
                .display
                .and_then(|id| heap_object(&self.engine.objects, id))
                .and_then(|object| match object.body {
                    ObjectBody::Display { midlet } => heap_object(&self.engine.objects, midlet),
                    _ => None,
                })
                .is_some_and(|owner| owner.construction_complete)
            && heap_object(&self.engine.objects, current.id)
                .is_some_and(|object| object.construction_complete)
    }

    pub(crate) fn lifecycle_ui_contexts_only(&self) -> bool {
        let active = self.engine.ui.as_ref().and_then(|ui| ui.active);
        self.contexts.len() == 1 + usize::from(active.is_some())
            && self
                .contexts
                .iter()
                .skip(1)
                .all(|c| active.is_some_and(|a| a.context == c.id))
    }

    pub(super) fn pump_ui(
        &mut self,
        handler: &mut dyn SessionServiceHandler,
    ) -> Result<(), ExecutionError> {
        let Some(mut ui) = self.engine.ui.take() else {
            return Ok(());
        };
        let result = self.pump_ui_inner(&mut ui, handler);
        self.engine.ui = Some(ui);
        result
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
                return Ok(());
            };
            // The completion record also supplies the bounded input/paint alternation.
            completed_input = matches!(active.kind, 3 | 4);
            // Terminal contexts cannot reuse a lease, even on unsupported exits.
            ui.active = None;
            if terminal != SchedulerTerminalOutcome::ReturnedVoid {
                return Err(ExecutionError::UnsupportedClassOperation);
            }
            self.retire_callback(active.context)
                .map_err(|_| ExecutionError::UnsupportedClassOperation)?;
            let canvas = ui
                .canvases
                .iter_mut()
                .find(|c| c.id == active.canvas)
                .ok_or(ExecutionError::UnsupportedClassOperation)?;
            if active.kind == 0 {
                canvas.sized = true;
            }
            if active.kind == 1 {
                canvas.shown = true;
                let (width, height) = ui.screen.dimensions();
                canvas.dirty = Some(Rect {
                    origin: Point { x: 0, y: 0 },
                    width,
                    height,
                });
            }
        }
        // AMS grants are host controls; application selection cannot undo a denial.
        let owner_complete = ui
            .display
            .and_then(|id| heap_object(&self.engine.objects, id))
            .and_then(|object| match object.body {
                ObjectBody::Display { midlet } => heap_object(&self.engine.objects, midlet),
                _ => None,
            })
            .is_some_and(|owner| owner.construction_complete);
        // A pending setCurrent is a replacement request, not an event FIFO.
        let target = ui.pending.flatten().or(ui.current);
        let target_complete = target
            .and_then(|id| heap_object(&self.engine.objects, id))
            .is_some_and(|canvas| canvas.construction_complete);
        let foreground = ui.desired_foreground
            && self.ui_foreground_override.unwrap_or(ui.started)
            && owner_complete
            && target_complete;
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
                return Ok(());
            }
        }
        if let Some(next) = ui.pending.take() {
            if next.is_some() {
                ui.current = next;
            }
        }
        ui.foreground = foreground;
        let Some(current) = ui.current.filter(|_| ui.foreground) else {
            while handler.ui_input().is_some() {
                handler.consume_ui_input();
            }
            return Ok(());
        };
        let canvas = ui
            .canvas(current)
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        if !canvas.sized {
            let (width, height) = ui.screen.dimensions();
            return self.start_ui_callback(
                ui,
                current,
                0,
                OwnedCallbackArgument::IntPair(width as i32, height as i32),
            );
        }
        if !canvas.shown {
            return self.start_ui_callback(ui, current, 1, OwnedCallbackArgument::None);
        }
        if let Some((pressed, code)) = handler.ui_input() {
            if !completed_input || canvas.dirty.is_none() {
                self.start_ui_callback(
                    ui,
                    current,
                    if pressed { 3 } else { 4 },
                    OwnedCallbackArgument::Int(code),
                )?;
                handler.consume_ui_input();
                return Ok(());
            }
        }
        if let Some(dirty) = canvas.dirty {
            if self.engine.objects.len() >= MAX_OBJECTS {
                return Err(ExecutionError::ObjectLimitExceeded);
            }
            self.engine
                .objects
                .try_reserve(1)
                .map_err(|_| ExecutionError::AllocationFailed)?;
            let graphics = self.engine.available_object_id()?;
            let state = GraphicsState::from_parts(
                ui.screen.dimensions(),
                Point { x: 0, y: 0 },
                dirty,
                0xff00_0000,
            )
            .map_err(|_| ExecutionError::UnsupportedClassOperation)?;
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
                },
            });
            if let Err(error) =
                self.start_ui_callback(ui, current, 2, OwnedCallbackArgument::Graphics(graphics))
            {
                self.engine.objects.pop();
                return Err(error);
            }
            self.engine.consume_object_id(graphics);
            ui.canvases
                .iter_mut()
                .find(|c| c.id == current)
                .expect("Canvas")
                .dirty = None;
            ui.active.as_mut().expect("paint activation").graphics = Some(graphics);
            return Ok(());
        }
        Ok(())
    }

    fn start_ui_callback(
        &mut self,
        ui: &mut UiState,
        canvas: ObjectId,
        kind: u8,
        argument: OwnedCallbackArgument,
    ) -> Result<(), ExecutionError> {
        let (name, _) = CALLBACKS[usize::from(kind)];
        let context =
            self.spawn_callback_owned(canvas, name, argument)
                .map_err(|error| match error {
                    SchedulerActivationError::AllocationFailed => ExecutionError::AllocationFailed,
                    _ => ExecutionError::UnsupportedClassOperation,
                })?;
        ui.active = Some(UiActivation {
            context,
            canvas,
            kind,
            graphics: None,
        });
        Ok(())
    }
}

pub(super) fn encode(writer: &mut CheckpointWriter, ui: &UiState) -> Result<(), CheckpointError> {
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
        writer.u8(u8::from(canvas.sized))?;
        writer.u8(u8::from(canvas.shown))?;
        writer.u8(u8::from(canvas.dirty.is_some()))?;
        if let Some(rect) = canvas.dirty {
            writer.i32(rect.origin.x)?;
            writer.i32(rect.origin.y)?;
            writer.u32(rect.width as usize)?;
            writer.u32(rect.height as usize)?;
        }
    }
    writer.u8(u8::from(ui.active.is_some()))?;
    if let Some(active) = ui.active {
        writer.u64(active.context)?;
        writer.object_id(active.canvas)?;
        writer.u8(active.kind)?;
        writer.object_id(active.graphics.unwrap_or(ObjectId(0)))?;
    }
    writer.u8(u8::from(ui.started))?;
    Ok(())
}

fn boolean(reader: &mut CheckpointReader<'_>) -> Result<bool, CheckpointError> {
    match reader.u8()? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(CheckpointError::InvalidEncoding),
    }
}
fn optional_id(reader: &mut CheckpointReader<'_>) -> Result<Option<ObjectId>, CheckpointError> {
    Ok(match reader.object_id()? {
        ObjectId(0) => None,
        id => Some(id),
    })
}

pub(super) fn decode(reader: &mut CheckpointReader<'_>) -> Result<UiState, CheckpointError> {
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
    let count = bounded_count(reader.u16()?, MAX_OBJECTS)?;
    let mut canvases = Vec::new();
    canvases
        .try_reserve_exact(count)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    for _ in 0..count {
        let id = reader.object_id()?;
        let sized = boolean(reader)?;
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
        canvases.push(CanvasState {
            id,
            sized,
            shown,
            dirty,
        });
    }
    let active = if boolean(reader)? {
        Some(UiActivation {
            context: reader.u64()?,
            canvas: reader.object_id()?,
            kind: reader.u8()?,
            graphics: optional_id(reader)?,
        })
    } else {
        None
    };
    let started = boolean(reader)?;
    Ok(UiState {
        started,
        screen,
        display,
        current,
        pending,
        foreground,
        desired_foreground,
        canvases,
        active,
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
    if ui.screen.pixels().iter().any(|pixel| pixel >> 24 != 255) {
        return Err(invalid);
    }
    let object = |id: ObjectId| heap_object(objects, id);
    let is_canvas = |id: ObjectId| {
        object(id).is_some_and(|o| {
            o.construction_complete
                && program
                    .class_environment
                    .is_assignable(o.class, ClassId::Canvas)
        })
    };
    let displays = objects
        .iter()
        .enumerate()
        .filter(|(_, o)| o.class == ClassId::Display)
        .map(|(_, object)| object.id)
        .collect::<Vec<_>>();
    if displays.as_slice() != ui.display.as_slice() || ui.canvases.len() > MAX_OBJECTS {
        return Err(invalid);
    }
    if ui.display.is_none() && (ui.current.is_some() || ui.pending.is_some()) {
        return Err(invalid);
    }
    for (i, canvas) in ui.canvases.iter().enumerate() {
        if !is_canvas(canvas.id)
            || ui.canvases[..i].iter().any(|other| other.id == canvas.id)
            || canvas.shown && (!canvas.sized || ui.current != Some(canvas.id) || !ui.foreground)
            || !canvas.shown && canvas.dirty.is_some()
        {
            return Err(invalid);
        }
        if let Some(rect) = canvas.dirty {
            if rect.origin.x < 0
                || rect.origin.y < 0
                || rect.width == 0
                || rect.height == 0
                || i64::from(rect.origin.x) + i64::from(rect.width) > i64::from(width)
                || i64::from(rect.origin.y) + i64::from(rect.height) > i64::from(height)
            {
                return Err(invalid);
            }
        }
    }
    if objects.iter().any(|o| {
        program
            .class_environment
            .is_assignable(o.class, ClassId::Canvas)
            && ui.canvas(o.id).is_none()
    }) || ui.current.is_some_and(|id| ui.canvas(id).is_none())
        || ui
            .pending
            .flatten()
            .is_some_and(|id| ui.canvas(id).is_none())
    {
        return Err(invalid);
    }
    for (i, item) in objects.iter().enumerate() {
        if let ObjectBody::Graphics {
            target: GraphicsTarget::Screen { canvas, lease },
            state,
        } = &item.body
        {
            if !is_canvas(*canvas)
                || *lease <= program.entries.len() as u64
                || *lease >= next_thread_id
                || state.target_dimensions() != (width, height)
                || state.alpha() != 255
            {
                return Err(invalid);
            }
            if objects[..i].iter().any(|other| matches!(other.body, ObjectBody::Graphics { target: GraphicsTarget::Screen { lease: previous, .. }, .. } if previous == *lease))
                || contexts.iter().any(|context| context.id == *lease && !ui.active.is_some_and(|active| active.kind == 2 && active.context == context.id)) {
                return Err(invalid);
            }
            if ui.active.is_some_and(|a| {
                a.context == *lease
                    && (a.kind != 2 || a.canvas != *canvas || a.graphics != Some(item.id))
            }) {
                return Err(invalid);
            }
        }
    }
    for context in contexts.iter().skip(program.entries.len()) {
        let root = program.methods.get(context.root_method).ok_or(invalid)?;
        if program
            .class_environment
            .is_assignable(root.owner, ClassId::Canvas)
            && CALLBACKS.contains(&(root.name.as_slice(), root.descriptor.as_slice()))
            && !ui.active.is_some_and(|active| active.context == context.id)
        {
            return Err(invalid);
        }
    }
    if let Some(active) = ui.active {
        let canvas = ui.canvas(active.canvas).ok_or(invalid)?;
        if usize::from(active.kind) >= CALLBACKS.len()
            || ui.current != Some(active.canvas)
            || !ui.foreground
            || active.context >= next_thread_id
            || active.context <= program.entries.len() as u64
            || active.kind == 0 && (canvas.sized || canvas.shown)
            || active.kind == 1 && (!canvas.sized || canvas.shown)
            || (2..=4).contains(&active.kind) && !canvas.shown
            || active.kind == 5 && canvas.shown
        {
            return Err(invalid);
        }
        let context = contexts
            .iter()
            .skip(program.entries.len())
            .find(|c| c.id == active.context)
            .ok_or(invalid)?;
        let (name, descriptor) = CALLBACKS[usize::from(active.kind)];
        if prepared_callback(
            program,
            object(active.canvas).ok_or(invalid)?.class,
            name,
            descriptor,
        ) != Some(context.root_method)
            || context
                .frames
                .first()
                .is_some_and(|f| f.invocation_receiver != Some(active.canvas))
            || context
                .terminal
                .is_some_and(|terminal| terminal != SchedulerTerminalOutcome::ReturnedVoid)
        {
            return Err(invalid);
        }
        if active.kind == 2 {
            let graphics = active.graphics.and_then(object).ok_or(invalid)?;
            if !matches!(graphics.body, ObjectBody::Graphics { target: GraphicsTarget::Screen { canvas, lease }, .. } if canvas == active.canvas && lease == active.context)
            {
                return Err(invalid);
            }
        } else if active.graphics.is_some() {
            return Err(invalid);
        }
    }
    Ok(())
}

fn clipped_region(arguments: &[Value], width: u32, height: u32) -> Option<Rect> {
    let ints = arguments[1..]
        .iter()
        .map(|v| match v {
            Value::Int(n) => i64::from(*n),
            _ => unreachable!("verified UI region"),
        })
        .collect::<Vec<_>>();
    if ints[2] <= 0 || ints[3] <= 0 {
        return None;
    }
    let left = ints[0].max(0);
    let top = ints[1].max(0);
    let right = (ints[0] + ints[2]).min(i64::from(width));
    let bottom = (ints[1] + ints[3]).min(i64::from(height));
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
