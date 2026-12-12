//! A standalone DLNA relay (proof of concept, `docs/dlna-relay.md`): a UPnP control
//! point that watches one renderer, the master, and later drives others to play the
//! same. GStreamer-free, and without Snapcast.
//!
//! [`master`] finds renderers and watches the master, [`lastchange`] reads its events,
//! [`discovery`] finds renderers again (new ones, restarted ones), [`infer`] deduces the commands it was given (step 1 of the plan), and [`follower`]
//! gives them to the followers by gmrender's relay's rules (steps 2 and 3), through
//! [`renderer`].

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
