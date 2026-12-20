// SPDX-License-Identifier: GPL-3.0-only
//! Regression tests for `drive_runtime_frame_budgeted` spin-yield sleep pacing
//! and bounded `Canvas.paint()` grace windows.

use std::time::{Duration, Instant};

use kilox::execution::{SchedulerRunStop, Value};
use kilox::session::{MidletRuntime, MidletState};
use kilox::surface::Surface;

use super::drive_runtime_frame_budgeted;

struct CpBuilder {
    entries: Vec<Vec<u8>>,
}

impl CpBuilder {
    fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    fn push(&mut self, bytes: Vec<u8>) -> u16 {
        self.entries.push(bytes);
        self.entries.len() as u16
    }

    fn utf8(&mut self, s: &str) -> u16 {
        let mut entry = vec![1];
        entry.extend_from_slice(&(s.len() as u16).to_be_bytes());
        entry.extend_from_slice(s.as_bytes());
        self.push(entry)
    }

    fn class(&mut self, name: &str) -> u16 {
        let idx = self.utf8(name);
        let mut entry = vec![7];
        entry.extend_from_slice(&idx.to_be_bytes());
        self.push(entry)
    }

    fn nat(&mut self, name: &str, desc: &str) -> u16 {
        let n = self.utf8(name);
        let d = self.utf8(desc);
        let mut entry = vec![12];
        entry.extend_from_slice(&n.to_be_bytes());
        entry.extend_from_slice(&d.to_be_bytes());
        self.push(entry)
    }

    fn method_ref(&mut self, owner: &str, name: &str, desc: &str) -> u16 {
        let cls = self.class(owner);
        let nt = self.nat(name, desc);
        let mut entry = vec![10];
        entry.extend_from_slice(&cls.to_be_bytes());
        entry.extend_from_slice(&nt.to_be_bytes());
        self.push(entry)
    }

    fn field_ref(&mut self, owner: &str, name: &str, desc: &str) -> u16 {
        let cls = self.class(owner);
        let nt = self.nat(name, desc);
        let mut entry = vec![9];
        entry.extend_from_slice(&cls.to_be_bytes());
        entry.extend_from_slice(&nt.to_be_bytes());
        self.push(entry)
    }
}

type MethodSpec = (u16, u16, u16, u16, u16, Vec<u8>);

fn finish_class(
    cp: CpBuilder,
    this_cls: u16,
    super_cls: u16,
    fields_count: u16,
    fields_out: &[u8],
    code_attr: u16,
    methods: &[MethodSpec],
) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&0xCAFE_BABEu32.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&47u16.to_be_bytes());
    out.extend_from_slice(&((cp.entries.len() + 1) as u16).to_be_bytes());
    for entry in cp.entries {
        out.extend_from_slice(&entry);
    }
    out.extend_from_slice(&0x0021u16.to_be_bytes());
    out.extend_from_slice(&this_cls.to_be_bytes());
    out.extend_from_slice(&super_cls.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&fields_count.to_be_bytes());
    out.extend_from_slice(fields_out);
    out.extend_from_slice(&(methods.len() as u16).to_be_bytes());
    for (flags, mname, mdesc, max_stack, max_locals, code) in methods {
        out.extend_from_slice(&flags.to_be_bytes());
        out.extend_from_slice(&mname.to_be_bytes());
        out.extend_from_slice(&mdesc.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&code_attr.to_be_bytes());
        out.extend_from_slice(&((12 + code.len()) as u32).to_be_bytes());
        out.extend_from_slice(&max_stack.to_be_bytes());
        out.extend_from_slice(&max_locals.to_be_bytes());
        out.extend_from_slice(&(code.len() as u32).to_be_bytes());
        out.extend_from_slice(code);
        out.extend_from_slice(&0u16.to_be_bytes());
        out.extend_from_slice(&0u16.to_be_bytes());
    }
    out.extend_from_slice(&0u16.to_be_bytes());
    out
}

fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        let offset = out.len() as u32;
        let crc = kilox::snapshot::crc32_ieee(data);
        let size = data.len() as u32;
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&[0u8; 8]);
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(b"PK\x01\x02");
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&[0u8; 8]);
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&[0u8; 12]);
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let central_offset = out.len() as u32;
    let central_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&central_size.to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn build_clock_spin_jar(wait_ms: i8) -> Vec<u8> {
    let mut cp = CpBuilder::new();
    let this_cls = cp.class("SpinFrameMidlet");
    let super_cls = cp.class("javax/microedition/midlet/MIDlet");
    let super_init = cp.method_ref("javax/microedition/midlet/MIDlet", "<init>", "()V");
    let code_attr = cp.utf8("Code");
    let init_name = cp.utf8("<init>");
    let void_desc = cp.utf8("()V");
    let start_name = cp.utf8("startApp");
    let pause_name = cp.utf8("pauseApp");
    let destroy_name = cp.utf8("destroyApp");
    let bool_void = cp.utf8("(Z)V");

    let fin_name = cp.utf8("finished");
    let int_desc = cp.utf8("I");
    let mut fields_out = Vec::new();
    fields_out.extend_from_slice(&0x0009u16.to_be_bytes());
    fields_out.extend_from_slice(&fin_name.to_be_bytes());
    fields_out.extend_from_slice(&int_desc.to_be_bytes());
    fields_out.extend_from_slice(&0u16.to_be_bytes());
    let fin_ref = cp.field_ref("SpinFrameMidlet", "finished", "I");

    let ctm = cp.method_ref("java/lang/System", "currentTimeMillis", "()J");
    let yld = cp.method_ref("java/lang/Thread", "yield", "()V");
    let mut start_code = Vec::new();
    start_code.push(0xb8);
    start_code.extend_from_slice(&ctm.to_be_bytes());
    start_code.push(0x40); // lstore_1
    start_code.push(0xb8);
    start_code.extend_from_slice(&ctm.to_be_bytes());
    start_code.extend_from_slice(&[0x1f, 0x65, 0x10, wait_ms as u8, 0x85, 0x94]);
    start_code.extend_from_slice(&[0x9c, 0x00, 0x09]);
    start_code.push(0xb8);
    start_code.extend_from_slice(&yld.to_be_bytes());
    start_code.extend_from_slice(&[0xa7, 0xff, 0xf1]);
    start_code.push(0x04);
    start_code.push(0xb3);
    start_code.extend_from_slice(&fin_ref.to_be_bytes());
    start_code.push(0xb1);

    let mut init_code = vec![0x2a, 0xb7];
    init_code.extend_from_slice(&super_init.to_be_bytes());
    init_code.push(0xb1);

    let class = finish_class(
        cp,
        this_cls,
        super_cls,
        1,
        &fields_out,
        code_attr,
        &[
            (0x0001, init_name, void_desc, 1, 1, init_code),
            (0x0004, start_name, void_desc, 6, 3, start_code),
            (0x0004, pause_name, void_desc, 0, 1, vec![0xb1]),
            (0x0004, destroy_name, bool_void, 0, 2, vec![0xb1]),
        ],
    );
    stored_zip(&[("SpinFrameMidlet.class", &class)])
}

fn build_paint_jar(infinite: bool) -> Vec<u8> {
    let canvas_bytes = {
        let mut cp = CpBuilder::new();
        let this_cls = cp.class("BusyPaintCanvas");
        let super_cls = cp.class("javax/microedition/lcdui/Canvas");
        let super_init = cp.method_ref("javax/microedition/lcdui/Canvas", "<init>", "()V");
        let code_attr = cp.utf8("Code");
        let init_name = cp.utf8("<init>");
        let void_desc = cp.utf8("()V");
        let paint_name = cp.utf8("paint");
        let paint_desc = cp.utf8("(Ljavax/microedition/lcdui/Graphics;)V");

        let done_name = cp.utf8("paintDone");
        let int_desc = cp.utf8("I");
        let mut fields_out = Vec::new();
        fields_out.extend_from_slice(&0x0009u16.to_be_bytes());
        fields_out.extend_from_slice(&done_name.to_be_bytes());
        fields_out.extend_from_slice(&int_desc.to_be_bytes());
        fields_out.extend_from_slice(&0u16.to_be_bytes());
        let done_ref = cp.field_ref("BusyPaintCanvas", "paintDone", "I");

        let mut init_code = vec![0x2a, 0xb7];
        init_code.extend_from_slice(&super_init.to_be_bytes());
        init_code.push(0xb1);

        let paint_code = if infinite {
            // while (true) {}
            vec![0xa7, 0x00, 0x00]
        } else {
            // for (int i = 0; i < 50; i++) {} paintDone = 1;
            let mut code = vec![0x03, 0x3d, 0x1c, 0x10, 50, 0xa2, 0x00, 0x09];
            code.extend_from_slice(&[0x84, 0x02, 0x01, 0xa7, 0xff, 0xf7]);
            code.push(0x04);
            code.push(0xb3);
            code.extend_from_slice(&done_ref.to_be_bytes());
            code.push(0xb1);
            code
        };

        finish_class(
            cp,
            this_cls,
            super_cls,
            1,
            &fields_out,
            code_attr,
            &[
                (0x0001, init_name, void_desc, 1, 1, init_code),
                (0x0004, paint_name, paint_desc, 3, 3, paint_code),
            ],
        )
    };

    let midlet_bytes = {
        let mut cp = CpBuilder::new();
        let this_cls = cp.class("BusyPaintMidlet");
        let super_cls = cp.class("javax/microedition/midlet/MIDlet");
        let super_init = cp.method_ref("javax/microedition/midlet/MIDlet", "<init>", "()V");
        let code_attr = cp.utf8("Code");
        let init_name = cp.utf8("<init>");
        let void_desc = cp.utf8("()V");
        let start_name = cp.utf8("startApp");
        let pause_name = cp.utf8("pauseApp");
        let destroy_name = cp.utf8("destroyApp");
        let bool_void = cp.utf8("(Z)V");

        let get_display = cp.method_ref(
            "javax/microedition/lcdui/Display",
            "getDisplay",
            "(Ljavax/microedition/midlet/MIDlet;)Ljavax/microedition/lcdui/Display;",
        );
        let canvas_cls = cp.class("BusyPaintCanvas");
        let canvas_init = cp.method_ref("BusyPaintCanvas", "<init>", "()V");
        let set_current = cp.method_ref(
            "javax/microedition/lcdui/Display",
            "setCurrent",
            "(Ljavax/microedition/lcdui/Displayable;)V",
        );

        let mut init_code = vec![0x2a, 0xb7];
        init_code.extend_from_slice(&super_init.to_be_bytes());
        init_code.push(0xb1);

        let mut start_code = vec![0x2a, 0xb8];
        start_code.extend_from_slice(&get_display.to_be_bytes());
        start_code.push(0xbb);
        start_code.extend_from_slice(&canvas_cls.to_be_bytes());
        start_code.push(0x59);
        start_code.push(0xb7);
        start_code.extend_from_slice(&canvas_init.to_be_bytes());
        start_code.push(0xb6);
        start_code.extend_from_slice(&set_current.to_be_bytes());
        start_code.push(0xb1);

        finish_class(
            cp,
            this_cls,
            super_cls,
            0,
            &[],
            code_attr,
            &[
                (0x0001, init_name, void_desc, 1, 1, init_code),
                (0x0004, start_name, void_desc, 4, 1, start_code),
                (0x0004, pause_name, void_desc, 0, 1, vec![0xb1]),
                (0x0004, destroy_name, bool_void, 0, 2, vec![0xb1]),
            ],
        )
    };

    stored_zip(&[
        ("BusyPaintMidlet.class", &midlet_bytes),
        ("BusyPaintCanvas.class", &canvas_bytes),
    ])
}

#[test]
fn drive_runtime_frame_budgeted_sleeps_on_clock_spin_without_burning_steps() {
    let jar = build_clock_spin_jar(100);
    let mut runtime =
        MidletRuntime::new(&jar, b"SpinFrameMidlet", Surface::new(16, 16, 0).unwrap()).unwrap();
    runtime.set_wall_clock_millis(1_000);
    assert_eq!(runtime.run(2_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(runtime.state(), Some(MidletState::Paused));
    runtime.request_start().unwrap();
    runtime.set_stop_on_clock_spin(true);

    let steps_before = runtime.session().scheduler().executed_steps();
    let mut last_tick = Instant::now();
    let started = Instant::now();
    let mut engine = kilox_ffi::KiloxEngine::from_workbench_runtime(runtime, false);
    drive_runtime_frame_budgeted(
        &mut engine,
        50_000,
        &mut last_tick,
        Duration::from_millis(12),
        1.0,
    )
    .expect("budgeted frame drive should succeed");
    let elapsed = started.elapsed();
    let runtime = engine.inspection();
    let steps_ran = runtime.session().scheduler().executed_steps() - steps_before;

    assert!(runtime.last_run_spin_yielded());
    assert!(
        elapsed < Duration::from_millis(5),
        "1x spin-yield should return immediately without sleeping (took {elapsed:?})"
    );
    assert!(
        steps_ran < 5_000,
        "spin-yield early return should avoid burning full slices (ran {steps_ran} steps)"
    );
    assert_eq!(
        runtime
            .session()
            .scheduler()
            .static_field(b"finished", b"I"),
        Some(Value::Int(0)),
        "virtual clock must not turbo past the 100 ms spin target"
    );
    assert!(
        runtime.session().timeline().now_nanos() < 100_000_000,
        "virtual time must advance at 1x real time"
    );
}

#[test]
fn drive_runtime_frame_budgeted_paint_grace_is_time_bounded() {
    // 1. Infinite Canvas.paint() must exit promptly after the bounded grace window.
    let inf_jar = build_paint_jar(true);
    let mut inf_rt = MidletRuntime::new(
        &inf_jar,
        b"BusyPaintMidlet",
        Surface::new(16, 16, 0).unwrap(),
    )
    .unwrap();
    inf_rt.set_foreground(true).unwrap();
    assert_eq!(inf_rt.run(2_000).unwrap(), SchedulerRunStop::Complete);
    inf_rt.request_start().unwrap();
    assert_eq!(
        inf_rt.run(2_000).unwrap(),
        SchedulerRunStop::BudgetExhausted
    );
    assert!(
        inf_rt.is_painting(),
        "infinite paint loop should be actively painting"
    );

    let mut last_tick = Instant::now();
    let started = Instant::now();
    let mut engine = kilox_ffi::KiloxEngine::from_workbench_runtime(inf_rt, false);
    drive_runtime_frame_budgeted(
        &mut engine,
        2_000,
        &mut last_tick,
        Duration::from_millis(6),
        1.0,
    )
    .expect("infinite paint must remain bounded");
    let elapsed = started.elapsed();
    assert!(engine.inspection().is_painting());
    assert!(
        elapsed < Duration::from_millis(250),
        "paint grace must be time-bounded, took {elapsed:?}"
    );

    // 2. Finite Canvas.paint() completes cleanly without being stuck.
    let fin_jar = build_paint_jar(false);
    let mut fin_rt = MidletRuntime::new(
        &fin_jar,
        b"BusyPaintMidlet",
        Surface::new(16, 16, 0).unwrap(),
    )
    .unwrap();
    fin_rt.set_foreground(true).unwrap();
    assert_eq!(fin_rt.run(2_000).unwrap(), SchedulerRunStop::Complete);
    fin_rt.request_start().unwrap();
    // Advance just enough to enter Canvas.paint() mid-loop.
    for _ in 0..40 {
        let _ = fin_rt.run(50).unwrap();
        if fin_rt.is_painting() {
            break;
        }
    }
    assert!(fin_rt.is_painting(), "expected mid-paint state");

    let mut last_tick = Instant::now();
    let mut engine = kilox_ffi::KiloxEngine::from_workbench_runtime(fin_rt, false);
    drive_runtime_frame_budgeted(
        &mut engine,
        500,
        &mut last_tick,
        Duration::from_millis(12),
        1.0,
    )
    .expect("finite paint should finish cleanly");
    let fin_rt = engine.inspection();
    assert!(!fin_rt.is_painting());
    assert_eq!(
        fin_rt
            .session()
            .scheduler()
            .static_field_for_class(b"BusyPaintCanvas", b"paintDone", b"I"),
        Some(Value::Int(1))
    );
}
