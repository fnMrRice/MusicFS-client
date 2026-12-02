use super::*;
use crate::ui::http_fixture::session;
use egui::accesskit::{Action, ActionRequest, NodeId};
use musicfs_player_core::Player;
use serde_json::json;
use std::time::{Duration, Instant};

#[test]
fn category_info_follows_album_and_artist_and_shows_their_saved_metadata() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let server = runtime.block_on(session(|url| match url.path() {
        "/api/v1/library/albums/record" => json!({
            "albumId":"record","name":"Record","originalName":"Original record","sourceLinks":[]
        }),
        "/api/v1/library/albums/record/scraped-fields" => json!({"items":[
            {"field":"albumDetails","item":{"artist":"Band","description":"Sleeve notes"}}
        ]}),
        "/api/v1/library/artists/band" => json!({
            "artistId":"band","name":"Band","localizedNames":[{"language":"zh","title":"乐队"}]
        }),
        _ => json!({"items":[]}),
    }));
    let player = Player::new(|_| Err("Unexpected playback".into())).unwrap();
    let activity = server.listen_activity(|| {});
    let svc = Services {
        runtime: runtime.handle(),
        server: &server,
        activity: &activity,
        player: &player,
    };
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut catalog = Catalog::default();
    for (tab, id, name, button, fields, size) in [
        (
            CategoryTab::Album,
            "record",
            "Record",
            "专辑信息",
            &["Original record", "Sleeve notes"][..],
            egui::vec2(1000., 780.),
        ),
        (
            CategoryTab::Artist,
            "band",
            "Band",
            "歌手信息",
            &["zh", "乐队"][..],
            egui::vec2(1000., 780.),
        ),
        (
            CategoryTab::Album,
            "record",
            "Record",
            "专辑信息",
            &["Original record", "Sleeve notes"][..],
            egui::vec2(660., 500.),
        ),
    ] {
        catalog.open_credit(tab, id.to_owned(), name.to_owned());
        let mut frame = |click: Option<NodeId>| {
            let events = click
                .into_iter()
                .map(|target| {
                    egui::Event::AccessKitActionRequest(ActionRequest {
                        target,
                        action: Action::Click,
                        data: None,
                    })
                })
                .collect();
            ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        catalog.library(ui, svc);
                    });
                },
            )
            .platform_output
            .accesskit_update
            .unwrap()
        };
        let tree = frame(None);
        let (target, _) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(tr(button)))
            .unwrap();
        frame(Some(*target));
        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            let tree = frame(None);
            let contains = |text: &str| {
                tree.nodes
                    .iter()
                    .any(|(_, n)| n.value() == Some(text) || n.label() == Some(text))
            };
            if fields.iter().all(|f| contains(f)) {
                if tab == CategoryTab::Artist {
                    assert!(!contains("Sleeve notes"));
                }
                break;
            }
            assert!(Instant::now() < deadline, "Missing metadata for {id}");
            std::thread::sleep(Duration::from_millis(8));
        }
        if size.y == 500. {
            let tree = frame(None);
            let (close, _) = tree
                .nodes
                .iter()
                .find(|(_, n)| n.label() == Some(tr("关闭")))
                .unwrap();
            frame(Some(*close));
            assert!(catalog
                .category
                .as_ref()
                .is_some_and(|(current, _)| current == id));
            assert!(!catalog.info.expanded && !catalog.info.overlay);
        }
    }
}
