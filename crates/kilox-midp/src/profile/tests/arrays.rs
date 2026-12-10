// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn typed_array_identity_remains_stable() {
    let mut environment = ClassEnvironment::one_user_class(b"TestGuest");
    environment.profile_factory = crate::profile::factory();
    environment.enable_lcdui_objects();
    assert!(environment.enable_typed_arrays().is_ok());
    // Classlib supplies the StringBuffer array type when a bundle admits it.
    assert_eq!(environment.typed_arrays.len(), 25);
    let array_class = environment.reference_array_of(ClassId::User(0)).unwrap();
    assert!(matches!(array_class, ClassId::TypedArray(_)));
    assert_eq!(
        environment.class_name(array_class),
        Some(&b"[LTestGuest;"[..])
    );
}
