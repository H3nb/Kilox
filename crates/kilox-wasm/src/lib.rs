// SPDX-License-Identifier: MPL-2.0
//! Private Web Worker bindings for the Kilox web SDK.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn build_id() -> String {
    option_env!("KILOX_WEB_ID").unwrap_or("development").into()
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn features() -> u8 {
    u8::from(cfg!(feature = "aac")) | (u8::from(cfg!(feature = "default-soundfont")) << 1)
}

#[cfg(target_arch = "wasm32")]
mod session;
#[cfg(target_arch = "wasm32")]
mod ui;
mod video;
