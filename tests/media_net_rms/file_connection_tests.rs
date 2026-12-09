// SPDX-License-Identifier: GPL-3.0-only
//! End-to-end clean-room regression tests for P4.5c (Sandboxed JSR-75 FileConnection):
//! - Default-deny when no VirtualFileSystem is attached
//! - Honest JSR-75 system properties (`FileConnection.version`, `file.separator`, `fileconn.dir.*`)
//!   and `MIDlet.checkPermission("javax.microedition.io.Connector.file.{read,write}")`
//! - `FileSystemRegistry` roots & listeners, `DeviceProfile::default_memory_vfs`
//! - Full `FileConnection` lifecycle (RFC 2396 escaped/unescaped, buffered streaming, in-place
//!   `openOutputStream(offset)`, append, truncate, hidden + `*` wildcard list, rename,
//!   `setFileConnection("..")` + root escape block, quotas, `Connector.open*Stream` shorthands)
//! - Exact JSR-75 exception taxonomy (`IllegalModeException`, `ConnectionClosedException`,
//!   `SecurityException`, `IllegalArgumentException`, `IOException`)
//! - `kilox_ffi::EngineConfig.vfs` wiring and `MemoryVfs` binary image persistence

use kilox::{
    execution::{SchedulerRunStop, Value, MAX_RUN_STEPS},
    host::{MemoryVfs, VfsAccess, VfsPath, VirtualFileSystem},
    session::{DeviceProfile, MidletRuntime, MidletState},
    snapshot::crc32_ieee,
    surface::Surface,
};

const PROBE_CLASS: &[u8] = include_bytes!("../fixtures/compiled/FileConnectionProbe.class");
const CLASS: &[u8] = b"audio/FileConnectionProbe";

fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32_ieee(data);
        let len = data.len() as u32;
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;

        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn build_probe_jar() -> Vec<u8> {
    build_stored_zip(&[
        (
            "META-INF/MANIFEST.MF",
            b"Manifest-Version: 1.0\r\nMIDlet-1: VfsProbe, , audio.FileConnectionProbe\r\n\r\n",
        ),
        ("audio/FileConnectionProbe.class", PROBE_CLASS),
    ])
}

fn int_field(runtime: &MidletRuntime, name: &[u8]) -> i32 {
    match runtime
        .session()
        .scheduler()
        .static_field_for_class(CLASS, name, b"I")
    {
        Some(Value::Int(v)) => v,
        other => panic!("missing int field {name:?}: {other:?}"),
    }
}

fn run_until_quiescent(runtime: &mut MidletRuntime) {
    for _ in 0..32 {
        match runtime.run(MAX_RUN_STEPS).expect("run steps") {
            SchedulerRunStop::Complete | SchedulerRunStop::Quiescent => return,
            SchedulerRunStop::BudgetExhausted => {}
            other => panic!("unexpected stop: {other:?}"),
        }
    }
    panic!("probe did not quiesce");
}

#[test]
fn jsr75_file_connection_is_default_deny_without_vfs_adapter() {
    let jar = build_probe_jar();
    let mut vm =
        MidletRuntime::new_from_package(&jar, None, 1, Surface::new(16, 16, 0).unwrap()).unwrap();
    run_until_quiescent(&mut vm);
    vm.request_start().unwrap();
    run_until_quiescent(&mut vm);
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(int_field(&vm, b"failures"), 0);
    assert_eq!(int_field(&vm, b"defaultDenyOk"), 1);
}

#[test]
fn jsr75_file_connection_end_to_end_security_modes_and_persistence() {
    let jar = build_probe_jar();
    let mut vm =
        MidletRuntime::new_from_package(&jar, None, 1, Surface::new(16, 16, 0).unwrap()).unwrap();
    vm.set_device_profile(DeviceProfile::NokiaS40);
    let mut vfs = DeviceProfile::NokiaS40.default_memory_vfs(1024 * 1024);
    vfs.add_root("ro", VfsAccess::ReadOnly, 64 * 1024).unwrap();
    vm.set_vfs(vfs);

    run_until_quiescent(&mut vm);
    vm.request_start().unwrap();
    run_until_quiescent(&mut vm);
    assert_eq!(vm.state(), Some(MidletState::Active));

    assert_eq!(int_field(&vm, b"failures"), 0);
    assert_eq!(int_field(&vm, b"propsAndPermsOk"), 1);
    assert_eq!(int_field(&vm, b"rootsAndListenersOk"), 1);
    assert_eq!(int_field(&vm, b"ioLifecycleOk"), 1);
    assert_eq!(int_field(&vm, b"modesAndClosedOk"), 1);
    assert_eq!(int_field(&vm, b"securityAndHostileOk"), 1);
    assert_eq!(int_field(&vm, b"readOnlyRootOk"), 1);
    assert_eq!(int_field(&vm, b"shorthandStreamsOk"), 1);

    // Host-side observable verification: file written via shorthand DataOutputStream is intact
    let saved_path = VfsPath::parse_file_url("file:///c/My%20Saves/slot2.dat").unwrap();
    let attached = vm.vfs().expect("attached VFS");
    let mut raw = [0u8; 6];
    let n = attached.read_at(&saved_path, 0, &mut raw).unwrap();
    assert_eq!(n, 6);
    assert_eq!(&raw[..4], &[0x12, 0x34, 0x56, 0x78]);
    assert_eq!(&raw[4..6], b"BC");

    // Verify Generic profile default VFS uses root1/ layout
    let generic_vfs = DeviceProfile::Generic.default_memory_vfs(1024 * 1024);
    let generic_roots: Vec<String> = generic_vfs.roots().into_iter().map(|r| r.name).collect();
    assert_eq!(generic_roots, vec!["root1".to_owned()]);
    let blob = generic_vfs.export_bytes().unwrap();
    let restored = MemoryVfs::import_bytes(&blob).unwrap();
    assert_eq!(restored.roots().len(), 1);
}
