// SPDX-License-Identifier: GPL-3.0-only
//! On-demand loader for clean-room Java CLDC/MIDP classes bundled in `classlib/kilox-classlib.jar`.
//!
//! Ordinary bundles admit their transitive symbolic dependencies. Package
//! sessions that use name-based reflection also admit the bootstrap catalog.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::archive::PackageArchive;
use crate::classfile::{parse_class, ClassFile, Constant};

use super::{error, method_reference, BundleMode, PrepareError, PrepareErrorKind};

const CLASSLIB_JAR: &[u8] = include_bytes!("../../../../classlib/kilox-classlib.jar");

pub(super) fn open() -> Result<PackageArchive<'static>, PrepareError> {
    PackageArchive::open(CLASSLIB_JAR).map_err(|_| {
        error(
            0,
            PrepareErrorKind::UnsupportedMethod("invalid embedded classlib"),
        )
    })
}

/// Returns the admitted embedded class files in deterministic name order.
pub(super) fn collect_needed_classes(
    archive: &PackageArchive<'_>,
    guest_classes: &[ClassFile<'_>],
    mode: BundleMode,
) -> Result<Vec<Vec<u8>>, PrepareError> {
    let mut guest_names: BTreeSet<Vec<u8>> = BTreeSet::new();
    let mut worklist: VecDeque<Vec<u8>> = VecDeque::new();
    let mut seen: BTreeSet<Vec<u8>> = BTreeSet::new();
    let uses_for_name = guest_classes.iter().any(references_class_for_name);
    let midlet = mode == BundleMode::MidletSession;
    if midlet {
        let name = super::out_of_memory::CLASS_NAME.to_vec();
        seen.insert(name.clone());
        worklist.push_back(name);
    }
    if uses_for_name
        && matches!(
            mode,
            BundleMode::Session | BundleMode::ConstructorSession | BundleMode::MidletSession
        )
    {
        for name in archive
            .names()
            .filter_map(|path| path.strip_suffix(".class"))
        {
            if (midlet || name.starts_with("java/")) && seen.insert(name.as_bytes().to_vec()) {
                worklist.push_back(name.as_bytes().to_vec());
            }
        }
    }

    for class in guest_classes {
        if let Some(name) = class.class_name_bytes() {
            guest_names.insert(name.to_vec());
        }
        enqueue_references(class, &mut seen, &mut worklist);
    }

    if super::http_connection::referenced(guest_classes) {
        for name in [
            super::http_connection::DATA_INPUT_STREAM,
            super::http_connection::DATA_OUTPUT_STREAM,
        ] {
            if seen.insert(name.to_vec()) {
                worklist.push_back(name.to_vec());
            }
        }
    }

    if super::standard_streams::trace_may_need_stream(guest_classes) {
        let name = super::standard_streams::STREAM_NAME;
        if seen.insert(name.to_vec()) {
            worklist.push_back(name.to_vec());
        }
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

fn references_class_for_name(class: &ClassFile<'_>) -> bool {
    class
        .constant_pool
        .iter()
        .enumerate()
        .any(|(index, entry)| {
            matches!(entry, Constant::Methodref { .. })
                && method_reference(class, index as u16, 0).is_ok_and(|reference| {
                    reference
                        == (
                            b"java/lang/Class".as_slice(),
                            b"forName".as_slice(),
                            b"(Ljava/lang/String;)Ljava/lang/Class;".as_slice(),
                        )
                })
        })
}

pub(super) fn references_string_buffer(class: &ClassFile<'_>) -> bool {
    class.constant_pool.iter().any(|entry| match entry {
        Constant::Class { name_index } => {
            class.utf8_bytes(*name_index) == Some(super::strings::BUFFER_CLASS)
        }
        Constant::NameAndType {
            descriptor_index, ..
        } => class.utf8_bytes(*descriptor_index) == Some(super::strings::BUFFER_CONSTRUCTOR),
        _ => false,
    })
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
        let companion: Option<&[u8]> = match normalized {
            b"javax/microedition/media/control/ToneControl" => {
                Some(b"javax/microedition/media/control/KiloxToneControl")
            }
            b"javax/microedition/media/control/RateControl" => {
                Some(b"javax/microedition/media/control/KiloxRateControl")
            }
            b"javax/microedition/media/control/TempoControl" => {
                Some(b"javax/microedition/media/control/KiloxTempoControl")
            }
            b"javax/microedition/media/control/PitchControl" => {
                Some(b"javax/microedition/media/control/KiloxPitchControl")
            }
            b"javax/microedition/media/control/MIDIControl" => {
                Some(b"javax/microedition/media/control/KiloxMidiControl")
            }
            b"javax/microedition/media/TimeBase" => Some(b"javax/microedition/media/KiloxTimeBase"),
            b"javax/microedition/media/protocol/DataSource" => {
                Some(b"javax/microedition/media/protocol/KiloxDataSourceHelper")
            }
            b"javax/microedition/rms/RecordStore" => {
                Some(b"javax/microedition/rms/RecordStoreEvents")
            }
            b"javax/microedition/rms/RecordEnumeration" => {
                Some(b"javax/microedition/rms/RecordEnumerationImpl")
            }
            _ => None,
        };
        if let Some(impl_name) = companion {
            if seen.insert(impl_name.to_vec()) {
                worklist.push_back(impl_name.to_vec());
            }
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
