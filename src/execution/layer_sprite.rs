// SPDX-License-Identifier: GPL-3.0-only
//! MIDP game Layer and Sprite bindings backed by ordinary guest instance fields.

use super::*;
use crate::graphics::ImageTransform;

pub(super) const LAYER_NAME: &[u8] = b"javax/microedition/lcdui/game/Layer";
pub(super) const SPRITE_NAME: &[u8] = b"javax/microedition/lcdui/game/Sprite";
const PUBLIC: u16 = 0x0001;
const PRIVATE: u16 = 0x0002;
const STATIC_FINAL: u16 = 0x0019;
const ABSTRACT: u16 = 0x0400;
const FINAL: u16 = 0x0010;

const LAYER_FIELDS: &[(&[u8], &[u8], ValueType)] = &[
    (b"vm$layerX", b"I", ValueType::Int),
    (b"vm$layerY", b"I", ValueType::Int),
    (b"vm$layerWidth", b"I", ValueType::Int),
    (b"vm$layerHeight", b"I", ValueType::Int),
    (b"vm$layerVisible", b"Z", ValueType::Int),
];

const SPRITE_FIELDS: &[(&[u8], &[u8], ValueType)] = &[
    (
        b"vm$spriteImage",
        b"Ljavax/microedition/lcdui/Image;",
        ValueType::Reference(ClassId::Image),
    ),
    (b"vm$spriteFrameWidth", b"I", ValueType::Int),
    (b"vm$spriteFrameHeight", b"I", ValueType::Int),
    (b"vm$spriteRawFrameCount", b"I", ValueType::Int),
    (
        b"vm$spriteSequence",
        b"[I",
        ValueType::Reference(ClassId::IntArray),
    ),
    (b"vm$spriteFrame", b"I", ValueType::Int),
    (b"vm$spriteRefX", b"I", ValueType::Int),
    (b"vm$spriteRefY", b"I", ValueType::Int),
    (b"vm$spriteTransform", b"I", ValueType::Int),
    (b"vm$spriteCollisionX", b"I", ValueType::Int),
    (b"vm$spriteCollisionY", b"I", ValueType::Int),
    (b"vm$spriteCollisionWidth", b"I", ValueType::Int),
    (b"vm$spriteCollisionHeight", b"I", ValueType::Int),
];

const TRANSFORM_CONSTANTS: &[(&[u8], i32)] = &[
    (b"TRANS_NONE", 0),
    (b"TRANS_ROT90", 5),
    (b"TRANS_ROT180", 3),
    (b"TRANS_ROT270", 6),
    (b"TRANS_MIRROR", 2),
    (b"TRANS_MIRROR_ROT90", 7),
    (b"TRANS_MIRROR_ROT180", 1),
    (b"TRANS_MIRROR_ROT270", 4),
];

const LAYER_CALLS: &[Call] = &[
    Call::LayerSetPosition,
    Call::LayerMove,
    Call::LayerGetX,
    Call::LayerGetY,
    Call::LayerGetWidth,
    Call::LayerGetHeight,
    Call::LayerSetVisible,
    Call::LayerIsVisible,
];

const SPRITE_CALLS: &[Call] = &[
    Call::SpriteImageConstructor,
    Call::SpriteFramesConstructor,
    Call::SpriteCopyConstructor,
    Call::SpritePaint,
    Call::SpriteSetTransform,
    Call::SpriteGetFrame,
    Call::SpriteSetFrame,
    Call::SpriteNextFrame,
    Call::SpritePrevFrame,
    Call::SpriteGetFrameSequenceLength,
    Call::SpriteGetRawFrameCount,
    Call::SpriteSetFrameSequence,
    Call::SpriteDefineReferencePixel,
    Call::SpriteGetRefPixelX,
    Call::SpriteGetRefPixelY,
    Call::SpriteSetRefPixelPosition,
    Call::SpriteDefineCollisionRectangle,
    Call::SpriteCollidesWith,
    Call::SpriteCollidesWithTiledLayer,
    Call::SpriteCollidesWithImage,
    Call::SpriteSetImage,
];

pub(super) const METHOD_ALLOWANCE: usize = 1 + LAYER_CALLS.len() + SPRITE_CALLS.len();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Call {
    LayerSetPosition,
    LayerMove,
    LayerGetX,
    LayerGetY,
    LayerGetWidth,
    LayerGetHeight,
    LayerSetVisible,
    LayerIsVisible,
    SpriteImageConstructor,
    SpriteFramesConstructor,
    SpriteCopyConstructor,
    SpritePaint,
    SpriteSetTransform,
    SpriteGetFrame,
    SpriteSetFrame,
    SpriteNextFrame,
    SpritePrevFrame,
    SpriteGetFrameSequenceLength,
    SpriteGetRawFrameCount,
    SpriteSetFrameSequence,
    SpriteDefineReferencePixel,
    SpriteGetRefPixelX,
    SpriteGetRefPixelY,
    SpriteSetRefPixelPosition,
    SpriteDefineCollisionRectangle,
    SpriteCollidesWith,
    SpriteCollidesWithTiledLayer,
    SpriteCollidesWithImage,
    SpriteSetImage,
}

impl Call {
    fn owner(self) -> ClassId {
        match self {
            Self::LayerSetPosition
            | Self::LayerMove
            | Self::LayerGetX
            | Self::LayerGetY
            | Self::LayerGetWidth
            | Self::LayerGetHeight
            | Self::LayerSetVisible
            | Self::LayerIsVisible => ClassId::Layer,
            _ => ClassId::Sprite,
        }
    }

    fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::LayerSetPosition => (b"setPosition", b"(II)V"),
            Self::LayerMove => (b"move", b"(II)V"),
            Self::LayerGetX => (b"getX", b"()I"),
            Self::LayerGetY => (b"getY", b"()I"),
            Self::LayerGetWidth => (b"getWidth", b"()I"),
            Self::LayerGetHeight => (b"getHeight", b"()I"),
            Self::LayerSetVisible => (b"setVisible", b"(Z)V"),
            Self::LayerIsVisible => (b"isVisible", b"()Z"),
            Self::SpriteImageConstructor => (b"<init>", b"(Ljavax/microedition/lcdui/Image;)V"),
            Self::SpriteFramesConstructor => (b"<init>", b"(Ljavax/microedition/lcdui/Image;II)V"),
            Self::SpriteCopyConstructor => {
                (b"<init>", b"(Ljavax/microedition/lcdui/game/Sprite;)V")
            }
            Self::SpritePaint => (b"paint", b"(Ljavax/microedition/lcdui/Graphics;)V"),
            Self::SpriteSetTransform => (b"setTransform", b"(I)V"),
            Self::SpriteGetFrame => (b"getFrame", b"()I"),
            Self::SpriteSetFrame => (b"setFrame", b"(I)V"),
            Self::SpriteNextFrame => (b"nextFrame", b"()V"),
            Self::SpritePrevFrame => (b"prevFrame", b"()V"),
            Self::SpriteGetFrameSequenceLength => (b"getFrameSequenceLength", b"()I"),
            Self::SpriteGetRawFrameCount => (b"getRawFrameCount", b"()I"),
            Self::SpriteSetFrameSequence => (b"setFrameSequence", b"([I)V"),
            Self::SpriteDefineReferencePixel => (b"defineReferencePixel", b"(II)V"),
            Self::SpriteGetRefPixelX => (b"getRefPixelX", b"()I"),
            Self::SpriteGetRefPixelY => (b"getRefPixelY", b"()I"),
            Self::SpriteSetRefPixelPosition => (b"setRefPixelPosition", b"(II)V"),
            Self::SpriteDefineCollisionRectangle => (b"defineCollisionRectangle", b"(IIII)V"),
            Self::SpriteCollidesWith => (
                b"collidesWith",
                b"(Ljavax/microedition/lcdui/game/Sprite;Z)Z",
            ),
            Self::SpriteCollidesWithTiledLayer => (
                b"collidesWith",
                b"(Ljavax/microedition/lcdui/game/TiledLayer;Z)Z",
            ),
            Self::SpriteCollidesWithImage => {
                (b"collidesWith", b"(Ljavax/microedition/lcdui/Image;IIZ)Z")
            }
            Self::SpriteSetImage => (b"setImage", b"(Ljavax/microedition/lcdui/Image;II)V"),
        }
    }

    fn parameters(self) -> &'static [ValueType] {
        use ValueType::{Int, Reference};
        match self {
            Self::LayerSetPosition
            | Self::LayerMove
            | Self::SpriteDefineReferencePixel
            | Self::SpriteSetRefPixelPosition => &[Int, Int],
            Self::SpriteDefineCollisionRectangle => &[Int, Int, Int, Int],
            Self::SpriteCollidesWith => &[Reference(ClassId::Sprite), Int],
            Self::SpriteCollidesWithTiledLayer => &[Reference(ClassId::Layer), Int],
            Self::SpriteCollidesWithImage => &[Reference(ClassId::Image), Int, Int, Int],
            Self::LayerSetVisible | Self::SpriteSetTransform | Self::SpriteSetFrame => &[Int],
            Self::SpriteImageConstructor => &[Reference(ClassId::Image)],
            Self::SpriteFramesConstructor | Self::SpriteSetImage => {
                &[Reference(ClassId::Image), Int, Int]
            }
            Self::SpriteCopyConstructor => &[Reference(ClassId::Sprite)],
            Self::SpritePaint => &[Reference(ClassId::Graphics)],
            Self::SpriteSetFrameSequence => &[Reference(ClassId::IntArray)],
            _ => &[],
        }
    }

    fn parameters_in(self, environment: &ClassEnvironment) -> Vec<ValueType> {
        if self == Self::SpriteCollidesWithTiledLayer {
            let tiled = environment
                .id_for_name(b"javax/microedition/lcdui/game/TiledLayer")
                .unwrap_or(ClassId::Layer);
            return vec![ValueType::Reference(tiled), ValueType::Int];
        }
        self.parameters().to_vec()
    }

    fn result(self) -> Option<ValueType> {
        match self {
            Self::LayerGetX
            | Self::LayerGetY
            | Self::LayerGetWidth
            | Self::LayerGetHeight
            | Self::LayerIsVisible
            | Self::SpriteGetFrame
            | Self::SpriteGetFrameSequenceLength
            | Self::SpriteGetRawFrameCount
            | Self::SpriteGetRefPixelX
            | Self::SpriteGetRefPixelY
            | Self::SpriteCollidesWith
            | Self::SpriteCollidesWithTiledLayer
            | Self::SpriteCollidesWithImage => Some(ValueType::Int),
            _ => None,
        }
    }

    fn constructor(self) -> bool {
        matches!(
            self,
            Self::SpriteImageConstructor
                | Self::SpriteFramesConstructor
                | Self::SpriteCopyConstructor
        )
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        match class {
            ClassId::NullPointerException => matches!(
                self,
                Self::SpriteImageConstructor
                    | Self::SpriteFramesConstructor
                    | Self::SpriteCopyConstructor
                    | Self::SpritePaint
                    | Self::SpriteCollidesWith
                    | Self::SpriteCollidesWithTiledLayer
                    | Self::SpriteCollidesWithImage
                    | Self::SpriteSetImage
            ),
            ClassId::IllegalArgumentException => {
                matches!(
                    self,
                    Self::SpriteFramesConstructor
                        | Self::SpritePaint
                        | Self::SpriteSetFrameSequence
                        | Self::SpriteSetTransform
                        | Self::SpriteDefineCollisionRectangle
                        | Self::SpriteSetImage
                )
            }
            ClassId::IllegalStateException => self == Self::SpritePaint,
            ClassId::IndexOutOfBoundsException => self == Self::SpriteSetFrame,
            ClassId::ArrayIndexOutOfBoundsException => self == Self::SpriteSetFrameSequence,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Init {
    Layer,
    SpriteImage,
    SpriteFrames,
    SpriteCopy,
}

impl Init {
    pub(super) fn can_throw(self, class: ClassId) -> bool {
        match class {
            ClassId::NullPointerException => {
                matches!(
                    self,
                    Self::SpriteImage | Self::SpriteFrames | Self::SpriteCopy
                )
            }
            ClassId::IllegalArgumentException => self == Self::SpriteFrames,
            _ => false,
        }
    }
}

pub(super) fn references_layer(classes: &[ClassFile<'_>]) -> bool {
    form::references(classes, &[LAYER_NAME])
}

pub(super) fn references_sprite(classes: &[ClassFile<'_>]) -> bool {
    form::references(classes, &[SPRITE_NAME])
}

pub(super) fn uses(program: &IntProgram) -> bool {
    program.class_environment.class(ClassId::Layer).is_some()
        || program.class_environment.class(ClassId::Sprite).is_some()
}

pub(super) fn uses_sprite(program: &IntProgram) -> bool {
    program.class_environment.class(ClassId::Sprite).is_some()
}

pub(super) fn is_class(class: ClassId) -> bool {
    matches!(class, ClassId::Layer | ClassId::Sprite)
}

pub(super) fn register_classes(environment: &mut ClassEnvironment, sprite: bool) {
    environment
        .by_name
        .insert(LAYER_NAME.to_vec(), ClassId::Layer);
    environment.bootstrap.push(ClassInfo {
        id: ClassId::Layer,
        name: LAYER_NAME.to_vec(),
        access_flags: PUBLIC | ABSTRACT,
        superclass: Some(ClassId::Object),
        interfaces: Vec::new(),
        is_interface: false,
        is_abstract: true,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        declared_fields: Vec::new(),
        methods: [
            (b"<init>".as_slice(), b"()V".as_slice(), 0),
            (b"setPosition", b"(II)V", PUBLIC),
            (b"move", b"(II)V", PUBLIC),
            (b"getX", b"()I", PUBLIC | FINAL),
            (b"getY", b"()I", PUBLIC | FINAL),
            (b"getWidth", b"()I", PUBLIC | FINAL),
            (b"getHeight", b"()I", PUBLIC | FINAL),
            (b"setVisible", b"(Z)V", PUBLIC),
            (b"isVisible", b"()Z", PUBLIC | FINAL),
            (
                b"paint",
                b"(Ljavax/microedition/lcdui/Graphics;)V",
                PUBLIC | ABSTRACT,
            ),
        ]
        .into_iter()
        .map(|(name, descriptor, access_flags)| MethodDeclaration {
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            access_flags,
            program_method: None,
        })
        .collect(),
    });
    if !sprite {
        return;
    }
    environment
        .by_name
        .insert(SPRITE_NAME.to_vec(), ClassId::Sprite);
    environment.bootstrap.push(ClassInfo {
        id: ClassId::Sprite,
        name: SPRITE_NAME.to_vec(),
        access_flags: PUBLIC,
        superclass: Some(ClassId::Layer),
        interfaces: Vec::new(),
        is_interface: false,
        is_abstract: false,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        declared_fields: Vec::new(),
        methods: [
            (
                b"<init>".as_slice(),
                Call::SpriteImageConstructor.signature().1,
                PUBLIC,
            ),
            (
                b"<init>",
                Call::SpriteFramesConstructor.signature().1,
                PUBLIC,
            ),
            (b"<init>", Call::SpriteCopyConstructor.signature().1, PUBLIC),
            (b"paint", Call::SpritePaint.signature().1, PUBLIC | FINAL),
            (b"setTransform", b"(I)V", PUBLIC),
            (b"getFrame", b"()I", PUBLIC | FINAL),
            (b"setFrame", b"(I)V", PUBLIC),
            (b"nextFrame", b"()V", PUBLIC),
            (b"prevFrame", b"()V", PUBLIC),
            (b"getFrameSequenceLength", b"()I", PUBLIC),
            (b"getRawFrameCount", b"()I", PUBLIC),
            (b"setFrameSequence", b"([I)V", PUBLIC),
            (b"defineReferencePixel", b"(II)V", PUBLIC),
            (b"getRefPixelX", b"()I", PUBLIC),
            (b"getRefPixelY", b"()I", PUBLIC),
            (b"setRefPixelPosition", b"(II)V", PUBLIC),
            (b"defineCollisionRectangle", b"(IIII)V", PUBLIC),
            (
                b"collidesWith",
                b"(Ljavax/microedition/lcdui/game/Sprite;Z)Z",
                PUBLIC | FINAL,
            ),
            (
                b"collidesWith",
                b"(Ljavax/microedition/lcdui/game/TiledLayer;Z)Z",
                PUBLIC | FINAL,
            ),
            (
                b"collidesWith",
                b"(Ljavax/microedition/lcdui/Image;IIZ)Z",
                PUBLIC | FINAL,
            ),
            (
                b"setImage",
                b"(Ljavax/microedition/lcdui/Image;II)V",
                PUBLIC,
            ),
        ]
        .into_iter()
        .map(|(name, descriptor, access_flags)| MethodDeclaration {
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            access_flags,
            program_method: None,
        })
        .collect(),
    });
}

pub(super) fn install_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
) -> Result<(), PrepareError> {
    let Some(layer) = environment.class(ClassId::Layer) else {
        return Ok(());
    };
    let sprite = environment.class(ClassId::Sprite).is_some();
    let count = LAYER_FIELDS.len()
        + if sprite {
            SPRITE_FIELDS.len() + TRANSFORM_CONSTANTS.len()
        } else {
            0
        };
    if fields.len().saturating_add(count) > environment.bundle_limits().fields {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(count)
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;

    let mut layer_layout = layer
        .superclass
        .and_then(|parent| environment.class(parent))
        .map_or_else(Vec::new, |parent| parent.instance_layout.clone());
    append_instance_fields(
        environment,
        fields,
        ClassId::Layer,
        LAYER_FIELDS,
        &mut layer_layout,
    );
    {
        let layer = environment
            .class_mut(ClassId::Layer)
            .expect("Layer registered");
        layer.instance_layout = layer_layout.clone();
        layer.instance_field_count = layer_layout.len();
    }
    if !sprite {
        return Ok(());
    }

    let mut sprite_layout = layer_layout;
    append_instance_fields(
        environment,
        fields,
        ClassId::Sprite,
        SPRITE_FIELDS,
        &mut sprite_layout,
    );
    {
        let sprite = environment
            .class_mut(ClassId::Sprite)
            .expect("Sprite registered");
        sprite.instance_layout = sprite_layout.clone();
        sprite.instance_field_count = sprite_layout.len();
    }
    let first_static_slot = fields.iter().filter(|field| field.is_static).count();
    for (index, &(name, value)) in TRANSFORM_CONSTANTS.iter().enumerate() {
        let id = fields.len();
        environment
            .class_mut(ClassId::Sprite)
            .expect("Sprite registered")
            .declared_fields
            .push(id);
        fields.push(FieldProgram {
            owner: ClassId::Sprite,
            name: name.to_vec(),
            descriptor: b"I".to_vec(),
            value_type: ValueType::Int,
            constant_value: Some(FieldConstantValue::Primitive(Value::Int(value))),
            access_flags: STATIC_FINAL,
            is_static: true,
            slot: first_static_slot + index,
        });
    }
    Ok(())
}

fn append_instance_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    owner: ClassId,
    declarations: &[(&[u8], &[u8], ValueType)],
    layout: &mut Vec<usize>,
) {
    for &(name, descriptor, value_type) in declarations {
        let id = fields.len();
        let slot = layout.len();
        fields.push(FieldProgram {
            owner,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            value_type,
            constant_value: None,
            access_flags: PRIVATE,
            is_static: false,
            slot,
        });
        environment
            .class_mut(owner)
            .expect("class registered")
            .declared_fields
            .push(id);
        layout.push(id);
    }
}

pub(super) fn generated(method: &MethodProgram) -> bool {
    method_call(method).is_some()
}

pub(super) fn resumable_frame(method: &MethodProgram) -> bool {
    generated(method) && !method.constructor
}

fn method_call(method: &MethodProgram) -> Option<Call> {
    if method.owner != ClassId::Layer && method.owner != ClassId::Sprite {
        return None;
    }
    if method.constructor || method.name == b"<init>" {
        return (method.owner == ClassId::Sprite)
            .then(|| {
                SPRITE_CALLS.iter().copied().find(|call| {
                    call.constructor()
                        && call.signature()
                            == (method.name.as_slice(), method.descriptor.as_slice())
                })
            })
            .flatten();
    }
    if method.is_static || method.native_hook.is_some() {
        return None;
    }
    match method.owner {
        ClassId::Layer => LAYER_CALLS.iter(),
        ClassId::Sprite => SPRITE_CALLS.iter(),
        _ => unreachable!(),
    }
    .copied()
    .find(|call| {
        !call.constructor()
            && call.signature() == (method.name.as_slice(), method.descriptor.as_slice())
    })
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
    if declaration.access_flags & ABSTRACT != 0 {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
    }
    if let Some(id) = declaration.program_method {
        return Ok(id);
    }
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue.methods.push(None);
    queue
        .environment
        .class_mut(owner)
        .expect("Layer or Sprite owner")
        .methods[index]
        .program_method = Some(id);
    queue.methods[id] = Some(build_method(owner, declaration, queue, pc)?);
    Ok(id)
}

fn build_method(
    owner: ClassId,
    declaration: MethodDeclaration,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<MethodProgram, PrepareError> {
    let constructor = declaration.name == b"<init>";
    let call = match owner {
        ClassId::Layer => LAYER_CALLS.iter(),
        ClassId::Sprite => SPRITE_CALLS.iter(),
        _ => unreachable!("Layer/Sprite owner"),
    }
    .copied()
    .find(|call| {
        call.signature()
            == (
                declaration.name.as_slice(),
                declaration.descriptor.as_slice(),
            )
    });
    if owner == ClassId::Layer && constructor {
        let object_constructor = queue
            .environment
            .declared_method(ClassId::Object, b"<init>", b"()V")
            .and_then(|method| method.program_method)
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        return Ok(MethodProgram {
            instructions: vec![
                instruction(0, Op::LoadReference(0)),
                instruction(1, Op::Call(object_constructor)),
                instruction(2, Op::LoadReference(0)),
                instruction(3, Op::LayerSpriteInit(Init::Layer)),
                instruction(4, Op::ReturnVoid),
            ],
            code_len: 5,
            max_stack: 1,
            max_locals: 1,
            parameters: Vec::new(),
            return_type: ReturnType::Void,
            owner,
            access_flags: declaration.access_flags,
            is_static: false,
            constructor: true,
            name: declaration.name,
            descriptor: declaration.descriptor,
            exception_handlers: Vec::new(),
            native_hook: None,
            switches: Vec::new(),
        });
    }
    let call = call.ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    let (parent_ctor_id, init) = if constructor {
        let parent_index = queue
            .environment
            .class(ClassId::Layer)
            .and_then(|class| {
                class
                    .methods
                    .iter()
                    .position(|method| method.name == b"<init>" && method.descriptor == b"()V")
            })
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        (
            Some(enqueue_builtin(ClassId::Layer, parent_index, queue, pc)?),
            Some(match call {
                Call::SpriteImageConstructor => Init::SpriteImage,
                Call::SpriteFramesConstructor => Init::SpriteFrames,
                Call::SpriteCopyConstructor => Init::SpriteCopy,
                _ => unreachable!("Sprite constructor call"),
            }),
        )
    } else {
        (None, None)
    };

    let mut instructions = Vec::new();
    instructions
        .try_reserve(3 + call.parameters().len() + usize::from(constructor))
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let mut next_pc = 0;
    if let Some(parent) = parent_ctor_id {
        instructions.push(instruction(next_pc, Op::LoadReference(0)));
        next_pc += 1;
        instructions.push(instruction(next_pc, Op::Call(parent)));
        next_pc += 1;
    }
    instructions.push(instruction(next_pc, Op::LoadReference(0)));
    next_pc += 1;
    let mut local = 1;
    for &parameter in call.parameters() {
        instructions.push(instruction(
            next_pc,
            match parameter {
                ValueType::Int => Op::LoadInt(local),
                ValueType::Reference(_) => Op::LoadReference(local),
                ValueType::Long | ValueType::Float | ValueType::Double => {
                    unreachable!("Layer/Sprite argument type")
                }
            },
        ));
        next_pc += 1;
        local += parameter.local_slots();
    }
    instructions.push(instruction(
        next_pc,
        if let Some(init) = init {
            Op::LayerSpriteInit(init)
        } else {
            Op::LayerSprite(call)
        },
    ));
    next_pc += 1;
    instructions.push(instruction(
        next_pc,
        match call.result() {
            None => Op::ReturnVoid,
            Some(ValueType::Int) => Op::ReturnInt,
            Some(ValueType::Reference(_)) => Op::ReturnReference,
            Some(ValueType::Long | ValueType::Float | ValueType::Double) => {
                unreachable!("Layer/Sprite result type")
            }
        },
    ));
    Ok(MethodProgram {
        code_len: instructions.len(),
        instructions,
        max_stack: local.max(3),
        max_locals: local,
        parameters: call.parameters_in(queue.environment),
        return_type: match call.result() {
            None => ReturnType::Void,
            Some(ValueType::Int) => ReturnType::Int,
            Some(ValueType::Reference(class)) => ReturnType::Reference(class),
            Some(ValueType::Long | ValueType::Float | ValueType::Double) => {
                unreachable!("Layer/Sprite result type")
            }
        },
        owner,
        access_flags: declaration.access_flags,
        is_static: false,
        constructor,
        name: declaration.name,
        descriptor: declaration.descriptor,
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    })
}

fn instruction(pc: usize, op: Op) -> Instruction {
    Instruction { pc, op }
}

fn frame_shape_matches(call: Call, method: &MethodProgram, environment: &ClassEnvironment) -> bool {
    let result = match call.result() {
        None => ReturnType::Void,
        Some(ValueType::Int) => ReturnType::Int,
        Some(ValueType::Reference(class)) => ReturnType::Reference(class),
        _ => return false,
    };
    method.owner == call.owner()
        && !method.constructor
        && method.name == call.signature().0
        && method.descriptor == call.signature().1
        && method.parameters == call.parameters_in(environment)
        && method.return_type == result
}

pub(super) fn verify_op(
    call: Call,
    method: &MethodProgram,
    out: &mut FrameShape,
    pc: usize,
    environment: &ClassEnvironment,
) -> Result<(), PrepareError> {
    if !frame_shape_matches(call, method, environment) {
        return Err(error(pc, PrepareErrorKind::InvalidMethodReference));
    }
    for parameter in call.parameters_in(environment).into_iter().rev() {
        if !assignable_to(pop_type(&mut out.stack, pc)?, parameter, environment) {
            return Err(error(pc, PrepareErrorKind::TypeMismatch));
        }
    }
    if !assignable_to(
        pop_type(&mut out.stack, pc)?,
        ValueType::Reference(call.owner()),
        environment,
    ) {
        return Err(error(pc, PrepareErrorKind::TypeMismatch));
    }
    if let Some(result) = call.result() {
        out.stack.push(verification_value_type(result));
    }
    Ok(())
}

pub(super) fn verify_init(
    init: Init,
    method: &MethodProgram,
    out: &mut FrameShape,
    pc: usize,
    environment: &ClassEnvironment,
) -> Result<(), PrepareError> {
    let (owner, descriptor, parameters) = match init {
        Init::Layer => (ClassId::Layer, b"()V".as_slice(), &[][..]),
        Init::SpriteImage => (
            ClassId::Sprite,
            Call::SpriteImageConstructor.signature().1,
            Call::SpriteImageConstructor.parameters(),
        ),
        Init::SpriteFrames => (
            ClassId::Sprite,
            Call::SpriteFramesConstructor.signature().1,
            Call::SpriteFramesConstructor.parameters(),
        ),
        Init::SpriteCopy => (
            ClassId::Sprite,
            Call::SpriteCopyConstructor.signature().1,
            Call::SpriteCopyConstructor.parameters(),
        ),
    };
    if !method.constructor
        || method.owner != owner
        || method.descriptor != descriptor
        || !out.constructor_super_initialized
    {
        return Err(error(pc, PrepareErrorKind::InvalidConstructor));
    }
    for &parameter in parameters.iter().rev() {
        if !assignable_to(pop_type(&mut out.stack, pc)?, parameter, environment) {
            return Err(error(pc, PrepareErrorKind::TypeMismatch));
        }
    }
    if !assignable_to(
        pop_type(&mut out.stack, pc)?,
        ValueType::Reference(owner),
        environment,
    ) || !out.stack.is_empty()
    {
        return Err(error(pc, PrepareErrorKind::TypeMismatch));
    }
    Ok(())
}

fn field_id(program: &IntProgram, owner: ClassId, name: &[u8]) -> Option<usize> {
    program
        .class_environment
        .class(owner)?
        .declared_fields
        .iter()
        .copied()
        .find(|id| {
            program
                .fields
                .get(*id)
                .is_some_and(|field| field.name == name && !field.is_static)
        })
}

fn field_value(
    program: &IntProgram,
    object: &ObjectRecord,
    owner: ClassId,
    name: &[u8],
) -> Option<Value> {
    let id = field_id(program, owner, name)?;
    let field = program.fields.get(id)?;
    object.instance_fields()?.get(field.slot).copied()
}

fn write_field(
    program: &IntProgram,
    object: &mut ObjectRecord,
    owner: ClassId,
    name: &[u8],
    value: Value,
) -> Result<(), ExecutionError> {
    let id = field_id(program, owner, name).ok_or(ExecutionError::InvalidHeapState)?;
    let field = program
        .fields
        .get(id)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let slot = field.slot;
    let value = field.normalize_store_value(value);
    let fields = match &mut object.body {
        ObjectBody::Instance(fields) => fields,
        _ => return Err(ExecutionError::InvalidHeapState),
    };
    *fields
        .get_mut(slot)
        .ok_or(ExecutionError::InvalidHeapState)? = value;
    Ok(())
}

fn int(value: Value) -> i32 {
    let Value::Int(value) = value else {
        unreachable!("verified Layer/Sprite integer argument")
    };
    value
}

fn object_id(value: Value) -> Option<ObjectId> {
    match value {
        Value::Object(id) => Some(id),
        _ => None,
    }
}

fn sprite_frame_count(width: i32, height: i32, image_width: u32, image_height: u32) -> Option<i32> {
    if width < 1
        || height < 1
        || !image_width.is_multiple_of(width as u32)
        || !image_height.is_multiple_of(height as u32)
    {
        return None;
    }
    let columns = image_width / width as u32;
    let rows = image_height / height as u32;
    i32::try_from(columns.checked_mul(rows)?)
        .ok()
        .filter(|count| *count > 0)
}

fn transformed_reference(
    transform: i32,
    frame_width: i32,
    frame_height: i32,
    x: i32,
    y: i32,
) -> Option<(i32, i32)> {
    Some(match transform {
        0 => (x, y),
        1 => (x, frame_height.wrapping_sub(1).wrapping_sub(y)),
        2 => (frame_width.wrapping_sub(1).wrapping_sub(x), y),
        3 => (
            frame_width.wrapping_sub(1).wrapping_sub(x),
            frame_height.wrapping_sub(1).wrapping_sub(y),
        ),
        4 => (y, x),
        5 => (frame_height.wrapping_sub(1).wrapping_sub(y), x),
        6 => (y, frame_width.wrapping_sub(1).wrapping_sub(x)),
        7 => (
            frame_height.wrapping_sub(1).wrapping_sub(y),
            frame_width.wrapping_sub(1).wrapping_sub(x),
        ),
        _ => return None,
    })
}

fn transformed_dimensions(transform: i32, width: i32, height: i32) -> Option<(i32, i32)> {
    match transform {
        0..=3 => Some((width, height)),
        4..=7 => Some((height, width)),
        _ => None,
    }
}

fn int_field(
    program: &IntProgram,
    object: &ObjectRecord,
    owner: ClassId,
    name: &[u8],
) -> Option<i32> {
    match field_value(program, object, owner, name)? {
        Value::Int(value) => Some(value),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy)]
struct CollisionRect {
    left: i64,
    top: i64,
    right: i64,
    bottom: i64,
}

impl CollisionRect {
    fn intersect(self, other: Self) -> Option<Self> {
        let rect = Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        };
        (rect.left < rect.right && rect.top < rect.bottom).then_some(rect)
    }
}

#[derive(Debug, Clone, Copy)]
struct CollisionSprite {
    image: ObjectId,
    frame_width: i32,
    frame_height: i32,
    raw_frame: i32,
    transform: i32,
    x: i32,
    y: i32,
    collision_x: i32,
    collision_y: i32,
    collision_width: i32,
    collision_height: i32,
}

fn transformed_pixel(
    transform: i32,
    frame_width: i64,
    frame_height: i64,
    x: i64,
    y: i64,
) -> Option<(i64, i64)> {
    Some(match transform {
        0 => (x, y),
        1 => (x, frame_height - 1 - y),
        2 => (frame_width - 1 - x, y),
        3 => (frame_width - 1 - x, frame_height - 1 - y),
        4 => (y, x),
        5 => (frame_height - 1 - y, x),
        6 => (y, frame_width - 1 - x),
        7 => (frame_height - 1 - y, frame_width - 1 - x),
        _ => return None,
    })
}

fn transformed_collision_rect(
    transform: i32,
    frame_width: i32,
    frame_height: i32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> Option<CollisionRect> {
    if width <= 0 || height <= 0 {
        return None;
    }
    let x = i64::from(x);
    let y = i64::from(y);
    let right = x + i64::from(width) - 1;
    let bottom = y + i64::from(height) - 1;
    let corners = [(x, y), (right, y), (x, bottom), (right, bottom)];
    let mut left = i64::MAX;
    let mut top = i64::MAX;
    let mut right = i64::MIN;
    let mut bottom = i64::MIN;
    for (x, y) in corners {
        let (x, y) = transformed_pixel(
            transform,
            i64::from(frame_width),
            i64::from(frame_height),
            x,
            y,
        )?;
        left = left.min(x);
        top = top.min(y);
        right = right.max(x);
        bottom = bottom.max(y);
    }
    Some(CollisionRect {
        left,
        top,
        right: right + 1,
        bottom: bottom + 1,
    })
}

fn collision_sprite(
    program: &IntProgram,
    object: &ObjectRecord,
    objects: &[ObjectRecord],
) -> Option<CollisionSprite> {
    let image =
        field_value(program, object, ClassId::Sprite, b"vm$spriteImage").and_then(object_id)?;
    let frame_width = int_field(program, object, ClassId::Sprite, b"vm$spriteFrameWidth")?;
    let frame_height = int_field(program, object, ClassId::Sprite, b"vm$spriteFrameHeight")?;
    let frame = int_field(program, object, ClassId::Sprite, b"vm$spriteFrame")?;
    let sequence = field_value(program, object, ClassId::Sprite, b"vm$spriteSequence")?;
    let raw_frame = if sequence == Value::Null {
        frame
    } else {
        let sequence = object_id(sequence)?;
        let object = heap_object(objects, sequence)?;
        let ObjectBody::IntArray(values) = &object.body else {
            return None;
        };
        *values.get(usize::try_from(frame).ok()?)?
    };
    Some(CollisionSprite {
        image,
        frame_width,
        frame_height,
        raw_frame,
        transform: int_field(program, object, ClassId::Sprite, b"vm$spriteTransform")?,
        x: int_field(program, object, ClassId::Layer, b"vm$layerX")?,
        y: int_field(program, object, ClassId::Layer, b"vm$layerY")?,
        collision_x: int_field(program, object, ClassId::Sprite, b"vm$spriteCollisionX")?,
        collision_y: int_field(program, object, ClassId::Sprite, b"vm$spriteCollisionY")?,
        collision_width: int_field(program, object, ClassId::Sprite, b"vm$spriteCollisionWidth")?,
        collision_height: int_field(
            program,
            object,
            ClassId::Sprite,
            b"vm$spriteCollisionHeight",
        )?,
    })
}

fn collision_pixel_is_opaque(
    image: &RasterImage,
    sprite: CollisionSprite,
    world_x: i64,
    world_y: i64,
) -> bool {
    let Ok(x) = u32::try_from(world_x - i64::from(sprite.x)) else {
        return false;
    };
    let Ok(y) = u32::try_from(world_y - i64::from(sprite.y)) else {
        return false;
    };
    let Ok(transform) = ImageTransform::try_from(sprite.transform) else {
        return false;
    };
    let (source_x, source_y) =
        transform.source_pixel(x, y, sprite.frame_width as u32, sprite.frame_height as u32);
    let (image_width, _) = image.surface().dimensions();
    let columns = image_width / sprite.frame_width as u32;
    let frame_x = (sprite.raw_frame as u32 % columns) * sprite.frame_width as u32;
    let frame_y = (sprite.raw_frame as u32 / columns) * sprite.frame_height as u32;
    let pixel_x = frame_x + source_x;
    let pixel_y = frame_y + source_y;
    let Ok(index) = usize::try_from(pixel_y * image_width + pixel_x) else {
        return false;
    };
    image
        .surface()
        .pixels()
        .get(index)
        .is_some_and(|pixel| pixel >> 24 == 0xff)
}

fn sprites_collide(
    left: CollisionSprite,
    left_image: &RasterImage,
    right: CollisionSprite,
    right_image: &RasterImage,
    pixel_level: bool,
) -> bool {
    let Some(left_collision) = transformed_collision_rect(
        left.transform,
        left.frame_width,
        left.frame_height,
        left.collision_x,
        left.collision_y,
        left.collision_width,
        left.collision_height,
    )
    .map(|rect| CollisionRect {
        left: rect.left + i64::from(left.x),
        top: rect.top + i64::from(left.y),
        right: rect.right + i64::from(left.x),
        bottom: rect.bottom + i64::from(left.y),
    }) else {
        return false;
    };
    let Some(right_collision) = transformed_collision_rect(
        right.transform,
        right.frame_width,
        right.frame_height,
        right.collision_x,
        right.collision_y,
        right.collision_width,
        right.collision_height,
    )
    .map(|rect| CollisionRect {
        left: rect.left + i64::from(right.x),
        top: rect.top + i64::from(right.y),
        right: rect.right + i64::from(right.x),
        bottom: rect.bottom + i64::from(right.y),
    }) else {
        return false;
    };
    let Some(mut overlap) = left_collision.intersect(right_collision) else {
        return false;
    };
    if !pixel_level {
        return true;
    }
    let left_width = transformed_dimensions(left.transform, left.frame_width, left.frame_height)
        .expect("validated Sprite transform")
        .0;
    let left_height = transformed_dimensions(left.transform, left.frame_width, left.frame_height)
        .expect("validated Sprite transform")
        .1;
    let right_width =
        transformed_dimensions(right.transform, right.frame_width, right.frame_height)
            .expect("validated Sprite transform")
            .0;
    let right_height =
        transformed_dimensions(right.transform, right.frame_width, right.frame_height)
            .expect("validated Sprite transform")
            .1;
    let left_frame = CollisionRect {
        left: i64::from(left.x),
        top: i64::from(left.y),
        right: i64::from(left.x) + i64::from(left_width),
        bottom: i64::from(left.y) + i64::from(left_height),
    };
    let right_frame = CollisionRect {
        left: i64::from(right.x),
        top: i64::from(right.y),
        right: i64::from(right.x) + i64::from(right_width),
        bottom: i64::from(right.y) + i64::from(right_height),
    };
    let Some(clipped) = overlap
        .intersect(left_frame)
        .and_then(|rect| rect.intersect(right_frame))
    else {
        return false;
    };
    overlap = clipped;
    for world_y in overlap.top..overlap.bottom {
        for world_x in overlap.left..overlap.right {
            if collision_pixel_is_opaque(left_image, left, world_x, world_y)
                && collision_pixel_is_opaque(right_image, right, world_x, world_y)
            {
                return true;
            }
        }
    }
    false
}

fn sprite_state_valid(
    program: &IntProgram,
    object: &ObjectRecord,
    objects: &[ObjectRecord],
    validate_sequence_values: bool,
) -> bool {
    if !program
        .class_environment
        .is_assignable(object.class, ClassId::Sprite)
    {
        return false;
    }
    let Some(Value::Object(image_id)) =
        field_value(program, object, ClassId::Sprite, b"vm$spriteImage")
    else {
        return false;
    };
    let Some(image) = heap_object(objects, image_id) else {
        return false;
    };
    let ObjectBody::Image(image_body) = &image.body else {
        return false;
    };
    if image.class != ClassId::Image || !image.construction_complete {
        return false;
    }
    let (
        Some(Value::Int(frame_width)),
        Some(Value::Int(frame_height)),
        Some(Value::Int(raw_count)),
        Some(Value::Int(frame)),
        Some(Value::Int(ref_x)),
        Some(Value::Int(ref_y)),
        Some(Value::Int(transform)),
        Some(Value::Int(collision_width)),
        Some(Value::Int(collision_height)),
        Some(sequence),
    ) = (
        field_value(program, object, ClassId::Sprite, b"vm$spriteFrameWidth"),
        field_value(program, object, ClassId::Sprite, b"vm$spriteFrameHeight"),
        field_value(program, object, ClassId::Sprite, b"vm$spriteRawFrameCount"),
        field_value(program, object, ClassId::Sprite, b"vm$spriteFrame"),
        field_value(program, object, ClassId::Sprite, b"vm$spriteRefX"),
        field_value(program, object, ClassId::Sprite, b"vm$spriteRefY"),
        field_value(program, object, ClassId::Sprite, b"vm$spriteTransform"),
        field_value(program, object, ClassId::Sprite, b"vm$spriteCollisionWidth"),
        field_value(
            program,
            object,
            ClassId::Sprite,
            b"vm$spriteCollisionHeight",
        ),
        field_value(program, object, ClassId::Sprite, b"vm$spriteSequence"),
    )
    else {
        return false;
    };
    let (image_width, image_height) = image_body.surface().dimensions();
    if frame_width < 1
        || frame_height < 1
        || image_width % frame_width as u32 != 0
        || image_height % frame_height as u32 != 0
        || i32::try_from((image_width / frame_width as u32) * (image_height / frame_height as u32))
            .ok()
            != Some(raw_count)
        || !(0..=7).contains(&transform)
        || collision_width < 0
        || collision_height < 0
        || transformed_dimensions(transform, frame_width, frame_height).is_none()
    {
        return false;
    }
    let sequence_length = if sequence == Value::Null {
        raw_count
    } else if let Some(sequence_id) = object_id(sequence) {
        let Some(sequence) = heap_object(objects, sequence_id) else {
            return false;
        };
        let ObjectBody::IntArray(values) = &sequence.body else {
            return false;
        };
        if sequence.class != ClassId::IntArray
            || !sequence.construction_complete
            || values.is_empty()
            || validate_sequence_values
                && values.iter().any(|value| *value < 0 || *value >= raw_count)
        {
            return false;
        }
        i32::try_from(values.len()).unwrap_or(-1)
    } else {
        return false;
    };
    if frame < 0 || frame >= sequence_length {
        return false;
    }
    let Some((width, height)) = transformed_dimensions(transform, frame_width, frame_height) else {
        return false;
    };
    matches!(
        (
            field_value(program, object, ClassId::Layer, b"vm$layerWidth"),
            field_value(program, object, ClassId::Layer, b"vm$layerHeight"),
            field_value(program, object, ClassId::Layer, b"vm$layerVisible"),
        ),
        (Some(Value::Int(actual_width)), Some(Value::Int(actual_height)), Some(Value::Int(visible)))
            if actual_width == width && actual_height == height && matches!(visible, 0 | 1)
    ) && transformed_reference(transform, frame_width, frame_height, ref_x, ref_y).is_some()
}

pub(super) fn validate_object(
    program: &IntProgram,
    object: &ObjectRecord,
    objects: &[ObjectRecord],
) -> bool {
    if program
        .class_environment
        .is_assignable(object.class, ClassId::Sprite)
    {
        return sprite_state_valid(program, object, objects, true);
    }
    if !program
        .class_environment
        .is_assignable(object.class, ClassId::Layer)
    {
        return true;
    }
    matches!(
        (
            field_value(program, object, ClassId::Layer, b"vm$layerWidth"),
            field_value(program, object, ClassId::Layer, b"vm$layerHeight"),
            field_value(program, object, ClassId::Layer, b"vm$layerVisible"),
        ),
        (Some(Value::Int(width)), Some(Value::Int(height)), Some(Value::Int(visible)))
            if width >= 0 && height >= 0 && matches!(visible, 0 | 1)
    )
}

fn live_state_valid(program: &IntProgram, object: &ObjectRecord, objects: &[ObjectRecord]) -> bool {
    if program
        .class_environment
        .is_assignable(object.class, ClassId::Sprite)
    {
        sprite_state_valid(program, object, objects, false)
    } else {
        validate_object(program, object, objects)
    }
}
fn sprite_image_id(program: &IntProgram, source: &ObjectRecord) -> Option<ObjectId> {
    field_value(program, source, ClassId::Sprite, b"vm$spriteImage").and_then(object_id)
}

pub(super) fn copy_allocation_need(machine: &IntMachine, frame: &IntFrame) -> gc::AllocationNeed {
    let Some(image) = frame
        .stack
        .last()
        .copied()
        .and_then(object_id)
        .and_then(|id| heap_object(&machine.objects, id))
        .and_then(|sprite| sprite_image_id(&machine.program, sprite))
        .and_then(|id| machine.image(id))
        .filter(|image| image.is_mutable())
    else {
        return gc::AllocationNeed::Object;
    };
    gc::AllocationNeed::Image(size_of_val(image.surface().pixels()))
}

fn copy_sprite(
    machine: &mut IntMachine,
    receiver: ObjectId,
    source: Value,
) -> Result<(), lcdui::LcduiFault> {
    if source == Value::Null {
        return Err(lcdui::LcduiFault::Guest(ClassId::NullPointerException));
    }
    let invalid = ExecutionError::InvalidHeapState;
    let source_index = object_id(source)
        .and_then(|id| object_index(&machine.objects, id))
        .ok_or(invalid)?;
    let receiver_index = object_index(&machine.objects, receiver).ok_or(invalid)?;
    let source = &machine.objects[source_index];
    if source_index == receiver_index
        || !source.construction_complete
        || !machine
            .program
            .class_environment
            .is_class_assignable(source.class, ClassId::Sprite)
    {
        return Err(invalid.into());
    }
    let slots = machine
        .program
        .class_environment
        .class(ClassId::Sprite)
        .ok_or(invalid)?
        .instance_field_count;
    let image_slot = machine.program.fields
        [field_id(&machine.program, ClassId::Sprite, b"vm$spriteImage").ok_or(invalid)?]
    .slot;
    let image = sprite_image_id(&machine.program, source).ok_or(invalid)?;
    if source
        .instance_fields()
        .is_none_or(|fields| fields.len() < slots)
        || machine.objects[receiver_index]
            .instance_fields()
            .is_none_or(|fields| fields.len() < slots)
        || image_slot >= slots
    {
        return Err(invalid.into());
    }
    let snapshot = machine.snapshot_image_for_display(Some(image))?;
    let (target, source) = distinct_objects_mut(&mut machine.objects, receiver_index, source_index);
    let target = target
        .instance_fields_mut()
        .expect("validated Sprite fields");
    let source = source.instance_fields().expect("validated Sprite fields");
    // setFrameSequence replaces its private sequence array, so the copies can share it.
    target[..slots].copy_from_slice(&source[..slots]);
    if let Some(snapshot) = snapshot {
        target[image_slot] = Value::Object(snapshot);
    }
    Ok(())
}

pub(super) fn execute_init(
    machine: &mut IntMachine,
    current: usize,
    init: Init,
    pc: usize,
    owns_monitor: bool,
) -> Step {
    let consumed = match init {
        Init::Layer => 1,
        Init::SpriteImage | Init::SpriteCopy => 2,
        Init::SpriteFrames => 4,
    };
    let start = machine.frames[current].stack.len();
    let base = start - consumed;
    let receiver = match machine.frames[current].stack.get(base) {
        Some(Value::Object(id)) => *id,
        _ => {
            machine.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
            return Step::Failed(ExecutionError::InvalidHeapState);
        }
    };
    if init == Init::SpriteCopy {
        let source = machine.frames[current].stack[base + 1];
        return match copy_sprite(machine, receiver, source) {
            Ok(()) => complete_init(machine, current, base),
            Err(lcdui::LcduiFault::Guest(class)) => {
                machine.throw_implicit_exception(class, pc, owns_monitor)
            }
            Err(lcdui::LcduiFault::Host(reason)) => {
                machine.outcome = MachineOutcome::Failed(reason);
                Step::Failed(reason)
            }
        };
    }
    let (owner, image_argument, width_argument, height_argument) = match init {
        Init::Layer => (ClassId::Layer, None, None, None),
        Init::SpriteImage => (ClassId::Sprite, Some(start - 1), None, None),
        Init::SpriteFrames => (
            ClassId::Sprite,
            Some(start - 3),
            Some(start - 2),
            Some(start - 1),
        ),
        Init::SpriteCopy => unreachable!("copy handled before image constructors"),
    };
    let mut initialization_error = None;
    let mut image_state = None;
    if let Some(image_position) = image_argument {
        if machine.frames[current].stack[image_position] == Value::Null {
            initialization_error = Some(ClassId::NullPointerException);
        } else {
            let Value::Object(image_id) = machine.frames[current].stack[image_position] else {
                machine.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
                return Step::Failed(ExecutionError::InvalidHeapState);
            };
            let Some(image) = heap_object(&machine.objects, image_id) else {
                machine.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
                return Step::Failed(ExecutionError::InvalidHeapState);
            };
            let ObjectBody::Image(image_body) = &image.body else {
                machine.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
                return Step::Failed(ExecutionError::InvalidHeapState);
            };
            if image.class != ClassId::Image || !image.construction_complete {
                machine.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
                return Step::Failed(ExecutionError::InvalidHeapState);
            }
            let (image_width, image_height) = image_body.surface().dimensions();
            let frame_width = width_argument.map_or(image_width as i32, |index| {
                int(machine.frames[current].stack[index])
            });
            let frame_height = height_argument.map_or(image_height as i32, |index| {
                int(machine.frames[current].stack[index])
            });
            match sprite_frame_count(frame_width, frame_height, image_width, image_height) {
                Some(raw_count) => {
                    image_state = Some((image_id, frame_width, frame_height, raw_count))
                }
                None => initialization_error = Some(ClassId::IllegalArgumentException),
            }
        }
    }
    if let Some(exception) = initialization_error {
        return machine.throw_implicit_exception(exception, pc, owns_monitor);
    }
    let object_index = object_index(&machine.objects, receiver).filter(|index| {
        machine.objects[*index].class == owner
            || machine
                .program
                .class_environment
                .is_assignable(machine.objects[*index].class, owner)
    });
    let Some(object_index) = object_index else {
        machine.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
        return Step::Failed(ExecutionError::InvalidHeapState);
    };
    let result = if let Some((image, frame_width, frame_height, raw_count)) = image_state {
        let (width, height) = match transformed_dimensions(0, frame_width, frame_height) {
            Some(dimensions) => dimensions,
            None => unreachable!(),
        };
        let object = &mut machine.objects[object_index];
        write_field(
            &machine.program,
            object,
            ClassId::Sprite,
            b"vm$spriteImage",
            Value::Object(image),
        )
        .and_then(|()| {
            write_field(
                &machine.program,
                object,
                ClassId::Sprite,
                b"vm$spriteFrameWidth",
                Value::Int(frame_width),
            )
        })
        .and_then(|()| {
            write_field(
                &machine.program,
                object,
                ClassId::Sprite,
                b"vm$spriteFrameHeight",
                Value::Int(frame_height),
            )
        })
        .and_then(|()| {
            write_field(
                &machine.program,
                object,
                ClassId::Sprite,
                b"vm$spriteRawFrameCount",
                Value::Int(raw_count),
            )
        })
        .and_then(|()| {
            write_field(
                &machine.program,
                object,
                ClassId::Sprite,
                b"vm$spriteSequence",
                Value::Null,
            )
        })
        .and_then(|()| {
            write_field(
                &machine.program,
                object,
                ClassId::Sprite,
                b"vm$spriteFrame",
                Value::Int(0),
            )
        })
        .and_then(|()| {
            write_field(
                &machine.program,
                object,
                ClassId::Sprite,
                b"vm$spriteRefX",
                Value::Int(0),
            )
        })
        .and_then(|()| {
            write_field(
                &machine.program,
                object,
                ClassId::Sprite,
                b"vm$spriteRefY",
                Value::Int(0),
            )
        })
        .and_then(|()| {
            write_field(
                &machine.program,
                object,
                ClassId::Sprite,
                b"vm$spriteTransform",
                Value::Int(0),
            )
        })
        .and_then(|()| {
            write_field(
                &machine.program,
                object,
                ClassId::Sprite,
                b"vm$spriteCollisionX",
                Value::Int(0),
            )
        })
        .and_then(|()| {
            write_field(
                &machine.program,
                object,
                ClassId::Sprite,
                b"vm$spriteCollisionY",
                Value::Int(0),
            )
        })
        .and_then(|()| {
            write_field(
                &machine.program,
                object,
                ClassId::Sprite,
                b"vm$spriteCollisionWidth",
                Value::Int(frame_width),
            )
        })
        .and_then(|()| {
            write_field(
                &machine.program,
                object,
                ClassId::Sprite,
                b"vm$spriteCollisionHeight",
                Value::Int(frame_height),
            )
        })
        .and_then(|()| {
            write_field(
                &machine.program,
                object,
                ClassId::Layer,
                b"vm$layerWidth",
                Value::Int(width),
            )
        })
        .and_then(|()| {
            write_field(
                &machine.program,
                object,
                ClassId::Layer,
                b"vm$layerHeight",
                Value::Int(height),
            )
        })
        .and_then(|()| {
            write_field(
                &machine.program,
                object,
                ClassId::Layer,
                b"vm$layerVisible",
                Value::Int(1),
            )
        })
    } else {
        let object = &mut machine.objects[object_index];
        write_field(
            &machine.program,
            object,
            ClassId::Layer,
            b"vm$layerX",
            Value::Int(0),
        )
        .and_then(|()| {
            write_field(
                &machine.program,
                object,
                ClassId::Layer,
                b"vm$layerY",
                Value::Int(0),
            )
        })
        .and_then(|()| {
            write_field(
                &machine.program,
                object,
                ClassId::Layer,
                b"vm$layerWidth",
                Value::Int(0),
            )
        })
        .and_then(|()| {
            write_field(
                &machine.program,
                object,
                ClassId::Layer,
                b"vm$layerHeight",
                Value::Int(0),
            )
        })
        .and_then(|()| {
            write_field(
                &machine.program,
                object,
                ClassId::Layer,
                b"vm$layerVisible",
                Value::Int(1),
            )
        })
    };
    if let Err(error) = result {
        machine.outcome = MachineOutcome::Failed(error);
        return Step::Failed(error);
    }
    complete_init(machine, current, base)
}

fn complete_init(machine: &mut IntMachine, current: usize, base: usize) -> Step {
    machine.frames[current].stack.truncate(base);
    machine.frames[current].position += 1;
    Step::Advanced {
        next_pc: machine.pc(),
    }
}

pub(super) fn execute_call(
    machine: &mut IntMachine,
    current: usize,
    call: Call,
    pc: usize,
    owns_monitor: bool,
    context_id: Option<u64>,
) -> Step {
    let argument_count = call.parameters().len() + 1;
    let start = machine.frames[current]
        .stack
        .len()
        .saturating_sub(argument_count);
    let args = machine.frames[current].stack[start..].to_vec();
    let Some(Value::Object(receiver)) = args.first().copied() else {
        machine.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
        return Step::Failed(ExecutionError::InvalidHeapState);
    };
    let Some(receiver_index) = object_index(&machine.objects, receiver) else {
        machine.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
        return Step::Failed(ExecutionError::InvalidHeapState);
    };
    if (!machine.objects[receiver_index].construction_complete
        && !matches!(machine.objects[receiver_index].class, ClassId::User(_)))
        || !machine
            .program
            .class_environment
            .is_assignable(machine.objects[receiver_index].class, call.owner())
        || !matches!(
            machine.objects[receiver_index].body,
            ObjectBody::Instance(_)
        )
    {
        machine.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
        return Step::Failed(ExecutionError::InvalidHeapState);
    }
    let mut exception = None;
    let mut result = None;
    macro_rules! get {
        ($owner:expr, $name:expr) => {
            field_value(
                &machine.program,
                &machine.objects[receiver_index],
                $owner,
                $name,
            )
        };
    }
    macro_rules! get_int {
        ($owner:expr, $name:expr) => {
            match get!($owner, $name) {
                Some(Value::Int(value)) => Some(value),
                _ => None,
            }
        };
    }
    macro_rules! set {
        ($owner:expr, $name:expr, $value:expr) => {
            write_field(
                &machine.program,
                &mut machine.objects[receiver_index],
                $owner,
                $name,
                $value,
            )
        };
    }
    macro_rules! internal_error {
        () => {{
            machine.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
            Step::Failed(ExecutionError::InvalidHeapState)
        }};
    }
    if call != Call::SpritePaint
        && !live_state_valid(
            &machine.program,
            &machine.objects[receiver_index],
            &machine.objects,
        )
    {
        return internal_error!();
    }
    match call {
        Call::LayerSetPosition => {
            if set!(ClassId::Layer, b"vm$layerX", Value::Int(int(args[1]))).is_err()
                || set!(ClassId::Layer, b"vm$layerY", Value::Int(int(args[2]))).is_err()
            {
                return internal_error!();
            }
        }
        Call::LayerMove => {
            let (Some(x), Some(y)) = (
                get_int!(ClassId::Layer, b"vm$layerX"),
                get_int!(ClassId::Layer, b"vm$layerY"),
            ) else {
                return internal_error!();
            };
            if set!(
                ClassId::Layer,
                b"vm$layerX",
                Value::Int(x.wrapping_add(int(args[1])))
            )
            .is_err()
                || set!(
                    ClassId::Layer,
                    b"vm$layerY",
                    Value::Int(y.wrapping_add(int(args[2])))
                )
                .is_err()
            {
                return internal_error!();
            }
        }
        Call::LayerGetX
        | Call::LayerGetY
        | Call::LayerGetWidth
        | Call::LayerGetHeight
        | Call::LayerIsVisible => {
            let name = match call {
                Call::LayerGetX => b"vm$layerX".as_slice(),
                Call::LayerGetY => b"vm$layerY",
                Call::LayerGetWidth => b"vm$layerWidth",
                Call::LayerGetHeight => b"vm$layerHeight",
                _ => b"vm$layerVisible",
            };
            let Some(Value::Int(value)) = get!(ClassId::Layer, name) else {
                return internal_error!();
            };
            result = Some(Value::Int(value));
        }
        Call::LayerSetVisible => {
            if set!(ClassId::Layer, b"vm$layerVisible", Value::Int(int(args[1]))).is_err() {
                return internal_error!();
            }
        }
        Call::SpriteImageConstructor
        | Call::SpriteFramesConstructor
        | Call::SpriteCopyConstructor => {
            unreachable!("constructors have an init op")
        }
        Call::SpritePaint => {
            if args[1] == Value::Null {
                exception = Some(ClassId::NullPointerException);
            } else if !sprite_state_valid(
                &machine.program,
                &machine.objects[receiver_index],
                &machine.objects,
                false,
            ) {
                return internal_error!();
            } else if get_int!(ClassId::Layer, b"vm$layerVisible") == Some(1) {
                let graphics = args[1];
                let Some(Value::Object(image_id)) = get!(ClassId::Sprite, b"vm$spriteImage") else {
                    return internal_error!();
                };
                let (
                    Some(Value::Int(frame_width)),
                    Some(Value::Int(frame_height)),
                    Some(Value::Int(raw_count)),
                    Some(Value::Int(transform)),
                    Some(Value::Int(frame)),
                    Some(Value::Int(x)),
                    Some(Value::Int(y)),
                    Some(sequence),
                ) = (
                    get!(ClassId::Sprite, b"vm$spriteFrameWidth"),
                    get!(ClassId::Sprite, b"vm$spriteFrameHeight"),
                    get!(ClassId::Sprite, b"vm$spriteRawFrameCount"),
                    get!(ClassId::Sprite, b"vm$spriteTransform"),
                    get!(ClassId::Sprite, b"vm$spriteFrame"),
                    get!(ClassId::Layer, b"vm$layerX"),
                    get!(ClassId::Layer, b"vm$layerY"),
                    get!(ClassId::Sprite, b"vm$spriteSequence"),
                )
                else {
                    return internal_error!();
                };
                let raw_frame = if sequence == Value::Null {
                    frame
                } else {
                    let Some(sequence_id) = object_id(sequence) else {
                        return internal_error!();
                    };
                    let Some(values) = machine.int_array(sequence_id) else {
                        return internal_error!();
                    };
                    let Some(value) = values.get(frame as usize) else {
                        return internal_error!();
                    };
                    *value
                };
                if raw_frame < 0 || raw_frame >= raw_count {
                    return internal_error!();
                }
                let Some(image_index) = object_index(&machine.objects, image_id) else {
                    return internal_error!();
                };
                let ObjectBody::Image(image) = &machine.objects[image_index].body else {
                    return internal_error!();
                };
                let (image_width, _) = image.surface().dimensions();
                let columns = image_width as i32 / frame_width;
                let source_x = (raw_frame % columns).wrapping_mul(frame_width);
                let source_y = (raw_frame / columns).wrapping_mul(frame_height);
                let draw_args = [
                    graphics,
                    Value::Object(image_id),
                    Value::Int(source_x),
                    Value::Int(source_y),
                    Value::Int(frame_width),
                    Value::Int(frame_height),
                    Value::Int(transform),
                    Value::Int(x),
                    Value::Int(y),
                    Value::Int(20),
                ];
                match machine.call_lcdui(LcduiCall::DrawRegion, &draw_args, context_id) {
                    Ok(_) => {}
                    Err(LcduiFault::Guest(class)) => exception = Some(class),
                    Err(LcduiFault::Host(error)) => {
                        machine.outcome = MachineOutcome::Failed(error);
                        return Step::Failed(error);
                    }
                }
            }
        }
        Call::SpriteGetFrame => {
            result = get_int!(ClassId::Sprite, b"vm$spriteFrame").map(Value::Int)
        }
        Call::SpriteGetRawFrameCount => {
            result = get_int!(ClassId::Sprite, b"vm$spriteRawFrameCount").map(Value::Int)
        }
        Call::SpriteGetFrameSequenceLength => {
            result = match get!(ClassId::Sprite, b"vm$spriteSequence") {
                Some(Value::Null) => {
                    get_int!(ClassId::Sprite, b"vm$spriteRawFrameCount").map(Value::Int)
                }
                Some(Value::Object(sequence)) => machine
                    .int_array(sequence)
                    .map(|values| Value::Int(values.len() as i32)),
                _ => None,
            };
            if result.is_none() {
                return internal_error!();
            }
        }
        Call::SpriteSetFrame => {
            let index = int(args[1]);
            let Some(Value::Int(length)) =
                get!(ClassId::Sprite, b"vm$spriteSequence").and_then(|value| match value {
                    Value::Null => {
                        get_int!(ClassId::Sprite, b"vm$spriteRawFrameCount").map(Value::Int)
                    }
                    Value::Object(id) => machine
                        .int_array(id)
                        .map(|values| Value::Int(values.len() as i32)),
                    _ => None,
                })
            else {
                return internal_error!();
            };
            if index < 0 || index >= length {
                exception = Some(ClassId::IndexOutOfBoundsException);
            } else if set!(ClassId::Sprite, b"vm$spriteFrame", Value::Int(index)).is_err() {
                return internal_error!();
            }
        }
        Call::SpriteNextFrame | Call::SpritePrevFrame => {
            let Some(Value::Int(frame)) = get!(ClassId::Sprite, b"vm$spriteFrame") else {
                return internal_error!();
            };
            let Some(Value::Int(length)) =
                get!(ClassId::Sprite, b"vm$spriteSequence").and_then(|value| match value {
                    Value::Null => {
                        get_int!(ClassId::Sprite, b"vm$spriteRawFrameCount").map(Value::Int)
                    }
                    Value::Object(id) => machine
                        .int_array(id)
                        .map(|values| Value::Int(values.len() as i32)),
                    _ => None,
                })
            else {
                return internal_error!();
            };
            let next = if call == Call::SpriteNextFrame {
                if frame + 1 == length {
                    0
                } else {
                    frame + 1
                }
            } else if frame == 0 {
                length - 1
            } else {
                frame - 1
            };
            if set!(ClassId::Sprite, b"vm$spriteFrame", Value::Int(next)).is_err() {
                return internal_error!();
            }
        }
        Call::SpriteSetFrameSequence => {
            let sequence = args[1];
            if sequence == Value::Null {
                if set!(ClassId::Sprite, b"vm$spriteSequence", Value::Null).is_err()
                    || set!(ClassId::Sprite, b"vm$spriteFrame", Value::Int(0)).is_err()
                {
                    return internal_error!();
                }
            } else {
                let Some(sequence_id) = object_id(sequence) else {
                    return internal_error!();
                };
                let Some(source) = machine.int_array(sequence_id) else {
                    return internal_error!();
                };
                let Some(Value::Int(raw_count)) = get!(ClassId::Sprite, b"vm$spriteRawFrameCount")
                else {
                    return internal_error!();
                };
                if source.is_empty() {
                    exception = Some(ClassId::IllegalArgumentException);
                } else if source.iter().any(|value| *value < 0 || *value >= raw_count) {
                    exception = Some(ClassId::ArrayIndexOutOfBoundsException);
                } else {
                    let count = source.len();
                    let new_id = match machine.allocate_array(ClassId::IntArray, count) {
                        Ok(id) => id,
                        Err(error) => {
                            machine.outcome = MachineOutcome::Failed(error);
                            return Step::Failed(error);
                        }
                    };
                    let Some(index) = object_index(&machine.objects, new_id) else {
                        return internal_error!();
                    };
                    let (old_objects, new_objects) = machine.objects.split_at_mut(index);
                    let Some(ObjectBody::IntArray(source)) =
                        heap_object(old_objects, sequence_id).map(|object| &object.body)
                    else {
                        return internal_error!();
                    };
                    let ObjectBody::IntArray(destination) = &mut new_objects[0].body else {
                        return internal_error!();
                    };
                    destination.copy_from_slice(source);
                    if set!(ClassId::Sprite, b"vm$spriteSequence", Value::Object(new_id)).is_err()
                        || set!(ClassId::Sprite, b"vm$spriteFrame", Value::Int(0)).is_err()
                    {
                        return internal_error!();
                    }
                }
            }
        }
        Call::SpriteDefineReferencePixel => {
            if set!(ClassId::Sprite, b"vm$spriteRefX", Value::Int(int(args[1]))).is_err()
                || set!(ClassId::Sprite, b"vm$spriteRefY", Value::Int(int(args[2]))).is_err()
            {
                return internal_error!();
            }
        }
        Call::SpriteGetRefPixelX | Call::SpriteGetRefPixelY => {
            let (
                Some(Value::Int(frame_width)),
                Some(Value::Int(frame_height)),
                Some(Value::Int(transform)),
                Some(Value::Int(ref_x)),
                Some(Value::Int(ref_y)),
                Some(Value::Int(x)),
                Some(Value::Int(y)),
            ) = (
                get!(ClassId::Sprite, b"vm$spriteFrameWidth"),
                get!(ClassId::Sprite, b"vm$spriteFrameHeight"),
                get!(ClassId::Sprite, b"vm$spriteTransform"),
                get!(ClassId::Sprite, b"vm$spriteRefX"),
                get!(ClassId::Sprite, b"vm$spriteRefY"),
                get!(ClassId::Layer, b"vm$layerX"),
                get!(ClassId::Layer, b"vm$layerY"),
            )
            else {
                return internal_error!();
            };
            let Some((offset_x, offset_y)) =
                transformed_reference(transform, frame_width, frame_height, ref_x, ref_y)
            else {
                return internal_error!();
            };
            result = Some(Value::Int(if call == Call::SpriteGetRefPixelX {
                x.wrapping_add(offset_x)
            } else {
                y.wrapping_add(offset_y)
            }));
        }
        Call::SpriteSetRefPixelPosition => {
            let (
                Some(Value::Int(frame_width)),
                Some(Value::Int(frame_height)),
                Some(Value::Int(transform)),
                Some(Value::Int(ref_x)),
                Some(Value::Int(ref_y)),
            ) = (
                get!(ClassId::Sprite, b"vm$spriteFrameWidth"),
                get!(ClassId::Sprite, b"vm$spriteFrameHeight"),
                get!(ClassId::Sprite, b"vm$spriteTransform"),
                get!(ClassId::Sprite, b"vm$spriteRefX"),
                get!(ClassId::Sprite, b"vm$spriteRefY"),
            )
            else {
                return internal_error!();
            };
            let Some((offset_x, offset_y)) =
                transformed_reference(transform, frame_width, frame_height, ref_x, ref_y)
            else {
                return internal_error!();
            };
            if set!(
                ClassId::Layer,
                b"vm$layerX",
                Value::Int(int(args[1]).wrapping_sub(offset_x))
            )
            .is_err()
                || set!(
                    ClassId::Layer,
                    b"vm$layerY",
                    Value::Int(int(args[2]).wrapping_sub(offset_y))
                )
                .is_err()
            {
                return internal_error!();
            }
        }
        Call::SpriteSetTransform => {
            let transform = int(args[1]);
            let (
                Some(Value::Int(frame_width)),
                Some(Value::Int(frame_height)),
                Some(Value::Int(old_transform)),
                Some(Value::Int(ref_x)),
                Some(Value::Int(ref_y)),
                Some(Value::Int(x)),
                Some(Value::Int(y)),
            ) = (
                get!(ClassId::Sprite, b"vm$spriteFrameWidth"),
                get!(ClassId::Sprite, b"vm$spriteFrameHeight"),
                get!(ClassId::Sprite, b"vm$spriteTransform"),
                get!(ClassId::Sprite, b"vm$spriteRefX"),
                get!(ClassId::Sprite, b"vm$spriteRefY"),
                get!(ClassId::Layer, b"vm$layerX"),
                get!(ClassId::Layer, b"vm$layerY"),
            )
            else {
                return internal_error!();
            };
            if ImageTransform::try_from(transform).is_err() {
                exception = Some(ClassId::IllegalArgumentException);
            } else {
                let Some((old_ref_x, old_ref_y)) =
                    transformed_reference(old_transform, frame_width, frame_height, ref_x, ref_y)
                else {
                    return internal_error!();
                };
                let Some((new_ref_x, new_ref_y)) =
                    transformed_reference(transform, frame_width, frame_height, ref_x, ref_y)
                else {
                    return internal_error!();
                };
                let Some((width, height)) =
                    transformed_dimensions(transform, frame_width, frame_height)
                else {
                    return internal_error!();
                };
                if set!(
                    ClassId::Layer,
                    b"vm$layerX",
                    Value::Int(x.wrapping_add(old_ref_x).wrapping_sub(new_ref_x))
                )
                .is_err()
                    || set!(
                        ClassId::Layer,
                        b"vm$layerY",
                        Value::Int(y.wrapping_add(old_ref_y).wrapping_sub(new_ref_y))
                    )
                    .is_err()
                    || set!(ClassId::Layer, b"vm$layerWidth", Value::Int(width)).is_err()
                    || set!(ClassId::Layer, b"vm$layerHeight", Value::Int(height)).is_err()
                    || set!(
                        ClassId::Sprite,
                        b"vm$spriteTransform",
                        Value::Int(transform)
                    )
                    .is_err()
                {
                    return internal_error!();
                }
            }
        }
        Call::SpriteSetImage => {
            if args[1] == Value::Null {
                exception = Some(ClassId::NullPointerException);
            } else {
                let Some(image_id) = object_id(args[1]) else {
                    return internal_error!();
                };
                let Some(image_obj) = heap_object(&machine.objects, image_id) else {
                    return internal_error!();
                };
                let ObjectBody::Image(image_body) = &image_obj.body else {
                    return internal_error!();
                };
                if image_obj.class != ClassId::Image || !image_obj.construction_complete {
                    return internal_error!();
                }
                let (image_width, image_height) = image_body.surface().dimensions();
                let frame_width = int(args[2]);
                let frame_height = int(args[3]);
                match sprite_frame_count(frame_width, frame_height, image_width, image_height) {
                    None => exception = Some(ClassId::IllegalArgumentException),
                    Some(new_raw_count) => {
                        let (
                            Some(Value::Int(old_fw)),
                            Some(Value::Int(old_fh)),
                            Some(Value::Int(old_raw_count)),
                            Some(Value::Int(transform)),
                            Some(Value::Int(ref_x)),
                            Some(Value::Int(ref_y)),
                            Some(Value::Int(x)),
                            Some(Value::Int(y)),
                        ) = (
                            get!(ClassId::Sprite, b"vm$spriteFrameWidth"),
                            get!(ClassId::Sprite, b"vm$spriteFrameHeight"),
                            get!(ClassId::Sprite, b"vm$spriteRawFrameCount"),
                            get!(ClassId::Sprite, b"vm$spriteTransform"),
                            get!(ClassId::Sprite, b"vm$spriteRefX"),
                            get!(ClassId::Sprite, b"vm$spriteRefY"),
                            get!(ClassId::Layer, b"vm$layerX"),
                            get!(ClassId::Layer, b"vm$layerY"),
                        )
                        else {
                            return internal_error!();
                        };
                        let Some((old_ref_x, old_ref_y)) =
                            transformed_reference(transform, old_fw, old_fh, ref_x, ref_y)
                        else {
                            return internal_error!();
                        };
                        let Some((new_ref_x, new_ref_y)) = transformed_reference(
                            transform,
                            frame_width,
                            frame_height,
                            ref_x,
                            ref_y,
                        ) else {
                            return internal_error!();
                        };
                        let Some((new_w, new_h)) =
                            transformed_dimensions(transform, frame_width, frame_height)
                        else {
                            return internal_error!();
                        };
                        let mut ok = set!(
                            ClassId::Layer,
                            b"vm$layerX",
                            Value::Int(x.wrapping_add(old_ref_x).wrapping_sub(new_ref_x))
                        )
                        .is_ok()
                            && set!(
                                ClassId::Layer,
                                b"vm$layerY",
                                Value::Int(y.wrapping_add(old_ref_y).wrapping_sub(new_ref_y))
                            )
                            .is_ok()
                            && set!(ClassId::Layer, b"vm$layerWidth", Value::Int(new_w)).is_ok()
                            && set!(ClassId::Layer, b"vm$layerHeight", Value::Int(new_h)).is_ok()
                            && set!(ClassId::Sprite, b"vm$spriteImage", Value::Object(image_id))
                                .is_ok()
                            && set!(
                                ClassId::Sprite,
                                b"vm$spriteFrameWidth",
                                Value::Int(frame_width)
                            )
                            .is_ok()
                            && set!(
                                ClassId::Sprite,
                                b"vm$spriteFrameHeight",
                                Value::Int(frame_height)
                            )
                            .is_ok()
                            && set!(
                                ClassId::Sprite,
                                b"vm$spriteRawFrameCount",
                                Value::Int(new_raw_count)
                            )
                            .is_ok();
                        if ok && new_raw_count < old_raw_count {
                            ok = set!(ClassId::Sprite, b"vm$spriteSequence", Value::Null).is_ok()
                                && set!(ClassId::Sprite, b"vm$spriteFrame", Value::Int(0)).is_ok();
                        }
                        if ok && (frame_width != old_fw || frame_height != old_fh) {
                            ok = set!(ClassId::Sprite, b"vm$spriteCollisionX", Value::Int(0))
                                .is_ok()
                                && set!(ClassId::Sprite, b"vm$spriteCollisionY", Value::Int(0))
                                    .is_ok()
                                && set!(
                                    ClassId::Sprite,
                                    b"vm$spriteCollisionWidth",
                                    Value::Int(frame_width)
                                )
                                .is_ok()
                                && set!(
                                    ClassId::Sprite,
                                    b"vm$spriteCollisionHeight",
                                    Value::Int(frame_height)
                                )
                                .is_ok();
                        }
                        if !ok {
                            return internal_error!();
                        }
                    }
                }
            }
        }
        Call::SpriteDefineCollisionRectangle => {
            let (x, y, width, height) = (int(args[1]), int(args[2]), int(args[3]), int(args[4]));
            if width < 0 || height < 0 {
                exception = Some(ClassId::IllegalArgumentException);
            } else if set!(ClassId::Sprite, b"vm$spriteCollisionX", Value::Int(x)).is_err()
                || set!(ClassId::Sprite, b"vm$spriteCollisionY", Value::Int(y)).is_err()
                || set!(
                    ClassId::Sprite,
                    b"vm$spriteCollisionWidth",
                    Value::Int(width)
                )
                .is_err()
                || set!(
                    ClassId::Sprite,
                    b"vm$spriteCollisionHeight",
                    Value::Int(height)
                )
                .is_err()
            {
                return internal_error!();
            }
        }
        Call::SpriteCollidesWith => {
            if args[1] == Value::Null {
                exception = Some(ClassId::NullPointerException);
            } else {
                let Some(other_id) = object_id(args[1]) else {
                    return internal_error!();
                };
                let Some(other_index) = object_index(&machine.objects, other_id) else {
                    return internal_error!();
                };
                let other = &machine.objects[other_index];
                if !other.construction_complete
                    || !machine
                        .program
                        .class_environment
                        .is_assignable(other.class, ClassId::Sprite)
                    || !matches!(other.body, ObjectBody::Instance(_))
                    || !sprite_state_valid(&machine.program, other, &machine.objects, false)
                {
                    return internal_error!();
                }
                let Some(other_visible) =
                    int_field(&machine.program, other, ClassId::Layer, b"vm$layerVisible")
                else {
                    return internal_error!();
                };
                let Some(this_visible) = get_int!(ClassId::Layer, b"vm$layerVisible") else {
                    return internal_error!();
                };
                if this_visible == 0 || other_visible == 0 {
                    result = Some(Value::Int(0));
                } else {
                    let Some(left) = collision_sprite(
                        &machine.program,
                        &machine.objects[receiver_index],
                        &machine.objects,
                    ) else {
                        return internal_error!();
                    };
                    let Some(right) = collision_sprite(&machine.program, other, &machine.objects)
                    else {
                        return internal_error!();
                    };
                    let Some(left_image) = heap_object(&machine.objects, left.image) else {
                        return internal_error!();
                    };
                    let ObjectBody::Image(left_image) = &left_image.body else {
                        return internal_error!();
                    };
                    let Some(right_image) = heap_object(&machine.objects, right.image) else {
                        return internal_error!();
                    };
                    let ObjectBody::Image(right_image) = &right_image.body else {
                        return internal_error!();
                    };
                    result = Some(Value::Int(i32::from(sprites_collide(
                        left,
                        left_image,
                        right,
                        right_image,
                        int(args[2]) != 0,
                    ))));
                }
            }
        }
        Call::SpriteCollidesWithTiledLayer => {
            if args[1] == Value::Null {
                exception = Some(ClassId::NullPointerException);
            } else {
                let Some(other_id) = object_id(args[1]) else {
                    return internal_error!();
                };
                let Some(other_index) = object_index(&machine.objects, other_id) else {
                    return internal_error!();
                };
                let other = &machine.objects[other_index];
                let Some(other_visible) =
                    int_field(&machine.program, other, ClassId::Layer, b"vm$layerVisible")
                else {
                    return internal_error!();
                };
                let Some(this_visible) = get_int!(ClassId::Layer, b"vm$layerVisible") else {
                    return internal_error!();
                };
                if this_visible == 0 || other_visible == 0 {
                    result = Some(Value::Int(0));
                } else {
                    let Some(left) = collision_sprite(
                        &machine.program,
                        &machine.objects[receiver_index],
                        &machine.objects,
                    ) else {
                        return internal_error!();
                    };
                    let tiled_class = other.class;
                    let tx = int_field(&machine.program, other, ClassId::Layer, b"vm$layerX")
                        .unwrap_or(0);
                    let ty = int_field(&machine.program, other, ClassId::Layer, b"vm$layerY")
                        .unwrap_or(0);
                    let cols =
                        int_field(&machine.program, other, tiled_class, b"columns").unwrap_or(0);
                    let rows =
                        int_field(&machine.program, other, tiled_class, b"rows").unwrap_or(0);
                    let tw =
                        int_field(&machine.program, other, tiled_class, b"tileWidth").unwrap_or(0);
                    let th =
                        int_field(&machine.program, other, tiled_class, b"tileHeight").unwrap_or(0);
                    let mut hit = false;
                    if cols > 0 && rows > 0 && tw > 0 && th > 0 {
                        let sx1 = i64::from(left.x) + i64::from(left.collision_x);
                        let sy1 = i64::from(left.y) + i64::from(left.collision_y);
                        let sx2 = sx1 + i64::from(left.collision_width);
                        let sy2 = sy1 + i64::from(left.collision_height);
                        let tx1 = i64::from(tx);
                        let ty1 = i64::from(ty);
                        let tx2 = tx1 + i64::from(cols) * i64::from(tw);
                        let ty2 = ty1 + i64::from(rows) * i64::from(th);
                        let ox1 = sx1.max(tx1);
                        let oy1 = sy1.max(ty1);
                        let ox2 = sx2.min(tx2);
                        let oy2 = sy2.min(ty2);
                        if ox1 < ox2 && oy1 < oy2 {
                            let cells_id =
                                field_value(&machine.program, other, tiled_class, b"cells")
                                    .and_then(object_id);
                            let anim_id =
                                field_value(&machine.program, other, tiled_class, b"animatedTiles")
                                    .and_then(object_id);
                            let cells = cells_id
                                .and_then(|id| heap_object(&machine.objects, id))
                                .and_then(|obj| match &obj.body {
                                    ObjectBody::IntArray(arr) => Some(&arr[..]),
                                    _ => None,
                                });
                            let anim = anim_id
                                .and_then(|id| heap_object(&machine.objects, id))
                                .and_then(|obj| match &obj.body {
                                    ObjectBody::IntArray(arr) => Some(&arr[..]),
                                    _ => None,
                                });
                            if let Some(cells) = cells {
                                let c0 = ((ox1 - tx1) / i64::from(tw)).max(0) as usize;
                                let c1 = (((ox2 - 1) - tx1) / i64::from(tw))
                                    .min(i64::from(cols - 1))
                                    as usize;
                                let r0 = ((oy1 - ty1) / i64::from(th)).max(0) as usize;
                                let r1 = (((oy2 - 1) - ty1) / i64::from(th))
                                    .min(i64::from(rows - 1))
                                    as usize;
                                'outer: for r in r0..=r1 {
                                    for c in c0..=c1 {
                                        if let Some(&tile) = cells.get(r * cols as usize + c) {
                                            let static_tile = if tile < 0 {
                                                let idx = (-tile - 1) as usize;
                                                anim.and_then(|a| a.get(idx).copied()).unwrap_or(0)
                                            } else {
                                                tile
                                            };
                                            if static_tile > 0 {
                                                hit = true;
                                                break 'outer;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    result = Some(Value::Int(i32::from(hit)));
                }
            }
        }
        Call::SpriteCollidesWithImage => {
            if args[1] == Value::Null {
                exception = Some(ClassId::NullPointerException);
            } else {
                let Some(image_id) = object_id(args[1]) else {
                    return internal_error!();
                };
                let Some(this_visible) = get_int!(ClassId::Layer, b"vm$layerVisible") else {
                    return internal_error!();
                };
                if this_visible == 0 {
                    result = Some(Value::Int(0));
                } else {
                    let Some(left) = collision_sprite(
                        &machine.program,
                        &machine.objects[receiver_index],
                        &machine.objects,
                    ) else {
                        return internal_error!();
                    };
                    let Some(left_image) = heap_object(&machine.objects, left.image) else {
                        return internal_error!();
                    };
                    let ObjectBody::Image(left_image) = &left_image.body else {
                        return internal_error!();
                    };
                    let Some(right_image) = heap_object(&machine.objects, image_id) else {
                        return internal_error!();
                    };
                    let ObjectBody::Image(right_image) = &right_image.body else {
                        return internal_error!();
                    };
                    let (rw, rh) = right_image.surface().dimensions();
                    let right = CollisionSprite {
                        image: image_id,
                        frame_width: rw as i32,
                        frame_height: rh as i32,
                        raw_frame: 0,
                        transform: 0,
                        x: int(args[2]),
                        y: int(args[3]),
                        collision_x: 0,
                        collision_y: 0,
                        collision_width: rw as i32,
                        collision_height: rh as i32,
                    };
                    result = Some(Value::Int(i32::from(sprites_collide(
                        left,
                        left_image,
                        right,
                        right_image,
                        int(args[4]) != 0,
                    ))));
                }
            }
        }
    }
    if let Some(class) = exception {
        return machine.throw_implicit_exception(class, pc, owns_monitor);
    }
    let frame = &mut machine.frames[current];
    frame.stack.truncate(start);
    if let Some(value) = result {
        frame.stack.push(value);
    }
    frame.position += 1;
    Step::Advanced {
        next_pc: machine.pc(),
    }
}
