// SPDX-License-Identifier: GPL-3.0-only
//! Transfer logic for Flexwormhole.
//!
//! Milestone 2 ports the magic-wormhole send/receive code from
//! wormhole-app/wormhole (GPL-3.0-or-later) into this crate. Until then it
//! only carries the version shown in the UI.

/// Version of this crate, shown in the UI.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
