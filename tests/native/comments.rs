use super::*;
use eframe::egui::{
    accesskit::{Action, ActionRequest, TreeUpdate},
    Event,
};
use musicfs_player_core::Player;
use serde_json::json;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use std::time::{Duration, Instant};

#[path = "http_fixture.rs"]
mod http_fixture;

fn page(avatar: &str, id: &str, revision: &str) -> serde_json::Value {
    json!({
        "total": 2, "canPost": true, "canReply": true, "nextCursor": "next",
        "account":{"accountId":"A","revision":revision,"displayName":"Alto","avatarUrl":avatar},
        "items":[{"id":id, "author":{"name":"Bass","avatarUrl":avatar},
          "content":"Listen carefully", "timeMs":1720000000000u64, "likeCount":8,
          "replyTo":{"id":"3","name":"Tenor","content":"Which instrument?"}}]
    })
}

#[test]
fn comments_drop_stale_replies_and_deduplicate_pages() {
    let mut thread = Thread::default();
    let decode = |id, rev| serde_json::from_value(page("", id, rev)).unwrap();
    thread.receive(decode("1", "r1"));
    thread.draft.content = "draft".into();
    thread.draft.reply = Some(("1".into(), "Bass".into()));
    thread.loading_more = true;
    thread.receive(decode("1", "r1"));
    thread.receive(decode("2", "r1"));
    assert_eq!(thread.page.as_ref().unwrap().items.len(), 2);
    thread.receive(decode("4", "r2"));
    assert!(thread.page.is_none());
    assert!(thread.draft.reply.is_none());
    assert!(thread.draft.content.is_empty());
}

fn find(tree: &TreeUpdate, name: &str) -> Option<usize> {
    tree.nodes
        .iter()
        .position(|(_, n)| n.label() == Some(name) || n.value() == Some(name))
}

fn click(tree: &TreeUpdate, label: &str) -> Vec<Event> {
    let index = find(tree, label).unwrap_or_else(|| panic!("Missing control: {label}"));
    vec![Event::AccessKitActionRequest(ActionRequest {
        action: Action::Click,
        target: tree.nodes[index].0,
        data: None,
    })]
}

#[test]
fn comments_search_an_unlinked_version_only_on_request_and_switch_back() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (tx, requests) = std::sync::mpsc::channel();
    let server = runtime.block_on(http_fixture::session(move |url| {
        let capabilities = json!([
            {"name":"comments.list","supported":true},
            {"name":"search.tracks","supported":true}
        ]);
        match url.path() {
            "/api/v1/source-tracks/cloud/comment-sources" => json!({"items":[
                {"instanceId":"A","name":"Cloud","externalId":"123","platform":"netease","availability":"available"}
            ]}),
            "/api/v1/online-instances" => json!({"items":[
                {"instanceId":"A","name":"Cloud","platform":"netease","availability":"available","capabilities":capabilities},
                {"instanceId":"C","name":"Expired","availability":"loginRequired","capabilities":capabilities},
                {"instanceId":"D","name":"No comments","availability":"available","capabilities":[{"name":"search.tracks","supported":true}]},
                {"instanceId":"B","name":"QQ Music","platform":"qqmusic","availability":"available","capabilities":capabilities}
            ]}),
            "/api/v1/online-instances/A/tracks/123/comments" => page("", "old", "r1"),
            "/api/v1/online-instances/B/search" => {
                tx.send(url.query().unwrap().to_string()).unwrap();
                if url.query_pairs().any(|(name, _)| name == "cursor") {
                    json!({"tracks":[{"externalId":"mid99","title":"Acoustic","artists":["Cello"]}]})
                } else {
                    json!({"tracks":[{"externalId":"mid42","title":"Concert","artists":["Cello"],"album":"Live"}],"nextCursor":"a+b"})
                }
            }
            "/api/v1/online-instances/B/tracks/mid42/comments" => {
                tx.send("opened".into()).unwrap();
                let mut song = page("", "q562_1:1Abc:2", "r2");
                song["account"] = json!({"displayName":"Solo","accountId":"B","revision":"r2"});
                song
            }
            _ => json!({"items":[]}),
        }
    }));
    let activity = server.listen_activity(|| {});
    let player = Player::new(|_| Err("No audio requested".into())).unwrap();
    let svc = Services {
        runtime: runtime.handle(),
        server: &server,
        activity: &activity,
        player: &player,
    };
    let ctx = Context::default();
    ctx.enable_accesskit();
    let mut art = Artwork::default();
    let mut panel = Panel::default();
    let mut frame = |panel: &mut Panel, track: &str, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1150., 800.),
                )),
                events,
                ..Default::default()
            },
            |ctx| panel.show(ctx, svc, &mut art, Some(track.into()), "Song & Me"),
        )
        .platform_output
        .accesskit_update
        .unwrap()
    };
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut wait_for = |panel: &mut Panel, track: &str, label: &str, mut events| loop {
        let tree = frame(panel, track, std::mem::take(&mut events));
        if find(&tree, label).is_some() {
            return tree;
        }
        assert!(Instant::now() < deadline, "Missing: {label}");
        std::thread::sleep(Duration::from_millis(10));
    };
    wait_for(&mut panel, "cloud", tr("回复"), vec![]);
    let link = tr("搜索其他版本");
    let tree = wait_for(&mut panel, "cloud", link, vec![]);
    panel.thread.draft.reply = Some(("old".into(), "Bass".into()));
    panel.thread.draft.content = "Private draft".into();
    let tree = wait_for(&mut panel, "cloud", tr("搜索"), click(&tree, link));
    assert!(find(&tree, "Song & Me").is_some());
    assert!(requests.try_recv().is_err());
    let tree = wait_for(
        &mut panel,
        "cloud",
        tr("查看评论"),
        click(&tree, tr("搜索")),
    );
    assert_eq!(
        requests.try_iter().collect::<Vec<_>>(),
        ["kind=tracks&q=Song+%26+Me&limit=20"]
    );
    let tree = wait_for(
        &mut panel,
        "cloud",
        "Acoustic · Cello",
        click(&tree, tr("加载更多")),
    );
    assert_eq!(
        requests.try_iter().collect::<Vec<_>>(),
        ["kind=tracks&q=Song+%26+Me&limit=20&cursor=a%2Bb"]
    );
    assert_eq!(panel.thread.draft.content, "Private draft");
    let account = tr("以 {0} 公开发布").replace("{0}", "Solo");
    let tree = wait_for(&mut panel, "cloud", &account, click(&tree, tr("查看评论")));
    assert!(find(&tree, "Concert · Cello · Live").is_some());
    assert_eq!(requests.try_iter().collect::<Vec<_>>(), ["opened"]);
    assert_eq!(panel.sources[panel.selected].source.instance_id, "B");
    assert!(panel.thread.draft.reply.is_none());
    assert!(panel.thread.draft.content.is_empty());
    panel.select(&ctx, svc, 0);
    wait_for(
        &mut panel,
        "cloud",
        &tr("以 {0} 公开发布").replace("{0}", "Alto"),
        vec![],
    );
    assert_eq!(panel.sources[panel.selected].source.instance_id, "A");
    wait_for(&mut panel, "local", link, vec![]);
    assert!(panel.sources.is_empty());
}

#[test]
fn comments_reload_latest_once_after_reply() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (sender, requests) = std::sync::mpsc::channel();
    let server = runtime.block_on(http_fixture::session(move |url| {
        if url.path() != "/api/v1/online-instances/B/tracks/456/comments" {
            return json!({});
        }
        let query = url.query().unwrap_or_default();
        sender.send(query.to_string()).unwrap();
        if query.is_empty() {
            json!({"id":"new"})
        } else {
            page("", "new", "r1")
        }
    }));
    let activity = server.listen_activity(|| {});
    let player = Player::new(|_| Err("No audio requested".into())).unwrap();
    let svc = Services {
        runtime: runtime.handle(),
        server: &server,
        activity: &activity,
        player: &player,
    };
    let ctx = Context::default();
    let mut thread = Thread::default();
    thread.receive(serde_json::from_value(page("", "1", "r1")).unwrap());
    thread.draft.content = "Reply".into();
    thread.draft.reply = Some(("1".into(), "Bass".into()));
    let source = serde_json::from_value(json!({
        "instanceId":"B","name":"Other","externalId":"456","platform":"other","availability":"available"
    })).unwrap();
    thread.send(&ctx, svc, &source);
    thread.send(&ctx, svc, &source);
    let deadline = Instant::now() + Duration::from_secs(6);
    while thread.write.is_some() || thread.read.is_some() {
        thread.poll(&ctx, svc, &source);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(thread.sort, Sort::Latest);
    assert_eq!(thread.page.unwrap().items[0].id, "new");
    assert!(thread.draft.content.is_empty());
    assert!(thread.draft.reply.is_none());
    assert_eq!(
        requests.try_iter().collect::<Vec<_>>(),
        ["", "sort=latest&limit=20"]
    );
}

#[test]
fn comments_use_the_selected_track_and_cache_shared_avatars() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let avatar = format!("/api/v1/comment-avatars/{}", "f".repeat(64));
    let seen = count.clone();
    let server = runtime.block_on(http_fixture::session_with_response(move |_, url| {
        let body = match url.path() {
            "/api/v1/source-tracks/cloud/comment-sources" => json!({"items":[
                {"instanceId":"A","name":"Music","externalId":"123","platform":"cloud","availability":"available"},
                {"instanceId":"B","name":"Other","externalId":"456","platform":"other","availability":"available"}
            ]}),
            "/api/v1/online-instances/A/tracks/123/comments" => page(&avatar, "1", "r1"),
            path if path == avatar => {
                seen.fetch_add(1, Ordering::SeqCst);
                return ("200 OK","image/png",include_bytes!("../../src/app/icons/controls.png").to_vec());
            }
            _ => json!({"items":[]}),
        };
        ("200 OK","application/json",body.to_string().into_bytes())
    }));
    let activity = server.listen_activity(|| {});
    let player = Player::new(|_| Err("No audio requested".into())).unwrap();
    let svc = Services {
        runtime: runtime.handle(),
        server: &server,
        activity: &activity,
        player: &player,
    };
    let ctx = Context::default();
    ctx.enable_accesskit();
    let mut panel = Panel::default();
    let mut art = Artwork::default();
    let mut frame = |panel: &mut Panel, track: &str, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280., 820.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                art.poll(ctx);
                panel.show(ctx, svc, &mut art, Some(track.into()), "Song");
            },
        )
        .platform_output
        .accesskit_update
        .unwrap()
    };
    let deadline = Instant::now() + Duration::from_secs(8);
    while panel.thread.page.is_none() || count.load(Ordering::SeqCst) == 0 {
        frame(&mut panel, "cloud", vec![]);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    for _ in 0..6 {
        frame(&mut panel, "cloud", vec![]);
    }
    let tree = frame(&mut panel, "cloud", vec![]);
    let reply = &tree.nodes[find(&tree, tr("回复")).unwrap()];
    let send = &tree.nodes[find(&tree, tr("发送评论")).unwrap()];
    assert!(find(&tree, &tr("以 {0} 公开发布").replace("{0}", "Alto")).is_some());
    assert!(send.1.is_disabled());
    assert!(send.1.bounds().unwrap().y1 < 820.);
    assert!(reply.1.bounds().unwrap().y1 < send.1.bounds().unwrap().y0);
    frame(
        &mut panel,
        "cloud",
        vec![Event::AccessKitActionRequest(ActionRequest {
            action: Action::Click,
            target: reply.0,
            data: None,
        })],
    );
    assert_eq!(panel.thread.draft.reply.as_ref().unwrap().0, "1");
    panel.thread.draft.content = "Unsent".into();
    frame(&mut panel, "other", vec![]);
    assert!(panel.thread.draft.reply.is_none());
    assert!(panel.thread.draft.content.is_empty());
    assert_eq!(count.load(Ordering::SeqCst), 1);
}
