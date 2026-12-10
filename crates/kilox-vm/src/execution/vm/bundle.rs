// SPDX-License-Identifier: GPL-3.0-only

pub(super) mod bootstrap;
pub(super) mod compile;
pub(super) mod env_builder;
mod instance_layout;
mod queue;
mod rewrite_static;
mod rewrite_virtual;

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
    env_builder::build_class_environment_with_guest_count(
        crate::execution::bundle_profile_factory(),
        classes,
        classes.len(),
        allow_services,
        application,
        strings,
    )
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
    let profile = classlib::profile_factory(classlibs);
    let bootstrap = profile.bootstrap();
    let classlib = classlib::open(classlibs)?;
    let classlib_buffers =
        classlib::collect_needed_classes(&classlib, class_files, mode, bootstrap)?;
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
    let all_classes;
    let classes = if parsed_classlib.is_empty() {
        guests
    } else {
        all_classes = guests
            .iter()
            .cloned()
            .chain(parsed_classlib)
            .collect::<Vec<_>>();
        &all_classes
    };
    bootstrap::prepare_bundle_program_inner(profile, classes, guests.len(), roots, callbacks, mode)
}

#[cfg(test)]
mod tests;
