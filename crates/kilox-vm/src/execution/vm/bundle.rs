// SPDX-License-Identifier: GPL-3.0-only

mod instance_layout;
mod queue;

use super::*;

pub(in crate::execution) use instance_layout::{
    inherit_bootstrap_fields, rebuild_instance_layouts,
};

#[cfg(test)]
pub(in crate::execution) fn build_class_environment(
    classes: &[ClassFile<'_>],
    allow_services: bool,
    application: bool,
    strings: &mut Vec<JavaString>,
) -> Result<(ClassEnvironment, Vec<FieldProgram>), PrepareError> {
    crate::execution::bundle_profile_factory()
        .bootstrap()
        .build_environment(classes, classes.len(), allow_services, application, strings)
}

pub(in crate::execution) use queue::{
    bundle_hierarchy_order, bundle_method_reference, bundle_method_shape, enqueue_bundle_method,
    supported_method_arguments, BundleMethodQueue, BundleMethodReference,
};

pub(in crate::execution) fn prepare_bundle_program(
    class_files: &[ClassFile<'_>],
    roots: &[(&[u8], &[u8], &[u8])],
    callbacks: &[CallbackEntry<'_>],
    mode: BundleMode,
) -> Result<IntProgram, PrepareError> {
    prepare_bundle_program_with_classlibs(
        class_files,
        roots,
        callbacks,
        mode,
        &[ClasslibBundle::Cldc],
    )
}

pub(in crate::execution) fn prepare_bundle_program_with_classlibs(
    class_files: &[ClassFile<'_>],
    roots: &[(&[u8], &[u8], &[u8])],
    callbacks: &[CallbackEntry<'_>],
    mode: BundleMode,
    classlibs: &[ClasslibBundle],
) -> Result<IntProgram, PrepareError> {
    let classlib = classlib::open(classlibs)?;
    let classlib_buffers = classlib::collect_needed_classes(&classlib, class_files, mode)?;
    let mut parsed_classlib: Vec<ClassFile<'_>> = Vec::with_capacity(classlib_buffers.len());
    for bytes in &classlib_buffers {
        let parsed = parse_class(bytes).map_err(|_| {
            error(
                0,
                PrepareErrorKind::UnsupportedMethod("invalid classlib class"),
            )
        })?;
        parsed_classlib.push(parsed);
    }
    let filtered_guests;
    let guests: &[ClassFile<'_>] = if mode == BundleMode::MidletSession {
        filtered_guests = lazy_link::filter_linkable_guest_classes(
            class_files,
            &parsed_classlib,
            roots,
            classlibs,
        );
        &filtered_guests
    } else {
        class_files
    };
    if parsed_classlib.is_empty() {
        return crate::execution::bundle_profile_factory()
            .bootstrap()
            .prepare_bundle(guests, guests.len(), roots, callbacks, mode);
    }
    let mut all_classes: Vec<ClassFile<'_>> =
        Vec::with_capacity(guests.len() + parsed_classlib.len());
    all_classes.extend(guests.iter().cloned());
    all_classes.extend(parsed_classlib);
    crate::execution::bundle_profile_factory()
        .bootstrap()
        .prepare_bundle(&all_classes, guests.len(), roots, callbacks, mode)
}

#[cfg(test)]
mod tests;
