use super::*;
use egui::{
    accesskit::{Action, ActionRequest, Node, NodeId, TreeUpdate},
    Event, Key, Modifiers, Pos2, Rect,
};

fn node<'a>(tree: &'a TreeUpdate, label: &str) -> (NodeId, &'a Node) {
    let (id, node) = tree
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some(label))
        .unwrap_or_else(|| panic!("Missing control {label}"));
    (*id, node)
}

fn action(id: NodeId, action: Action) -> Event {
    Event::AccessKitActionRequest(ActionRequest {
        target: id,
        action,
        data: None,
    })
}

fn input(width: f32, events: Vec<Event>) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 180.))),
        events,
        ..Default::default()
    }
}

#[test]
fn both_time_buttons_toggle_independently_and_fit_between_transport_and_queue() {
    let ctx = Context::default();
    ctx.enable_accesskit();
    style::apply(&ctx, "dark", "system");
    let mut panel = PlayerUi::default();
    let player = Player::new(|_| Err("Unexpected playback".into())).unwrap();
    panel.snapshot.queue = vec![serde_json::from_value(serde_json::json!({
        "id": "song", "title": "Title", "artists": []
    }))
    .unwrap()]
    .into();
    panel.snapshot.index = Some(0);
    panel.snapshot.duration_ms = Some(90_000);
    panel.snapshot.position_ms = 10_000;
    let draw = |panel: &mut PlayerUi, width, events| {
        ctx.run(input(width, events), |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    panel.bar(ui, &player, 0.42, 0.42, &mut None, |_, _| {});
                });
        })
        .platform_output
        .accesskit_update
        .unwrap()
    };
    let elapsed = tr("当前时间，点击显示剩余时间");
    let total = tr("总时间，点击显示剩余时间");
    let left = tr("剩余时间，点击显示当前时间");
    let right = tr("剩余时间，点击显示总时间");
    for width in [660., 850., 851., 1150., 1151., 1440.] {
        let tree = draw(&mut panel, width, vec![]);
        let bounds = |label| node(&tree, label).1.bounds().unwrap();
        let queue = bounds(tr("播放队列"));
        let next = bounds(tr("下一首"));
        assert!(next.x1 <= queue.x0);
        if width <= 850. {
            assert!(!tree.nodes.iter().any(|(_, n)| n.label() == Some(elapsed)));
        } else {
            assert!(next.x1 <= bounds(elapsed).x0);
            assert!(bounds(elapsed).x1 < bounds(total).x0);
            assert!(bounds(total).x1 <= queue.x0);
        }
        for placeholder in ["未知歌手", "暂无作者", "暂无编码信息"] {
            assert!(!tree
                .nodes
                .iter()
                .any(|(_, n)| n.value() == Some(tr(placeholder))));
        }
    }
    let tree = draw(&mut panel, 920., vec![]);
    draw(
        &mut panel,
        920.,
        vec![action(node(&tree, elapsed).0, Action::Click)],
    );
    let tree = draw(&mut panel, 920., vec![]);
    assert_eq!(node(&tree, left).1.description(), Some("-1:20"));
    assert_eq!(node(&tree, total).1.description(), Some("1:30"));
    draw(
        &mut panel,
        920.,
        vec![action(node(&tree, total).0, Action::Click)],
    );
    panel.snapshot.position_ms = 93_000;
    let tree = draw(&mut panel, 920., vec![]);
    assert_eq!(node(&tree, right).1.description(), Some("-0:00"));
    panel.snapshot.duration_ms = None;
    let tree = draw(&mut panel, 920., vec![]);
    assert_eq!(node(&tree, left).1.description(), Some("—"));
}

#[test]
fn timeline_keyboard_uses_actual_seek_range_and_reduced_motion_is_immediate() {
    let ctx = Context::default();
    ctx.enable_accesskit();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut panel = PlayerUi::default();
    panel.snapshot.seek_range_ms = Some((5_000, 95_070));
    panel.snapshot.seekable = true;
    panel.snapshot.position_ms = 15_000;
    let mut draw = |events| {
        let mut seek = None;
        let output = ctx.run(input(900., events), |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    seek = panel.timeline(ui, ui.available_rect_before_wrap());
                });
        });
        (seek, output)
    };
    let (_, frame) = draw(vec![]);
    let tree = frame.platform_output.accesskit_update.unwrap();
    let (slider, control) = node(&tree, tr("曲目进度"));
    assert!(control.bounds().unwrap().height() >= 22.);
    let (_, frame) = draw(vec![
        action(slider, Action::Focus),
        Event::PointerMoved(egui::pos2(50., 18.)),
    ]);
    assert!(frame.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Circle(c) if c.radius == 6. && c.fill != egui::Color32::TRANSPARENT
    )));
    for (key, expected) in [
        (Key::PageUp, 24_007),
        (Key::PageDown, 5_993),
        (Key::End, 95_070),
        (Key::Home, 5_000),
    ] {
        let (seek, _) = draw(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        assert_eq!(seek, Some(expected));
        assert_eq!(draw(vec![]).0, None);
    }
}

#[test]
fn queue_starts_at_current_song_then_keeps_manual_scroll_position() {
    let ctx = Context::default();
    ctx.enable_accesskit();
    let track: Track = serde_json::from_value(serde_json::json!({
        "id": "song", "title": "Title", "artists": ["Artist"], "forcedSourceTrackId": "opaque-id"
    }))
    .unwrap();
    let mut snapshot = PlayerSnapshot {
        queue: vec![track; 100].into(),
        index: Some(70),
        ..Default::default()
    };
    let draw = |snapshot: &PlayerSnapshot, scroll_to_top| {
        let mut y = 0.;
        let output = ctx.run(input(420., vec![]), |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    let id = ui.make_persistent_id(egui::Id::new("queue-tracks"));
                    if scroll_to_top {
                        let mut state = egui::scroll_area::State::load(ctx, id).unwrap();
                        state.offset.y = 0.;
                        state.store(ctx, id);
                    }
                    queue_list::show(ui, snapshot, &mut Default::default());
                    y = egui::scroll_area::State::load(ctx, id).unwrap().offset.y;
                });
        });
        let tree = output.platform_output.accesskit_update.unwrap();
        assert!(tree
            .nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Title · Artist")));
        y
    };
    let initial = draw(&snapshot, false);
    let current_top = (queue_list::ROW_HEIGHT + 1.) * 70.;
    assert!(initial < current_top && current_top + queue_list::ROW_HEIGHT <= initial + 168.);
    assert_eq!(draw(&snapshot, true), 0.);
    snapshot.index = Some(71);
    assert_eq!(draw(&snapshot, false), 0.);
}
