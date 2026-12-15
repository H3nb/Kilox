// SPDX-License-Identifier: GPL-3.0-only

#[path = "bundle/bootstrap.rs"]
pub(super) mod bootstrap;
#[path = "bundle/compile.rs"]
pub(super) mod compile;
#[path = "bundle/env_builder.rs"]
pub(super) mod env_builder;
#[path = "bundle/instance_layout.rs"]
mod instance_layout;
#[path = "bundle/queue.rs"]
mod queue;
#[path = "bundle/rewrite_static.rs"]
mod rewrite_static;
#[path = "bundle/rewrite_virtual.rs"]
mod rewrite_virtual;

use super::*;

pub use instance_layout::{
    compute_ref_slots, inherit_bootstrap_fields, rebuild_instance_layouts, refresh_ref_slots,
};

pub fn build_class_environment(
    profile: ProfileFactory,
    classes: &[ClassFile<'_>],
    allow_services: bool,
    application: bool,
    strings: &mut Vec<JavaString>,
) -> Result<(ClassEnvironment, Vec<FieldProgram>), PrepareError> {
    env_builder::build_class_environment_with_guest_count(
        profile,
        classes,
        classes.len(),
        allow_services,
        application,
        strings,
    )
}

pub use queue::{
    bundle_hierarchy_order, bundle_method_reference, bundle_method_shape, enqueue_bundle_method,
    supported_method_arguments, BundleMethodQueue, BundleMethodReference,
};

pub fn prepare_bundle_program(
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

pub fn prepare_bundle_program_with_classlibs(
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
    let mut dropped_class_reasons = BTreeMap::new();
    let guests: &[ClassFile<'_>] = if mode == BundleMode::MidletSession {
        let filtered = lazy_link::filter_linkable_guest_classes(
            class_files,
            &parsed_classlib,
            roots,
            classlibs,
        )?;
        filtered_guests = filtered.kept;
        dropped_class_reasons = filtered.dropped_reasons;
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
    bootstrap::prepare_bundle_program_inner(
        profile,
        classes,
        guests.len(),
        roots,
        callbacks,
        mode,
        dropped_class_reasons,
    )
}

#[cfg(test)]
#[path = "bundle/tests.rs"]
mod tests;
