// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

pub fn compute_ref_slots(
    layout: &[usize],
    fields: &[FieldProgram],
) -> Result<Box<[u16]>, PrepareError> {
    let mut ref_slots = Vec::new();
    for (slot, &field_id) in layout.iter().enumerate() {
        if fields
            .get(field_id)
            .is_some_and(|field| matches!(field.value_type, ValueType::Reference(_)))
        {
            let slot = u16::try_from(slot)
                .map_err(|_| error(0, PrepareErrorKind::UnsupportedMethod("field count limit")))?;
            ref_slots
                .try_reserve(1)
                .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
            ref_slots.push(slot);
        }
    }
    Ok(ref_slots.into_boxed_slice())
}

pub fn refresh_ref_slots(
    environment: &mut ClassEnvironment,
    fields: &[FieldProgram],
) -> Result<(), PrepareError> {
    for class in &mut environment.bootstrap {
        class.ref_slots = compute_ref_slots(&class.instance_layout, fields)?;
    }
    for class in &mut environment.users {
        class.ref_slots = compute_ref_slots(&class.instance_layout, fields)?;
    }
    Ok(())
}

pub fn rebuild_instance_layouts(
    environment: &mut ClassEnvironment,
    fields: &mut [FieldProgram],
) -> Result<(), PrepareError> {
    for class in &mut environment.bootstrap {
        class.ref_slots = compute_ref_slots(&class.instance_layout, fields)?;
    }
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
        let ref_slots = compute_ref_slots(&layout, fields)?;
        let class = &mut environment.users[index];
        class.profile_backed_fields = profile_backed_fields;
        class.instance_field_count = layout.len();
        class.instance_layout = layout;
        class.ref_slots = ref_slots;
    }
    Ok(())
}

pub fn inherit_bootstrap_fields(
    environment: &mut ClassEnvironment,
    base: ClassId,
    subclasses: &[ClassId],
) {
    let Some((layout, ref_slots)) = environment
        .class(base)
        .map(|info| (info.instance_layout.clone(), info.ref_slots.clone()))
    else {
        return;
    };
    for &subclass in subclasses {
        if let Some(info) = environment.class_mut(subclass) {
            debug_assert!(info.instance_layout.is_empty());
            info.instance_field_count = layout.len();
            info.instance_layout.clone_from(&layout);
            info.ref_slots.clone_from(&ref_slots);
        }
    }
}
