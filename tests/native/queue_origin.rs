use super::*;
use eframe::egui::{
    accesskit::{Role, TreeUpdate},
    Event, Modifiers, PointerButton,
};
use musicfs_player_core::OriginKind;

fn paint(
    ctx: &egui::Context,
    track: &Track,
    events: Vec<Event>,
) -> (TreeUpdate, Option<RowAction>) {
    let mut action = None;
    let mut cover_seen = false;
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(420., 120.))),
        events,
        ..Default::default()
    };
    let output = ctx.run(input, |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let mut tools = RowUi {
                    cover: Some(&mut |_, rect, t| {
                        assert_eq!(rect.size(), egui::Vec2::splat(38.));
                        assert_eq!(t.cover(), Some("cover"));
                        cover_seen = true;
                    }),
                    favorite: Some(&mut |_, _| Some(false)),
                    action: None,
                };
                track_row(ui, track, 0, false, Status::Idle, &mut tools);
                action = tools.action;
            });
    });
    assert!(cover_seen);
    (output.platform_output.accesskit_update.unwrap(), action)
}

fn bounds(tree: &TreeUpdate, label: &str) -> egui::accesskit::Rect {
    tree.nodes
        .iter()
        .map(|(_, n)| n)
        .find(|n| n.label() == Some(label))
        .unwrap_or_else(|| panic!("Missing control {label}"))
        .bounds()
        .unwrap()
}

#[test]
fn queue_links_and_hover_buttons_open_their_own_targets_and_preserve_row_height() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let origin = PlaybackOrigin::named(OriginKind::Playlist, "original-list", "Evening");
    let track:Track=serde_json::from_value(serde_json::json!({"id":"song","title":"Song", "artists":["One","Two"], "artistIds":["id1","id2"],"durationMs":60000,"coverObjectId":"cover"})).unwrap();
    let origin_label = tr("来自 {0}").replace("{0}", &origin_label(&origin));
    let mut track = track.from_origin(&origin);
    let (idle, _) = paint(&ctx, &track, vec![]);
    let height = |tree: &TreeUpdate| {
        let row = tree
            .nodes
            .iter()
            .map(|(_, n)| n)
            .find(|n| n.label().is_some_and(|s| s.starts_with("Song ·")))
            .unwrap()
            .bounds()
            .unwrap();
        row.y1 - row.y0
    };
    assert!(!idle
        .nodes
        .iter()
        .any(|(_, n)| n.label() == Some(&origin_label)));
    let row = idle
        .nodes
        .iter()
        .find(|(_, n)| n.label().is_some_and(|s| s.starts_with("Song ·")))
        .unwrap()
        .0;
    let focus = Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
        action: egui::accesskit::Action::Focus,
        target: row,
        data: None,
    });
    paint(&ctx, &track, vec![focus]);
    let (focused, _) = paint(&ctx, &track, vec![]);
    assert!(focused
        .nodes
        .iter()
        .any(|(_, n)| n.label() == Some(origin_label.as_str())));
    let at = egui::pos2(23., 20.);
    let (tree, _) = paint(&ctx, &track, vec![Event::PointerMoved(at)]);
    assert_eq!(height(&tree), height(&idle));
    let controls = [
        origin_label.as_str(),
        tr("加入收藏"),
        tr("加入歌单"),
        tr("更多操作"),
    ]
    .map(|label| bounds(&tree, label));
    assert!(controls
        .windows(2)
        .all(|w| w[0].x1 <= w[1].x0 && w[0].y0 == w[1].y0));
    let click = |label: &str| {
        let b = bounds(&tree, label);
        let p = egui::pos2((b.x0 + b.x1) as f32 / 2., (b.y0 + b.y1) as f32 / 2.);
        let button = |pressed| Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        paint(&ctx, &track, vec![Event::PointerMoved(p), button(true)]);
        paint(&ctx, &track, vec![button(false)]).1
    };
    assert!(matches!(click(&origin_label),Some(RowAction::Origin(o)) if o==origin));
    assert!(matches!(click("Two"),Some(RowAction::Artist(id,name)) if id=="id2" && name=="Two"));
    assert!(
        matches!(click(tr("加入歌单")),Some(RowAction::Add(t)) if t.playback_origin.as_ref()==Some(&origin))
    );
    track.playback_origin = None;
    let (unknown, _) = paint(&ctx, &track, vec![Event::PointerMoved(at)]);
    assert!(unknown
        .nodes
        .iter()
        .map(|(_, n)| n)
        .any(|n| n.role() == Role::Button
            && n.label() == Some(tr("未记录来源"))
            && n.is_disabled()));
}
