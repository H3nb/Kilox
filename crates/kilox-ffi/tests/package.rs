// SPDX-License-Identifier: MPL-2.0
use kilox_ffi::{
    ArchiveError, EngineConfig, FfiError, KiloxEngine, KiloxPackage, MidletError,
    MidletPackageError, PackageMatchError,
};

const JAR: &[u8] = include_bytes!("../../../tests/fixtures/embedding-budget-48_0.jar");

fn jad(extra: &str) -> String {
    format!("MIDlet-Name: Embedding Tests\nMIDlet-Vendor: Kilox Tests\nMIDlet-Version: 1.0\nMIDlet-Jar-URL: test.jar\nMIDlet-Jar-Size: {}\n{extra}\n", JAR.len())
}

#[test]
fn inspect_and_prepare_select_the_same_entry_and_jar() {
    let info = KiloxPackage::inspect(JAR, None).unwrap();
    assert_eq!(info.name(), Some("Embedding Tests"));
    assert_eq!(info.vendor(), Some("Kilox Tests"));
    assert_eq!(info.version(), Some("1.0"));
    assert_eq!(info.entries().len(), 2);
    assert_eq!(info.entries()[1].class_name, "EmbeddingBudgetFaultMidlet");
    assert_eq!(info.read_icon(JAR, 1, 0).unwrap(), None);
    let jad =
        jad("MIDlet-2: Override, /absent.png, EmbeddingBudgetMidlet\nMIDlet-4: Ignored,,Absent");
    let info = KiloxPackage::inspect(JAR, Some(jad.as_bytes())).unwrap();
    assert_eq!(info.entries().len(), 2);
    let entry = &info.entries()[1];
    assert_eq!(entry.number, 2);
    assert_eq!(entry.name, "Override");
    assert_eq!(info.read_icon(JAR, 2, 64).unwrap(), None);
    let mut engine = KiloxEngine::prepare_runtime(
        JAR,
        Some(jad.as_bytes()),
        entry.number,
        16,
        24,
        EngineConfig::default(),
    )
    .unwrap();
    assert_eq!(engine.package_digest(), info.package_digest());
    let mut by_class = KiloxEngine::prepare_runtime_for_class(
        JAR,
        entry.class_name.as_bytes(),
        16,
        24,
        EngineConfig::default(),
    )
    .unwrap();
    assert_eq!(engine.boot(0).unwrap(), by_class.boot(0).unwrap());
    assert_eq!(engine.save_state().unwrap(), by_class.save_state().unwrap());
}

#[test]
fn icon_bytes_are_lazy_bounded_and_package_bound() {
    // Encoded bytes are opaque to the SDK. Use an existing resource as a sentinel.
    let jad = jad("MIDlet-Icon: /META-INF/MANIFEST.MF\nMIDlet-1: Declared,,absent.NotLoaded");
    let info = KiloxPackage::inspect(JAR, Some(jad.as_bytes())).unwrap();
    assert_eq!(info.entries()[0].class_name, "absent/NotLoaded");
    let data = info.read_icon(JAR, 1, 1024).unwrap().unwrap();
    assert!(data.starts_with(b"Manifest-Version:"));
    assert_eq!(info.read_icon(JAR, 1, data.len()).unwrap().unwrap(), data);
    assert!(matches!(
        info.read_icon(JAR, 1, data.len() - 1),
        Err(FfiError::Midlet(MidletError::Package(
            MidletPackageError::Match(PackageMatchError::Archive(ArchiveError::LimitExceeded))
        )))
    ));
    assert!(matches!(
        info.read_icon(
            include_bytes!("../../../tests/fixtures/android-embedding.jar"),
            1,
            1024
        ),
        Err(FfiError::PackageMismatch)
    ));
}

#[test]
fn malformed_or_over_budget_suites_fail_before_boot() {
    let mut limits = EngineConfig::default().limits.archive;
    limits.archive_bytes = JAR.len() - 1;
    assert!(KiloxPackage::inspect_with_limits(JAR, None, limits).is_err());
    assert!(KiloxPackage::inspect(b"broken", None).is_err());
    for bad in [
        String::from("MIDlet-Name: Missing attributes"),
        jad("MIDlet-1: broken"),
        jad("").replace("Kilox Tests", "other"),
    ] {
        assert!(KiloxPackage::inspect(JAR, Some(bad.as_bytes())).is_err());
    }
}
