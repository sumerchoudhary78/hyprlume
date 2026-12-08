use super::{
    store::{Store, MAX_ITEMS},
    types::{Incoming, RawImage, Signal},
    Request,
};
use std::time::{Duration, Instant};

fn incoming(timeout_ms: i32) -> Incoming {
    Incoming {
        app_name: "Test app".into(),
        summary: "Build finished".into(),
        body: "<b>Plain text only</b>".into(),
        actions: vec!["default".into(), "Open".into()],
        urgency: 1,
        timeout_ms,
        ..Default::default()
    }
}

#[test]
fn replacements_keep_ids_refresh_deadlines_and_invalidate_old_actions() {
    let mut store = Store::default();
    let now = Instant::now();
    let (id, _) = store.receive(":1.1", incoming(10), now).unwrap();
    let old = store.snapshot().items[0].revision;
    let replacement = Incoming {
        replaces_id: id,
        ..incoming(500)
    };
    assert_eq!(store.receive(":1.1", replacement, now).unwrap().0, id);
    assert_eq!(store.snapshot().items.len(), 1);
    assert!(store
        .request(Request::Invoke {
            id,
            revision: old,
            key: "default".into()
        })
        .is_err());
    assert!(store.expire(now + Duration::from_millis(11)).is_empty());
    assert_eq!(
        store.expire(now + Duration::from_millis(501)),
        vec![Signal::Closed {
            owner: ":1.1".into(),
            id,
            reason: 1
        }]
    );
    assert!(store.expire(now + Duration::from_secs(1)).is_empty());
}

#[test]
fn senders_cannot_replace_or_close_other_applications_notifications() {
    let mut store = Store::default();
    let (first, _) = store.receive(":1.1", incoming(0), Instant::now()).unwrap();
    let replacement = Incoming {
        replaces_id: first,
        ..incoming(0)
    };
    let (second, _) = store.receive(":1.2", replacement, Instant::now()).unwrap();
    assert_ne!(first, second);
    assert!(store.close_from_client(":1.2", first).is_err());
    assert_eq!(
        store.close_from_client(":1.1", first).unwrap(),
        vec![Signal::Closed {
            owner: ":1.1".into(),
            id: first,
            reason: 3
        }]
    );
    assert!(store.close_from_client(":1.1", first).is_err());
}

#[test]
fn actions_use_current_keys_once_and_resident_notifications_stay_active() {
    let mut store = Store::default();
    let (id, _) = store.receive(":1.1", incoming(0), Instant::now()).unwrap();
    let revision = store.snapshot().items[0].revision;
    assert!(store
        .request(Request::Invoke {
            id,
            revision,
            key: "exec:sh".into()
        })
        .is_err());
    assert_eq!(
        store
            .request(Request::Invoke {
                id,
                revision,
                key: "default".into()
            })
            .unwrap(),
        vec![
            Signal::Action {
                owner: ":1.1".into(),
                id,
                key: "default".into()
            },
            Signal::Closed {
                owner: ":1.1".into(),
                id,
                reason: 2
            }
        ]
    );
    assert!(store
        .request(Request::Invoke {
            id,
            revision,
            key: "default".into()
        })
        .is_err());
    let (id, _) = store
        .receive(
            ":1.1",
            Incoming {
                resident: true,
                ..incoming(-1)
            },
            Instant::now(),
        )
        .unwrap();
    let revision = store.snapshot().items[0].revision;
    assert_eq!(
        store
            .request(Request::Invoke {
                id,
                revision,
                key: "default".into()
            })
            .unwrap()
            .len(),
        1
    );
    assert!(store.snapshot().items[0].active);
    assert!(store.deadline().is_none());
}

#[test]
fn dnd_suppresses_popups_without_replaying_them_and_opening_marks_read() {
    let mut store = Store::default();
    store.request(Request::Dnd { enabled: true }).unwrap();
    store.receive(":1.1", incoming(0), Instant::now()).unwrap();
    assert!(!store.snapshot().items[0].popup);
    assert_eq!(store.snapshot().unread, 1);
    store.request(Request::Dnd { enabled: false }).unwrap();
    assert!(!store.snapshot().items[0].popup);
    store.request(Request::Toggle).unwrap();
    assert_eq!(store.snapshot().unread, 0);
    store.receive(":1.1", incoming(0), Instant::now()).unwrap();
    assert!(store
        .snapshot()
        .items
        .iter()
        .all(|item| item.read && !item.popup));
}

#[test]
fn critical_notifications_do_not_expire_and_transient_ones_leave_no_history() {
    let mut store = Store::default();
    let now = Instant::now();
    store
        .receive(
            ":1.1",
            Incoming {
                urgency: 2,
                ..incoming(-1)
            },
            now,
        )
        .unwrap();
    store
        .receive(
            ":1.1",
            Incoming {
                transient: true,
                ..incoming(10)
            },
            now,
        )
        .unwrap();
    store.expire(now + Duration::from_secs(60));
    assert_eq!(store.snapshot().items.len(), 1);
    assert!(store.snapshot().items[0].active);
    assert!(store.deadline().is_none());
}

#[test]
fn dismiss_remove_and_clear_emit_exactly_one_close_per_active_notice() {
    let mut store = Store::default();
    let (id, _) = store.receive(":1.1", incoming(0), Instant::now()).unwrap();
    let revision = store.snapshot().items[0].revision;
    assert_eq!(
        store
            .request(Request::Dismiss { id, revision })
            .unwrap()
            .len(),
        1
    );
    assert!(!store.snapshot().items[0].active);
    assert!(store
        .request(Request::Remove { id, revision })
        .unwrap()
        .is_empty());
    assert!(store.snapshot().items.is_empty());
    store.receive(":1.1", incoming(0), Instant::now()).unwrap();
    store.receive(":1.2", incoming(0), Instant::now()).unwrap();
    assert_eq!(store.request(Request::Clear).unwrap().len(), 2);
    assert!(store.snapshot().items.is_empty());
}

#[test]
fn history_popups_and_wire_size_are_bounded_even_with_adversarial_text() {
    let mut store = Store::default();
    let mut closed = 0;
    for _ in 0..40 {
        let input = Incoming {
            app_name: "\\".repeat(1024),
            summary: "\"".repeat(8192),
            body: "\n".repeat(32768),
            actions: (0..6)
                .map(|index| {
                    if index % 2 == 0 {
                        "k".repeat(64)
                    } else {
                        "\\".repeat(1000)
                    }
                })
                .collect(),
            ..incoming(0)
        };
        closed += store
            .receive(":1.1", input, Instant::now())
            .unwrap()
            .1
            .len();
    }
    let state = store.snapshot();
    assert_eq!(state.items.len(), MAX_ITEMS);
    assert_eq!(state.items.iter().filter(|item| item.popup).count(), 3);
    assert_eq!(closed, 40 - MAX_ITEMS);
    assert!(serde_json::to_vec(&state).unwrap().len() < 60 * 1024);
}

#[test]
fn malformed_inputs_do_not_mutate_history_or_truncate_action_identifiers() {
    let mut store = Store::default();
    let malformed = Incoming {
        actions: vec!["unpaired key".into()],
        ..incoming(0)
    };
    assert!(store.receive(":1.1", malformed, Instant::now()).is_err());
    assert!(store
        .receive(
            ":1.1",
            Incoming {
                body: "x".repeat(32769),
                ..incoming(0)
            },
            Instant::now()
        )
        .is_err());
    assert!(store.snapshot().items.is_empty());
    store
        .receive(
            ":1.1",
            Incoming {
                actions: vec!["a".repeat(65), "label".into()],
                ..incoming(0)
            },
            Instant::now(),
        )
        .unwrap();
    assert!(store.snapshot().items[0].actions.is_empty());
}

#[test]
fn markup_images_and_icons_are_sanitized_and_bounded() {
    let mut store = Store::default();
    let raw = RawImage {
        width: 2,
        height: 2,
        rowstride: 8, // 2 RGBA pixels (8 bytes) per row, no padding
        has_alpha: true,
        bits_per_sample: 8,
        channels: 4,
        data: vec![
            255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 255, 10, 20, 30, 40,
        ],
    };
    let input = Incoming {
        body: "Build <b>ok</b> <a href=\"javascript:x\">bad</a>".into(),
        image_path: Some("/tmp/shot.png".into()),
        app_icon: Some("cargo".into()),
        image_data: Some(raw),
        ..incoming(0)
    };
    store.receive(":1.1", input, Instant::now()).unwrap();
    let notice = &store.snapshot().items[0];
    assert_eq!(notice.image_path.as_deref(), Some("/tmp/shot.png"));
    assert_eq!(notice.app_icon.as_deref(), Some("cargo"));
    let image = notice.image.as_ref().unwrap();
    assert_eq!((image.width, image.height), (2, 2));
    assert_eq!(image.rgba.len(), 16);
    assert_eq!(&image.rgba[..4], &[255, 0, 0, 255]);
    assert_eq!(notice.segments.len(), 3);
    assert_eq!(notice.segments[1].text, "ok");
    assert!(notice.segments[1].bold);
    assert!(
        notice.segments[2].link.is_none(),
        "javascript: href dropped"
    );
}

#[test]
fn malformed_images_drop_only_the_image_not_the_notification() {
    let mut store = Store::default();
    for raw in [
        // Oversized dimensions.
        RawImage {
            width: 300,
            height: 300,
            rowstride: 1200,
            has_alpha: false,
            bits_per_sample: 8,
            channels: 3,
            data: vec![0; 360_000],
        },
        // Short data buffer.
        RawImage {
            width: 4,
            height: 4,
            rowstride: 16,
            has_alpha: true,
            bits_per_sample: 8,
            channels: 4,
            data: vec![0; 8],
        },
        // Unsupported bits per sample.
        RawImage {
            width: 2,
            height: 2,
            rowstride: 16,
            has_alpha: true,
            bits_per_sample: 16,
            channels: 4,
            data: vec![0; 32],
        },
    ] {
        let input = Incoming {
            image_data: Some(raw),
            image_path: Some("relative/path.png".into()),
            app_icon: Some("../escape".into()),
            ..incoming(0)
        };
        store.receive(":1.1", input, Instant::now()).unwrap();
        let notice = &store.snapshot().items[0];
        assert!(notice.image.is_none());
        assert!(notice.image_path.is_none(), "relative image-path dropped");
        assert!(notice.app_icon.is_none(), "traversal app_icon dropped");
    }
    // RGB rows gain an opaque alpha channel and stride padding is skipped.
    let rgb = RawImage {
        width: 2,
        height: 1,
        rowstride: 8, // 2*3 bytes + 2 padding
        has_alpha: false,
        bits_per_sample: 8,
        channels: 3,
        data: vec![1, 2, 3, 4, 5, 6, 99, 99],
    };
    store
        .receive(
            ":1.1",
            Incoming {
                image_data: Some(rgb),
                ..incoming(0)
            },
            Instant::now(),
        )
        .unwrap();
    assert_eq!(
        store.snapshot().items[0].image.as_ref().unwrap().rgba,
        [1, 2, 3, 255, 4, 5, 6, 255]
    );
}

#[test]
fn popup_sounds_follow_urgency_and_silence() {
    use crate::config::Notifications as FocusConfig;
    let mut store = Store::default();
    store.configure_focus(
        FocusConfig {
            sound_normal: Some("message-new-instant".into()),
            sound_critical: Some("/usr/share/sounds/alert.ogg".into()),
            ..FocusConfig::default()
        },
        0,
    );
    let now = Instant::now();
    let (_, signals) = store.receive(":1.1", incoming(0), now).unwrap();
    assert_eq!(signals, vec![Signal::Sound("message-new-instant".into())]);
    let critical = Incoming {
        urgency: 2,
        ..incoming(-1)
    };
    let (_, signals) = store.receive(":1.1", critical, now).unwrap();
    assert!(signals.contains(&Signal::Sound("/usr/share/sounds/alert.ogg".into())));

    // Commands: names go to canberra -i, files to pw-play first.
    assert_eq!(
        super::sound_commands("dialog-warning"),
        vec![(
            "canberra-gtk-play".to_owned(),
            vec!["-i".to_owned(), "dialog-warning".to_owned()]
        )]
    );
    let file_cmds = super::sound_commands("/tmp/pop.wav");
    assert_eq!(file_cmds[0].0, "pw-play");
    assert_eq!(file_cmds[1].0, "canberra-gtk-play");

    // No popup (DND on) means no sound, even when configured.
    store.request(Request::Dnd { enabled: true }).unwrap();
    let (_, signals) = store.receive(":1.1", incoming(0), now).unwrap();
    assert!(signals.is_empty());

    // Unconfigured urgency stays silent.
    let mut quiet = Store::default();
    quiet.configure_focus(
        FocusConfig {
            sound_low: Some("low".into()),
            ..FocusConfig::default()
        },
        0,
    );
    let (_, signals) = quiet.receive(":1.1", incoming(0), now).unwrap();
    assert!(signals.is_empty(), "normal urgency has no sound configured");
}

#[test]
fn scheduled_focus_silences_popups_except_allow_listed_apps() {
    use crate::config::{FocusWindow, Notifications as FocusConfig};
    let mut store = Store::default();
    store.configure_focus(
        FocusConfig {
            focus_windows: vec![FocusWindow {
                start: "22:00".into(),
                end: "07:00".into(),
                days: Vec::new(),
            }],
            focus_allow_list: vec!["Signal".into()],
            ..FocusConfig::default()
        },
        0,
    );
    let now = Instant::now();
    // Monday 2026-12-07 21:00 UTC: outside the window, popups flow.
    store.set_wall_for_test(Some(1_796_677_200));
    store.receive(":1.1", incoming(0), now).unwrap();
    assert!(store.snapshot().items[0].popup);
    assert!(!store.snapshot().dnd);
    // 22:00: window starts; a normal app stays silent, Signal pops up.
    store.set_wall_for_test(Some(1_796_680_800));
    store.request(Request::RefreshFocus).unwrap();
    assert!(store.snapshot().dnd);
    assert!(!store.snapshot().items[0].popup, "pending popup withdrawn");
    store.receive(":1.1", incoming(0), now).unwrap();
    assert!(!store.snapshot().items[0].popup);
    assert_eq!(store.snapshot().unread, 2);
    let signal = Incoming {
        app_name: "signal".into(),
        ..incoming(0)
    };
    store.receive(":1.2", signal, now).unwrap();
    assert!(store.snapshot().items[0].popup, "allow-list breaks through");
    // Manual DND is a hard silence, even for allow-listed apps.
    store.request(Request::Dnd { enabled: true }).unwrap();
    store
        .receive(
            ":1.2",
            Incoming {
                app_name: "Signal".into(),
                ..incoming(0)
            },
            now,
        )
        .unwrap();
    assert!(!store.snapshot().items[0].popup);
    store.request(Request::Dnd { enabled: false }).unwrap();
    // Tuesday 07:00 UTC: window over; state.dnd clears on refresh and
    // new popups flow again (old ones are never replayed).
    store.set_wall_for_test(Some(1_796_713_200));
    store.request(Request::RefreshFocus).unwrap();
    assert!(!store.snapshot().dnd);
    assert!(store.snapshot().items.iter().all(|item| !item.popup));
    store.receive(":1.1", incoming(0), now).unwrap();
    assert!(store.snapshot().items[0].popup);
}

#[test]
fn a_lost_bus_keeps_history_but_invalidates_actions_popups_and_timers() {
    let mut store = Store::default();
    let (id, _) = store
        .receive(":1.1", incoming(2000), Instant::now())
        .unwrap();
    let revision = store.snapshot().items[0].revision;
    store.offline("Session bus disconnected");
    let state = store.snapshot();
    assert_eq!(state.items.len(), 1);
    assert!(!state.available && !state.items[0].popup && !state.items[0].active);
    assert!(store.deadline().is_none());
    assert!(store
        .request(Request::Invoke {
            id,
            revision,
            key: "default".into()
        })
        .is_err());
}
