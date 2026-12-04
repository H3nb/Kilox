// SPDX-License-Identifier: GPL-3.0-only
//! Independently authored bytecode probes for the exact `Object[]` subset.
#[cfg(feature = "legacy-checkpoint")]
use std::fs;
#[cfg(feature = "legacy-checkpoint")]
use std::path::{Path, PathBuf};
#[cfg(feature = "legacy-checkpoint")]
use std::process::{Command, Output};
#[cfg(feature = "legacy-checkpoint")]
use std::time::{SystemTime, UNIX_EPOCH};

use kilox::classfile::{parse_class, Constant};
use kilox::execution::{IntMachine, IntProgram, Step, Value};

const REFERENCE_IDENTITY: &[u8] = include_bytes!("fixtures/compiled/ReferenceIdentity.class");
#[cfg(feature = "legacy-checkpoint")]
const WORKER_ROLE: &str = "KILOX_OBJECT_ARRAY_CHECKPOINT_ROLE";
#[cfg(feature = "legacy-checkpoint")]
const WORKER_IMAGE: &str = "KILOX_OBJECT_ARRAY_CHECKPOINT_IMAGE";

fn class_constant(class: &kilox::classfile::ClassFile<'_>, name: &[u8]) -> u16 {
    class
        .constant_pool
        .iter()
        .enumerate()
        .find_map(|(index, constant)| match constant {
            Constant::Class { name_index } if class.utf8_bytes(*name_index) == Some(name) => {
                Some(index as u16)
            }
            _ => None,
        })
        .expect("class constant in provenance-recorded fixture")
}

fn object_constructor(class: &kilox::classfile::ClassFile<'_>) -> u16 {
    class
        .constant_pool
        .iter()
        .enumerate()
        .find_map(|(index, constant)| {
            let Constant::Methodref {
                class_index,
                name_and_type_index,
            } = constant
            else {
                return None;
            };
            let Constant::Class { name_index } = &class.constant_pool[*class_index as usize] else {
                return None;
            };
            let Constant::NameAndType {
                name_index: method_name,
                descriptor_index,
            } = &class.constant_pool[*name_and_type_index as usize]
            else {
                return None;
            };
            (class.utf8_bytes(*name_index) == Some(b"java/lang/Object")
                && class.utf8_bytes(*method_name) == Some(b"<init>")
                && class.utf8_bytes(*descriptor_index) == Some(b"()V"))
            .then_some(index as u16)
        })
        .expect("Object.<init>()V method reference in fixture")
}

fn constant_pool_end(input: &[u8]) -> (usize, usize) {
    let count = u16::from_be_bytes([input[8], input[9]]) as usize;
    let mut offset = 10;
    let mut index = 1;
    while index < count {
        let tag = input[offset];
        offset += 1;
        match tag {
            1 => {
                let length = u16::from_be_bytes([input[offset], input[offset + 1]]) as usize;
                offset += 2 + length;
            }
            3 | 4 | 9 | 10 | 11 | 12 => offset += 4,
            5 | 6 => {
                offset += 8;
                index += 1;
            }
            7 | 8 => offset += 2,
            _ => panic!("unexpected constant-pool tag in version 48.0 fixture: {tag}"),
        }
        index += 1;
    }
    (offset, count)
}

fn append_system_arraycopy_reference(input: &[u8]) -> (Vec<u8>, u16) {
    let (pool_end, count) = constant_pool_end(input);
    let system_name = count as u16;
    let system_class = system_name + 1;
    let method_name = system_name + 2;
    let descriptor = system_name + 3;
    let name_and_type = system_name + 4;
    let method_reference = system_name + 5;
    let system_bytes = b"java/lang/System";
    let method_bytes = b"arraycopy";
    let descriptor_bytes = b"(Ljava/lang/Object;ILjava/lang/Object;II)V";
    let mut additions = Vec::new();
    additions.push(1);
    additions.extend_from_slice(&(system_bytes.len() as u16).to_be_bytes());
    additions.extend_from_slice(system_bytes);
    additions.extend_from_slice(&[7]);
    additions.extend_from_slice(&system_name.to_be_bytes());
    additions.push(1);
    additions.extend_from_slice(&(method_bytes.len() as u16).to_be_bytes());
    additions.extend_from_slice(method_bytes);
    additions.push(1);
    additions.extend_from_slice(&(descriptor_bytes.len() as u16).to_be_bytes());
    additions.extend_from_slice(descriptor_bytes);
    additions.push(12);
    additions.extend_from_slice(&method_name.to_be_bytes());
    additions.extend_from_slice(&descriptor.to_be_bytes());
    additions.push(10);
    additions.extend_from_slice(&system_class.to_be_bytes());
    additions.extend_from_slice(&name_and_type.to_be_bytes());

    let mut bytes = Vec::with_capacity(input.len() + additions.len());
    bytes.extend_from_slice(&input[..8]);
    bytes.extend_from_slice(&((count + 6) as u16).to_be_bytes());
    bytes.extend_from_slice(&input[10..pool_end]);
    bytes.extend_from_slice(&additions);
    bytes.extend_from_slice(&input[pool_end..]);
    parse_class(&bytes).expect("parse appended System.arraycopy interface reference");
    (bytes, method_reference)
}

fn replace_evaluate_code(input: &[u8], code: &[u8], max_stack: u16, max_locals: u16) -> Vec<u8> {
    let class = parse_class(input).expect("parse original reference fixture");
    let method = class
        .methods
        .iter()
        .find(|method| class.utf8_bytes(method.name_index) == Some(b"evaluate"))
        .expect("evaluate method");
    let code_attribute = method.code.as_ref().expect("evaluate Code attribute");
    assert!(code_attribute.exceptions.is_empty());
    assert!(code_attribute.attributes.is_empty());

    let code_offset = code_attribute.instructions.as_ptr() as usize - input.as_ptr() as usize;
    let old_code_len = code_attribute.instructions.len();
    let code_length_offset = code_offset - 4;
    let code_attribute_length_offset = code_offset - 12;
    let old_attribute_len = u32::from_be_bytes(
        input[code_attribute_length_offset..code_attribute_length_offset + 4]
            .try_into()
            .expect("Code attribute length"),
    ) as usize;
    let new_attribute_len = old_attribute_len - old_code_len + code.len();

    let mut bytes = Vec::with_capacity(input.len() - old_code_len + code.len());
    bytes.extend_from_slice(&input[..code_offset]);
    bytes.extend_from_slice(code);
    bytes.extend_from_slice(&input[code_offset + old_code_len..]);
    bytes[code_offset - 8..code_offset - 6].copy_from_slice(&max_stack.to_be_bytes());
    bytes[code_offset - 6..code_offset - 4].copy_from_slice(&max_locals.to_be_bytes());
    bytes[code_length_offset..code_length_offset + 4]
        .copy_from_slice(&(code.len() as u32).to_be_bytes());
    bytes[code_attribute_length_offset..code_attribute_length_offset + 4]
        .copy_from_slice(&(new_attribute_len as u32).to_be_bytes());
    parse_class(&bytes).expect("parse independently authored bytecode method");
    bytes
}

fn object_array_load_store_class() -> Vec<u8> {
    let class = parse_class(REFERENCE_IDENTITY).unwrap();
    let object = class_constant(&class, b"java/lang/Object").to_be_bytes();
    let constructor = object_constructor(&class).to_be_bytes();
    // Allocate Object[1], store a completed Object and check that the load is
    // non-null. The overlap-copy probe below checks identity preservation.
    let code = [
        0x04,
        0xbd,
        object[0],
        object[1],
        0x4c,
        0x2b,
        0x03,
        0xbb,
        object[0],
        object[1],
        0x59,
        0xb7,
        constructor[0],
        constructor[1],
        0x53,
        0x2b,
        0x03,
        0x32,
        0xc6,
        0x00,
        0x05,
        0x04,
        0xac,
        0x03,
        0xac,
    ];
    replace_evaluate_code(REFERENCE_IDENTITY, &code, 4, 2)
}

fn object_array_collection_class() -> Vec<u8> {
    let class = parse_class(REFERENCE_IDENTITY).unwrap();
    let object = class_constant(&class, b"java/lang/Object").to_be_bytes();
    let constructor = object_constructor(&class).to_be_bytes();
    let mut code = vec![0x04, 0xbd, object[0], object[1], 0x4c]; // Object[1] in local 1
    code.extend_from_slice(&[0x2b, 0x03, 0xbb, object[0], object[1], 0x59, 0xb7]);
    code.extend_from_slice(&constructor);
    code.push(0x53); // the array is the element's only root after this store
    for _ in 0..63 {
        code.extend_from_slice(&[0xbb, object[0], object[1], 0x59, 0xb7]);
        code.extend_from_slice(&constructor);
        code.push(0x57);
    }
    code.extend_from_slice(&[0x2b, 0x03, 0x32, 0xc6, 0x00, 0x05, 0x04, 0xac, 0x03, 0xac]);
    replace_evaluate_code(REFERENCE_IDENTITY, &code, 4, 2)
}

fn object_array_copy_class() -> Vec<u8> {
    let class = parse_class(REFERENCE_IDENTITY).unwrap();
    let object = class_constant(&class, b"java/lang/Object").to_be_bytes();
    let constructor = object_constructor(&class).to_be_bytes();
    let (class_bytes, arraycopy) = append_system_arraycopy_reference(REFERENCE_IDENTITY);
    let arraycopy = arraycopy.to_be_bytes();

    let mut code = vec![0x06, 0xbd, object[0], object[1], 0x4b]; // Object[3] in local 0
    for index in 0..3 {
        code.extend_from_slice(&[0x2a, 0x03 + index, 0xbb, object[0], object[1], 0x59, 0xb7]);
        code.extend_from_slice(&constructor);
        if index == 1 {
            code.extend_from_slice(&[0x59, 0x4c]); // retain original element at index 1
        }
        code.push(0x53);
    }
    code.extend_from_slice(&[
        0x2a,
        0x03,
        0x2a,
        0x04,
        0x05,
        0xb8,
        arraycopy[0],
        arraycopy[1], // overlapping copy [0, 2) -> [1, 3)
        0x2a,
        0x05,
        0x32,
        0x2b,
        0xa6,
        0x00,
        0x05,
        0x04,
        0xac,
        0x03,
        0xac,
    ]);
    replace_evaluate_code(&class_bytes, &code, 5, 2)
}

fn prepare(bytes: &[u8]) -> IntMachine {
    let program = IntProgram::prepare_reference_program_from_bytes(bytes, b"evaluate", b"()I")
        .expect("prepare Object[] bytecode");
    IntMachine::new(program)
}

#[test]
fn object_array_defaults_and_reference_load_store() {
    let bytes = object_array_load_store_class();
    let mut machine = prepare(&bytes);

    assert_eq!(machine.step(), Step::Advanced { next_pc: 1 });
    assert_eq!(machine.step(), Step::Advanced { next_pc: 4 });
    assert!(matches!(machine.operand_stack(), [Value::Object(_)]));
    assert_eq!(machine.run(100), Some(1));

    let mut null_default = prepare(&replace_evaluate_code(
        REFERENCE_IDENTITY,
        &{
            let class = parse_class(REFERENCE_IDENTITY).unwrap();
            let object = class_constant(&class, b"java/lang/Object").to_be_bytes();
            vec![
                0x04, 0xbd, object[0], object[1], 0x59, 0x03, 0x32, 0xc7, 0x00, 0x06, 0x57, 0x04,
                0xac, 0x57, 0x03, 0xac,
            ]
        },
        3,
        0,
    ));
    assert_eq!(null_default.run(100), Some(1));
}

#[test]
fn reference_array_elements_are_gc_roots() {
    let bytes = object_array_collection_class();
    let mut machine = prepare(&bytes);
    let mut collected = None;
    for _ in 0..2_000 {
        match machine.step() {
            Step::GarbageCollected { objects } => {
                collected = Some(objects);
                break;
            }
            Step::Advanced { .. } => {}
            step => panic!("unexpected Object[] collection transition: {step:?}"),
        }
    }
    assert!(
        collected.is_some(),
        "allocation pressure must collect garbage"
    );
    assert_eq!(
        machine.object_count(),
        3,
        "array and pending allocation retain their identities"
    );
    assert_eq!(machine.run(1_000), Some(1));
}

#[test]
fn reference_arraycopy_preserves_overlapping_element_identity() {
    let bytes = object_array_copy_class();
    let mut machine = prepare(&bytes);
    assert_eq!(machine.run(1_000), Some(1));
}

fn reach_object_array_continuation(machine: &mut IntMachine) {
    for _ in 0..100 {
        if machine.pc() == 15 {
            assert!(machine.operand_stack().is_empty());
            assert_eq!(machine.object_count(), 2);
            return;
        }
        assert!(matches!(machine.step(), Step::Advanced { .. }));
    }
    panic!("guest did not reach the Object[] continuation");
}

#[test]
fn object_array_continues_with_its_stored_element() {
    let mut machine = prepare(&object_array_load_store_class());
    reach_object_array_continuation(&mut machine);
    assert_eq!(machine.fork_detached().run(100), Some(1));
}

#[cfg(feature = "legacy-checkpoint")]
struct TempDir(PathBuf);

#[cfg(feature = "legacy-checkpoint")]
impl TempDir {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "kilox-object-array-process-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&path).expect("create isolated checkpoint directory");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

#[cfg(feature = "legacy-checkpoint")]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(feature = "legacy-checkpoint")]
fn run_worker(role: &str, image: &Path) -> Output {
    Command::new(std::env::current_exe().expect("test executable path"))
        .arg("--exact")
        .arg("object_array_checkpoint_process_worker")
        .arg("--nocapture")
        .env(WORKER_ROLE, role)
        .env(WORKER_IMAGE, image)
        .output()
        .expect("launch isolated checkpoint worker")
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn object_array_checkpoint_restores_in_a_fresh_process() {
    let directory = TempDir::new();
    let image_path = directory.path().join("state.bin");
    let producer = run_worker("producer", &image_path);
    assert!(
        producer.status.success(),
        "producer failed: stdout={} stderr={}",
        String::from_utf8_lossy(&producer.stdout),
        String::from_utf8_lossy(&producer.stderr)
    );
    let image = fs::read(&image_path).expect("closed producer checkpoint");
    assert_eq!(u16::from_be_bytes([image[8], image[9]]), 8);
    assert_eq!(u16::from_be_bytes([image[10], image[11]]), 17);

    let restorer = run_worker("restorer", &image_path);
    assert!(
        restorer.status.success(),
        "restorer failed: stdout={} stderr={}",
        String::from_utf8_lossy(&restorer.stdout),
        String::from_utf8_lossy(&restorer.stderr)
    );
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn object_array_checkpoint_process_worker() {
    let Ok(role) = std::env::var(WORKER_ROLE) else {
        return;
    };
    let image_path = PathBuf::from(std::env::var_os(WORKER_IMAGE).unwrap());
    let bytes = object_array_load_store_class();
    let mut machine = prepare(&bytes);
    match role.as_str() {
        "producer" => {
            reach_object_array_continuation(&mut machine);
            let image = machine.checkpoint().expect("Object[] graph checkpoint");
            fs::write(image_path, image).expect("write checkpoint for next process");
        }
        "restorer" => {
            machine
                .restore_checkpoint(&fs::read(image_path).expect("read producer checkpoint"))
                .expect("restore Object[] graph in fresh process");
            assert_eq!(machine.run(100), Some(1));
        }
        _ => panic!("unknown worker role"),
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn programs_without_object_arrays_keep_their_checkpoint_profile() {
    let program =
        IntProgram::prepare_reference_program_from_bytes(REFERENCE_IDENTITY, b"evaluate", b"()I")
            .expect("prepare original reference fixture");
    let mut machine = IntMachine::new(program);
    for _ in 0..100 {
        if machine.frames().len() == 1
            && machine.object_count() == 1
            && matches!(machine.operand_stack(), [Value::Object(_)])
        {
            break;
        }
        assert!(matches!(machine.step(), Step::Advanced { .. }));
    }
    let image = machine
        .checkpoint()
        .expect("checkpoint old reference profile");
    assert_eq!(u16::from_be_bytes([image[8], image[9]]), 7);
    assert_eq!(u16::from_be_bytes([image[10], image[11]]), 7);
}
