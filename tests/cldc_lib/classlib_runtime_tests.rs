// SPDX-License-Identifier: GPL-3.0-only
//! End-to-end tests proving clean-room Java `classlib/` classes load on demand
//! and execute through Kilox's bytecode interpreter and generic NativeRegistry.

use kilox::execution::midp::*;
use std::sync::Arc;

use kilox::{
    execution::{
        last_prepare_error_detail, ClasslibBundle, IntMachine, IntProgram, PackageProgramError,
        PrepareError, PrepareErrorKind, ReferenceProgramError, Step, Value,
    },
    midp_classlib_bundles,
    session::{KeyInput, MidletHeapProfile, MidletRuntime, MidletState, TimedInput},
    surface::Surface,
};

const CORE_PROOF_CLASS: &[u8] = include_bytes!("../fixtures/compiled/ClasslibCoreProof.class");
const GAME_MIDLET_JAR: &[u8] = include_bytes!("../fixtures/classlib-game-48_0.jar");
const NOKIA_MIDLET_JAR: &[u8] = include_bytes!("../fixtures/classlib-nokia-48_0.jar");
const COMPAT_MIDLET_JAR: &[u8] = include_bytes!("../fixtures/classlib-compat-48_0.jar");
const LCDUI_IO_MIDLET_JAR: &[u8] = include_bytes!("../fixtures/classlib-lcdui-io-48_0.jar");
const RUNTIME_FIXES_MIDLET_JAR: &[u8] =
    include_bytes!("../fixtures/classlib-runtime-fixes-48_0.jar");

const BLACK: u32 = 0xff00_0000;
const RED: u32 = 0xffff_0000;
const GREEN: u32 = 0xff00_ff00;
const BLUE: u32 = 0xff00_00ff;

#[test]
fn resource_only_class_names_initialize_targets_once_and_keep_mirror_identity() {
    let jar = include_bytes!("../fixtures/runtime-lookup-48_0.jar");
    let open = || {
        MidletRuntime::new_from_package(jar, None, 1, Surface::new(4, 4, BLACK).unwrap()).unwrap()
    };
    let at_initializer = || {
        let mut vm = open();
        vm.run(10_000).unwrap();
        vm.request_start().unwrap();
        let thread = vm.session().scheduler().thread_id_at(0).unwrap();
        for _ in 0..10_000 {
            let scheduler = vm.session().scheduler();
            if scheduler.thread_frame_owner_name(thread, 1) == Some(b"LookupTarget") {
                assert_eq!(
                    scheduler.static_field(b"initialized", b"I"),
                    Some(Value::Int(0))
                );
                return vm;
            }
            vm.step().unwrap();
        }
        panic!("stop at initializer entered by runtime name");
    };
    for mut runtime in [at_initializer(), at_initializer()] {
        runtime.run(10_000).unwrap();
        assert_eq!(runtime.state(), Some(MidletState::Active));
        assert_eq!(
            runtime.session().scheduler().static_field(b"results", b"I"),
            Some(Value::Int(127))
        );
    }
}

#[test]
fn classlib_runtime_and_date_execute_end_to_end() {
    let program = IntProgram::prepare_class_bundle_from_bytes(
        &[CORE_PROOF_CLASS],
        b"ClasslibCoreProof",
        b"verifyRuntimeAndDate",
        b"()I",
    )
    .expect("prepare bundle with on-demand Runtime and Date classlib classes");

    let mut machine = IntMachine::new(program);
    let mut returned = None;
    for _ in 0..20_000 {
        match machine.step() {
            Step::Returned(value) => {
                returned = Some(value);
                break;
            }
            Step::Advanced { .. } => {}
            other => panic!("unexpected VM step while executing classlib proof: {other:?}"),
        }
    }
    assert_eq!(returned, Some(42));
}

#[test]
fn classlib_tiled_layer_and_layer_manager_render_and_animate_pixels() {
    let mut vm = MidletRuntime::new_from_package_with_heap_profile(
        GAME_MIDLET_JAR,
        None,
        1,
        Surface::new(4, 4, BLACK).unwrap(),
        MidletHeapProfile::Large,
    )
    .expect("open MIDlet using on-demand TiledLayer and LayerManager");

    vm.run(10_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));

    vm.request_start().unwrap();
    vm.run(20_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));

    // Confirm all in-Java API/bounds assertions passed.
    let receiver = vm.session().scheduler().launch_receiver().unwrap();
    assert_eq!(
        vm.session()
            .scheduler()
            .instance_field(receiver, b"checksPassed", b"I"),
        Some(Value::Int(1))
    );

    // Expected 4x4 frame:
    // Top-left 2x2 = RED (static tile 1)
    // Top-right 2x2 = GREEN (animated tile -1 -> tile 2)
    // Bottom-left 2x2 = BLACK (transparent tile 0)
    // Bottom-right 2x2 = BLUE (foreground Layer painted above background by LayerManager)
    #[rustfmt::skip]
    let expected_initial = [
        RED,   RED,   GREEN, GREEN,
        RED,   RED,   GREEN, GREEN,
        BLACK, BLACK, BLUE,  BLUE,
        BLACK, BLACK, BLUE,  BLUE,
    ];
    assert_eq!(vm.session().surface().pixels(), &expected_initial);

    // Press '1' to retarget animated tile -1 from GREEN (2) to RED (1) and repaint.
    let now = vm.session().timeline().now_nanos();
    vm.enqueue_input(TimedInput {
        at_nanos: now,
        key: KeyInput::Pressed(i32::from(b'1')),
    })
    .unwrap();
    vm.run(20_000).unwrap();

    #[rustfmt::skip]
    let expected_after_anim = [
        RED,   RED,   RED,  RED,
        RED,   RED,   RED,  RED,
        BLACK, BLACK, BLUE, BLUE,
        BLACK, BLACK, BLUE, BLUE,
    ];
    assert_eq!(vm.session().surface().pixels(), &expected_after_anim);
}

#[test]
fn classlib_nokia_ui_sound_and_cldc_wrappers_work_on_cldc10_midp10_suite() {
    let mut vm = MidletRuntime::new_from_package_with_heap_profile(
        NOKIA_MIDLET_JAR,
        None,
        1,
        Surface::new(4, 4, BLACK).unwrap(),
        MidletHeapProfile::Large,
    )
    .expect("open CLDC-1.0 / MIDP-1.0 Nokia UI MIDlet using classlib");

    vm.run(10_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));

    vm.request_start().unwrap();
    vm.run(20_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));

    let receiver = vm.session().scheduler().launch_receiver().unwrap();
    assert_eq!(
        vm.session()
            .scheduler()
            .instance_field(receiver, b"checksPassed", b"I"),
        Some(Value::Int(1))
    );

    #[rustfmt::skip]
    let expected = [
        RED,   RED,   GREEN, GREEN,
        RED,   RED,   GREEN, GREEN,
        BLACK, BLACK, BLUE,  BLUE,
        BLACK, BLACK, BLUE,  BLUE,
    ];
    assert_eq!(vm.session().surface().pixels(), &expected);
}

fn build_probe_class(
    this_name: &str,
    super_name: &str,
    methods: &[(&str, &str, u16, &[u8])],
    extra_methodref: Option<(&str, &str, &str)>,
) -> Vec<u8> {
    let mut cp: Vec<Vec<u8>> = Vec::new();
    fn add_utf8(cp: &mut Vec<Vec<u8>>, s: &str) -> u16 {
        let mut entry = vec![1u8];
        entry.extend_from_slice(&(s.len() as u16).to_be_bytes());
        entry.extend_from_slice(s.as_bytes());
        cp.push(entry);
        cp.len() as u16
    }
    fn add_class(cp: &mut Vec<Vec<u8>>, name_idx: u16) -> u16 {
        let mut entry = vec![7u8];
        entry.extend_from_slice(&name_idx.to_be_bytes());
        cp.push(entry);
        cp.len() as u16
    }

    let this_utf8 = add_utf8(&mut cp, this_name);
    let this_class = add_class(&mut cp, this_utf8);
    let super_utf8 = add_utf8(&mut cp, super_name);
    let super_class = add_class(&mut cp, super_utf8);
    let code_attr = add_utf8(&mut cp, "Code");

    if let Some((owner, name, desc)) = extra_methodref {
        let owner_utf8 = add_utf8(&mut cp, owner);
        let owner_class = add_class(&mut cp, owner_utf8);
        let target_name = add_utf8(&mut cp, name);
        let target_desc = add_utf8(&mut cp, desc);
        let mut nat = vec![12u8];
        nat.extend_from_slice(&target_name.to_be_bytes());
        nat.extend_from_slice(&target_desc.to_be_bytes());
        cp.push(nat);
        let nat_idx = cp.len() as u16;
        let mut mref = vec![10u8];
        mref.extend_from_slice(&owner_class.to_be_bytes());
        mref.extend_from_slice(&nat_idx.to_be_bytes());
        cp.push(mref);
    }

    let encoded_methods: Vec<(u16, u16, u16, &[u8])> = methods
        .iter()
        .map(|&(name, desc, flags, code)| {
            let name_idx = add_utf8(&mut cp, name);
            let desc_idx = add_utf8(&mut cp, desc);
            (flags, name_idx, desc_idx, code)
        })
        .collect();

    let mut out = Vec::new();
    out.extend_from_slice(&0xCAFE_BABEu32.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&48u16.to_be_bytes());
    out.extend_from_slice(&((cp.len() + 1) as u16).to_be_bytes());
    for entry in cp {
        out.extend_from_slice(&entry);
    }
    out.extend_from_slice(&0x0021u16.to_be_bytes()); // ACC_PUBLIC | ACC_SUPER
    out.extend_from_slice(&this_class.to_be_bytes());
    out.extend_from_slice(&super_class.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes()); // interfaces
    out.extend_from_slice(&0u16.to_be_bytes()); // fields
    out.extend_from_slice(&(encoded_methods.len() as u16).to_be_bytes());
    for (flags, name_idx, desc_idx, code) in encoded_methods {
        out.extend_from_slice(&flags.to_be_bytes());
        out.extend_from_slice(&name_idx.to_be_bytes());
        out.extend_from_slice(&desc_idx.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes()); // Code attribute
        out.extend_from_slice(&code_attr.to_be_bytes());
        let attr_len = (12 + code.len()) as u32;
        out.extend_from_slice(&attr_len.to_be_bytes());
        out.extend_from_slice(&2u16.to_be_bytes()); // max_stack
        out.extend_from_slice(&1u16.to_be_bytes()); // max_locals
        out.extend_from_slice(&(code.len() as u32).to_be_bytes());
        out.extend_from_slice(code);
        out.extend_from_slice(&0u16.to_be_bytes()); // exception_table
        out.extend_from_slice(&0u16.to_be_bytes()); // code attributes
    }
    out.extend_from_slice(&0u16.to_be_bytes()); // class attributes
    out
}

#[test]
fn nop_and_static_synchronized_method_execute_cleanly() {
    // Extra methodref is CP index 11:
    // 1..5 base (this_utf8, this_class, super_utf8, super_class, Code)
    // 6 owner_utf8, 7 owner_class, 8 name, 9 desc, 10 nat, 11 methodref
    let class = build_probe_class(
        "NopSyncProbe",
        "java/lang/Object",
        &[
            ("run", "()I", 0x0009, &[0xb8, 0x00, 11, 0xac]), // invokestatic helper()I, ireturn
            ("helper", "()I", 0x0029, &[0x00, 0x10, 42, 0xac]), // ACC_PUBLIC|STATIC|SYNCHRONIZED: nop, bipush 42, ireturn
        ],
        Some(("NopSyncProbe", "helper", "()I")),
    );
    let program =
        IntProgram::prepare_class_bundle_from_bytes(&[&class], b"NopSyncProbe", b"run", b"()I")
            .expect("nop and static synchronized should be admitted");
    let mut machine = IntMachine::new(program);
    let mut returned = None;
    for _ in 0..64 {
        match machine.step() {
            Step::Returned(val) => {
                returned = Some(val);
                break;
            }
            Step::Advanced { .. } => {}
            other => panic!("unexpected step: {other:?}"),
        }
    }
    assert_eq!(returned, Some(42));
}

#[test]
fn prepare_error_detail_identifies_missing_superclass_and_unresolved_method() {
    let missing_super = build_probe_class(
        "BadSuper",
        "com/example/MissingBase",
        &[("run", "()I", 0x0009, &[0x03, 0xac])],
        None,
    );
    let err =
        IntProgram::prepare_class_bundle_from_bytes(&[&missing_super], b"BadSuper", b"run", b"()I")
            .expect_err("missing superclass must fail");
    assert!(matches!(
        err,
        ReferenceProgramError::Prepare(PrepareError {
            kind: PrepareErrorKind::InvalidClassReference,
            ..
        })
    ));
    let detail = last_prepare_error_detail().expect("missing superclass detail");
    assert!(
        detail.contains("com/example/MissingBase"),
        "expected missing superclass in detail, got: {detail}"
    );

    // Extra methodref is CP index 11:
    // 1..5 base, 6 owner_utf8, 7 owner_class, 8 name, 9 desc, 10 nat, 11 methodref
    let missing_call = build_probe_class(
        "BadCall",
        "java/lang/Object",
        &[("run", "()I", 0x0009, &[0xb8, 0x00, 11, 0xac])],
        Some(("java/lang/Math", "noSuchMethod", "()I")),
    );
    let err =
        IntProgram::prepare_class_bundle_from_bytes(&[&missing_call], b"BadCall", b"run", b"()I")
            .expect_err("unresolved method must fail");
    assert!(matches!(
        err,
        ReferenceProgramError::Prepare(PrepareError {
            kind: PrepareErrorKind::UnresolvedMethod,
            ..
        })
    ));
    let detail = last_prepare_error_detail().expect("unresolved method detail");
    assert!(
        detail.contains("java/lang/Math.noSuchMethod()I"),
        "expected unresolved method signature in detail, got: {detail}"
    );
}

#[test]
fn cldc_midp_compat_apis_execute_end_to_end() {
    let mut vm = MidletRuntime::new_from_package_with_heap_profile(
        COMPAT_MIDLET_JAR,
        None,
        1,
        Surface::new(4, 4, BLACK).unwrap(),
        MidletHeapProfile::Large,
    )
    .expect("open CLDC/MIDP compatibility proof MIDlet");

    vm.run(10_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));

    vm.request_start().unwrap();
    // Drive multiple frames so startApp(), worker wait/notify/join, Canvas paint,
    // and Display.callSerially(Runnable) all run to completion.
    for _ in 0..8 {
        vm.drive(16_666_667, 50_000).unwrap();
    }
    assert_eq!(vm.state(), Some(MidletState::Active));

    let receiver = vm.session().scheduler().launch_receiver().unwrap();
    assert_eq!(
        vm.session()
            .scheduler()
            .instance_field(receiver, b"checksPassed", b"I"),
        Some(Value::Int(1)),
        "all CLDC/MIDP compatibility checks (Display, Exceptions, String charsets, StringBuffer float/double, PrintStream(Object), RecordStore metadata, Hashtable keys/elements, Calendar, Ticker, wait/notify, join/activeCount, DeviceControl) must pass"
    );
    assert_eq!(
        vm.session()
            .scheduler()
            .instance_field(receiver, b"workerNotified", b"I"),
        Some(Value::Int(1)),
        "worker thread must notify waiting thread before join() completes"
    );
    assert_eq!(
        vm.session()
            .scheduler()
            .instance_field(receiver, b"serialRan", b"I"),
        Some(Value::Int(1)),
        "Display.callSerially(Runnable) must execute on the UI loop"
    );
    assert!(
        vm.session()
            .surface()
            .pixels()
            .iter()
            .all(|&px| px == GREEN),
        "CompatCanvas should have painted all pixels green"
    );
}

#[test]
fn lcdui_screens_and_charset_io_apis_execute_end_to_end() {
    let mut vm = MidletRuntime::new_from_package_with_heap_profile(
        LCDUI_IO_MIDLET_JAR,
        None,
        1,
        Surface::new(4, 4, BLACK).unwrap(),
        MidletHeapProfile::Large,
    )
    .expect("open LCDUI and charset I/O proof MIDlet");

    vm.run(10_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));

    vm.request_start().unwrap();
    for _ in 0..8 {
        vm.drive(16_666_667, 50_000).unwrap();
    }
    assert_eq!(vm.state(), Some(MidletState::Active));

    let receiver = vm.session().scheduler().launch_receiver().unwrap();
    assert_eq!(
        vm.session()
            .scheduler()
            .instance_field(receiver, b"checksPassed", b"I"),
        Some(Value::Int(1)),
        "all LCDUI Screen/Item and charset I/O checks (InputStream.read([B) alongside HttpConnection, StringBuffer.insert(II), System.exit, Thread(String)/Thread(Runnable,String), InputStreamReader, Image.createImage(Image), Graphics.getDisplayColor, Canvas.getKeyName, Displayable title/ticker, Gauge, ImageItem, ItemCommandListener, TextBox) must pass"
    );
    assert_eq!(
        vm.session()
            .scheduler()
            .instance_field(receiver, b"workerRan", b"I"),
        Some(Value::Int(1)),
        "Thread(Runnable, String) must execute Runnable"
    );
    assert!(
        vm.session()
            .surface()
            .pixels()
            .iter()
            .all(|&px| px == GREEN),
        "Canvas should render the immutable Image.createImage(Image) green copy"
    );

    let now = vm.session().timeline().now_nanos();
    vm.enqueue_input(TimedInput {
        at_nanos: now,
        key: KeyInput::Pressed(i32::from(b'1')),
    })
    .unwrap();
    for _ in 0..4 {
        vm.drive(16_666_667, 50_000).unwrap();
    }
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert!(
        vm.session()
            .surface()
            .pixels()
            .iter()
            .any(|&px| px != GREEN),
        "Switching Display to TextBox should render its Screen surface instead of stale Canvas pixels"
    );

    let (displayable, save_cmd) = {
        let scheduler = vm.session().scheduler();
        let displayable = scheduler.current_displayable().expect("active TextBox");
        let commands: Vec<_> = scheduler.visible_commands().collect();
        assert_eq!(
            commands.len(),
            1,
            "TextBox must expose its retained Command"
        );
        assert_eq!(String::from_utf16_lossy(commands[0].short_label), "Save");
        (displayable, commands[0].handle)
    };
    vm.activate_command(displayable, save_cmd).unwrap();
    for _ in 0..4 {
        vm.drive(16_666_667, 50_000).unwrap();
    }
    assert_eq!(
        vm.session()
            .scheduler()
            .instance_field(receiver, b"boxCommandCalls", b"I"),
        Some(Value::Int(1)),
        "Activating a TextBox command must deliver CommandListener.commandAction"
    );
}

#[test]
fn runtime_fixes_and_extended_apis_execute_end_to_end() {
    let mut vm = MidletRuntime::new_from_package_with_heap_profile(
        RUNTIME_FIXES_MIDLET_JAR,
        None,
        1,
        Surface::new(8, 8, BLACK).unwrap(),
        MidletHeapProfile::Large,
    )
    .unwrap_or_else(|err| {
        panic!(
            "open runtime fixes proof MIDlet failed: {err:?} (detail: {:?})",
            last_prepare_error_detail()
        )
    });

    vm.run(20_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));

    vm.request_start().unwrap();
    for _ in 0..12 {
        vm.drive(16_666_667, 50_000).unwrap();
    }
    assert_eq!(vm.state(), Some(MidletState::Active));

    let scheduler = vm.session().scheduler();
    let receiver = scheduler.launch_receiver().unwrap();
    assert_eq!(
        scheduler.instance_field(receiver, b"ctorSyncRan", b"I"),
        Some(Value::Int(1)),
        "synchronized block inside constructor must succeed after super()"
    );
    assert_eq!(
        scheduler.instance_field(receiver, b"selfStartThreadRan", b"I"),
        Some(Value::Int(1)),
        "Thread subclass starting itself in constructor with synchronized run() must execute"
    );
    assert_eq!(
        scheduler.instance_field(receiver, b"timerTaskRan", b"I"),
        Some(Value::Int(1)),
        "TimerTask subclass scheduling itself in constructor with synchronized run() must execute"
    );
    assert_eq!(
        scheduler.instance_field(receiver, b"checksPassed", b"I"),
        Some(Value::Int(1)),
        "all extended CLDC/MIDP/WMA/MMAPI compatibility checks must pass"
    );
    assert_eq!(
        scheduler.instance_field(receiver, b"serialRepaintRan", b"I"),
        Some(Value::Int(1)),
        "Display.callSerially(Runnable) invoking canvas.serviceRepaints() must complete cleanly"
    );
    let Some(Value::Int(paint_count)) = scheduler.instance_field(receiver, b"syncPaintCount", b"I")
    else {
        panic!("missing syncPaintCount field");
    };
    assert!(
        paint_count >= 2,
        "synchronized Canvas.paint must recover from initial uncaught NPE and repaint (got {paint_count})"
    );
    assert!(
        vm.session()
            .surface()
            .pixels()
            .iter()
            .all(|&px| px == GREEN),
        "second synchronized paint after uncaught NPE recovery must render full green surface"
    );
}

#[test]
fn native_call_gc_preflight_collects_dead_images_and_arrays_for_nokia_and_mascot() {
    use kilox::session::MidletLimits;
    use std::io::Write;

    let mut jar = rawzip::ZipArchiveWriter::new(Vec::new());
    let entries: [(&str, &[u8]); 2] = [
        (
            "META-INF/MANIFEST.MF",
            b"Manifest-Version: 1.0\nMIDlet-Name: Native GC Preflight Probe\nMIDlet-Version: 1.0\nMIDlet-Vendor: Kilox Tests\nMicroEdition-Configuration: CLDC-1.1\nMicroEdition-Profile: MIDP-2.0\nMIDlet-1: Native GC Preflight Probe, , NativeGcPreflightProbe\n\n",
        ),
        (
            "NativeGcPreflightProbe.class",
            include_bytes!("../fixtures/compiled/NativeGcPreflightProbe.class"),
        ),
    ];
    for (name, bytes) in entries {
        let (entry, config) = jar.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(bytes).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    let suite = jar.finish().unwrap();

    // Tight image & array budgets force pre-flight GC on both DirectUtils.createImage
    // (6 dead 8x8 images = 1536 bytes > 512) and Mascot Figure load (6 dead int[200] = 4800 bytes > 1200).
    let mut limits = MidletLimits::from(MidletHeapProfile::Large);
    limits.heap.image_bytes = 512;
    limits.heap.array_bytes = 1200;

    let mut vm = MidletRuntime::new_from_package_with_limits(
        &suite,
        None,
        1,
        Surface::new(4, 4, BLACK).unwrap(),
        limits,
    )
    .unwrap_or_else(|err| panic!("{err:?}, {:?}", last_prepare_error_detail()));

    vm.run(10_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));
    vm.request_start().unwrap();
    vm.run(50_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));

    let scheduler = vm.session().scheduler();
    assert_eq!(
        scheduler.static_field(b"nokiaOk", b"I"),
        Some(Value::Int(42))
    );
    assert_eq!(
        scheduler.static_field(b"drawSplitOk", b"I"),
        Some(Value::Int(42))
    );
    assert_eq!(
        scheduler.static_field(b"drawSelfOk", b"I"),
        Some(Value::Int(42))
    );
    assert_eq!(
        scheduler.static_field(b"mascotOk", b"I"),
        Some(Value::Int(42))
    );
}

#[test]
fn class_for_name_resolves_unreferenced_classlib_classes() {
    use std::io::Write;

    let mut jar = rawzip::ZipArchiveWriter::new(Vec::new());
    let entries: [(&str, &[u8]); 2] = [
        (
            "META-INF/MANIFEST.MF",
            b"Manifest-Version: 1.0\nMIDlet-Name: ClassForName Classlib Proof\nMIDlet-Version: 1.0\nMIDlet-Vendor: Kilox Tests\nMicroEdition-Configuration: CLDC-1.1\nMicroEdition-Profile: MIDP-2.0\nMIDlet-1: ClassForName Classlib Proof, , ClassForNameClasslibProof\n\n",
        ),
        (
            "ClassForNameClasslibProof.class",
            include_bytes!("../fixtures/compiled/ClassForNameClasslibProof.class"),
        ),
    ];
    for (name, bytes) in entries {
        let (entry, config) = jar.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(bytes).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    let suite = jar.finish().unwrap();

    let mut vm = MidletRuntime::new_from_package_with_heap_profile(
        &suite,
        None,
        1,
        Surface::new(4, 4, BLACK).unwrap(),
        MidletHeapProfile::Large,
    )
    .unwrap_or_else(|err| panic!("{err:?}, {:?}", last_prepare_error_detail()));

    vm.run(10_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));
    vm.request_start().unwrap();
    vm.run(50_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));

    let scheduler = vm.session().scheduler();
    assert_eq!(scheduler.static_field(b"m3gOk", b"I"), Some(Value::Int(42)));
    assert_eq!(
        scheduler.static_field(b"arrayOk", b"I"),
        Some(Value::Int(42))
    );
    assert_eq!(
        scheduler.static_field(b"nokiaOk", b"I"),
        Some(Value::Int(42))
    );
    assert_eq!(
        scheduler.static_field(b"dynamicDateOk", b"I"),
        Some(Value::Int(42))
    );
    assert_eq!(
        scheduler.static_field(b"missingThrew", b"I"),
        Some(Value::Int(42))
    );
}

#[test]
fn cldc_only_bundle_isolates_midp_and_shared_3d_classes() {
    fn assert_send_static<T: Send + 'static>() {}
    assert_send_static::<ClasslibBundle>();

    let sprite_jar = include_bytes!("../fixtures/sprite-layer-45_3.jar");
    assert!(
        IntProgram::prepare_class_bundle_from_jar(sprite_jar, b"SpriteLayerProof", b"run", b"()I")
            .is_err(),
        "CLDC-only kilox-vm must not implicitly admit MIDP Sprite/Layer classes"
    );

    let midp_program = IntProgram::prepare_class_bundle_from_jar_with_classlibs(
        sprite_jar,
        b"SpriteLayerProof",
        b"run",
        b"()I",
        &midp_classlib_bundles(),
    )
    .unwrap();
    let mut vm = IntMachine::new(midp_program);
    assert_eq!(vm.run(20_000), Some(42));

    let cldc_program = IntProgram::prepare_class_bundle_from_bytes(
        &[CORE_PROOF_CLASS],
        b"ClasslibCoreProof",
        b"verifyRuntimeAndDate",
        b"()I",
    )
    .unwrap();
    let mut cldc_vm = IntMachine::new(cldc_program);
    assert_eq!(cldc_vm.run(20_000), Some(42));

    // Shared-3D (Mascot Capsule) lives in its own bundle, separate from cldc and midp.
    let mut jar = rawzip::ZipArchiveWriter::new(Vec::new());
    let (entry, config) = jar.new_file("MascotContractProbe.class").start().unwrap();
    let mut writer = config.wrap(entry);
    std::io::Write::write_all(
        &mut writer,
        include_bytes!("../fixtures/compiled/MascotContractProbe.class"),
    )
    .unwrap();
    let (entry, descriptor) = writer.finish().unwrap();
    entry.finish(descriptor).unwrap();
    let mascot_jar = jar.finish().unwrap();
    let mascot_archive = kilox::archive::PackageArchive::open(&mascot_jar).unwrap();

    let cldc_and_midp_only = [
        ClasslibBundle::Cldc,
        ClasslibBundle::StaticArchive(include_bytes!("../../classlib/kilox-classlib-midp.jar")),
    ];
    assert!(
        IntProgram::prepare_midlet_bundle_from_archive_with_classlibs(
            &mascot_archive,
            b"MascotContractProbe",
            &cldc_and_midp_only,
        )
        .is_err(),
        "cldc + midp without shared-3d must not resolve com.mascotcapsule.* classes"
    );
    assert!(
        IntProgram::prepare_midlet_bundle_from_archive_with_classlibs(
            &mascot_archive,
            b"MascotContractProbe",
            &midp_classlib_bundles(),
        )
        .is_ok(),
        "midp_classlib_bundles() includes shared-3d and prepares MascotContractProbe"
    );
}

#[test]
fn owned_and_invalid_profile_classlib_bundles_are_handled_safely() {
    let sprite_jar = include_bytes!("../fixtures/sprite-layer-45_3.jar");
    let midp_owned =
        Arc::<[u8]>::from(include_bytes!("../../classlib/kilox-classlib-midp.jar").as_slice());
    let owned_program = IntProgram::prepare_class_bundle_from_jar_with_classlibs(
        sprite_jar,
        b"SpriteLayerProof",
        b"run",
        b"()I",
        &[
            ClasslibBundle::Cldc,
            ClasslibBundle::OwnedArchive(midp_owned),
            kilox::midp_profile_bundle(),
        ],
    )
    .unwrap();
    let mut vm = IntMachine::new(owned_program);
    assert_eq!(vm.run(20_000), Some(42));

    let corrupt = Arc::<[u8]>::from(b"not a zip archive".as_slice());
    let err = IntProgram::prepare_class_bundle_from_jar_with_classlibs(
        sprite_jar,
        b"SpriteLayerProof",
        b"run",
        b"()I",
        &[ClasslibBundle::Cldc, ClasslibBundle::OwnedArchive(corrupt)],
    )
    .unwrap_err();
    assert!(matches!(
        err,
        PackageProgramError::Program(ReferenceProgramError::Prepare(PrepareError {
            kind: PrepareErrorKind::UnsupportedMethod("invalid embedded classlib"),
            ..
        }))
    ));
}
