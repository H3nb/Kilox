// SPDX-License-Identifier: GPL-3.0-only
//! On-demand loader for clean-room Java CLDC/MIDP classes bundled in `classlib/kilox-classlib.jar`.
//!
//! Only classes transitively referenced by the guest bundle (and not already
//! supplied by the guest bundle) are loaded, preserving zero overhead and
//! identical checkpoint identities for bundles that do not use them.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::archive::PackageArchive;
use crate::classfile::{parse_class, ClassFile, Constant};

use super::{error, PrepareError, PrepareErrorKind};

const CLASSLIB_JAR: &[u8] = include_bytes!("../../classlib/kilox-classlib.jar");

/// Returns raw `.class` byte buffers for clean-room bootstrap library classes
/// transitively referenced by `guest_classes`, in deterministic name order.
pub(super) fn collect_needed_classes(
    guest_classes: &[ClassFile<'_>],
) -> Result<Vec<Vec<u8>>, PrepareError> {
    let archive = PackageArchive::open(CLASSLIB_JAR).map_err(|_| {
        error(
            0,
            PrepareErrorKind::UnsupportedMethod("invalid embedded classlib"),
        )
    })?;

    let mut guest_names: BTreeSet<Vec<u8>> = BTreeSet::new();
    let mut worklist: VecDeque<Vec<u8>> = VecDeque::new();
    let mut seen: BTreeSet<Vec<u8>> = BTreeSet::new();

    for class in guest_classes {
        if let Some(name) = class.class_name_bytes() {
            guest_names.insert(name.to_vec());
        }
        enqueue_references(class, &mut seen, &mut worklist);
    }

    let mut loaded: BTreeMap<Vec<u8>, Vec<u8>> = BTreeMap::new();
    while let Some(name) = worklist.pop_front() {
        if guest_names.contains(&name) || loaded.contains_key(&name) {
            continue;
        }
        let Ok(name_str) = std::str::from_utf8(&name) else {
            continue;
        };
        let entry_path = format!("{name_str}.class");
        let Some(bytes) = archive.read(&entry_path).map_err(|_| {
            error(
                0,
                PrepareErrorKind::UnsupportedMethod("classlib read failed"),
            )
        })?
        else {
            continue;
        };
        let owned = bytes.into_owned();
        let parsed = parse_class(&owned).map_err(|_| {
            error(
                0,
                PrepareErrorKind::UnsupportedMethod("invalid classlib class"),
            )
        })?;
        enqueue_references(&parsed, &mut seen, &mut worklist);
        loaded.insert(name, owned);
    }

    Ok(loaded.into_values().collect())
}

fn enqueue_references(
    class: &ClassFile<'_>,
    seen: &mut BTreeSet<Vec<u8>>,
    worklist: &mut VecDeque<Vec<u8>>,
) {
    let mut push = |name: &[u8]| {
        let normalized = strip_array_prefix(name);
        if !normalized.is_empty() && seen.insert(normalized.to_vec()) {
            worklist.push_back(normalized.to_vec());
        }
    };

    for constant in &class.constant_pool {
        match constant {
            Constant::Class { name_index } => {
                if let Some(name) = class.utf8_bytes(*name_index) {
                    push(name);
                }
            }
            Constant::NameAndType {
                name_index,
                descriptor_index,
            } => {
                if class.utf8_bytes(*name_index) == Some(b"<init>")
                    && class.utf8_bytes(*descriptor_index)
                        == Some(b"(Ljava/io/InputStream;Ljava/lang/String;)V")
                {
                    push(b"java/io/UnsupportedEncodingException");
                }
                if class.utf8_bytes(*name_index) == Some(b"append")
                    && class.utf8_bytes(*descriptor_index)
                        == Some(b"(Ljavax/microedition/lcdui/Image;)I")
                {
                    push(b"javax/microedition/lcdui/ImageItem");
                }
                if let Some(desc) = class.utf8_bytes(*descriptor_index) {
                    scan_descriptor_classes(desc, &mut push);
                }
            }
            _ => {}
        }
    }

    for field in &class.fields {
        if let Some(desc) = class.utf8_bytes(field.descriptor_index) {
            scan_descriptor_classes(desc, &mut push);
        }
    }
    for method in &class.methods {
        if let Some(desc) = class.utf8_bytes(method.descriptor_index) {
            scan_descriptor_classes(desc, &mut push);
        }
    }
}

fn strip_array_prefix(name: &[u8]) -> &[u8] {
    let mut slice = name;
    while let Some(rest) = slice.strip_prefix(b"[") {
        slice = rest;
    }
    if let Some(inner) = slice.strip_prefix(b"L").and_then(|s| s.strip_suffix(b";")) {
        inner
    } else if slice.len() == 1
        && matches!(
            slice[0],
            b'B' | b'C' | b'D' | b'F' | b'I' | b'J' | b'S' | b'Z'
        )
    {
        &[]
    } else {
        slice
    }
}

fn scan_descriptor_classes(descriptor: &[u8], push: &mut impl FnMut(&[u8])) {
    let mut i = 0;
    while i < descriptor.len() {
        if descriptor[i] == b'L' {
            let start = i + 1;
            if let Some(rel_end) = descriptor[start..].iter().position(|&b| b == b';') {
                push(&descriptor[start..start + rel_end]);
                i = start + rel_end + 1;
                continue;
            }
            break;
        }
        i += 1;
    }
}
