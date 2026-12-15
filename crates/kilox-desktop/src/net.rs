// SPDX-License-Identifier: GPL-3.0-only
//! Opt-in desktop network adapters (`http://` and `socket://`) over `std::net`.
//!
//! Networking is disabled by default; hosts must explicitly opt in via
//! `--allow-network` (CLI) or the per-game / default profile setting (GUI).

mod http;
mod socket;
#[cfg(test)]
mod tests;

use kilox::session::MidletRuntime;

pub use http::DesktopHttpTransport;
pub use socket::DesktopSocketTransport;

/// Attaches the desktop HTTP and socket transports to `runtime` when opted in.
pub fn attach_if_allowed(runtime: &mut MidletRuntime, allow_network: bool) {
    if allow_network {
        runtime.set_http_transport(DesktopHttpTransport::new());
        runtime.set_socket_transport(DesktopSocketTransport::new());
    }
}
