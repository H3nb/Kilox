// SPDX-License-Identifier: GPL-3.0-only
//! Regression tests for opt-in `currentTimeMillis()` + `Thread.yield()` spin
//! detection, determinism parity when disabled, and non-false-positive loops.

use kilox_midp::{
    execution::{SchedulerRunStop, Value},
    session::{MidletRuntime, MidletState},
    surface::Surface,
};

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
        let name_idx = self.utf8(name);
        let mut entry = vec![7];
        entry.extend_from_slice(&name_idx.to_be_bytes());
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

fn encode_midlet_class(
    name: &str,
    static_fields: &[(&str, &str)],
    start_max_stack: u16,
    start_max_locals: u16,
    build_start: impl FnOnce(&mut CpBuilder, &[u16]) -> Vec<u8>,
) -> Vec<u8> {
    let mut cp = CpBuilder::new();
    let this_cls = cp.class(name);
    let super_cls = cp.class("javax/microedition/midlet/MIDlet");
    let super_init = cp.method_ref("javax/microedition/midlet/MIDlet", "<init>", "()V");
    let code_attr = cp.utf8("Code");
    let init_name = cp.utf8("<init>");
    let void_desc = cp.utf8("()V");
    let start_name = cp.utf8("startApp");
    let pause_name = cp.utf8("pauseApp");
    let destroy_name = cp.utf8("destroyApp");
    let bool_void = cp.utf8("(Z)V");

    let mut fields_out = Vec::new();
    let mut field_refs = Vec::new();
    for &(fname, fdesc) in static_fields {
        let fn_idx = cp.utf8(fname);
        let fd_idx = cp.utf8(fdesc);
        fields_out.extend_from_slice(&0x0009u16.to_be_bytes());
        fields_out.extend_from_slice(&fn_idx.to_be_bytes());
        fields_out.extend_from_slice(&fd_idx.to_be_bytes());
        fields_out.extend_from_slice(&0u16.to_be_bytes());
        field_refs.push(cp.field_ref(name, fname, fdesc));
    }

    let start_code = build_start(&mut cp, &field_refs);
    let mut init_code = vec![0x2a, 0xb7];
    init_code.extend_from_slice(&super_init.to_be_bytes());
    init_code.push(0xb1);

    let methods = [
        (0x0001u16, init_name, void_desc, 1u16, 1u16, init_code),
        (
            0x0004u16,
            start_name,
            void_desc,
            start_max_stack,
            start_max_locals,
            start_code,
        ),
        (0x0004u16, pause_name, void_desc, 0u16, 1u16, vec![0xb1]),
        (0x0004u16, destroy_name, bool_void, 0u16, 2u16, vec![0xb1]),
    ];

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
    out.extend_from_slice(&(static_fields.len() as u16).to_be_bytes());
    out.extend_from_slice(&fields_out);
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
        out.extend_from_slice(&code);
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
        let crc = kilox_vm::snapshot::crc32_ieee(data);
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

fn clock_spin_jar() -> Vec<u8> {
    let class = encode_midlet_class(
        "ClockSpinMidlet",
        &[("doneAt", "J"), ("finished", "I")],
        6,
        3,
        |cp, fields| {
            let ctm = cp.method_ref("java/lang/System", "currentTimeMillis", "()J");
            let yld = cp.method_ref("java/lang/Thread", "yield", "()V");
            let mut code = Vec::new();
            // 0: start = System.currentTimeMillis()
            code.push(0xb8);
            code.extend_from_slice(&ctm.to_be_bytes());
            code.push(0x40); // lstore_1
                             // 4: while (System.currentTimeMillis() - start < 50L) Thread.yield();
            code.push(0xb8);
            code.extend_from_slice(&ctm.to_be_bytes());
            code.extend_from_slice(&[0x1f, 0x65, 0x10, 50, 0x85, 0x94]);
            code.extend_from_slice(&[0x9c, 0x00, 0x09]); // ifge +9 -> pc 22
            code.push(0xb8);
            code.extend_from_slice(&yld.to_be_bytes());
            code.extend_from_slice(&[0xa7, 0xff, 0xf1]); // goto -15 -> pc 4
                                                         // 22: doneAt = System.currentTimeMillis(); finished = 1;
            code.push(0xb8);
            code.extend_from_slice(&ctm.to_be_bytes());
            code.push(0xb3);
            code.extend_from_slice(&fields[0].to_be_bytes());
            code.push(0x04);
            code.push(0xb3);
            code.extend_from_slice(&fields[1].to_be_bytes());
            code.push(0xb1);
            code
        },
    );
    stored_zip(&[("ClockSpinMidlet.class", &class)])
}

fn boot_to_start_app(jar: &[u8], class: &[u8], wall_ms: i64) -> MidletRuntime {
    let mut rt = MidletRuntime::new(jar, class, Surface::new(16, 16, 0).unwrap()).unwrap();
    rt.set_wall_clock_millis(wall_ms);
    assert_eq!(rt.run(2_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(rt.state(), Some(MidletState::Paused));
    rt.request_start().unwrap();
    rt
}

#[test]
fn clock_spin_yield_stops_early_preserves_50ms_wait_and_matches_off_mode() {
    let jar = clock_spin_jar();

    // 1. Opt-in mode stops early without skipping virtual time.
    let mut opt_in = boot_to_start_app(&jar, b"ClockSpinMidlet", 1_000);
    opt_in.set_stop_on_clock_spin(true);

    let steps_before = opt_in.session().scheduler().executed_steps();
    let stop = opt_in.run(50_000).unwrap();
    let steps_first = opt_in.session().scheduler().executed_steps() - steps_before;
    assert_eq!(stop, SchedulerRunStop::BudgetExhausted);
    assert!(opt_in.last_run_spin_yielded());
    assert!(
        steps_first < 500,
        "clock-spin loop should stop after a few yields, ran {steps_first} steps"
    );
    assert_eq!(
        opt_in.session().scheduler().static_field(b"finished", b"I"),
        Some(Value::Int(0))
    );

    // Advance 49 ms total: must still be waiting (no turbo).
    for delta_ms in [10u64, 10, 10, 10, 9] {
        let s0 = opt_in.session().scheduler().executed_steps();
        let stop = opt_in.drive(delta_ms * 1_000_000, 50_000).unwrap();
        let ran = opt_in.session().scheduler().executed_steps() - s0;
        assert_eq!(stop, SchedulerRunStop::BudgetExhausted);
        assert!(opt_in.last_run_spin_yielded());
        assert!(ran < 500, "spin slice ran too many steps: {ran}");
        assert_eq!(
            opt_in.session().scheduler().static_field(b"finished", b"I"),
            Some(Value::Int(0))
        );
    }

    // Snapshot restore must clear transient `last_run_spin_yielded` and perf counters.
    let pre_snap_stats = opt_in.execution_stats();
    assert!(pre_snap_stats.hot_burst_entries > 0);
    assert!(pre_snap_stats.hot_burst_steps > 0);
    assert!(pre_snap_stats.slow_steps > 0);
    assert!(pre_snap_stats.yield_count > 0);
    assert!(pre_snap_stats.spin_yield_early_stops >= 6);
    let snap = opt_in.save_snapshot().unwrap();
    let mut restored =
        MidletRuntime::new(&jar, b"ClockSpinMidlet", Surface::new(16, 16, 0).unwrap()).unwrap();
    restored.set_stop_on_clock_spin(true);
    restored.restore_snapshot(&snap).unwrap();
    assert!(!restored.last_run_spin_yielded());
    assert_eq!(restored.execution_stats(), Default::default());
    assert_eq!(restored.midp_perf_stats(), Default::default());

    // Final 1 ms reaches exact 50 ms virtual time and completes.
    let stop = opt_in.drive(1_000_000, 50_000).unwrap();
    assert_eq!(stop, SchedulerRunStop::Complete);
    assert!(!opt_in.last_run_spin_yielded());
    assert_eq!(
        opt_in.session().scheduler().static_field(b"finished", b"I"),
        Some(Value::Int(1))
    );
    assert_eq!(
        opt_in.session().scheduler().static_field(b"doneAt", b"J"),
        Some(Value::Long(1_050))
    );
    assert_eq!(opt_in.session().timeline().now_nanos(), 50_000_000);

    // 2. Default mode (`stop_on_clock_spin = false`) runs full budgets and is 100% bit-for-bit deterministic.
    let run_off = || {
        let mut rt = boot_to_start_app(&jar, b"ClockSpinMidlet", 1_000);
        let s0 = rt.session().scheduler().executed_steps();
        assert_eq!(rt.run(2_000).unwrap(), SchedulerRunStop::BudgetExhausted);
        assert!(!rt.last_run_spin_yielded());
        assert_eq!(rt.session().scheduler().executed_steps() - s0, 2_000);
        for delta_ms in [10u64, 10, 10, 10, 9] {
            assert_eq!(
                rt.drive(delta_ms * 1_000_000, 2_000).unwrap(),
                SchedulerRunStop::BudgetExhausted
            );
            assert!(!rt.last_run_spin_yielded());
        }
        assert_eq!(
            rt.drive(1_000_000, 2_000).unwrap(),
            SchedulerRunStop::Complete
        );
        assert!(!rt.last_run_spin_yielded());
        assert_eq!(
            rt.session().scheduler().static_field(b"doneAt", b"J"),
            Some(Value::Long(1_050))
        );
        assert_eq!(
            rt.session().scheduler().static_field(b"finished", b"I"),
            Some(Value::Int(1))
        );
        rt.save_snapshot().unwrap()
    };
    let snap_off_a = run_off();
    let snap_off_b = run_off();
    assert_eq!(snap_off_a, snap_off_b);
}

#[test]
fn cooperative_work_loop_without_clock_read_does_not_false_positive() {
    let class = encode_midlet_class("WorkYieldMidlet", &[("result", "I")], 3, 3, |cp, fields| {
        let yld = cp.method_ref("java/lang/Thread", "yield", "()V");
        let mut code = vec![0x03, 0x3c, 0x03, 0x3d]; // sum = 0; i = 0;
                                                     // 4: while (i < 20) { sum += i; Thread.yield(); i++; }
        code.extend_from_slice(&[0x1c, 0x10, 20, 0xa2, 0x00, 0x10]);
        code.extend_from_slice(&[0x1b, 0x1c, 0x60, 0x3c]);
        code.push(0xb8);
        code.extend_from_slice(&yld.to_be_bytes());
        code.extend_from_slice(&[0x84, 0x02, 0x01]);
        code.extend_from_slice(&[0xa7, 0xff, 0xf0]);
        // 23: result = sum; return;
        code.push(0x1b);
        code.push(0xb3);
        code.extend_from_slice(&fields[0].to_be_bytes());
        code.push(0xb1);
        code
    });
    let jar = stored_zip(&[("WorkYieldMidlet.class", &class)]);
    let mut rt = boot_to_start_app(&jar, b"WorkYieldMidlet", 1_000);
    rt.set_stop_on_clock_spin(true);

    let stop = rt.run(10_000).unwrap();
    assert_eq!(stop, SchedulerRunStop::Complete);
    assert!(!rt.last_run_spin_yielded());
    assert_eq!(
        rt.session().scheduler().static_field(b"result", b"I"),
        Some(Value::Int(190))
    );
}

#[test]
fn native_call_polling_loop_with_clock_read_does_not_false_positive() {
    let class = encode_midlet_class("NativePollMidlet", &[("count", "I")], 4, 2, |cp, fields| {
        let ctm = cp.method_ref("java/lang/System", "currentTimeMillis", "()J");
        let get_rt = cp.method_ref("java/lang/Runtime", "getRuntime", "()Ljava/lang/Runtime;");
        let free_mem = cp.method_ref("java/lang/Runtime", "freeMemory", "()J");
        let yld = cp.method_ref("java/lang/Thread", "yield", "()V");
        let mut code = vec![0x03, 0x3c]; // i = 0;
                                         // 2: while (i < 10) { ctm(); Runtime.getRuntime().freeMemory(); Thread.yield(); i++; }
        code.extend_from_slice(&[0x1b, 0x10, 10, 0xa2, 0x00, 0x17]);
        code.push(0xb8);
        code.extend_from_slice(&ctm.to_be_bytes());
        code.push(0x58); // pop2
        code.push(0xb8);
        code.extend_from_slice(&get_rt.to_be_bytes());
        code.push(0xb6);
        code.extend_from_slice(&free_mem.to_be_bytes());
        code.push(0x58); // pop2
        code.push(0xb8);
        code.extend_from_slice(&yld.to_be_bytes());
        code.extend_from_slice(&[0x84, 0x01, 0x01]);
        code.extend_from_slice(&[0xa7, 0xff, 0xe9]);
        // 28: count = i; return;
        code.push(0x1b);
        code.push(0xb3);
        code.extend_from_slice(&fields[0].to_be_bytes());
        code.push(0xb1);
        code
    });
    let jar = stored_zip(&[("NativePollMidlet.class", &class)]);
    let mut rt = boot_to_start_app(&jar, b"NativePollMidlet", 1_000);
    rt.set_stop_on_clock_spin(true);

    let stop = rt.run(50_000).unwrap();
    assert_eq!(stop, SchedulerRunStop::Complete);
    assert!(!rt.last_run_spin_yielded());
    assert_eq!(
        rt.session().scheduler().static_field(b"count", b"I"),
        Some(Value::Int(10))
    );
}
