//! A call's connection to the other end, kept when the phone changes network.
//!
//! Gecko ties a call to the address it started on and gives up 30 s after that is gone. So app
//! finds ways to the other end itself ([`Link`]), and engine only ever talks to app, on
//! 127.0.0.1. Sound and picture pass through encrypted, unread.

mod agent;
mod random;
mod run;
mod sdp;
mod stun;
mod turn;
#[cfg(test)]
mod world;

pub use agent::State;
pub use run::{Event, Link};
pub use sdp::without_loopback;

/// Milliseconds since link opened.
type Ms = u64;
