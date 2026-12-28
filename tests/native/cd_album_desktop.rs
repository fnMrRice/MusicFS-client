use super::*;
use crate::i18n::tr;
use egui::accesskit::{Action, ActionRequest, Node, NodeId};
use musicfs_player_core::Player;
use musicfs_server_adapter::ServerSession;
use std::time::{Duration, Instant};

#[test]
fn restore_cd_location_for_the_same_server_only() {
    let mut prefs = Preferences::default();
    let mut windows = WorkWindows::new(&prefs, "first");
    let selected = CdLocation {
        provider_instance_id: "rip".into(),
        root_id: "music".into(),
        path: "Disc 1".into(),
    };
    windows.location = Some(selected.clone());
    windows.location_changed = true;
    windows.view = WorkView::Cards;
    assert!(windows.store_changes(&mut prefs));
    assert!(!windows.store_changes(&mut prefs));
    let prefs = serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
    let restored = WorkWindows::new(&prefs, "first");
    assert_eq!(restored.location, Some(selected));
    assert_eq!(restored.view, WorkView::Cards);
    assert!(WorkWindows::new(&prefs, "another").location.is_none());
}

#[test]
fn recent_work_tags_survive_restart_for_the_same_server() {
    let mut prefs = Preferences::default();
    let mut windows = WorkWindows::new(&prefs, "first");
    assert!(!windows.store_changes(&mut prefs));
    windows.editor.recent_tags = vec!["Live".into(), "Soundtrack".into()];
    assert!(windows.store_changes(&mut prefs));
    assert!(!windows.store_changes(&mut prefs));
    let restored = serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
    assert_eq!(
        WorkWindows::new(&restored, "first").editor.recent_tags,
        ["Live", "Soundtrack"]
    );
    assert!(WorkWindows::new(&restored, "second")
        .editor
        .recent_tags
        .is_empty());
}

struct NativeView<'a> {
    app: SignedUi,
    ctx: egui::Context,
    svc: Services<'a>,
    prefs: Preferences,
}
impl NativeView<'_> {
    fn frame(&mut self, target: Option<NodeId>) -> Vec<(NodeId, Node)> {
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
        self.input(events)
    }
    fn input(&mut self, events: Vec<egui::Event>) -> Vec<(NodeId, Node)> {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280., 1200.),
            )),
            events,
            ..Default::default()
        };
        let frame = self.ctx.run(raw, |ctx| {
            self.app.show(ctx, self.svc, &self.prefs, false, None);
        });
        self.app.work_windows.store_changes(&mut self.prefs);
        frame.platform_output.accesskit_update.unwrap().nodes
    }
    fn wait_for(&mut self, text: &str, click: bool) {
        let until = Instant::now() + Duration::from_secs(12);
        loop {
            let nodes = self.frame(None);
            if let Some((id, _)) = nodes.iter().rev().find(|(_, node)| {
                (node.label() == Some(text) || node.value() == Some(text))
                    && (!click || (!node.is_disabled() && node.supports_action(Action::Click)))
            }) {
                if click {
                    self.frame(Some(*id));
                }
                return;
            }
            assert!(
                Instant::now() < until,
                "Missing UI item {text:?}: {:?}",
                nodes
                    .iter()
                    .filter_map(|(_, n)| n.label().or(n.value()))
                    .collect::<Vec<_>>()
            );
            std::thread::sleep(Duration::from_millis(15));
        }
    }
}

#[test]
fn marking_a_work_and_cleaning_up_require_separate_user_actions() {
    use crate::ui::http_fixture::session_with_response;
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    let writes = Arc::new(Mutex::new(Vec::new()));
    let seen = writes.clone();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(session_with_response(move |method, url| {
        let body = match (method, url.path()) {
            ("GET", "/api/v1/content-types") => json!({"items": [{
                "id":"asmr", "pluginId":"fixture.audio", "name":"ASMR",
                "library":{"order":1,"icon":"music"}
            }]}),
            ("GET", "/api/v1/works/recording") => json!({
                "workId":"recording","contentType":"asmr","title":"Field recording",
                "description":"","credits":[],"tags":[],"revision":1,"showInTrackList":false
            }),
            ("DELETE", "/api/v1/works/recording") => {
                seen.lock().unwrap().push("delete");
                return ("204 No Content", "", vec![]);
            }
            ("POST", "/api/v1/database/cleanup") => {
                seen.lock().unwrap().push("cleanup");
                json!({"deletedWorks":1})
            }
            _ => json!({"items":[]}),
        };
        ("200 OK", "application/json", body.to_string().into_bytes())
    }));
    let activity = server.listen_activity(|| {});
    let player = Player::new(|_| Err("Unexpected playback".into())).unwrap();
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut view = NativeView {
        app: SignedUi::default(),
        ctx,
        prefs: Default::default(),
        svc: Services {
            runtime: rt.handle(),
            server: &server,
            activity: &activity,
            player: &player,
        },
    };
    view.app.navigate(Screen::Works("asmr".into()));
    view.app.browse.open_work("asmr", "recording");
    view.wait_for(tr("删除作品"), true);
    view.wait_for(tr("取消"), true);
    assert!(writes.lock().unwrap().is_empty());
    view.wait_for(tr("删除作品"), true);
    view.wait_for(tr("确认删除"), true);
    view.wait_for(tr("尚未收录音声作品"), false);
    assert_eq!(*writes.lock().unwrap(), ["delete"]);

    view.app.navigate(Screen::Settings);
    view.wait_for(tr("数据库"), true);
    view.wait_for(tr("清理数据库"), true);
    assert_eq!(*writes.lock().unwrap(), ["delete"]);
    view.wait_for(tr("确认清理"), true);
    view.wait_for(&tr("已清理 {0} 个作品。").replace("{0}", "1"), false);
    assert_eq!(*writes.lock().unwrap(), ["delete", "cleanup"]);
}

// 在仅启用 CD 来源的专用临时实例执行，允许目录含有 CUE、EAC 日志、封面和 WAV。
#[test]
#[ignore = "requires an isolated MusicFS server and CD rip fixture"]
fn creates_cd_from_authorized_folder_in_native_window() {
    let endpoint = std::env::var("MUSICFS_TEST_ENDPOINT").unwrap();
    assert!(endpoint.starts_with("http://127.0.0.1:"));
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt
        .block_on(ServerSession::login(
            &endpoint,
            &std::env::var("MUSICFS_TEST_TOKEN").unwrap(),
        ))
        .unwrap();
    let activity = server.listen_activity(|| {});
    let player = Player::new(|_| Err("Unexpected playback".into())).unwrap();
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut view = NativeView {
        app: SignedUi::default(),
        ctx,
        prefs: Default::default(),
        svc: Services {
            runtime: rt.handle(),
            server: &server,
            activity: &activity,
            player: &player,
        },
    };
    view.app.work_windows = WorkWindows::new(&view.prefs, &server.info.instance_id);
    view.app.navigate(Screen::Works("cd_album".into()));
    view.wait_for(tr("创建专辑"), true);
    view.wait_for(tr("选择目录"), true);
    view.wait_for(&tr("展开 {0}").replace("{0}", "CD Library"), true);
    view.wait_for("Disc A", true);
    view.wait_for(tr("选择目录"), true);
    view.wait_for("Native CD Fixture", false);
    view.wait_for(tr("创建专辑"), true);
    view.wait_for(tr("‹  返回作品列表"), false);
    let page = rt
        .block_on(server.works("cd_album", "Native CD Fixture", None))
        .unwrap();
    assert_eq!(page.items.len(), 1);
    let work = &page.items[0];
    assert_eq!(work.disc_toc.as_deref(), Some("0:150"));
    let image = rt
        .block_on(server.cover_bytes(work.cover_path.as_deref().unwrap()))
        .unwrap();
    assert!(image.starts_with(&[0xff, 0xd8]));
    let detail = rt.block_on(server.work_detail(&work.work_id)).unwrap();
    assert!(detail
        .work
        .discs
        .iter()
        .flat_map(|d| &d.tracks)
        .any(|t| t.title == "Opening"));
    let packages = rt
        .block_on(server.settings_json(
            "GET",
            &format!("/works/{}/packages", work.work_id),
            None,
            &[],
        ))
        .unwrap();
    let location = &view.prefs.cd_locations[&server.info.instance_id];
    assert_eq!(
        packages["items"][0]["providerInstanceId"],
        location.provider_instance_id
    );
    assert_eq!(packages["items"][0]["rootId"], location.root_id);
    assert_eq!(packages["items"][0]["kind"], "cd_dump");
    assert!(detail
        .packages
        .iter()
        .flat_map(|p| &p.audio)
        .any(|t| t.source_track_id.is_some()));
    view.wait_for(tr("‹  返回作品列表"), true);
    view.wait_for(tr("创建专辑"), true);
    view.wait_for("CD Library / Disc A", false);
    assert_eq!(
        view.prefs.cd_locations[&server.info.instance_id].path,
        "Disc A"
    );
}

impl NativeView<'_> {
    fn key(&mut self, key: egui::Key, modifiers: egui::Modifiers) {
        let event = |pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        self.input(vec![event(true), event(false)]);
    }

    fn open_card(&mut self, title: &str) {
        let until = Instant::now() + Duration::from_secs(12);
        loop {
            if let Some((id, _)) = self.frame(None).iter().find(|(_, node)| {
                node.role() == egui::accesskit::Role::Button && node.label() == Some(title)
            }) {
                self.frame(Some(*id));
                return;
            }
            assert!(Instant::now() < until, "Missing work card: {title}");
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    fn replace_text(&mut self, text: &str) {
        self.key(egui::Key::A, egui::Modifiers::COMMAND);
        self.input(vec![egui::Event::Text(text.into())]);
    }

    fn fill_field(&mut self, label: &str, text: &str) {
        self.wait_for(label, false);
        let nodes = self.frame(None);
        let field = nodes
            .iter()
            .find(|(_, node)| {
                matches!(
                    node.role(),
                    egui::accesskit::Role::TextInput | egui::accesskit::Role::MultilineTextInput
                ) && node.labelled_by().iter().any(|id| {
                    nodes.iter().any(|(other, label_node)| {
                        id == other
                            && (label_node.label() == Some(label)
                                || label_node.value() == Some(label))
                    })
                })
            })
            .unwrap_or_else(|| panic!("Missing input labelled {label:?}"))
            .0;
        self.input(vec![egui::Event::AccessKitActionRequest(ActionRequest {
            action: Action::Focus,
            target: field,
            data: None,
        })]);
        self.replace_text(text);
    }

    fn filter_by(&mut self, text: &str, tag: bool) {
        self.key(egui::Key::F, egui::Modifiers::COMMAND);
        if tag {
            self.key(egui::Key::Tab, egui::Modifiers::NONE);
        }
        self.replace_text(text);
        self.wait_for(tr("筛选"), true);
    }
}

// 使用专用本机实例；创建、键盘输入、筛选和编辑全部经过桌面组件。
#[test]
#[ignore = "requires an isolated MusicFS server with ASMR and radio work types"]
fn creates_filters_and_edits_asmr_and_radio_in_native_windows() {
    let endpoint = std::env::var("MUSICFS_TEST_ENDPOINT").unwrap();
    assert!(endpoint.starts_with("http://127.0.0.1:"));
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt
        .block_on(ServerSession::login(
            &endpoint,
            &std::env::var("MUSICFS_TEST_TOKEN").unwrap(),
        ))
        .unwrap();
    let activity = server.listen_activity(|| {});
    let player = Player::new(|_| Err("Unexpected playback".into())).unwrap();
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut view = NativeView {
        app: SignedUi::default(),
        ctx,
        prefs: Default::default(),
        svc: Services {
            runtime: rt.handle(),
            server: &server,
            activity: &activity,
            player: &player,
        },
    };
    view.app.work_windows = WorkWindows::new(&view.prefs, &server.info.instance_id);
    let batch = uuid::Uuid::new_v4();
    for (kind, create) in [("asmr", "创建 ASMR 作品"), ("radio", "创建电台")] {
        let title = format!("Native {kind} {batch}");
        let tag = format!("tag-{kind}-{batch}");
        view.app.navigate(Screen::Works(kind.into()));
        view.wait_for(tr(create), true);
        view.fill_field(tr("作品标题"), &title);
        view.fill_field(tr("标签"), &tag);
        view.wait_for(tr(create), true);
        view.wait_for(tr("‹  返回作品列表"), true);

        view.filter_by("absent-keyword", false);
        view.wait_for(tr("未找到作品"), false);
        view.wait_for(tr("清除筛选"), true);
        view.filter_by(&title, false);
        view.open_card(&title);
        view.wait_for(tr("‹  返回作品列表"), true);
        view.filter_by("absent-tag", true);
        view.wait_for(tr("未找到作品"), false);
        view.filter_by(&tag, true);
        view.wait_for(&title, false);
        view.wait_for(tr("作品操作"), true);
        view.wait_for(tr("编辑作品资料"), true);
        let edited = format!("{title} revised");
        view.fill_field(tr("作品标题"), &edited);
        view.wait_for(tr("保存"), true);
        view.open_card(&edited);
        view.wait_for(tr("‹  返回作品列表"), true);
        let page = rt
            .block_on(server.works_filtered(kind, &edited, &tag, None))
            .unwrap();
        assert_eq!(page.items.len(), 1);
        let work = &page.items[0];
        assert_eq!(work.content_type, kind);
        assert_eq!(work.title, edited);
        assert_eq!(work.tags, [tag]);
        assert!(work.revision >= 2);
    }
}
