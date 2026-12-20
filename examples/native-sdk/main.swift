// SPDX-License-Identifier: MIT
import CKilox
import Foundation

// This fixture completes startup and each AMS transition within one tick.
func ok(_ status: KiloxStatus, line: UInt = #line) {
    precondition(status == KILOX_OK, "Kilox status \(status) at line \(line)")
}

func tick(_ engine: OpaquePointer) -> KiloxStep {
    var step = KiloxStep()
    step.struct_size = UInt32(MemoryLayout<KiloxStep>.stride)
    ok(kilox_engine_advance(engine, 16_666_667, &step, nil))
    return step
}

func pixel(_ engine: OpaquePointer, _ x: Int, _ y: Int, _ expected: UInt32) {
    var frame = KiloxFrame()
    frame.struct_size = UInt32(MemoryLayout<KiloxFrame>.stride)
    ok(kilox_engine_frame(engine, &frame))
    precondition(frame.width == 240 && frame.height == 320 && frame.stride_pixels == 240)
    precondition(frame.pixel_count == 76800 && frame.pixels?[240 * y + x] == expected)
}

func tone(_ engine: OpaquePointer) {
    var audio: OpaquePointer?
    ok(kilox_engine_take_audio(engine, &audio))
    defer {
        ok(kilox_audio_destroy(&audio))
        precondition(audio == nil)
    }
    var pcm = [Int16](repeating: 0, count: 2048)
    pcm.withUnsafeMutableBufferPointer {
        ok(kilox_audio_pull(audio, $0.baseAddress, $0.count / 2))
    }
    precondition(pcm.contains { $0 != 0 }, "Silent tone")
}

func persist(_ engine: OpaquePointer, to url: URL) throws {
    var blob: OpaquePointer?
    ok(kilox_engine_export_rms(engine, &blob, nil))
    defer { ok(kilox_blob_destroy(&blob)) }
    var bytes: UnsafePointer<UInt8>?
    var count = 0
    ok(kilox_blob_view(blob, &bytes, &count))
    guard let bytes, count > 0 else { fatalError("Empty RMS") }
    try Data(bytes: bytes, count: count).write(to: url, options: .atomic)
}

func exercise(directory: URL, features: UInt32, launch: UInt32) throws {
    precondition(kilox_abi_version() >> 16 == KILOX_ABI_VERSION >> 16)
    let jar = try Data(contentsOf: directory.appendingPathComponent("fixture.jar"))
    let records = directory.appendingPathComponent("records.rms")
    var cfg = KiloxConfig()
    cfg.struct_size = UInt32(MemoryLayout<KiloxConfig>.stride)
    cfg.width = 240
    cfg.height = 320
    cfg.midlet_number = 1
    let required: UInt32 = launch <= 2 ? 0x00010000 : KILOX_ABI_VERSION
    var owner: OpaquePointer?
    jar.withUnsafeBytes { raw in
        ok(kilox_engine_create(required, &cfg, raw.bindMemory(to: UInt8.self).baseAddress,
                               raw.count, nil, 0, &owner, nil))
    }
    guard let engine = owner else { fatalError("Missing handle") }
    defer {
        ok(kilox_engine_destroy(&owner))
        precondition(owner == nil)
    }
    var rate: UInt32 = 0
    var actual: UInt32 = 0
    var digest = [UInt8](repeating: 0, count: 32)
    digest.withUnsafeMutableBufferPointer {
        ok(kilox_engine_info(engine, &rate, &actual, $0.baseAddress, $0.count))
    }
    precondition(rate == 44100 && actual == features)
    if launch > 1 {
        let rms = try Data(contentsOf: records)
        rms.withUnsafeBytes { raw in
            let bytes = raw.bindMemory(to: UInt8.self)
            ok(kilox_engine_import_rms(engine, bytes.baseAddress, bytes.count, nil))
            let truncated = kilox_engine_import_rms(engine, bytes.baseAddress, bytes.count - 1, nil)
            precondition(truncated != KILOX_OK, "Truncated RMS accepted")
        }
    }
    let first = tick(engine)
    #if KILOX_V11
    if required >= 0x00010001 {
        var screen = KiloxScreen()
        screen.struct_size = UInt32(MemoryLayout<KiloxScreen>.stride)
        var view: OpaquePointer?
        ok(kilox_engine_ui(engine, &view, &screen))
        precondition(screen.kind == KILOX_UI_CANVAS)
        ok(kilox_ui_destroy(&view))
        var batch: OpaquePointer?
        var count = 0
        ok(kilox_engine_drain_events(engine, &batch, &count))
        precondition(count == 0)
        ok(kilox_events_destroy(&batch))
    }
    #endif
    precondition(first.state == KILOX_STATE_ACTIVE && first.flags & KILOX_STEP_BOOTING == 0)
    pixel(engine, 130, 20, 0xff902000 | launch)
    pixel(engine, 20, 100, 0xff193049)
    tone(engine)
    ok(kilox_engine_key(engine, 53, KILOX_KEY_PRESS))
    ok(kilox_engine_key(engine, 53, KILOX_KEY_RELEASE))
    ok(kilox_engine_pointer(engine, 0, 120, 160, KILOX_POINTER_PRESS))
    ok(kilox_engine_pointer(engine, 0, 120, 160, KILOX_POINTER_RELEASE))
    _ = tick(engine)
    pixel(engine, 20, 100, 0xffeabe33)
    pixel(engine, 130, 100, 0xff43c780)
    ok(kilox_engine_control(engine, KILOX_CONTROL_MIDLET_PAUSE, nil))
    precondition(tick(engine).state == KILOX_STATE_PAUSED)
    ok(kilox_engine_control(engine, KILOX_CONTROL_PAUSE, nil))
    precondition(tick(engine).execution == KILOX_RUN_PAUSED)
    try persist(engine, to: records)
    ok(kilox_engine_control(engine, KILOX_CONTROL_RESUME, nil))
    ok(kilox_engine_control(engine, KILOX_CONTROL_MIDLET_START, nil))
    precondition(tick(engine).state == KILOX_STATE_ACTIVE)
    pixel(engine, 20, 180, 0xffc760cb)
    ok(kilox_engine_control(engine, KILOX_CONTROL_FORCE_DESTROY, nil))
    precondition(tick(engine).flags & KILOX_STEP_FINISHED != 0)
}

let args = CommandLine.arguments
guard args.count == 4, let features = UInt32(args[2]), let launch = UInt32(args[3])
else { fatalError("Expected directory, feature bits and launch number") }
try exercise(directory: URL(fileURLWithPath: args[1], isDirectory: true),
             features: features, launch: launch)
print("PASS Swift features=\(features) launch=\(launch)")
