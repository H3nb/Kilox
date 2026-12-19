## Summary

<!-- Briefly describe what this PR changes and why. -->

## Primary Specification / Evidence

<!-- Link to relevant JVMS / CLDC / MIDP / JSR / vendor docs, if applicable. -->

## Verification

- [ ] `python tools/build_classlib.py --check` (if `classlib/` was modified)
- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --locked --workspace --all-targets -- -D warnings`
- [ ] `cargo check --locked --target wasm32-unknown-unknown -p kilox-ffi --no-default-features`
- [ ] `cargo check --locked --target aarch64-linux-android -p kilox-ffi -p kilox-libretro`
- [ ] `cargo test --locked --workspace --no-fail-fast`

## Clean-Room & Licensing Checklist

- [ ] All authored code is original clean-room work under the applicable component license (no code derived from other Java ME emulators).
- [ ] No copyrighted ROMs/JARs, proprietary JDK/SDK binaries, or secrets are included.
- [ ] Core crates preserve `#![forbid(unsafe_code)]`, zero OS handles, and deterministic virtual time.
