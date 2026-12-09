// SPDX-License-Identifier: GPL-3.0-only
use crate::classfile::{ClassFile, Constant};

pub(in crate::execution) fn references(classes: &[ClassFile<'_>], names: &[&[u8]]) -> bool {
    classes.iter().any(|class| {
        let uses_descriptor = |index| {
            class.utf8_bytes(index).is_some_and(|descriptor| {
                names.iter().any(|api| {
                    descriptor.windows(api.len() + 2).any(|part| {
                        part[0] == b'L'
                            && part[part.len() - 1] == b';'
                            && &part[1..part.len() - 1] == *api
                    })
                })
            })
        };
        class.constant_pool.iter().any(|entry| match entry {
            Constant::Class { name_index } => class.utf8_bytes(*name_index).is_some_and(|name| {
                names.contains(&name) || name.starts_with(b"[") && uses_descriptor(*name_index)
            }),
            Constant::NameAndType {
                descriptor_index, ..
            } => uses_descriptor(*descriptor_index),
            _ => false,
        }) || class
            .fields
            .iter()
            .chain(&class.methods)
            .any(|member| uses_descriptor(member.descriptor_index))
    })
}
