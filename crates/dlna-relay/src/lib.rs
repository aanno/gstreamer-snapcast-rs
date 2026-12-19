//! A standalone DLNA relay (`docs/dlna/dlna-relay.md`): a UPnP control point that watches
//! one renderer, the master, and drives others, the followers, to play the same.
//! GStreamer-free, and without Snapcast (it uses Snapcast sessions when the renderers
//! play them).
//!
//! [`master`] finds renderers and watches the master, [`lastchange`] reads its events,
//! [`discovery`] finds renderers again (new ones, restarted ones), [`infer`] deduces
//! the commands it was given, and [`follower`] gives them to the followers by
//! gmrender's relay's rules, through [`renderer`].

pub mod discovery;
pub mod follower;
pub mod group;
pub mod infer;
pub mod item;
pub mod lastchange;
pub mod master;
pub mod renderer;
pub mod time;

/// The version of this program.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
