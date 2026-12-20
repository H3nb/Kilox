# Native language probes

These standalone consumers exercise the preview [C ABI](../../crates/kilox-cabi/include/kilox.h).
For C11 and C++17 package examples see the [SDK guide](../../docs/native-sdk.md).
The [SDK5B runner](../../tools/test_sdk_hosts.py) uses the clean-room
[launch counter](../../tests/fixtures/java/AndroidEmbeddingMidlet.java) and a
temporary directory per feature variant. It does not install an application.

## Windows x64

Use Python 3.11+, MSVC x64 build tools, [Swift for Windows](https://www.swift.org/install/windows/)
and the 64-bit Windows .NET Framework compiler. From the repository root run

```sh
python tools/test_sdk_hosts.py --packages target/sdk5a/REVISION
```

Replace REVISION with the directory containing the trusted default and minimal
SDK5A ZIPs. Omit the package option to build fresh Windows DLLs with Cargo.
Use `--host csharp` or `--host swift` for one language. The default runs
[C#](KiloxHost.cs) and [Swift](main.swift) alternately in four processes per
variant. The first pair requests ABI 1.0. With the 1.1 SDK the second pair also checks the Canvas view. All calls stay on the owner thread. Swift imports the staged header
through a [Clang module map](module.modulemap). C# uses sequential structs,
pointer-sized lengths and explicit C calling conventions. Both copy RMS bytes
before releasing blobs and finish reading each frame before the next engine call.

A passing run proves creation, expected feature bits, 240×320 ARGB samples,
key and touch responses, nonzero stereo PCM, MIDlet and emulation pause/resume,
RMS reload and teardown. A truncated replacement must leave the imported counter
intact. Each new process checks the guest's counter pixel before updating the
same RMS file. The probes depend on this fixture completing transitions in a
single tick. General applications need to handle budgeted transitions.

## Apple ARM64

Install the [Rust iOS targets](https://doc.rust-lang.org/stable/rustc/platform-support/apple-ios.html)
and matching LLVM tools. On Windows the following PowerShell checks archives
without any Apple SDK.

```powershell
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
rustup component add llvm-tools-preview
$bin = "$(rustc --print sysroot)\lib\rustlib\x86_64-pc-windows-msvc\bin"
python tools/test_sdk_hosts.py --host ios --llvm-bin $bin
```

On Apple silicon with full Xcode selected and both Rust targets installed,
boot an ARM64 iOS 16+ simulator and supply its actual UDID.

```sh
xcrun simctl list devices booted
python tools/test_sdk_hosts.py --host ios --simulator UDID
```

The macOS path attempts Swift linkage for device and simulator separately.
Only the simulator command attempts execution through simctl. Omitting the
UDID skips execution. This is a headless probe of the engine's lifecycle,
framebuffer and PCM buffers. OS application backgrounding, display presentation,
speaker playback, signing and physical iPhone deployment require separate tests.

## Qualification boundary

Windows x64 passed with Swift 6.4.4 and C# compiler 14.8.10001.0 using the
SDK5A DLLs from revision 764a98dc02db. Rust 1.99.1 produced default and minimal
ARM64 static libraries for device and simulator. LLVM checked their CPU,
platform tags and exported ABI names. Xcode linking and iOS execution have
not been verified. No console is qualified by these tests.
