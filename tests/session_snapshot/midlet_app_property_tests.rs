// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    session::{MidletRuntime, MidletState},
    surface::Surface,
};
use std::{io::Write, sync::OnceLock};

const MANIFEST: &[u8] = b"Manifest-Version: 1.0\n\
MIDlet-Name: App Property Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.0\n\
MIDlet-1: Properties, , apppropertyprobe.AppPropertyMidlet\n\
Game-Title: manifest title\n\
Manifest-Only: manifest fallback\n\
Case-Property: manifest case\n\n";

fn suite() -> &'static [u8] {
    static SUITE: OnceLock<Vec<u8>> = OnceLock::new();
    SUITE.get_or_init(|| {
        let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
        for (name, bytes) in [
            ("META-INF/MANIFEST.MF", MANIFEST),
            (
                "apppropertyprobe/AppPropertyMidlet.class",
                include_bytes!("../fixtures/compiled/AppPropertyMidlet.class").as_slice(),
            ),
        ] {
            let (entry, config) = archive.new_file(name).start().unwrap();
            let mut writer = config.wrap(entry);
            writer.write_all(bytes).unwrap();
            let (entry, descriptor) = writer.finish().unwrap();
            entry.finish(descriptor).unwrap();
        }
        archive.finish().unwrap()
    })
}

fn jad(title: &str) -> Vec<u8> {
    format!(
        "MIDlet-Name: App Property Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MIDlet-Jar-URL: app-property.jar\n\
MIDlet-Jar-Size: {}\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.0\n\
MIDlet-1: Properties, , apppropertyprobe.AppPropertyMidlet\n\
Game-Title: {title}\n\
case-property: descriptor lower\n",
        suite().len()
    )
    .into_bytes()
}

fn runtime(descriptor: &[u8]) -> MidletRuntime {
    MidletRuntime::new_from_package(
        suite(),
        Some(descriptor),
        1,
        Surface::new(1, 1, 0xff00_0000).unwrap(),
    )
    .unwrap()
}

fn start(vm: &mut MidletRuntime) {
    vm.run(2_000).unwrap();
    vm.request_start().unwrap();
    vm.run(2_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
}

fn checks(vm: &MidletRuntime) -> i32 {
    let receiver = vm.session().scheduler().launch_receiver().unwrap();
    match vm
        .session()
        .scheduler()
        .instance_field(receiver, b"checks", b"I")
    {
        Some(kilox::execution::Value::Int(value)) => value,
        value => panic!("unexpected check field: {value:?}"),
    }
}

#[test]
fn untrusted_midlet_properties_override_fallback_and_match_case() {
    let mut source = runtime(&jad("descriptor title"));
    start(&mut source);
    assert_eq!(checks(&source), 8);

    let mut changed_descriptor = runtime(&jad("changed title"));
    start(&mut changed_descriptor);
    assert_eq!(checks(&changed_descriptor), 6);
}
