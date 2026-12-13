// SPDX-License-Identifier: GPL-3.0-only
//! Regression tests for runtime `getstatic` resolution of MIDP 2.0/2.1 integer constants.

use kilox::execution::{IntMachine, IntProgram, PrepareErrorKind, ReferenceProgramError};

struct ClassWriter {
    cp: Vec<Vec<u8>>,
}

impl ClassWriter {
    fn new() -> Self {
        Self { cp: Vec::new() }
    }

    fn push_cp(&mut self, entry: Vec<u8>) -> u16 {
        self.cp.push(entry);
        self.cp.len() as u16
    }

    fn utf8(&mut self, bytes: &[u8]) -> u16 {
        let mut entry = Vec::with_capacity(3 + bytes.len());
        entry.push(1);
        entry.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
        entry.extend_from_slice(bytes);
        self.push_cp(entry)
    }

    fn class(&mut self, name: &[u8]) -> u16 {
        let idx = self.utf8(name);
        let mut entry = Vec::with_capacity(3);
        entry.push(7);
        entry.extend_from_slice(&idx.to_be_bytes());
        self.push_cp(entry)
    }

    fn name_and_type(&mut self, name: &[u8], desc: &[u8]) -> u16 {
        let n = self.utf8(name);
        let d = self.utf8(desc);
        let mut entry = Vec::with_capacity(5);
        entry.push(12);
        entry.extend_from_slice(&n.to_be_bytes());
        entry.extend_from_slice(&d.to_be_bytes());
        self.push_cp(entry)
    }

    fn fieldref(&mut self, owner: &[u8], name: &[u8], desc: &[u8]) -> u16 {
        let c = self.class(owner);
        let nt = self.name_and_type(name, desc);
        let mut entry = Vec::with_capacity(5);
        entry.push(9);
        entry.extend_from_slice(&c.to_be_bytes());
        entry.extend_from_slice(&nt.to_be_bytes());
        self.push_cp(entry)
    }

    fn int_const(&mut self, value: i32) -> u16 {
        let mut entry = Vec::with_capacity(5);
        entry.push(3);
        entry.extend_from_slice(&value.to_be_bytes());
        self.push_cp(entry)
    }

    fn finish(
        mut self,
        this_name: &[u8],
        super_name: &[u8],
        static_int_fields: &[(&[u8], i32)],
        method_name: &[u8],
        code: &[u8],
        max_stack: u16,
    ) -> Vec<u8> {
        let this_idx = self.class(this_name);
        let super_idx = self.class(super_name);
        let code_attr = self.utf8(b"Code");
        let const_val_attr = self.utf8(b"ConstantValue");
        let int_desc = self.utf8(b"I");
        let m_name = self.utf8(method_name);
        let m_desc = self.utf8(b"()I");

        let mut encoded_fields = Vec::new();
        for &(fname, fval) in static_int_fields {
            let fn_idx = self.utf8(fname);
            let cv_idx = self.int_const(fval);
            encoded_fields.push((fn_idx, cv_idx));
        }

        let mut out = Vec::new();
        out.extend_from_slice(&0xCAFE_BABEu32.to_be_bytes());
        out.extend_from_slice(&0u16.to_be_bytes());
        out.extend_from_slice(&48u16.to_be_bytes());
        out.extend_from_slice(&((self.cp.len() + 1) as u16).to_be_bytes());
        for entry in &self.cp {
            out.extend_from_slice(entry);
        }
        // access_flags = ACC_PUBLIC | ACC_SUPER
        out.extend_from_slice(&0x0021u16.to_be_bytes());
        out.extend_from_slice(&this_idx.to_be_bytes());
        out.extend_from_slice(&super_idx.to_be_bytes());
        out.extend_from_slice(&0u16.to_be_bytes()); // interfaces

        // fields
        out.extend_from_slice(&(encoded_fields.len() as u16).to_be_bytes());
        for (fn_idx, cv_idx) in encoded_fields {
            // ACC_PUBLIC | ACC_STATIC | ACC_FINAL
            out.extend_from_slice(&0x0019u16.to_be_bytes());
            out.extend_from_slice(&fn_idx.to_be_bytes());
            out.extend_from_slice(&int_desc.to_be_bytes());
            out.extend_from_slice(&1u16.to_be_bytes()); // 1 attribute: ConstantValue
            out.extend_from_slice(&const_val_attr.to_be_bytes());
            out.extend_from_slice(&2u32.to_be_bytes());
            out.extend_from_slice(&cv_idx.to_be_bytes());
        }

        // 1 method: public static int <method_name>()
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&0x0009u16.to_be_bytes());
        out.extend_from_slice(&m_name.to_be_bytes());
        out.extend_from_slice(&m_desc.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes()); // 1 attribute: Code
        let code_attr_len = 12 + code.len() as u32;
        out.extend_from_slice(&code_attr.to_be_bytes());
        out.extend_from_slice(&code_attr_len.to_be_bytes());
        out.extend_from_slice(&max_stack.to_be_bytes());
        out.extend_from_slice(&0u16.to_be_bytes()); // max_locals
        out.extend_from_slice(&(code.len() as u32).to_be_bytes());
        out.extend_from_slice(code);
        out.extend_from_slice(&0u16.to_be_bytes()); // exception_table_length
        out.extend_from_slice(&0u16.to_be_bytes()); // code attributes

        out.extend_from_slice(&0u16.to_be_bytes()); // class attributes
        out
    }
}

fn sum_getstatic_class(
    name: &[u8],
    super_name: &[u8],
    fields: &[(&[u8], i32)],
    refs: &[(&[u8], &[u8])],
) -> Vec<u8> {
    let mut writer = ClassWriter::new();
    let mut code = Vec::new();
    for (i, &(owner, field)) in refs.iter().enumerate() {
        let idx = writer.fieldref(owner, field, b"I");
        code.push(0xB2); // getstatic
        code.extend_from_slice(&idx.to_be_bytes());
        if i > 0 {
            code.push(0x60); // iadd
        }
    }
    code.push(0xAC); // ireturn
    writer.finish(name, super_name, fields, b"sum", &code, 4)
}

#[test]
fn direct_getstatic_resolves_all_midp2_builtin_integer_constant_families() {
    let refs: &[(&[u8], &[u8])] = &[
        (
            b"javax/microedition/lcdui/Display",
            b"COLOR_HIGHLIGHTED_BORDER",
        ), // 5
        (b"javax/microedition/lcdui/Display", b"ALERT"), // 3
        (b"javax/microedition/lcdui/Canvas", b"FIRE"),   // 8
        (b"javax/microedition/lcdui/Canvas", b"KEY_POUND"), // 35
        (b"javax/microedition/lcdui/game/GameCanvas", b"FIRE_PRESSED"), // 256
        (b"javax/microedition/lcdui/Graphics", b"BASELINE"), // 64
        (b"javax/microedition/lcdui/Graphics", b"DOTTED"), // 1
        (b"javax/microedition/lcdui/Item", b"LAYOUT_2"), // 16384
        (b"javax/microedition/lcdui/Item", b"BUTTON"),   // 2
        (b"javax/microedition/lcdui/Command", b"EXIT"),  // 7
        (b"javax/microedition/rms/RecordStore", b"AUTHMODE_ANY"), // 1
        (b"javax/microedition/io/Connector", b"READ_WRITE"), // 3
        (b"javax/microedition/io/HttpConnection", b"HTTP_NOT_FOUND"), // 404
        (b"javax/microedition/io/HttpConnection", b"HTTP_VERSION"), // 505
    ];
    let expected = 5 + 3 + 8 + 35 + 256 + 64 + 1 + 16384 + 2 + 7 + 1 + 3 + 404 + 505;
    let class = sum_getstatic_class(b"DirectMidpConstants", b"java/lang/Object", &[], refs);

    let program = IntProgram::prepare_class_bundle_from_bytes_with_classlibs(
        &[class.as_slice()],
        b"DirectMidpConstants",
        b"sum",
        b"()I",
        &super::midp_fixture_bundles(),
    )
    .expect("direct MIDP getstatic constants should prepare cleanly");
    let mut vm = IntMachine::new(program);
    assert_eq!(vm.run(1_000), Some(expected));
}

#[test]
fn inherited_getstatic_resolves_superclass_constants_while_preserving_subclass_shadowing() {
    // Subclass of Command in strict mode: inherits Command.EXIT (7) while shadowing Command.OK (4 -> 77).
    let class = sum_getstatic_class(
        b"ShadowingCommand",
        b"javax/microedition/lcdui/Command",
        &[(b"OK", 77)],
        &[
            (b"ShadowingCommand", b"EXIT"), // inherited Command.EXIT == 7
            (b"ShadowingCommand", b"OK"),   // shadowed by subclass == 77
        ],
    );
    let program = IntProgram::prepare_class_bundle_from_bytes_with_classlibs(
        &[class.as_slice()],
        b"ShadowingCommand",
        b"sum",
        b"()I",
        &super::midp_fixture_bundles(),
    )
    .expect("inherited constant and subclass shadow should prepare cleanly");
    let mut vm = IntMachine::new(program);
    assert_eq!(vm.run(1_000), Some(7 + 77));

    // Inherited putstatic against Command.EXIT via subclass must still be rejected.
    let mut w = ClassWriter::new();
    let exit_ref = w.fieldref(b"ShadowingCommand", b"EXIT", b"I");
    let mut put_code = vec![0x03, 0xB3]; // iconst_0; putstatic
    put_code.extend_from_slice(&exit_ref.to_be_bytes());
    put_code.extend_from_slice(&[0x03, 0xAC]); // iconst_0; ireturn
    let bad_put = w.finish(
        b"ShadowingCommand",
        b"javax/microedition/lcdui/Command",
        &[],
        b"run",
        &put_code,
        2,
    );
    let err = IntProgram::prepare_class_bundle_from_bytes_with_classlibs(
        &[bad_put.as_slice()],
        b"ShadowingCommand",
        b"run",
        b"()I",
        &super::midp_fixture_bundles(),
    )
    .expect_err("inherited putstatic to final MIDP constant must fail");
    assert!(
        matches!(
            err,
            ReferenceProgramError::Prepare(ref p)
                if p.kind == PrepareErrorKind::InvalidFieldReference
        ),
        "unexpected error: {err:?}"
    );
}

#[test]
fn putstatic_and_unknown_midp_constants_are_rejected_in_strict_mode() {
    // putstatic against Canvas.FIRE must fail with InvalidFieldReference.
    let mut w = ClassWriter::new();
    let fire = w.fieldref(b"javax/microedition/lcdui/Canvas", b"FIRE", b"I");
    let mut put_code = vec![0x03]; // iconst_0
    put_code.push(0xB3); // putstatic
    put_code.extend_from_slice(&fire.to_be_bytes());
    put_code.push(0x03); // iconst_0
    put_code.push(0xAC); // ireturn
    let bad_put = w.finish(
        b"BadPutCanvasConst",
        b"java/lang/Object",
        &[],
        b"run",
        &put_code,
        2,
    );

    let err = IntProgram::prepare_class_bundle_from_bytes_with_classlibs(
        &[bad_put.as_slice()],
        b"BadPutCanvasConst",
        b"run",
        b"()I",
        &super::midp_fixture_bundles(),
    )
    .expect_err("putstatic to final MIDP constant must fail");
    assert!(
        matches!(
            err,
            ReferenceProgramError::Prepare(ref p)
                if p.kind == PrepareErrorKind::InvalidFieldReference
        ),
        "unexpected error: {err:?}"
    );

    // getstatic against nonexistent Canvas.NO_SUCH_CONST must fail with UnresolvedField.
    let unknown = sum_getstatic_class(
        b"UnknownCanvasConst",
        b"java/lang/Object",
        &[],
        &[(b"javax/microedition/lcdui/Canvas", b"NO_SUCH_CONST")],
    );
    let err = IntProgram::prepare_class_bundle_from_bytes_with_classlibs(
        &[unknown.as_slice()],
        b"UnknownCanvasConst",
        b"sum",
        b"()I",
        &super::midp_fixture_bundles(),
    )
    .expect_err("unknown constant must fail in strict mode");
    assert!(
        matches!(
            err,
            ReferenceProgramError::Prepare(ref p)
                if p.kind == PrepareErrorKind::UnresolvedField
                    || p.kind == PrepareErrorKind::InvalidFieldReference
        ),
        "unexpected error: {err:?}"
    );
}
