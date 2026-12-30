//! Transport for `deltachat-rpc-server` JSON-RPC 2.0 over stdio.
//!
//! No Delta Chat logic: spawn, frame, correlate, drain events. See `docs/PROJECT.md`.

mod client;
mod error;
mod events;
mod log;
mod protocol;

pub use client::{set_call_timeout, RpcClient};
pub use error::{RpcError, SpawnError};
pub use events::{spawn_event_loop, CoreEvent, EventLoopHandle};
#[doc(hidden)]
pub use log::write_line;
pub use protocol::ErrorObject;
