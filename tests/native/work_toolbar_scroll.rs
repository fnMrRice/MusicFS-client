use super::*;
use egui::accesskit::{Node, Rect, TreeUpdate};
use musicfs_player_core::Player;
use serde_json::json;
use std::time::{Duration, Instant};

#[path = "http_fixture.rs"]
mod http_fixture;

fn node<'a>(tree: &'a TreeUpdate, label: &str) -> Option<&'a Node> {
    tree.nodes
        .iter()
        .map(|(_, node)| node)
        .find(|node| node.label() == Some(tr(label)))
}

fn bounds(tree: &TreeUpdate, label: &str) -> Rect {
    node(tree, label)
        .and_then(Node::bounds)
        .unwrap_or_else(|| panic!("Missing control: {label}"))
}

#[test]
fn scrolling_the_work_gallery_keeps_the_toolbar_in_place_and_clickable() {
    let albums: Vec<_> = (0..40).map(|i| json!({
        "workId":format!("album-{i}"), "contentType":"cd_album", "title":format!("Album {i:02}"),
        "description":"", "credits":[], "tags":[], "showInTrackList":false, "revision":1
    })).collect();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(http_fixture::session(move |url| {
        if url.path() == "/api/v1/works" {
            json!({"items":albums})
        } else {
            json!({})
        }
    }));
    let activity = server.listen_activity(|| {});
    let player = Player::new(|_| Err("Unexpected playback".into())).unwrap();
    let svc = Services {
        runtime: rt.handle(),
        server: &server,
        player: &player,
        activity: &activity,
    };
    let kind = WorkType {
        id: "cd_album".into(),
        plugin_id: "fixture.discs".into(),
        name: "CD".into(),
        icon: "disc".into(),
        separate_history: false,
        track_list_optional: true,
        credit_roles: vec![],
        external_id_namespaces: vec![],
    };
    let mut works = Works::default();
    let mut art = Artwork::default();
    let mut view = WorkView::Masonry;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut frame = |view: &mut WorkView, events| {
        let input = egui::RawInput {
            events,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(980., 600.),
            )),
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                works.show(ui, svc, &mut art, &kind, view, None);
            });
        })
        .platform_output
        .accesskit_update
        .unwrap()
    };
    let end = Instant::now() + Duration::from_secs(5);
    while node(&frame(&mut view, vec![]), "Album 06").is_none() {
        assert!(Instant::now() < end, "Gallery failed to load works");
        std::thread::sleep(Duration::from_millis(8));
    }
    let before = frame(&mut view, vec![]);
    let labels = [
        "筛选",
        "瀑布流视图",
        "列表视图",
        "卡片视图",
        "刷新列表",
        "创建专辑",
    ];
    let fixed = labels.map(|label| bounds(&before, label));
    let item = bounds(&before, "Album 06");
    frame(
        &mut view,
        vec![
            egui::Event::PointerMoved(egui::pos2(420., 400.)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., -144.),
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let mut scrolled = frame(&mut view, vec![]);
    for _ in 0..30 {
        if bounds(&scrolled, "Album 06").y0 < item.y0 - 80. {
            break;
        }
        scrolled = frame(&mut view, vec![]);
    }
    assert!(
        bounds(&scrolled, "Album 06").y0 < item.y0 - 80.,
        "Works did not scroll"
    );
    assert_eq!(labels.map(|label| bounds(&scrolled, label)), fixed);
    for (label, mode) in [
        ("列表视图", WorkView::List),
        ("卡片视图", WorkView::Cards),
        ("瀑布流视图", WorkView::Masonry),
    ] {
        let button = bounds(&scrolled, label);
        let pos = egui::pos2(
            ((button.x0 + button.x1) / 2.) as f32,
            ((button.y0 + button.y1) / 2.) as f32,
        );
        let click = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut view, vec![egui::Event::PointerMoved(pos), click(true)]);
        frame(&mut view, vec![click(false)]);
        assert_eq!(view, mode);
        scrolled = frame(&mut view, vec![]);
        assert_eq!(labels.map(|label| bounds(&scrolled, label)), fixed);
    }
}
