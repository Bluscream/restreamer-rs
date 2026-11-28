//! Comparing two snapshots of a server to spot new failures.

use crate::model::{Channel, Egress};

/// Egresses in `current` that are failing (ordered to run, but FFmpeg
/// failed) and were not failing in `previous`. An egress missing from
/// `previous` counts as not failing there.
///
/// Core restarts a failed process after its reconnect delay, so an egress
/// that keeps failing is reported again after every attempt that got as
/// far as starting.
#[must_use]
pub fn newly_failed<'a>(previous: &[Channel], current: &'a [Channel]) -> Vec<&'a Egress> {
    current
        .iter()
        .flat_map(|channel| &channel.egresses)
        .filter(|egress| egress.status.is_failing())
        .filter(|egress| {
            Channel::find_egress(previous, &egress.status.id)
                .is_none_or(|before| !before.status.is_failing())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::model::channels;
    use crate::wire::Process;

    const CHANNEL: &str = "c08c2fe3-a42b-4716-b564-eb2c35c7360f";

    fn snapshot(egresses: &[(&str, &str, &str)]) -> Vec<Channel> {
        let mut processes = vec![json!({"id": format!("restreamer-ui:ingest:{CHANNEL}")})];
        for (index, order, exec) in egresses {
            processes.push(json!({
                "id": format!("restreamer-ui:egress:rtmp:{index}"),
                "reference": CHANNEL,
                "state": {"order": order, "exec": exec},
            }));
        }
        let processes: Vec<Process> = serde_json::from_value(json!(processes)).unwrap();
        channels(&processes)
    }

    const A: &str = "11111111-2222-4333-8444-555555555555";
    const B: &str = "66666666-2222-4333-8444-555555555555";

    #[test]
    fn reports_only_transitions_into_failure() {
        let before = snapshot(&[(A, "start", "running"), (B, "start", "failed")]);
        let after = snapshot(&[(A, "start", "failed"), (B, "start", "failed")]);
        let failed = newly_failed(&before, &after);
        assert_eq!(failed.len(), 1);
        assert!(failed[0].status.id.as_str().ends_with(A));
    }

    #[test]
    fn new_egress_already_failing_is_reported() {
        let after = snapshot(&[(A, "start", "failed")]);
        assert_eq!(newly_failed(&[], &after).len(), 1);
    }

    #[test]
    fn stopped_egress_is_not_a_failure() {
        let before = snapshot(&[(A, "start", "running")]);
        let after = snapshot(&[(A, "stop", "failed")]);
        assert!(newly_failed(&before, &after).is_empty());
    }
}
