use super::*;
use serde_json::json;

#[test]
fn online_queue_uses_resolved_metadata_and_falls_back_to_listing_art() {
    let fallback = serde_json::from_value::<TrackInfo>(json!({
        "externalId": "item", "title": "Listing title", "artists": ["Listing artist"],
        "coverUrl": "https://music.example/cover.jpg"
    }))
    .unwrap();
    let listed = online_playlist_track("song".into(), fallback.clone());
    assert_eq!(listed.id, "song");
    assert!(listed.source_track_id.is_none() && listed.forced_source_track_id.is_none());
    assert_eq!(listed.cover(), fallback.cover_url.as_deref());
    let mut response = json!({
        "providerInstanceId": "provider", "assetId": "asset", "availability": "available",
        "sourceTrackId": "playable"
    });
    let queue = online_queue_track(
        "song".into(),
        serde_json::from_value(response.clone()).unwrap(),
        fallback.clone(),
    );
    assert_eq!(queue.cover(), fallback.cover_url.as_deref());
    assert_eq!(queue.title, fallback.title);
    assert!(!queue.source_only);
    assert_eq!(queue.id, "song");
    assert_eq!(queue.forced_source_track_id.as_deref(), Some("playable"));
    assert_eq!(queue.source_track_id.as_deref(), Some("playable"));

    let path = "/api/v1/source-tracks/playable/online-artwork";
    response["onlineCoverPath"] = json!(path);
    response["title"] = json!("Resolved title");
    let queue = online_queue_track(
        "song".into(),
        serde_json::from_value(response.clone()).unwrap(),
        fallback.clone(),
    );
    assert_eq!(queue.cover(), Some(path));
    assert_eq!(queue.title, "Resolved title");
    response["coverObjectId"] = json!("cover");
    let queue = online_queue_track(
        "song".into(),
        serde_json::from_value(response).unwrap(),
        fallback,
    );
    assert_eq!(queue.cover(), Some("cover"));
}

#[test]
fn remote_playlist_play_next_and_play_all_register_canonical_tracks() {
    use crate::{
        browse::{BrowseAction, OnlinePlaylistDetail},
        ui::{http_fixture, Artwork},
    };
    use eframe::egui::{
        self,
        accesskit::{Action, ActionRequest},
        Event,
    };
    use std::{
        cell::RefCell,
        sync::atomic::{AtomicUsize, Ordering},
    };

    let runtime = tokio::runtime::Runtime::new().unwrap();
    let registered = AtomicUsize::new(0);
    let server = runtime.block_on(http_fixture::session(move |url| {
        if url.path().ends_with("/playlist-track-sources") {
            let ids = match registered.fetch_add(1, Ordering::Relaxed) {
                0 => vec!["canonical-1"],
                1 => vec!["canonical-1"],
                2 => vec!["canonical-1", "canonical-2"],
                _ => panic!("Unexpected playlist registration"),
            };
            return json!({"items": ids.into_iter().map(|id| json!({"trackId":id,"sourceTrackId":"fixed-version"})).collect::<Vec<_>>()});
        }
        if !url.path().ends_with("/playlists/list/tracks") { return json!({"items":[]}); }
        let second = url.query_pairs().any(|(k, v)| k == "cursor" && v == "second");
        let id = if second {"second"} else {"first"};
        json!({"playlist":{"externalId":"list","title":"Remote playlist"},
            "items":[{"externalId":id,"position":u32::from(second),"addedFrom":(!second).then_some(json!({"kind":"artist","id":"original-artist","name":"First artist"})),"track":{"externalId":id,"title":id,"artists":[]}}],
            "nextCursor":(!second).then_some("second"),"complete":true,"observedAt":"2026-01-01"})
    }));
    let player = Player::new(|_| Err("Unexpected playback".into())).unwrap();
    let activity = server.listen_activity(|| {});
    let svc = Services {
        runtime: runtime.handle(),
        activity: &activity,
        server: &server,
        player: &player,
    };
    let mut detail =
        OnlinePlaylistDetail::new("provider", "account", "list", None, true, "Cloud".into());
    let mut art = Artwork::default();
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let output = RefCell::new(None);
    let mut frame = |events| {
        ctx.run(
            egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200., 500.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if let Some(action) = detail.show(ui, svc, &mut art, |_, _| {}) {
                        output.replace(Some(action));
                    }
                });
            },
        )
        .platform_output
        .accesskit_update
        .unwrap()
    };
    for (i, label) in [
        crate::i18n::tr("播放 {0}").replace("{0}", "first"),
        crate::i18n::tr("下一首播放").into(),
        crate::i18n::tr("播放全部").into(),
        crate::i18n::tr("来自 {0}").replace(
            "{0}",
            &format!("{} · First artist", crate::i18n::tr("歌手")),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let deadline = Instant::now() + Duration::from_secs(5);
        let button = loop {
            if let Some((id, _)) = frame(vec![])
                .nodes
                .into_iter()
                .find(|(_, n)| n.label() == Some(&label) && !n.is_disabled())
            {
                break id;
            }
            assert!(
                Instant::now() < deadline,
                "Playlist action missing: {label}"
            );
            std::thread::sleep(Duration::from_millis(5));
        };
        frame(vec![Event::AccessKitActionRequest(ActionRequest {
            action: Action::Click,
            target: button,
            data: None,
        })]);
        while output.borrow().is_none() {
            assert!(
                Instant::now() < deadline,
                "Playlist action timed out: {label}"
            );
            frame(vec![]);
            std::thread::sleep(Duration::from_millis(5));
        }
        let tracks = match (i, output.take().unwrap()) {
            (0, BrowseAction::Play(t)) | (1, BrowseAction::Next(t)) => vec![t],
            (2, BrowseAction::PlayAll(tracks)) => tracks,
            (3, BrowseAction::OpenOrigin(origin)) => {
                assert_eq!(origin.id, "original-artist");
                continue;
            }
            _ => panic!("Unexpected playlist action"),
        };
        assert_eq!(tracks.len(), if i == 2 { 2 } else { 1 });
        for (n, track) in tracks.iter().enumerate() {
            assert_eq!(track.id, format!("canonical-{}", n + 1));
            let origin = track.playback_origin.as_ref().unwrap();
            assert_eq!(origin.platform_id, "list");
            assert_eq!(origin.provider_instance_id, "provider");
            assert_eq!(origin.name, "Remote playlist");
            assert!(track.source_track_id.is_none() && track.forced_source_track_id.is_none());
        }
    }
}
