use crate::i18n::tr;
use crate::ui::{http_fixture, navigation::Screen, Services, SignedUi};
use eframe::egui::{
    self,
    accesskit::{Action, ActionRequest, NodeId, Role},
};
use musicfs_player_core::Player;
use serde_json::json;
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

#[test]
fn ignored_sources_have_only_individual_restore_actions() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (tx, rx) = mpsc::channel();
    let server = rt.block_on(http_fixture::session_with_response(move |method, url| {
        if method == "PUT" {
            tx.send(url.path().to_owned()).unwrap();
            return ("204 No Content", "", vec![]);
        }
        let mut body = json!({"items": []});
        if url.path() == "/api/v1/library/tracks" &&
            url.query_pairs().any(|(k, v)| k == "ignoredOnly" && v == "true") {
            let source = |id| json!({"sourceTrackId":id, "displayName":id, "availability":"available", "providerInstanceId":"files"});
            let mut first = source("first-source");
            first["versions"] = json!([source("second-source")]);
            body = json!({"items":[{"trackId":"song", "title":"Ignored song", "artists":[], "albums":[], "selectedSource":first}]});
        }
        ("200 OK", "application/json", body.to_string().into_bytes())
    }));
    let player = Player::new(|_| Err("Unexpected playback".into())).unwrap();
    let activity = server.listen_activity(|| {});
    let svc = Services {
        runtime: rt.handle(),
        server: &server,
        player: &player,
        activity: &activity,
    };
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = SignedUi::default();
    let frame = |app: &mut SignedUi, target: Option<NodeId>| {
        let events = target
            .into_iter()
            .map(|target| {
                egui::Event::AccessKitActionRequest(ActionRequest {
                    action: Action::Click,
                    target,
                    data: None,
                })
            })
            .collect();
        ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.page(ui, svc));
            },
        )
        .platform_output
        .accesskit_update
        .unwrap()
    };
    for label in ["更多", "显示已忽略音乐"] {
        let tree = frame(&mut app, None);
        let button = tree
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(tr(label)))
            .unwrap();
        frame(&mut app, Some(button.0));
    }
    assert!(app.screen == Screen::IgnoredTracks);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let tree = frame(&mut app, None);
        if !app.ignored_tracks.items.is_empty() {
            let buttons: Vec<_> = tree
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == Role::Button)
                .collect();
            assert_eq!(buttons.len(), 2);
            assert!(buttons
                .iter()
                .all(|(_, n)| n.label() == Some(tr("取消忽略"))));
            frame(&mut app, Some(buttons[1].0));
            break;
        }
        assert!(Instant::now() < deadline, "Ignored sources did not load");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(5)).unwrap(),
        "/api/v1/library/sources/second-source/ignored"
    );
}
