// SPDX-License-Identifier: GPL-3.0-only
//! Integration tests for the universal Heap Inspector, Primitive Value Scanner,
//! and safe Memory Editor APIs on `MidletRuntime`.

use std::fs;
use std::path::PathBuf;

use kilox::execution::{
    HeapObjectKind, InspectError, InspectedValue, PrimitiveScanQuery, PrimitiveValue, WatchAddress,
};
use kilox::session::{MidletLimits, MidletRuntime};
use kilox::surface::Surface;

fn boot_fixture(name: &str) -> MidletRuntime {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name);
    let jar_bytes = fs::read(&path).expect("fixture jar should exist");
    let surface = Surface::new(240, 320, 0xff00_0000).expect("valid surface");
    let mut runtime = MidletRuntime::new_from_package_with_limits(
        &jar_bytes,
        None,
        1,
        surface,
        MidletLimits::frontend_defaults(),
    )
    .expect("fixture should open");
    for _ in 0..200 {
        if runtime.state().is_some() {
            break;
        }
        let _ = runtime.run(50_000).expect("constructor should run");
    }
    let _ = runtime.request_start();
    let _ = runtime.run(50_000).expect("startApp should run");
    runtime
}

#[test]
fn inspects_heap_objects_fields_and_arrays_and_safely_edits_primitives() {
    let mut runtime = boot_fixture("android-embedding.jar");

    // 1. Inspect live heap objects deterministically.
    let objects = runtime.inspect_heap_objects(false, 256);
    assert!(!objects.is_empty());
    assert!(objects
        .windows(2)
        .all(|pair| pair[0].object_id < pair[1].object_id));

    // 2. Scan for primitive slots (instance fields, static fields, primitive arrays).
    let query = PrimitiveScanQuery {
        include_static_fields: true,
        include_instance_fields: true,
        include_primitive_arrays: true,
        guest_classes_only: false,
        max_results: 500,
    };
    let int_hits = runtime.scan_primitives(query, |v| matches!(v, PrimitiveValue::Int(_)));
    assert!(!int_hits.is_empty(), "expected at least one int slot");

    let target = int_hits[0].address;
    let original = match runtime
        .read_watch_value(target)
        .expect("target should be readable")
    {
        InspectedValue::Primitive(PrimitiveValue::Int(v)) => v,
        other => panic!("expected Int primitive, got {other:?}"),
    };
    let updated = original.wrapping_add(1337);
    runtime
        .write_primitive(target, PrimitiveValue::Int(updated))
        .expect("editing matching primitive slot should succeed");
    assert_eq!(
        runtime.read_watch_value(target),
        Ok(InspectedValue::Primitive(PrimitiveValue::Int(updated)))
    );

    // 3. Type mismatch on the same slot must be rejected without mutating state.
    assert_eq!(
        runtime.write_primitive(target, PrimitiveValue::Long(99)),
        Err(InspectError::TypeMismatch)
    );
    assert_eq!(
        runtime.read_watch_value(target),
        Ok(InspectedValue::Primitive(PrimitiveValue::Int(updated)))
    );

    // 4. Inspecting an instance object returns field metadata, and reference slots cannot be overwritten.
    let instance_obj = objects
        .iter()
        .find(|o| matches!(o.kind, HeapObjectKind::Instance { field_count } if field_count > 0))
        .expect("expected a live instance with fields");
    let detail = runtime
        .inspect_object(instance_obj.object_id, 0, 32)
        .expect("live object detail should exist");
    assert!(!detail.fields.is_empty());

    // Find any reference field (instance or static) and verify write_primitive forbids it.
    let static_fields = runtime.inspect_static_fields(false);
    if let Some(ref_static) = static_fields
        .iter()
        .find(|f| f.descriptor.starts_with('L') || f.descriptor.starts_with('['))
    {
        assert_eq!(
            runtime.write_primitive(
                WatchAddress::StaticField {
                    field_index: ref_static.field_index
                },
                PrimitiveValue::Int(0),
            ),
            Err(InspectError::ReferenceWriteForbidden)
        );
    }

    // 5. Stale/non-existent ObjectId must return ObjectNotFound cleanly.
    assert_eq!(
        runtime.read_watch_value(WatchAddress::InstanceField {
            object_id: u64::MAX,
            slot: 0
        }),
        Err(InspectError::ObjectNotFound)
    );
    assert_eq!(
        runtime.write_primitive(
            WatchAddress::ArrayElement {
                object_id: u64::MAX,
                index: 0
            },
            PrimitiveValue::Int(1),
        ),
        Err(InspectError::ObjectNotFound)
    );
}
