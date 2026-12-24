use crate::models::Alarm;

pub struct AlarmMerge {
    pub alarms: Vec<Alarm>,
    pub offline_inserts: Vec<Alarm>,
    pub offline_edits: Vec<Alarm>,
}

/// Server events are applied in timestamp order per alarm. A pending local
/// offline edit wins ties until it has been flushed to the server.
pub fn server_alarm_should_replace(current: &Alarm, incoming: &Alarm) -> bool {
    if current.offline && current.modified >= incoming.modified {
        false
    } else {
        incoming.modified >= current.modified
    }
}

#[cfg(feature = "native")]
fn log_ignored_server_alarm(outcome: &'static str) {
    tracing::info!(
        target: "untamo_reliability",
        event = "sync_conflict",
        outcome,
        "server alarm event ignored"
    );
}

/// Applies an alarm received from a server event (WebSocket or full update).
/// Returns whether local state changed.
pub fn apply_server_alarm(alarms: &mut Vec<Alarm>, incoming: Alarm) -> bool {
    if let Some(existing) = alarms.iter_mut().find(|alarm| alarm.id == incoming.id) {
        if !server_alarm_should_replace(existing, &incoming) {
            #[cfg(feature = "native")]
            log_ignored_server_alarm(
                if existing.offline && existing.modified >= incoming.modified {
                    "local_offline_retained"
                } else {
                    "stale_or_duplicate_ignored"
                },
            );
            return false;
        }
        if existing.offline && incoming.modified > existing.modified {
            #[cfg(feature = "native")]
            tracing::info!(
                target: "untamo_reliability",
                event = "sync_conflict",
                outcome = "server_replaced_offline",
                "server alarm replaced pending offline edit"
            );
        }
        *existing = incoming;
        true
    } else {
        alarms.push(incoming);
        true
    }
}

/// Applies the response to an edit this client attempted. If the local alarm
/// still has the attempted timestamp, the response is authoritative even when
/// server and client clocks disagree. Otherwise the normal server-event order
/// applies so a late response cannot overwrite a newer remote edit.
pub fn alarm_response_should_replace(
    current: &Alarm,
    incoming: &Alarm,
    attempted_modified: i64,
) -> bool {
    current.modified == attempted_modified || server_alarm_should_replace(current, incoming)
}

pub fn apply_alarm_response(
    alarms: &mut [Alarm],
    incoming: Alarm,
    attempted_modified: i64,
) -> bool {
    let Some(existing) = alarms.iter_mut().find(|alarm| alarm.id == incoming.id) else {
        // An edit response must not resurrect an alarm deleted by a newer event.
        #[cfg(feature = "native")]
        log_ignored_server_alarm("deleted_alarm_response_ignored");
        return false;
    };
    if !alarm_response_should_replace(existing, &incoming, attempted_modified) {
        #[cfg(feature = "native")]
        log_ignored_server_alarm("stale_response_ignored");
        return false;
    }
    *existing = incoming;
    true
}

fn unique_alarms(alarms: Vec<Alarm>) -> Vec<Alarm> {
    let mut unique: Vec<Alarm> = Vec::with_capacity(alarms.len());
    for alarm in alarms {
        if let Some(existing) = unique.iter_mut().find(|item| item.id == alarm.id) {
            *existing = alarm;
        } else {
            unique.push(alarm);
        }
    }
    unique
}

/// Outcome of reconciling pending offline alarm changes against the server's
/// authoritative device list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RemovedDeviceReconciliation {
    pub dropped_inserts: usize,
    pub dropped_edits: usize,
    pub filtered_alarms: usize,
}

/// Removes references to devices that no longer exist on the server from
/// pending offline alarm changes before they are flushed.
///
/// - A pending offline insert with no remaining device is dropped.
/// - A pending offline edit with no remaining device is discarded
///   (`offline = false`) so the server copy wins (or the alarm is removed if the
///   server deleted it).
/// - An alarm with multiple devices keeps the surviving assignments.
/// - Empty-device offline alarms are left unchanged, and non-offline alarms are
///   not modified here.
pub fn reconcile_offline_alarms_for_devices(
    alarms: Vec<Alarm>,
    server_device_ids: &[String],
) -> (Vec<Alarm>, RemovedDeviceReconciliation) {
    let valid_devices: std::collections::HashSet<&str> =
        server_device_ids.iter().map(String::as_str).collect();
    let mut reconciled = Vec::with_capacity(alarms.len());
    let mut report = RemovedDeviceReconciliation::default();

    for mut alarm in alarms {
        if !alarm.offline || alarm.devices.is_empty() {
            reconciled.push(alarm);
            continue;
        }
        let before = alarm.devices.len();
        alarm
            .devices
            .retain(|device| valid_devices.contains(device.as_str()));
        if alarm.devices.len() == before {
            reconciled.push(alarm);
            continue;
        }
        if alarm.devices.is_empty() {
            if alarm.id.ends_with("OFFLINE") {
                report.dropped_inserts += 1;
            } else {
                alarm.offline = false;
                reconciled.push(alarm);
                report.dropped_edits += 1;
            }
        } else {
            report.filtered_alarms += 1;
            reconciled.push(alarm);
        }
    }

    (reconciled, report)
}

/// Merges server alarms with local offline edits/inserts. Pending offline edits
/// whose timestamp is at least as new as the server copy are kept and queued
/// for flush; server deletes still remove edited non-insert alarms because
/// deletions have no tombstone. Offline inserts are always preserved.
pub fn merge_server_alarms(local_alarms: Vec<Alarm>, server_alarms: Vec<Alarm>) -> AlarmMerge {
    let mut merged: Vec<Alarm> = Vec::new();
    let mut offline_inserts: Vec<Alarm> = Vec::new();
    let mut offline_edits: Vec<Alarm> = Vec::new();
    #[cfg(feature = "native")]
    let mut local_offline_kept = 0usize;
    #[cfg(feature = "native")]
    let mut server_replaced_offline = 0usize;
    for server_alarm in server_alarms {
        if let Some(local) = local_alarms
            .iter()
            .find(|alarm| alarm.id == server_alarm.id)
            && local.offline
            && local.modified >= server_alarm.modified
        {
            #[cfg(feature = "native")]
            {
                local_offline_kept += 1;
            }
            merged.push(local.clone());
            offline_edits.push(local.clone());
        } else {
            #[cfg(feature = "native")]
            if let Some(local) = local_alarms
                .iter()
                .find(|alarm| alarm.id == server_alarm.id)
                && local.offline
            {
                server_replaced_offline += 1;
            }
            merged.push(server_alarm);
        }
    }
    for local in &local_alarms {
        if local.id.ends_with("OFFLINE") {
            merged.push(local.clone());
            offline_inserts.push(local.clone());
        }
    }
    #[cfg(feature = "native")]
    if local_offline_kept > 0 || server_replaced_offline > 0 {
        tracing::info!(
            target: "untamo_reliability",
            event = "sync_merge",
            local_offline_kept,
            server_replaced_offline,
            "sync merge resolved offline edits"
        );
    }
    AlarmMerge {
        alarms: unique_alarms(merged),
        offline_inserts,
        offline_edits,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::AlarmCases;
    use proptest::prelude::*;

    fn alarm(id: &str, modified: i64, label: &str) -> Alarm {
        Alarm {
            id: id.to_owned(),
            occurrence: AlarmCases::Daily,
            time: [8, 0],
            label: label.to_owned(),
            devices: vec!["dev-1".to_owned()],
            snooze: vec![0],
            tune: "rooster".to_owned(),
            active: true,
            modified,
            fingerprint: "fp".to_owned(),
            ..Default::default()
        }
    }

    fn alarm_strategy() -> impl Strategy<Value = Alarm> {
        (
            "[a-z]{1,8}",
            any::<i64>(),
            "[a-zA-Z0-9]{1,12}",
            any::<bool>(),
        )
            .prop_map(|(id, modified, label, offline)| {
                let mut alarm = alarm(&id, modified, &label);
                alarm.offline = offline;
                alarm
            })
    }

    #[test]
    fn stale_and_duplicate_server_events_are_idempotent() {
        let mut alarms = vec![alarm("a", 20, "current")];
        assert!(!apply_server_alarm(&mut alarms, alarm("a", 10, "stale")));
        assert_eq!(alarms[0].label, "current");

        let duplicate = alarm("a", 20, "current");
        assert!(apply_server_alarm(&mut alarms, duplicate.clone()));
        assert!(apply_server_alarm(&mut alarms, duplicate));
        assert_eq!(alarms.len(), 1);
        assert_eq!(alarms[0].label, "current");
    }

    #[test]
    fn pending_offline_edit_wins_ties_but_not_newer_server_state() {
        let mut pending = alarm("a", 50, "offline");
        pending.offline = true;
        assert!(!server_alarm_should_replace(
            &pending,
            &alarm("a", 50, "server")
        ));
        assert!(!server_alarm_should_replace(
            &pending,
            &alarm("a", 40, "server")
        ));
        assert!(server_alarm_should_replace(
            &pending,
            &alarm("a", 51, "server")
        ));
    }

    #[test]
    fn response_guard_accepts_own_edit_and_rejects_late_response() {
        let current = alarm("a", 50, "newer remote");
        let own_response = alarm("a", 10, "own older response");
        assert!(!alarm_response_should_replace(&current, &own_response, 5));
        assert!(alarm_response_should_replace(
            &alarm("a", 5, "pending request"),
            &own_response,
            5
        ));
        let mut alarms = vec![alarm("a", 5, "pending request")];
        assert!(apply_alarm_response(&mut alarms, own_response.clone(), 5));
        assert_eq!(alarms[0].label, "own older response");

        let mut deleted = vec![];
        assert!(!apply_alarm_response(&mut deleted, own_response, 5));
        assert!(deleted.is_empty());
    }

    #[test]
    fn merge_preserves_offline_inserts_and_server_delete_wins() {
        let mut pending_edit = alarm("edited", 50, "offline edit");
        pending_edit.offline = true;
        let mut deleted_local = alarm("deleted", 80, "offline edit of deleted");
        deleted_local.offline = true;
        let mut inserted = alarm("newOFFLINE", 60, "offline insert");
        inserted.offline = true;
        let server = vec![alarm("edited", 40, "server older")];
        let merged = merge_server_alarms(
            vec![pending_edit.clone(), deleted_local, inserted.clone()],
            server,
        );
        assert_eq!(merged.alarms.len(), 2);
        assert_eq!(
            merged
                .alarms
                .iter()
                .find(|item| item.id == "edited")
                .unwrap()
                .label,
            "offline edit"
        );
        assert!(!merged.alarms.iter().any(|item| item.id == "deleted"));
        assert!(merged.alarms.iter().any(|item| item.id == "newOFFLINE"));
        assert_eq!(merged.offline_edits.len(), 1);
        assert_eq!(merged.offline_inserts.len(), 1);
    }

    #[test]
    fn removed_devices_filter_or_drop_only_pending_offline_alarms() {
        let valid = vec!["keep".to_owned()];
        let mut insert_only = alarm("goneOFFLINE", 10, "insert only");
        insert_only.offline = true;
        insert_only.devices = vec!["gone".to_owned()];
        let mut insert_shared = alarm("sharedOFFLINE", 11, "insert shared");
        insert_shared.offline = true;
        insert_shared.devices = vec!["gone".to_owned(), "keep".to_owned()];
        let mut edit_only = alarm("server-only", 12, "edit only");
        edit_only.offline = true;
        edit_only.devices = vec!["gone".to_owned()];
        let mut edit_shared = alarm("server-shared", 13, "edit shared");
        edit_shared.offline = true;
        edit_shared.devices = vec!["gone".to_owned(), "keep".to_owned()];
        let mut empty_insert = alarm("emptyOFFLINE", 14, "empty");
        empty_insert.offline = true;
        empty_insert.devices = vec![];
        let mut server_alarm = alarm("server-fresh", 1, "server");
        server_alarm.devices = vec!["gone".to_owned()];

        let input = vec![
            insert_only,
            insert_shared,
            edit_only,
            edit_shared,
            empty_insert,
            server_alarm,
        ];
        let (reconciled, report) = reconcile_offline_alarms_for_devices(input, &valid);

        assert_eq!(
            report,
            RemovedDeviceReconciliation {
                dropped_inserts: 1,
                dropped_edits: 1,
                filtered_alarms: 2,
            }
        );
        assert!(!reconciled.iter().any(|item| item.id == "goneOFFLINE"));
        let shared = reconciled
            .iter()
            .find(|item| item.id == "sharedOFFLINE")
            .unwrap();
        assert!(shared.offline);
        assert_eq!(shared.devices, vec!["keep".to_owned()]);
        let edit_only = reconciled
            .iter()
            .find(|item| item.id == "server-only")
            .unwrap();
        assert!(!edit_only.offline);
        assert!(edit_only.devices.is_empty());
        let edit_shared = reconciled
            .iter()
            .find(|item| item.id == "server-shared")
            .unwrap();
        assert!(edit_shared.offline);
        assert_eq!(edit_shared.devices, vec!["keep".to_owned()]);
        let empty_insert = reconciled
            .iter()
            .find(|item| item.id == "emptyOFFLINE")
            .unwrap();
        assert!(empty_insert.offline);
        assert!(empty_insert.devices.is_empty());
        let server_alarm = reconciled
            .iter()
            .find(|item| item.id == "server-fresh")
            .unwrap();
        assert_eq!(server_alarm.devices, vec!["gone".to_owned()]);
    }

    proptest! {
        #[test]
        fn server_event_sequences_converge_regardless_of_order_and_duplicates(
            updates in prop::collection::vec(("[a-zA-Z0-9]{1,12}", 0usize..50), 0..40)
        ) {
            let mut events: Vec<(Alarm, i64)> = updates
                .into_iter()
                .enumerate()
                .map(|(index, (label, _))| {
                    let modified = index as i64 + 1;
                    (alarm("a", modified, &label), modified)
                })
                .collect();
            let highest = events
                .iter()
                .max_by_key(|(_, modified)| *modified)
                .map(|(alarm, _)| alarm.clone());

            let mut forward = vec![alarm("a", 0, "initial")];
            for (event, _) in &events {
                apply_server_alarm(&mut forward, event.clone());
                apply_server_alarm(&mut forward, event.clone());
            }

            events.reverse();
            let mut reverse = vec![alarm("a", 0, "initial")];
            for (event, _) in &events {
                apply_server_alarm(&mut reverse, event.clone());
            }

            assert_eq!(forward, reverse);
            if let Some(highest) = highest {
                prop_assert_eq!(&forward[0], &highest);
            }
        }

        #[test]
        fn merge_preserves_all_offline_inserts_and_is_idempotent(
            insert_count in 0usize..6,
            server_count in 0usize..6,
        ) {
            let inserts: Vec<Alarm> = (0..insert_count)
                .map(|index| {
                    let mut value = alarm(&format!("insert{index}OFFLINE"), index as i64 + 1, "insert");
                    value.offline = true;
                    value
                })
                .collect();
            let server: Vec<Alarm> = (0..server_count)
                .map(|index| alarm(&format!("server{index}"), index as i64 + 1, "server"))
                .collect();
            let first = merge_server_alarms(inserts.clone(), server.clone());
            let second = merge_server_alarms(first.alarms.clone(), server);
            prop_assert_eq!(first.alarms, second.alarms);
            prop_assert_eq!(first.offline_inserts.len(), insert_count);
            prop_assert_eq!(first.offline_inserts, inserts);
        }

        #[test]
        fn offline_edit_survives_merge_if_not_older_than_server(
            local_modified in 0i64..100,
            server_modified in 0i64..100,
        ) {
            let mut local = alarm("a", local_modified, "local");
            local.offline = true;
            let server = vec![alarm("a", server_modified, "server")];
            let merged = merge_server_alarms(vec![local], server);
            if local_modified >= server_modified {
                prop_assert_eq!(&merged.alarms[0].label, "local");
                prop_assert_eq!(merged.offline_edits.len(), 1);
            } else {
                prop_assert_eq!(&merged.alarms[0].label, "server");
                prop_assert!(merged.offline_edits.is_empty());
            }
        }

        #[test]
        fn server_alarm_sequence_is_idempotent_and_unique_by_id(
            events in prop::collection::vec(alarm_strategy(), 0..30)
        ) {
            let mut state = vec![];
            for event in &events {
                apply_server_alarm(&mut state, event.clone());
                apply_server_alarm(&mut state, event.clone());
            }
            let mut ids: Vec<&str> = state.iter().map(|alarm| alarm.id.as_str()).collect();
            ids.sort_unstable();
            ids.dedup();
            prop_assert_eq!(ids.len(), state.len());

            let replay = {
                let mut replay = state.clone();
                for event in &events {
                    apply_server_alarm(&mut replay, event.clone());
                }
                replay
            };
            prop_assert_eq!(state, replay);
        }
    }
}
