use crate::i18n::tr;
use crate::ui::Services;
use crate::ui::{actions::Actions, catalog::Catalog, http_fixture};
use eframe::egui;
use egui::accesskit::{Action, ActionRequest, Role, TreeUpdate};
use musicfs_player_core::Player;
use serde_json::json;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

#[test]
fn source_buttons_pin_play_and_queue_without_replacing_the_track_entry() {
    let rev = AtomicU64::new(1);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let server = runtime.block_on(http_fixture::session(move |url| {
        let version = |id: &str| json!({"sourceTrackId":id,"providerInstanceId":"files","displayName":id,"availability":"available"});
        match url.path() {
            "/api/v1/matching/revision" => json!({"revision":rev.load(Ordering::SeqCst)}),
            "/api/v1/matching/default-source" => json!({"revision":rev.fetch_add(1, Ordering::SeqCst) + 1}),
            "/api/v1/library/tracks/song" => {
                let mut first = version("file");
                if rev.load(Ordering::SeqCst) % 2 == 0 {
                    first["manualSourceTrackId"] = json!("file");
                }
                json!({"trackId":"song","title":"Song","artists":[],"albums":[],"selectedSource":first})
            }
            _ => json!({"items":[]})
        }
    }));
    let activity = server.listen_activity(|| {});
    let player = Player::new(|_| Err("Test playback".into())).unwrap();
    let svc = Services {
        runtime: runtime.handle(),
        server: &server,
        activity: &activity,
        player: &player,
    };
    let track = runtime.block_on(server.library_track("song")).unwrap();
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut data = Catalog::default();
    let mut actions = Actions::default();
    data.tracks.items.push(track.clone());
    player
        .play_track(crate::ui::data::queue_track(&data.tracks.items[0]).unwrap())
        .unwrap();
    let mut frame = |events| {
        ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if !data.versions.is_open(0) {
                        data.versions.toggle(ui, svc, 0, &track);
                    }
                    data.poll_versions(ui, svc);
                    data.versions.source(
                        ui,
                        svc,
                        &data.tracks.items,
                        0,
                        0,
                        &data.providers,
                        None,
                        &mut actions,
                    );
                });
            },
        )
        .platform_output
        .accesskit_update
        .unwrap()
    };
    fn find<'a>(
        tree: &'a TreeUpdate,
        label: &str,
    ) -> Option<&'a (egui::accesskit::NodeId, egui::accesskit::Node)> {
        tree.nodes
            .iter()
            .find(|(_, n)| n.label() == Some(tr(label)) && !n.is_disabled())
    }
    let click = |target| {
        vec![egui::Event::AccessKitActionRequest(ActionRequest {
            action: Action::Click,
            target,
            data: None,
        })]
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut tree = frame(vec![]);
    for (toggle, label) in [
        ("设为默认版本", "默认"),
        ("取消默认", "默认(手动)"),
        ("设为默认版本", "默认"),
    ] {
        while find(&tree, toggle).is_none() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
            tree = frame(vec![]);
        }
        let toggle_node = find(&tree, toggle).unwrap();
        let play = find(&tree, "播放此版本").unwrap();
        let next = find(&tree, "下一首播放").unwrap();
        assert!(toggle_node.1.bounds().unwrap().x1 <= play.1.bounds().unwrap().x0);
        assert!(play.1.bounds().unwrap().x1 <= next.1.bounds().unwrap().x0);
        assert!(tree.nodes.iter().any(|(_, n)| n.role() == Role::Label
            && n.value().is_some_and(|text| text.ends_with(tr(label)))));
        if label == "默认(手动)" {
            frame(click(play.0));
            frame(click(next.0));
            let snapshot = player.snapshot().unwrap();
            assert_eq!(snapshot.queue.len(), 2);
            assert_eq!(snapshot.queue[0].forced_source_track_id, None);
            assert_eq!(
                snapshot.queue[1].forced_source_track_id.as_deref(),
                Some("file")
            );
        }
        tree = frame(click(toggle_node.0));
    }
}
