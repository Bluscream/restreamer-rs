//! JSON shapes of the Core v3 API (`docs/swagger.json` in datarhei/core),
//! limited to the fields this crate reads. Unknown fields are ignored and
//! missing ones fall back to defaults, so newer servers keep working.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A command for `PUT /api/v3/process/{id}/command`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Command {
    /// Start the process; Core keeps restarting it while the order is "start".
    Start,
    /// Stop the process.
    Stop,
    /// Stop and start the process.
    Restart,
    /// Reload the process config, then restart it if it was running.
    Reload,
}

impl Command {
    /// The wire name, e.g. `"start"`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
            Self::Reload => "reload",
        }
    }
}

impl fmt::Display for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What the process is doing right now (`state.exec`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum ExecState {
    /// FFmpeg is running.
    Running,
    /// FFmpeg is being started.
    Starting,
    /// FFmpeg is being stopped.
    Finishing,
    /// FFmpeg exited normally (stopped on request).
    Finished,
    /// FFmpeg exited with an error; Core retries if reconnect is enabled.
    Failed,
    /// FFmpeg was killed.
    Killed,
    /// A state this crate does not know.
    #[default]
    #[serde(other)]
    Unknown,
}

impl ExecState {
    /// Lower-case wire name, e.g. `"running"`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Starting => "starting",
            Self::Finishing => "finishing",
            Self::Finished => "finished",
            Self::Failed => "failed",
            Self::Killed => "killed",
            Self::Unknown => "unknown",
        }
    }
}

impl fmt::Display for ExecState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What the process was last told to do (`state.order`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Order {
    /// The process should run.
    Start,
    /// The process should be stopped.
    Stop,
    /// An order this crate does not know.
    #[default]
    #[serde(other)]
    Unknown,
}

/// Live FFmpeg statistics (`state.progress`).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct Progress {
    /// Total output bitrate in kbit/s.
    pub bitrate_kbit: f64,
    /// Current frames per second.
    pub fps: f64,
    /// Frames dropped so far.
    pub drop: u64,
    /// Frames duplicated so far.
    pub dup: u64,
    /// Frames processed so far.
    pub frame: u64,
}

/// A process's runtime state (`GET /api/v3/process?filter=state`).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct ProcessState {
    /// Desired state.
    pub order: Order,
    /// Actual state.
    pub exec: ExecState,
    /// Seconds since the current run started.
    pub runtime_seconds: i64,
    /// Seconds until the next reconnect attempt; negative when none is due.
    pub reconnect_seconds: i64,
    /// The last line FFmpeg logged, usually the error after a failure.
    pub last_logline: String,
    /// Live statistics; zeros while not running.
    pub progress: Progress,
}

/// One process as listed by `GET /api/v3/process`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct Process {
    /// Process id, e.g. `restreamer-ui:ingest:<uuid>`.
    pub id: String,
    /// Free-form reference; the Restreamer UI stores the channel id here.
    #[serde(default)]
    pub reference: String,
    /// Present when requested with `filter=state`.
    #[serde(default)]
    pub state: Option<ProcessState>,
    /// Metadata by key; present when requested with `filter=metadata`.
    #[serde(default)]
    pub metadata: Option<serde_json::Value>,
}

/// Server identity from `GET /api`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct About {
    /// Application name, `datarhei-core`.
    pub app: String,
    /// Instance name (only shown to authenticated callers).
    pub name: String,
    /// Version information.
    pub version: Version,
}

/// The `version` object in [`About`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct Version {
    /// Semantic version, e.g. `16.0.0`.
    pub number: String,
}

/// The `rtmp` section of the server config (`GET /api/v3/config`).
#[derive(Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct RtmpConfig {
    /// Plain RTMP listener enabled.
    pub enable: bool,
    /// RTMPS listener enabled.
    pub enable_tls: bool,
    /// Plain listen address, e.g. `:1935`.
    pub address: String,
    /// TLS listen address, e.g. `:1936`.
    pub address_tls: String,
    /// RTMP app prefix, `/` by default.
    pub app: String,
    /// Publish/play token; empty if none.
    pub token: String,
}

impl fmt::Debug for RtmpConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RtmpConfig")
            .field("enable", &self.enable)
            .field("enable_tls", &self.enable_tls)
            .field("address", &self.address)
            .field("address_tls", &self.address_tls)
            .field("app", &self.app)
            .field("token", &redacted(&self.token))
            .finish()
    }
}

/// `"<redacted>"` for a set secret, `""` for an empty one.
pub(crate) fn redacted(secret: &str) -> &'static str {
    if secret.is_empty() { "" } else { "<redacted>" }
}

#[derive(Deserialize)]
pub(crate) struct ConfigEnvelope {
    pub config: CoreConfig,
}

#[derive(Deserialize)]
pub(crate) struct CoreConfig {
    #[serde(default)]
    pub rtmp: RtmpConfig,
}

#[derive(Serialize)]
pub(crate) struct Login<'a> {
    pub username: &'a str,
    pub password: &'a str,
}

#[derive(Deserialize)]
pub(crate) struct Tokens {
    pub access_token: String,
    pub refresh_token: String,
}

#[derive(Deserialize)]
pub(crate) struct Refreshed {
    pub access_token: String,
}

#[derive(Serialize)]
pub(crate) struct CommandBody {
    pub command: Command,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(crate) struct ApiError {
    pub message: String,
    pub details: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_states_do_not_fail_decoding() {
        let state: ProcessState =
            serde_json::from_str(r#"{"order":"pause","exec":"hibernating"}"#).unwrap();
        assert_eq!(state.order, Order::Unknown);
        assert_eq!(state.exec, ExecState::Unknown);
    }

    #[test]
    fn command_serializes_lowercase() {
        let body = serde_json::to_string(&CommandBody {
            command: Command::Restart,
        })
        .unwrap();
        assert_eq!(body, r#"{"command":"restart"}"#);
    }

    #[test]
    fn rtmp_debug_hides_token() {
        let rtmp = RtmpConfig {
            token: "s3cr3t".into(),
            ..RtmpConfig::default()
        };
        let debug = format!("{rtmp:?}");
        assert!(!debug.contains("s3cr3t"), "{debug}");
        assert!(debug.contains("<redacted>"), "{debug}");
    }
}
