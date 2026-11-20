// SPDX-License-Identifier: GPL-3.0-only
//! CLDC 1.1 Reader methods for guest-defined character streams.

use super::*;

const CLASS: ClassId = ClassId::Reader;
const NAME: &[u8] = b"java/io/Reader";
const RANGE: &[u8] = b"([CII)I";
const PROTECTED: u16 = 0x0004;
const PUBLIC: u16 = 0x0001;
const ABSTRACT: u16 = 0x0400;

pub(super) fn register(environment: &mut ClassEnvironment) {
    environment.by_name.insert(NAME.to_vec(), CLASS);
    environment.bootstrap.push(ClassInfo {
        id: CLASS,
        name: NAME.to_vec(),
        access_flags: PUBLIC | ABSTRACT,
        superclass: Some(ClassId::Object),
        interfaces: Vec::new(),
        is_interface: false,
        is_abstract: true,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        declared_fields: Vec::new(),
        methods: [
            (b"<init>".as_slice(), b"()V".as_slice(), PROTECTED),
            (b"<init>", b"(Ljava/lang/Object;)V", PROTECTED),
            (b"read", b"()I", PUBLIC),
            (b"read", b"([C)I", PUBLIC),
            (b"read", RANGE, PUBLIC | ABSTRACT),
            (b"close", b"()V", PUBLIC | ABSTRACT),
            (b"mark", b"(I)V", PUBLIC),
            (b"reset", b"()V", PUBLIC),
            (b"ready", b"()Z", PUBLIC),
            (b"markSupported", b"()Z", PUBLIC),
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

pub(super) fn install_lock(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
) -> Result<(), PrepareError> {
    if !environment
        .users
        .iter()
        .any(|class| environment.is_class_assignable(class.id, CLASS))
    {
        return Ok(());
    }
    if fields.len() >= environment.bundle_limits().fields {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(1)
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    let id = fields.len();
    fields.push(FieldProgram {
        owner: CLASS,
        name: b"lock".to_vec(),
        descriptor: b"Ljava/lang/Object;".to_vec(),
        value_type: ValueType::Reference(ClassId::Object),
        constant_value: None,
        access_flags: PROTECTED,
        is_static: false,
        slot: 0,
    });
    let class = environment.class_mut(CLASS).expect("Reader class");
    class.declared_fields.push(id);
    class.instance_layout.push(id);
    class.instance_field_count = 1;
    Ok(())
}

pub(super) fn enqueue(
    index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let declaration = queue
        .environment
        .class(CLASS)
        .and_then(|class| class.methods.get(index))
        .filter(|method| method.access_flags & ABSTRACT == 0)
        .cloned()
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if let Some(id) = declaration.program_method {
        return Ok(id);
    }

    let id = queue.methods.len();
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    queue.methods.push(None);
    queue
        .environment
        .class_mut(CLASS)
        .expect("Reader class")
        .methods[index]
        .program_method = Some(id);
    queue.methods[id] = Some(build(declaration, queue, pc)?);
    Ok(id)
}

fn build(
    declaration: MethodDeclaration,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<MethodProgram, PrepareError> {
    let (parameters, return_type) =
        parse_reference_descriptor_in(&declaration.descriptor, queue.environment)
            .expect("Reader method descriptor");
    let mut max_locals = parameter_local_slots(&parameters, true);
    let constructor = declaration.name == b"<init>";
    let ops = match (
        declaration.name.as_slice(),
        declaration.descriptor.as_slice(),
    ) {
        (b"<init>", _) => {
            let lock = *queue
                .environment
                .class(CLASS)
                .and_then(|class| class.declared_fields.first())
                .ok_or_else(|| error(pc, PrepareErrorKind::InvalidFieldReference))?;
            let parent = queue
                .environment
                .declared_method(ClassId::Object, b"<init>", b"()V")
                .and_then(|method| method.program_method)
                .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
            let mut ops = vec![Op::LoadReference(0), Op::Call(parent)];
            if !parameters.is_empty() {
                ops.extend([
                    Op::LoadReference(1),
                    Op::NullBranch(false, 6),
                    Op::PushNull,
                    Op::Throw,
                ]);
            }
            ops.extend([
                Op::LoadReference(0),
                Op::LoadReference(usize::from(!parameters.is_empty())),
                Op::PutField(lock, CLASS),
                Op::ReturnVoid,
            ]);
            ops
        }
        (b"read", b"()I") => {
            let site = byte_io::virtual_site(queue, CLASS, b"read", RANGE, pc)?;
            max_locals = 2;
            vec![
                Op::Push(1),
                Op::NewArray(ArrayKind::Char),
                Op::StoreReference(1),
                Op::LoadReference(0),
                Op::LoadReference(1),
                Op::Push(0),
                Op::Push(1),
                Op::CallInstance(site),
                Op::ZeroBranch(Comparison::Less, 13),
                Op::LoadReference(1),
                Op::Push(0),
                Op::ArrayLoad(ArrayKind::Char),
                Op::ReturnInt,
                Op::Push(-1),
                Op::ReturnInt,
            ]
        }
        (b"read", b"([C)I") => {
            let site = byte_io::virtual_site(queue, CLASS, b"read", RANGE, pc)?;
            vec![
                Op::LoadReference(0),
                Op::LoadReference(1),
                Op::Push(0),
                Op::LoadReference(1),
                Op::ArrayLength,
                Op::CallInstance(site),
                Op::ReturnInt,
            ]
        }
        (b"ready" | b"markSupported", b"()Z") => vec![Op::Push(0), Op::ReturnInt],
        (b"mark" | b"reset", _) => {
            let exception = ClassId::IoException;
            let init = checked_exception::enqueue(exception, 0, queue, pc)?;
            vec![
                Op::AllocateObject(exception),
                Op::Duplicate,
                Op::Call(init),
                Op::Throw,
            ]
        }
        _ => return Err(error(pc, PrepareErrorKind::UnresolvedMethod)),
    };
    Ok(MethodProgram {
        code_len: ops.len(),
        instructions: ops
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect(),
        max_stack: 4,
        max_locals,
        parameters,
        return_type,
        owner: CLASS,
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
