//! A standalone DLNA relay (proof of concept, `docs/dlna-relay.md`): a UPnP control
//! point that watches one renderer, the master, and later drives others to play the
//! same. GStreamer-free, and without Snapcast.
//!
//! Step 1 of the plan, observing: [`master`] finds renderers and watches the master,
//! [`lastchange`] reads its events, [`infer`] deduces the commands it was given.

pub mod infer;
pub mod lastchange;
pub mod master;
pub mod time;

/// The version of this program.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
