# Security Policy

## Scope

Kilox executes **untrusted guest inputs** (`.jar` archives, `.jad` descriptors, `.class` bytecode, PNG/JPEG/GIF images, MBAC/MTRA 3D assets, audio streams, and binary save-state snapshots). Security-relevant issues include:

- Panics, integer overflows, or out-of-bounds failures triggered by untrusted guest files or snapshots.
- Resource-exhaustion / denial-of-service bypasses of configured archive, heap, surface, audio, or verifier limits.
- Sandbox escapes across host boundaries (`RecordStorage`, `HttpTransport`, `PlatformRequestPolicy`, JNI / Libretro FFI boundaries).
- Memory safety violations inside `unsafe` FFI/JNI blocks in `kilox-android` or `kilox-libretro`.

## Supported Versions

Kilox is currently pre-1.0 (`0.1.0`). Security fixes are applied to the latest `main` and `dev` branches.

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, report vulnerabilities privately via **GitHub Security Advisories** (`Security` → `Advisories` → `Report a vulnerability` on this repository).

Please include:

1. A clear description of the vulnerability and impact.
2. Affected crate(s), commit SHA, and target platform.
3. A minimal, clean-room reproduction case (never attach copyrighted third-party JARs).

We aim to acknowledge reports within 7 days and coordinate a fix before public disclosure.
