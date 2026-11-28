//! A blocking Rust client for [datarhei Restreamer] v2, through the
//! [Core v3 API] it runs on.
//!
//! - [`Client`]: JWT login and refresh, process list, process commands and
//!   the server's RTMP settings.
//! - [`channels`]: groups processes into Restreamer channels with their
//!   ingest, snapshot and egress ("publication") processes.
//! - [`PublishTarget`]: the RTMP server URL and stream key an encoder such
//!   as OBS publishes a channel with (and plays it back from); [`hls_url`]:
//!   the channel's HLS playlist.
//! - [`newly_failed`]: egresses that started failing between two snapshots.
//!
//! The client blocks (pure-Rust HTTP via `ureq` with rustls). Run it on a
//! worker thread in GUI applications.
//!
//! Core has no push channel for process state (no WebSocket or event
//! stream in the v3 API), so callers poll [`Client::processes`].
//!
//! ```no_run
//! use std::time::Duration;
//! use restreamer::{Client, Command, Credentials, channels};
//!
//! # fn main() -> restreamer::Result<()> {
//! let credentials = Credentials { username: "admin".into(), password: "secret".into() };
//! let mut client = Client::new("http://restreamer.example:8080", credentials, Duration::from_secs(5))?;
//! for channel in channels(&client.processes()?) {
//!     println!("{}: {}", channel.name, channel.ingest.exec);
//!     for egress in &channel.egresses {
//!         client.command(&egress.status.id, Command::Restart)?;
//!     }
//! }
//! # Ok(())
//! # }
//! ```
//!
//! [datarhei Restreamer]: https://github.com/datarhei/restreamer
//! [Core v3 API]: https://github.com/datarhei/core/blob/main/docs/swagger.json

mod client;
mod error;
mod health;
mod model;
mod target;
mod wire;

pub use client::{Client, Credentials};
pub use error::{Error, Result};
pub use health::newly_failed;
pub use model::{Channel, ChannelId, Egress, ProcessId, ProcessKind, ProcessStatus, channels};
pub use target::{PublishTarget, hls_url};
pub use wire::{
    About, Command, ExecState, Order, Process, ProcessState, Progress, RtmpConfig, Version,
};
