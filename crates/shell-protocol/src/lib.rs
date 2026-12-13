// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The bindings of `fluo_shell_v1`, the private protocol between the
//! compositor and the shell (`protocols/fluo-shell-v1.xml`). The compositor
//! uses the `server` side, and the shell the `client` side.
//!
//! See docs/architecture/shell-link.md.

#![allow(dead_code, non_camel_case_types, unused_unsafe, unused_variables)]
#![allow(non_upper_case_globals, non_snake_case, unused_imports)]
#![allow(missing_docs, clippy::all)]

// The macros below do not tell Cargo to build again when the protocol changes
const _: &str = include_str!("../../../protocols/fluo-shell-v1.xml");

#[cfg(feature = "client")]
pub mod client {
    //! The shell's side
    use wayland_client;
    use wayland_client::protocol::*;

    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("../../protocols/fluo-shell-v1.xml");
    }
    use self::__interfaces::*;

    wayland_scanner::generate_client_code!("../../protocols/fluo-shell-v1.xml");
}

#[cfg(feature = "server")]
pub mod server {
    //! The compositor's side
    use wayland_server;
    use wayland_server::protocol::*;

    pub mod __interfaces {
        use wayland_server::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("../../protocols/fluo-shell-v1.xml");
    }
    use self::__interfaces::*;

    wayland_scanner::generate_server_code!("../../protocols/fluo-shell-v1.xml");
}
