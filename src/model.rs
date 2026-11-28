//! Restreamer's view of Core processes: channels with their ingest and
//! snapshot processes, and the egresses ("publications") that forward them.
//!
//! The Restreamer UI names its processes (see `_discoverChannels` in
//! `src/utils/restreamer.js` of datarhei/restreamer-ui):
//!
//! | Process | Id | `reference` |
//! | :--- | :--- | :--- |
//! | Channel ingest | `restreamer-ui:ingest:<channel uuid>` | channel uuid |
//! | Channel snapshot | `restreamer-ui:ingest:<channel uuid>_snapshot` | channel uuid |
//! | Egress | `restreamer-ui:egress:<service>:<egress uuid>` | channel uuid |
//!
//! Names live in the `restreamer-ui` metadata key: `meta.name` on the
//! ingest process, `name` on an egress.

use std::fmt;

use uuid::Uuid;

use crate::wire::{ExecState, Order, Process, ProcessState};

const INGEST_PREFIX: &str = "restreamer-ui:ingest:";
const EGRESS_PREFIX: &str = "restreamer-ui:egress:";
const SNAPSHOT_SUFFIX: &str = "_snapshot";
/// Metadata key the Restreamer UI writes.
const UI_METADATA_KEY: &str = "restreamer-ui";

/// A Restreamer channel id: the lowercase hyphenated UUID in its process ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChannelId(Uuid);

impl ChannelId {
    /// Parses a lowercase hyphenated UUID, the only form the UI writes.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        parse_ui_uuid(text).map(Self)
    }
}

impl fmt::Display for ChannelId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.hyphenated().fmt(f)
    }
}

/// The UI only writes `uuidv4()` output: 36 lowercase characters.
fn parse_ui_uuid(text: &str) -> Option<Uuid> {
    let canonical = text.len() == 36 && !text.bytes().any(|b| b.is_ascii_uppercase());
    canonical.then(|| Uuid::try_parse(text).ok()).flatten()
}

/// A Core process id.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProcessId(String);

impl ProcessId {
    /// Wraps a process id as returned by the server.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The ingest process of `channel`.
    #[must_use]
    pub fn ingest(channel: ChannelId) -> Self {
        Self(format!("{INGEST_PREFIX}{channel}"))
    }

    /// The snapshot process of `channel`.
    #[must_use]
    pub fn snapshot(channel: ChannelId) -> Self {
        Self(format!("{INGEST_PREFIX}{channel}{SNAPSHOT_SUFFIX}"))
    }

    /// The id as sent on the wire.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// What this process is to the Restreamer UI.
    #[must_use]
    pub fn kind(&self) -> ProcessKind {
        if let Some(rest) = self.0.strip_prefix(INGEST_PREFIX) {
            if let Some(channel) = rest
                .strip_suffix(SNAPSHOT_SUFFIX)
                .and_then(ChannelId::parse)
            {
                return ProcessKind::Snapshot(channel);
            }
            return ChannelId::parse(rest).map_or(ProcessKind::Other, ProcessKind::Ingest);
        }
        let Some((service, index)) = self
            .0
            .strip_prefix(EGRESS_PREFIX)
            .and_then(|rest| rest.split_once(':'))
        else {
            return ProcessKind::Other;
        };
        let service_ok = !service.is_empty()
            && service
                .bytes()
                .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase());
        match parse_ui_uuid(index) {
            Some(index) if service_ok => ProcessKind::Egress {
                service: service.to_owned(),
                index,
            },
            _ => ProcessKind::Other,
        }
    }
}

impl fmt::Display for ProcessId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The role of a process, decoded from its id.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ProcessKind {
    /// A channel's ingest process.
    Ingest(ChannelId),
    /// A channel's snapshot (thumbnail) process.
    Snapshot(ChannelId),
    /// An egress (publication) of some channel.
    Egress {
        /// Publication service id, e.g. `youtube`, `twitch`, `rtmp`.
        service: String,
        /// The egress's own UUID.
        index: Uuid,
    },
    /// Not created by the Restreamer UI.
    Other,
}

/// The parts of a process's state a dashboard shows.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ProcessStatus {
    /// Process id, for commands.
    pub id: ProcessId,
    /// Desired state.
    pub order: Order,
    /// Actual state.
    pub exec: ExecState,
    /// Output bitrate in kbit/s.
    pub bitrate_kbit: f64,
    /// Frames per second.
    pub fps: f64,
    /// Frames dropped so far.
    pub dropped_frames: u64,
    /// Seconds since the current run started.
    pub runtime_seconds: i64,
    /// FFmpeg's last log line.
    pub last_logline: String,
}

impl ProcessStatus {
    fn new(id: ProcessId, state: Option<&ProcessState>) -> Self {
        let state = state.cloned().unwrap_or_default();
        Self {
            id,
            order: state.order,
            exec: state.exec,
            bitrate_kbit: state.progress.bitrate_kbit,
            fps: state.progress.fps,
            dropped_frames: state.progress.drop,
            runtime_seconds: state.runtime_seconds,
            last_logline: state.last_logline,
        }
    }

    /// Ordered to run but failed: the case worth alerting on.
    #[must_use]
    pub fn is_failing(&self) -> bool {
        self.order == Order::Start && self.exec == ExecState::Failed
    }
}

/// An egress ("publication") forwarding a channel somewhere.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Egress {
    /// Its process.
    pub status: ProcessStatus,
    /// Publication service id, e.g. `youtube`.
    pub service: String,
    /// The name given in the UI; the service id if none.
    pub name: String,
}

/// A Restreamer channel with its processes.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Channel {
    /// Channel id.
    pub id: ChannelId,
    /// The name given in the UI; the id if none.
    pub name: String,
    /// The ingest process.
    pub ingest: ProcessStatus,
    /// The snapshot process, if the channel has one.
    pub snapshot: Option<ProcessStatus>,
    /// Egresses, sorted by name.
    pub egresses: Vec<Egress>,
}

impl Channel {
    /// The ingest process followed by the snapshot process, if any: what the
    /// UI starts and stops together when a channel is switched.
    #[must_use]
    pub fn ingest_processes(&self) -> Vec<ProcessId> {
        std::iter::once(&self.ingest)
            .chain(&self.snapshot)
            .map(|status| status.id.clone())
            .collect()
    }

    /// The egress with this process id, in any of `channels`.
    #[must_use]
    pub fn find_egress<'a>(channels: &'a [Self], id: &ProcessId) -> Option<&'a Egress> {
        channels
            .iter()
            .flat_map(|channel| &channel.egresses)
            .find(|egress| &egress.status.id == id)
    }
}

/// Groups a process list into channels, sorted by name.
///
/// Snapshots and egresses whose channel has no ingest process are dropped,
/// as the Restreamer UI does; so are processes it did not create.
#[must_use]
pub fn channels(processes: &[Process]) -> Vec<Channel> {
    let mut channels: Vec<Channel> = processes
        .iter()
        .filter_map(|process| {
            let id = ProcessId::new(process.id.as_str());
            let ProcessKind::Ingest(channel) = id.kind() else {
                return None;
            };
            Some(Channel {
                id: channel,
                name: ui_string(process, &["meta", "name"]).unwrap_or_else(|| channel.to_string()),
                ingest: ProcessStatus::new(id, process.state.as_ref()),
                snapshot: None,
                egresses: Vec::new(),
            })
        })
        .collect();
    for process in processes {
        let id = ProcessId::new(process.id.as_str());
        match id.kind() {
            ProcessKind::Snapshot(channel) => {
                if let Some(owner) = channels.iter_mut().find(|c| c.id == channel) {
                    owner.snapshot = Some(ProcessStatus::new(id, process.state.as_ref()));
                }
            }
            ProcessKind::Egress { service, .. } => {
                let reference = ChannelId::parse(&process.reference);
                if let Some(owner) = channels.iter_mut().find(|c| Some(c.id) == reference) {
                    owner.egresses.push(Egress {
                        name: ui_string(process, &["name"]).unwrap_or_else(|| service.clone()),
                        service,
                        status: ProcessStatus::new(id, process.state.as_ref()),
                    });
                }
            }
            ProcessKind::Ingest(_) | ProcessKind::Other => {}
        }
    }
    for channel in &mut channels {
        channel.egresses.sort_by(|a, b| a.name.cmp(&b.name));
    }
    channels.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    channels
}

/// A non-empty string at `path` inside the process's `restreamer-ui` metadata.
fn ui_string(process: &Process, path: &[&str]) -> Option<String> {
    let mut value = process.metadata.as_ref()?.get(UI_METADATA_KEY)?;
    for key in path {
        value = value.get(key)?;
    }
    value
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const CHANNEL: &str = "c08c2fe3-a42b-4716-b564-eb2c35c7360f";
    const OTHER: &str = "2c54854d-5a5c-40ec-9781-6ceadf00d8a9";
    const EGRESS: &str = "7d1f7a51-0d8c-4a43-9a4e-7b0f3c0b1a2e";

    fn process(id: &str, reference: &str, exec: &str, metadata: &serde_json::Value) -> Process {
        serde_json::from_value(json!({
            "id": id,
            "reference": reference,
            "state": {"order": "start", "exec": exec, "progress": {"bitrate_kbit": 6000.5, "fps": 60.0, "drop": 3}},
            "metadata": metadata,
        }))
        .unwrap()
    }

    #[test]
    fn decodes_ui_process_ids() {
        let channel = ChannelId::parse(CHANNEL).unwrap();
        assert_eq!(
            ProcessId::new(format!("restreamer-ui:ingest:{CHANNEL}")).kind(),
            ProcessKind::Ingest(channel)
        );
        assert_eq!(
            ProcessId::new(format!("restreamer-ui:ingest:{CHANNEL}_snapshot")).kind(),
            ProcessKind::Snapshot(channel)
        );
        assert_eq!(
            ProcessId::new(format!("restreamer-ui:egress:youtube:{EGRESS}")).kind(),
            ProcessKind::Egress {
                service: "youtube".into(),
                index: Uuid::try_parse(EGRESS).unwrap(),
            }
        );
        assert_eq!(
            ProcessId::ingest(channel).kind(),
            ProcessKind::Ingest(channel)
        );
        assert_eq!(
            ProcessId::snapshot(channel).kind(),
            ProcessKind::Snapshot(channel)
        );
    }

    #[test]
    fn rejects_ids_the_ui_would_not_write() {
        for id in [
            "my-own-ffmpeg-job".to_owned(),
            format!("restreamer-ui:ingest:{}", CHANNEL.to_uppercase()),
            format!("restreamer-ui:ingest:{CHANNEL}_thumb"),
            format!("restreamer-ui:egress:YouTube:{EGRESS}"),
            format!("restreamer-ui:egress::{EGRESS}"),
            "restreamer-ui:egress:youtube:not-a-uuid".to_owned(),
            format!("restreamer-ui:ingest:{{{CHANNEL}}}"),
        ] {
            assert_eq!(
                ProcessId::new(id.as_str()).kind(),
                ProcessKind::Other,
                "{id}"
            );
        }
    }

    #[test]
    fn groups_processes_into_channels() {
        let processes = vec![
            process(
                &format!("restreamer-ui:egress:twitch:{EGRESS}"),
                CHANNEL,
                "failed",
                &json!({"restreamer-ui": {"name": "Twitch main"}}),
            ),
            process(
                &format!("restreamer-ui:ingest:{CHANNEL}"),
                CHANNEL,
                "running",
                &json!({"restreamer-ui": {"meta": {"name": "OBS", "description": "PC"}}}),
            ),
            process(
                &format!("restreamer-ui:ingest:{CHANNEL}_snapshot"),
                CHANNEL,
                "running",
                &json!({}),
            ),
            process(
                &format!("restreamer-ui:ingest:{OTHER}"),
                OTHER,
                "finished",
                &json!(null),
            ),
            // An orphan egress (its channel was deleted) and a foreign process.
            process(
                "restreamer-ui:egress:rtmp:11111111-2222-4333-8444-555555555555",
                "99999999-2222-4333-8444-555555555555",
                "running",
                &json!({}),
            ),
            process("custom", "", "running", &json!({})),
        ];
        let channels = channels(&processes);
        assert_eq!(channels.len(), 2);
        let obs = &channels[1];
        assert_eq!(
            channels[0].name, OTHER,
            "unnamed channels fall back to the id"
        );
        assert_eq!(obs.name, "OBS");
        assert_eq!(obs.ingest.exec, ExecState::Running);
        assert!((obs.ingest.bitrate_kbit - 6000.5).abs() < f64::EPSILON);
        assert_eq!(obs.ingest.dropped_frames, 3);
        assert_eq!(obs.ingest_processes().len(), 2);
        assert_eq!(obs.egresses.len(), 1);
        assert_eq!(obs.egresses[0].name, "Twitch main");
        assert_eq!(obs.egresses[0].service, "twitch");
        assert!(obs.egresses[0].status.is_failing());
        assert!(channels[0].egresses.is_empty());
        assert_eq!(channels[0].ingest_processes().len(), 1);
    }

    #[test]
    fn egress_without_name_uses_service() {
        let processes = vec![
            process(
                &format!("restreamer-ui:ingest:{CHANNEL}"),
                CHANNEL,
                "running",
                &json!({}),
            ),
            process(
                &format!("restreamer-ui:egress:youtube:{EGRESS}"),
                CHANNEL,
                "running",
                &json!({"restreamer-ui": {"name": "  "}}),
            ),
        ];
        assert_eq!(channels(&processes)[0].egresses[0].name, "youtube");
    }

    #[test]
    fn missing_state_reads_as_unknown() {
        let processes: Vec<Process> =
            serde_json::from_value(json!([{"id": format!("restreamer-ui:ingest:{CHANNEL}")}]))
                .unwrap();
        let channel = &channels(&processes)[0];
        assert_eq!(channel.ingest.exec, ExecState::Unknown);
        assert!(!channel.ingest.is_failing());
    }
}
