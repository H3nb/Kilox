// SPDX-License-Identifier: GPL-3.0-only

fn main() {
    // Rust std registers pthread_key TLS destructors inside the cdylib.
    // On Android (Bionic), RetroArch unloads cores via dlclose(), which would
    // unmap the destructor code before pthread_exit() runs pthread_key_clean_all().
    // Marking DF_1_NODELETE keeps the core mapped safely across dlclose().
    if std::env::var_os("CARGO_CFG_TARGET_OS").as_deref() == Some(std::ffi::OsStr::new("android")) {
        println!("cargo:rustc-cdylib-link-arg=-Wl,-z,nodelete");
    }
    println!("cargo:rerun-if-changed=build.rs");
}
