use super::*;
use crate::ui::http_fixture;
use egui::{accesskit, pos2, vec2, Context, Event, Rect, Shape};
use musicfs_player_core::Player;
use serde_json::json;

#[test]
fn track_actions_fit_their_cell_and_dispatch_queue_without_playing() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let server = runtime.block_on(http_fixture::session(|_| {
        json!({
            "trackId": "song", "title": "Song", "artists": [{"name": "Artist"}], "albums": [],
            "selectedSource": {
                "sourceTrackId": "file", "providerInstanceId": "files",
                "displayName": "track.flac", "availability": "available"
            }
        })
    }));
    let activity = server.listen_activity(|| {});
    let player = Player::new(|_| Err("No playback requested".into())).unwrap();
    let svc = Services {
        runtime: runtime.handle(),
        server: &server,
        activity: &activity,
        player: &player,
    };
    let mut data = Catalog::default();
    data.tracks
        .items
        .push(runtime.block_on(server.library_track("song")).unwrap());
    let ctx = Context::default();
    ctx.enable_accesskit();
    let mut frame = |width, events| {
        let mut event = None;
        let output = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let rect = Rect::from_min_size(pos2(10., 10.), vec2(width, HEIGHT));
                    event = row::show(
                        ui,
                        rect,
                        &Columns::new(width, true),
                        &mut data,
                        &Actions::default(),
                        svc,
                        0,
                        1,
                        true,
                        None,
                        Status::Idle,
                    );
                });
            },
        );
        (output.platform_output.accesskit_update.unwrap(), event)
    };
    for (width, count) in [
        (320., 1),
        (615., 2),
        (700., 3),
        (810., 4),
        (910., 5),
        (1600., 5),
    ] {
        let (tree, _) = frame(width, vec![]);
        let cell = Columns::new(width, true)
            .cells(Rect::from_min_size(pos2(10., 10.), vec2(width, HEIGHT)))[8];
        let mut controls = tree
            .nodes
            .iter()
            .filter(|(_, node)| {
                node.role() == accesskit::Role::Button
                    && node
                        .bounds()
                        .is_some_and(|r| r.x0 >= f64::from(cell.left()))
            })
            .collect::<Vec<_>>();
        controls.sort_by(|a, b| {
            a.1.bounds()
                .unwrap()
                .x0
                .total_cmp(&b.1.bounds().unwrap().x0)
        });
        assert_eq!(controls.len(), count, "width={width}");
        assert_eq!(controls.last().unwrap().1.label(), Some(tr("更多操作")));
        let mut previous = f64::from(cell.left());
        for (_, control) in &controls {
            let bounds = control.bounds().unwrap();
            assert!(bounds.x0 >= previous && bounds.x1 <= f64::from(cell.right()));
            assert!(bounds.x1 - bounds.x0 >= 36.);
            previous = bounds.x1;
        }
        if count >= 4 {
            let target = controls[count - 2];
            assert_eq!(target.1.label(), Some(tr("加入队列")));
            let click = Event::AccessKitActionRequest(accesskit::ActionRequest {
                action: accesskit::Action::Click,
                target: target.0,
                data: None,
            });
            assert!(matches!(
                frame(width, vec![click]).1,
                Some(RowEvent::Action(Action::Queue, false))
            ));
        }
    }
}

#[test]
fn row_activation_distinguishes_keyboard_from_single_pointer_clicks() {
    let ctx = Context::default();
    let rect = Rect::from_min_size(pos2(20., 20.), vec2(380., HEIGHT));
    let frame = |events| {
        let mut activated = false;
        let _ = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let row = view::row_background(ui, rect, false);
                    row.request_focus();
                    activated = view::activated(&row);
                });
            },
        );
        activated
    };
    let pos = rect.center();
    let pointer = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    assert!(!frame(vec![]));
    assert!(!frame(vec![Event::PointerMoved(pos), pointer(true)]));
    assert!(!frame(vec![pointer(false)]));
    assert!(frame(vec![Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]));
}

#[test]
fn selected_rows_fade_without_moving_controls_and_can_skip_motion() {
    let rect = Rect::from_min_size(pos2(20., 20.), vec2(380., HEIGHT));
    let ctx = Context::default();
    let frame = |marked| {
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let response = view::row_background(ui, rect, marked);
                assert_eq!(response.rect, rect);
            });
        });
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                Shape::Rect(r) if r.rect == rect => Some(r.fill),
                _ => None,
            })
            .unwrap()
    };
    let start = frame(false);
    let colors: Vec<_> = (0..24).map(|_| frame(true)).collect();
    let end = *colors.last().unwrap();
    assert_ne!(start, end);
    assert!(colors.iter().any(|&color| color != start && color != end));
    ctx.style_mut(|style| style.animation_time = 0.);
    assert_eq!(frame(false), start);
    assert_eq!(frame(true), end);
}

#[test]
fn playback_motion_respects_reduced_motion_and_offscreen_rows() {
    let ctx = Context::default();
    let frame = |status, time, top| {
        let output = ctx.run(
            egui::RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(320., 120.))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let rect = Rect::from_min_size(pos2(20., top), vec2(42., HEIGHT));
                    indicator::show(ui, rect, status, 1);
                });
            },
        );
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                Shape::Rect(r) if r.rect.width() == 3. => Some(r.rect),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    for (index, status) in [Status::Playing, Status::Loading].into_iter().enumerate() {
        let time = index as f64 * 2.;
        ctx.style_mut(|style| style.animation_time = 0.15);
        let initial = frame(status, time, 20.);
        assert_eq!(initial.len(), 3);
        assert_ne!(initial, frame(status, time + 0.3, 20.));
        assert!(frame(status, time + 0.4, 180.).is_empty());
        ctx.style_mut(|style| style.animation_time = 0.);
        let still = frame(status, time + 0.5, 20.);
        assert_eq!(still.len(), 3);
        assert_eq!(still, frame(status, time + 0.8, 20.));
    }
}
