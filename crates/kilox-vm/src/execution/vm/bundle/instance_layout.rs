// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

pub(in crate::execution) fn rebuild_instance_layouts(
    environment: &mut ClassEnvironment,
    fields: &mut [FieldProgram],
) -> Result<(), PrepareError> {
    for index in bundle_hierarchy_order(environment)? {
        let info = &environment.users[index];
        let parent = info.superclass.and_then(|parent| environment.class(parent));
        let profile_backed_fields =
            info.profile_backed_fields || parent.is_some_and(|class| class.profile_backed_fields);
        let mut layout = parent.map_or_else(Vec::new, |parent| parent.instance_layout.clone());
        for &field_id in &info.declared_fields {
            let field = &mut fields[field_id];
            if !field.is_static {
                field.slot = layout.len();
                layout.push(field_id);
            }
        }
        let class = &mut environment.users[index];
        class.profile_backed_fields = profile_backed_fields;
        class.instance_field_count = layout.len();
        class.instance_layout = layout;
    }
    Ok(())
}

pub(in crate::execution) fn inherit_bootstrap_fields(
    environment: &mut ClassEnvironment,
    base: ClassId,
    subclasses: &[ClassId],
) {
    let Some(layout) = environment
        .class(base)
        .map(|info| info.instance_layout.clone())
    else {
        return;
    };
    for &subclass in subclasses {
        if let Some(info) = environment.class_mut(subclass) {
            debug_assert!(info.instance_layout.is_empty());
            info.instance_field_count = layout.len();
            info.instance_layout.clone_from(&layout);
        }
    }
}
