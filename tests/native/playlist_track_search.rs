use super::*;
use crate::browse::OnlinePlaylistDetail;
use egui::{
    accesskit::{Action, ActionRequest, Role, TreeUpdate},
    Event, Key, Modifiers,
};
use musicfs_player_core::Player;
use musicfs_server_adapter::ServerSession;
use serde_json::json;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

async fn fixture() -> (ServerSession, Receiver<(String, Option<String>)>) {
    let (requests, received) = channel();
    let server_track = |id: &str| {
        let title = if id == "song-50" {
            "Needle"
        } else {
            "Other title"
        };
        json!({"trackId":id,"title":title,"artists":[{"artistId":"a1","name":"Performer"},{"artistId":"a2","name":"Duet"}],"albums":[{"albumId":"album-1","name":"Fixture album"}],
            "selectedSource":{"sourceTrackId":id,"providerInstanceId":"files","displayName":title,"availability":"available","durationMs":185000}})
    };
    let session = super::http_fixture::session(move |url| match url.path() {
        "/api/v1/playlists/local/snapshots/1" => {
            assert!(url.query_pairs().any(|(k, v)| k == "order" && v == "addedDesc"));
            let param = |name| url.query_pairs().find(|(k, _)| k == name).unwrap().1.parse::<usize>().unwrap();
            let (offset, limit) = (param("offset"), param("limit"));
            requests.send(("local".into(), Some(format!("{offset}:{limit}")))).unwrap();
            let end = (offset + limit).min(52);
            let items: Vec<_> = (offset..end).map(|pos| {
                if pos == 51 {
                    json!({"entryId":"extra","source":{"remoteSourceId":"imported"}})
                } else {
                    json!({"entryId":format!("e{pos}"),"source":{"trackId":format!("song-{pos}")}})
                }
            }).collect();
            json!({"playlistId":"local","revision":1,"total":52,"nextOffset":(end < 52).then_some(end),"items":items})
        }
        path if path.starts_with("/api/v1/library/tracks/song-") => server_track(path.rsplit('/').next().unwrap()),
        "/api/v1/source-refs/lookup" => json!({"items":[{
            "source":{"remoteSourceId":"imported"},
            "remoteTrack":{"externalId":"x","title":"Hidden gem","artists":["Cloud"],"album":"Online"}
        }]}),
        "/api/v1/library/favorites" | "/api/v1/online-instances/test/playlists/remote/tracks" => {
            let online = url.path().ends_with("/tracks");
            if online {
                assert!(url.query_pairs().any(|(k, v)| k == "order" && v == "addedDesc"));
            }
            let after = url.query_pairs().find(|(k, _)| k == "cursor").map(|(_, v)| v.into_owned());
            let first = after.is_none();
            requests.send((if online { "remote" } else { "favorites" }.into(), after)).unwrap();
            let rows = if first { 0..50 } else { 50..51 };
            let items: Vec<_> = rows.map(|i| {
                let id = format!("song-{i}");
                let title = if i == 50 { "Needle" } else { "Other title" };
                if online {
                    json!({"externalId":id,"position":i,"track":{"externalId":id,"title":title,"artists":["Performer"],"album":"Fixture album","durationMs":185000}})
                } else {
                    json!({"musicTrack":server_track(&id)})
                }
            }).collect();
            if online {
                json!({"playlist":{"externalId":"remote","title":"Remote playlist"},"items":items,"nextCursor":first.then_some("page-two"),"complete":true,"observedAt":"2026-01-02"})
            } else {
                json!({"items":items,"nextCursor":first.then_some("page-two")})
            }
        }
        _ => json!({"items":[]}),
    })
    .await;
    (session, received)
}

#[test]
fn all_playlist_routes_search_later_pages_without_scrolling() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (server, requests) = runtime.block_on(fixture());
    let activity = server.listen_activity(|| {});
    let player = Player::new(|_| Err("Unexpected playback".into())).unwrap();
    let svc = Services {
        runtime: runtime.handle(),
        activity: &activity,
        server: &server,
        player: &player,
    };
    let mut signed = SignedUi::default();
    signed.lists.items.push(serde_json::from_value(json!({
        "playlistId":"local", "name":"Local", "snapshotRevision":1,"ruleRevision":1,"stale":false
    })).unwrap());
    for scope in ["favorites", "local", "remote"] {
        let online = scope == "remote";
        signed.set_screen(if scope == "local" {
            Screen::Playlist("local".into())
        } else {
            Screen::Favorites
        });
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut detail =
            OnlinePlaylistDetail::new("test", "", "remote", None, false, "Test source".into());
        let mut frame = |events: Vec<Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200., 420.),
                )),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if online {
                        detail.show(ui, svc, &mut signed.catalog.artwork, |_, _| {});
                    } else {
                        signed.page(ui, svc);
                    }
                });
            })
            .platform_output
            .accesskit_update
            .unwrap()
        };
        let other = tr("播放 {0}").replace("{0}", "Other title");
        let needle = tr("播放 {0}").replace("{0}", "Needle");
        let tree = wait(&mut frame, |tree| {
            tree.nodes.iter().any(|(_, n)| n.label() == Some(&other))
        });
        for text in [
            tr("曲名"),
            tr("歌手"),
            tr("专辑"),
            tr("时长"),
            "Performer",
            "Fixture album",
            "03:05",
        ] {
            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, n)| n.label().or(n.value()) == Some(text)),
                "Missing {text} on {scope}"
            );
        }
        let visible_rows = tree
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == Role::Button && n.label() == Some(&other))
            .count();
        assert!(
            (1..50).contains(&visible_rows),
            "Expected virtualized rows on {scope}"
        );
        let (edit, search) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::TextInput)
            .unwrap();
        let (sort_id, sort) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::Button && n.label() == Some(tr("曲名")))
            .unwrap();
        let search = search.bounds().unwrap();
        assert!(search.x0 < 20. && search.y1 <= sort.bounds().unwrap().y0);
        assert!(!tree.nodes.iter().any(|(_, n)| n.role() == Role::ComboBox));
        let first_requests = if scope == "local" {
            vec![(scope.into(), Some("0:50".into()))]
        } else {
            vec![(scope.into(), None)]
        };
        assert_eq!(requests.try_iter().collect::<Vec<_>>(), first_requests);
        frame(vec![Event::AccessKitActionRequest(ActionRequest {
            action: Action::Focus,
            target: *edit,
            data: None,
        })]);
        frame(vec![Event::Text("NEEDLE performer album".into())]);
        let tree = wait(&mut frame, |tree| {
            tree.nodes.iter().any(|(_, n)| n.label() == Some(&needle))
        });
        let hit = &tree
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(&needle))
            .unwrap()
            .1;
        assert_eq!(hit.role(), Role::Button);
        assert_eq!(hit.is_disabled(), online);
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| { n.role() == Role::Label && n.value() == Some("51") }),
            "Filtering renumbered the matching track on {scope}"
        );
        assert!(!tree.nodes.iter().any(|(_, n)| n
            .label()
            .or(n.value())
            .is_some_and(|s| s.contains("Other title"))));
        assert_eq!(
            requests.try_iter().collect::<Vec<_>>(),
            [(
                scope.into(),
                Some(
                    if scope == "local" {
                        "50:50"
                    } else {
                        "page-two"
                    }
                    .into()
                )
            )]
        );
        if !online {
            let enqueue = tree
                .nodes
                .iter()
                .find(|(_, n)| n.label() == Some(tr("加入队列")))
                .unwrap()
                .0;
            frame(vec![Event::AccessKitActionRequest(ActionRequest {
                action: Action::Click,
                target: enqueue,
                data: None,
            })]);
            let queued = player.snapshot().unwrap();
            assert_eq!(queued.queue.len(), 1);
            assert_eq!(queued.queue[0].id, "song-50");
            assert!(queued.queue[0].forced_source_track_id.is_none());
            frame(vec![Event::AccessKitActionRequest(ActionRequest {
                action: Action::Focus,
                target: *edit,
                data: None,
            })]);
        }
        frame(vec![
            Event::Key {
                key: Key::End,
                physical_key: None,
                modifiers: Modifiers::NONE,
                pressed: true,
                repeat: false,
            },
            Event::Text(" nonexistent".into()),
        ]);
        let tree = wait(&mut frame, |tree| {
            tree.nodes
                .iter()
                .any(|(_, n)| n.label().or(n.value()) == Some(tr("没有找到相关曲目")))
        });
        let (clear, _) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(tr("清除")))
            .unwrap();
        frame(vec![Event::AccessKitActionRequest(ActionRequest {
            action: Action::Click,
            target: *clear,
            data: None,
        })]);
        wait(&mut frame, |tree| {
            tree.nodes.iter().any(|(_, n)| {
                n.label()
                    .or(n.value())
                    .is_some_and(|s| s.contains("Other title"))
            })
        });
        assert!(requests.try_iter().next().is_none());
        if scope == "local" {
            frame(vec![Event::AccessKitActionRequest(ActionRequest {
                action: Action::Focus,
                target: *edit,
                data: None,
            })]);
            frame(vec![Event::Text("GEM online cloud".into())]);
            wait(&mut frame, |tree| {
                tree.nodes.iter().any(|(_, n)| {
                    n.label()
                        .or(n.value())
                        .is_some_and(|s| s.contains("Hidden gem"))
                })
            });
            assert_eq!(signed.catalog.tracks.items.len(), 1);
            assert_eq!(signed.catalog.tracks.items[0].id, "imported");
        } else if online {
            let needle_is_visible =
                |tree: &TreeUpdate| tree.nodes.iter().any(|(_, n)| n.label() == Some(&needle));
            frame(vec![
                Event::PointerMoved(egui::pos2(450., 350.)),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Page,
                    delta: egui::vec2(0., -30.),
                    modifiers: Modifiers::NONE,
                },
            ]);
            wait(&mut frame, needle_is_visible);
            let click = |target| {
                Event::AccessKitActionRequest(ActionRequest {
                    action: Action::Click,
                    target,
                    data: None,
                })
            };
            frame(vec![click(*sort_id)]);
            let sorted = wait(&mut frame, |tree| {
                needle_is_visible(tree) && tree.nodes.iter().any(|(_, n)| n.label() == Some(&other))
            });
            let row_y = |label: &str| {
                sorted
                    .nodes
                    .iter()
                    .find(|(_, n)| n.label() == Some(label))
                    .unwrap()
                    .1
                    .bounds()
                    .unwrap()
                    .y0
            };
            assert!(row_y(&needle) < row_y(&other));
            let number_header = sorted
                .nodes
                .iter()
                .find(|(_, n)| n.role() == Role::Button && n.label() == Some("#"))
                .unwrap()
                .0;
            frame(vec![click(number_header)]);
            wait(&mut frame, |tree| !needle_is_visible(tree));
            frame(vec![click(number_header)]);
            wait(&mut frame, needle_is_visible);
            assert!(requests.try_iter().next().is_none());
        } else {
            assert_eq!(signed.catalog.tracks.items.len(), 51);
            assert_eq!(signed.catalog.tracks.items.last().unwrap().id, "song-50");
        }
    }
}

#[test]
fn playlist_credits_open_the_library_and_each_performer_has_its_own_link() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (server, _requests) = runtime.block_on(fixture());
    let activity = server.listen_activity(|| {});
    let player = Player::new(|_| Err("Unexpected playback".into())).unwrap();
    let svc = Services {
        runtime: runtime.handle(),
        activity: &activity,
        server: &server,
        player: &player,
    };
    for (label, id, tab) in [
        ("Performer", "a1", data::CategoryTab::Artist),
        ("Duet", "a2", data::CategoryTab::Artist),
        ("Fixture album", "album-1", data::CategoryTab::Album),
    ] {
        let mut signed = SignedUi::default();
        let playlist = Screen::Playlist("local".into());
        signed.set_screen(playlist.clone());
        signed.lists.items.push(serde_json::from_value(json!({
            "playlistId":"local","name":"Local","snapshotRevision":1,"ruleRevision":1,"stale":false
        })).unwrap());
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut frame = |events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1600., 600.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| signed.page(ui, svc));
                },
            )
            .platform_output
            .accesskit_update
            .unwrap()
        };
        let link = |tree: &TreeUpdate| {
            tree.nodes
                .iter()
                .find(|(_, node)| node.role() == Role::Link && node.label() == Some(label))
                .map(|(id, _)| *id)
        };
        let tree = wait(&mut frame, |tree| link(tree).is_some());
        frame(vec![Event::AccessKitActionRequest(ActionRequest {
            action: Action::Click,
            target: link(&tree).unwrap(),
            data: None,
        })]);
        assert!(signed.screen == Screen::Library);
        assert!(signed.catalog.tabs == tab);
        assert_eq!(
            signed.catalog.category.as_ref(),
            Some(&(id.into(), label.into()))
        );
        signed.back(true);
        assert!(signed.screen == playlist);
        assert!(player.snapshot().unwrap().queue.is_empty());
    }
}

#[track_caller]
fn wait(
    frame: &mut impl FnMut(Vec<Event>) -> TreeUpdate,
    check: impl Fn(&TreeUpdate) -> bool,
) -> TreeUpdate {
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        let tree = frame(vec![]);
        if check(&tree) {
            return tree;
        }
        assert!(
            Instant::now() < deadline,
            "Timed out waiting for playlist content: {:?}",
            tree.nodes
                .iter()
                .filter_map(|(id, n)| n.label().or(n.value()).map(|s| (id, s)))
                .collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(8));
    }
}
