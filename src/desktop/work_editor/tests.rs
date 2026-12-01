use super::*;
use egui::accesskit::{Action, ActionRequest, Role, TreeUpdate};
use musicfs_player_core::Player;
use serde_json::json;
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

#[path = "../../../tests/native/http_fixture.rs"]
mod http_fixture;
#[path = "../../../tests/native/work_editor_layout.rs"]
mod work_editor_layout;

fn kind(id: &str) -> WorkType {
    WorkType {
        id: id.into(),
        name: id.into(),
        icon: String::new(),
        separate_history: false,
        track_list_optional: true,
        credit_roles: vec![],
        external_id_namespaces: vec![],
    }
}

struct Panel<'a> {
    ctx: egui::Context,
    editor: WorkEditor,
    svc: Services<'a>,
    event: Option<EditorEvent>,
    viewport: egui::Vec2,
}

impl<'a> Panel<'a> {
    fn new(svc: Services<'a>) -> Self {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.style_mut(|s| s.animation_time = 0.);
        Self {
            ctx,
            svc,
            editor: Default::default(),
            event: None,
            viewport: egui::vec2(1100., 1000.),
        }
    }
    fn frame(&mut self, events: Vec<egui::Event>) -> TreeUpdate {
        let input = egui::RawInput {
            events,
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.viewport)),
            ..Default::default()
        };
        let output = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                if let Some(event) = self.editor.show(ui, self.svc) {
                    self.event = Some(event);
                }
            });
        });
        output.platform_output.accesskit_update.unwrap()
    }
    fn field_action(&mut self, label: &str, role: Role, action: Action) {
        let tree = self.frame(vec![]);
        let (label_id, _) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::Label && n.value() == Some(tr(label)))
            .unwrap_or_else(|| panic!("Missing field label: {label}"));
        let (field, _) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == role && n.labelled_by().contains(label_id))
            .unwrap_or_else(|| panic!("Missing labelled field: {label}"));
        self.frame(vec![egui::Event::AccessKitActionRequest(ActionRequest {
            target: *field,
            action,
            data: None,
        })]);
    }

    fn wait_for_item(
        &mut self,
        item: &str,
        matches: impl Fn(&egui::accesskit::Node) -> bool,
    ) -> egui::accesskit::Rect {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let tree = self.frame(vec![]);
            if let Some(bounds) = tree
                .nodes
                .iter()
                .find(|(_, node)| matches(node))
                .and_then(|(_, node)| node.bounds())
            {
                return bounds;
            }
            assert!(
                Instant::now() < deadline,
                "Missing dialog item {item} at {:?}",
                self.viewport
            );
            std::thread::sleep(Duration::from_millis(8));
        }
    }

    fn click_visible_button(&mut self, label: &str) {
        let bounds = self.wait_for_item(label, |n| {
            n.role() == Role::Button && n.label() == Some(tr(label)) && !n.is_disabled()
        });
        assert!(bounds.x0 >= 0. && bounds.x1 <= f64::from(self.viewport.x));
        assert!(bounds.y0 >= 0. && bounds.y1 <= f64::from(self.viewport.y));
        let pos = egui::pos2(
            ((bounds.x0 + bounds.x1) / 2.) as f32,
            ((bounds.y0 + bounds.y1) / 2.) as f32,
        );
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![egui::Event::PointerMoved(pos), button(true)]);
        self.frame(vec![button(false)]);
    }

    fn click(&mut self, title: &str) {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let tree = self.frame(vec![]);
            if let Some((id, _)) = tree.nodes.iter().find(|(_, n)| {
                n.role() == Role::Button && n.label() == Some(tr(title)) && !n.is_disabled()
            }) {
                self.frame(vec![egui::Event::AccessKitActionRequest(ActionRequest {
                    target: *id,
                    action: Action::Click,
                    data: None,
                })]);
                return;
            }
            assert!(Instant::now() < end, "Missing enabled button: {title}");
            std::thread::sleep(Duration::from_millis(8));
        }
    }
}

#[test]
fn selecting_search_results_returns_to_the_unsaved_cd_and_retries_the_same_creation() {
    let writes = Arc::new(AtomicUsize::new(0));
    let calls = writes.clone();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let respond = move |method: &str, url: &url::Url| {
        let mut status = "200 OK";
        let body = match (method, url.path()) {
            ("GET", "/api/v1/cd-album-draft/package-sources") => json!({"items":[]}),
            ("GET", "/api/v1/scrapers") => json!({"items":[{
                "pluginId":"test.album", "name":"Text", "available":true, "fields":["albumDetails"]
            }]}),
            ("POST", "/api/v1/scrapers/test.album/search") => json!({"items":[{
                "id":"release", "title":"Candidate", "album":"Chosen album", "artist":"Performer",
                "tracks":[{"number":1,"title":"Opening"}], "candidateToken":"preview"
            }]}),
            ("POST", "/api/v1/works") if calls.fetch_add(1, Ordering::SeqCst) == 0 => {
                status = "503 Service Unavailable";
                json!({"error":{"code":"TEMPORARY"}})
            }
            ("POST", "/api/v1/works") => json!({
                "workId":"album", "revision":1, "contentType":"cd_album", "title":"Chosen album",
                "description":"1 · Opening", "credits":[], "tags":[], "showInTrackList":false
            }),
            _ => {
                status = "404 Not Found";
                json!({})
            }
        };
        (status, "application/json", body.to_string().into_bytes())
    };
    let server = rt.block_on(http_fixture::session_with_response(respond));
    let activity = server.listen_activity(|| {});
    let player = Player::new(|_| Err("No playback expected".into())).unwrap();
    let mut panel = Panel::new(Services {
        runtime: rt.handle(),
        server: &server,
        activity: &activity,
        player: &player,
    });
    panel.editor.create(&kind("cd_album"), None);
    panel.editor.dialog.as_mut().unwrap().data.title = "Search term".into();
    panel.click("搜索专辑信息");
    panel.click("搜索");
    panel.click("填入专辑");
    let dialog = panel
        .editor
        .dialog
        .as_ref()
        .expect("Draft must stay open after choosing a candidate");
    assert!(dialog.search.is_none());
    assert_eq!(dialog.data.title, "Chosen album");
    assert_eq!(dialog.data.credits[0].name, "Performer");
    assert_eq!(dialog.data.description, "1 · Opening");
    assert_eq!(writes.load(Ordering::SeqCst), 0);
    panel.editor.dialog.as_mut().unwrap().tags = "Live，Vocal, Live".into();
    panel.click("创建专辑");
    panel.click("重试确认保存");
    assert!(panel.editor.recent_tags.is_empty());
    let end = Instant::now() + Duration::from_secs(5);
    while panel.editor.dialog.is_some() {
        panel.frame(vec![]);
        assert!(Instant::now() < end, "Creation did not complete");
        std::thread::sleep(Duration::from_millis(8));
    }
    assert!(
        matches!(panel.event,Some(EditorEvent::Saved{kind,id,created:true}) if kind == "cd_album" && id == "album")
    );
    assert_eq!(writes.load(Ordering::SeqCst), 2);
    assert_eq!(panel.editor.recent_tags, ["Live", "Vocal"]);
}

#[test]
fn changing_cd_directory_preserves_manual_edits_and_clears_derived_fields() {
    use musicfs_server_adapter::cd_album::Credit;
    let mut data = CdAlbumInput::default();
    let info = CdInspection {
        title: "Parsed".into(),
        description: "Original".into(),
        credits: vec![Credit {
            role: "artist".into(),
            name: "Player".into(),
        }],
        cover_image: Some("data:image/jpeg;base64,x".into()),
        disc_toc: Some("0:1500".into()),
    };
    fields::apply_inspection(&mut data, &info);
    data.title = "My title".into();
    data.credits[0].name = "My performer".into();
    fields::clear_inspection(&mut data, info);
    assert_eq!(data.title, "My title");
    assert_eq!(data.credits[0].name, "My performer");
    assert!(data.description.is_empty() && data.cover_image.is_none() && data.disc_toc.is_none());
}

#[test]
fn existing_cd_uses_its_toc_and_only_loads_gd3_release_details_on_request() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let searches = Arc::new(AtomicUsize::new(0));
    let calls = searches.clone();
    let server = rt.block_on(http_fixture::session(move |url| match url.path() {
        "/api/v1/scrapers" => json!({"items":[{
            "pluginId":"test.gd3","name":"GD3","available":true,"fields":["albumDetails"],
            "requiresDiscToc":true,"externalIdNamespace":"gd3"
        }]}),
        "/api/v1/scrapers/test.gd3/search" => {
            let full = calls.fetch_add(1,Ordering::SeqCst) > 0;
            let tracks = if full { json!([{"title":"Opening"}]) } else { json!([]) };
            json!({"items":[{"id":"release","title":"Candidate","tracks":tracks,"candidateToken":"signed-preview"}]})
        }
        "/api/v1/works/album/scraped-fields/albumDetails" => json!({"revision":2}),
        _ => json!({}),
    }));
    let activity = server.listen_activity(|| {});
    let player = Player::new(|_| Err("No playback expected".into())).unwrap();
    let mut panel = Panel::new(Services {
        runtime: rt.handle(),
        server: &server,
        activity: &activity,
        player: &player,
    });
    let work: Work = serde_json::from_value(json!({
        "workId":"album","revision":1,"contentType":"cd_album","title":"Original","description":"","credits":[],"tags":[],
        "showInTrackList":false, "discToc":"0:1500"
    })).unwrap();
    panel.editor.search(&kind("cd_album"), &work);
    panel.click("搜索");
    panel.click("读取此发行的完整资料");
    panel.click("选用这项资料");
    let end = Instant::now() + Duration::from_secs(5);
    while panel.editor.dialog.is_some() {
        panel.frame(vec![]);
        assert!(Instant::now() < end, "Selection did not complete");
        std::thread::sleep(Duration::from_millis(8));
    }
    assert_eq!(searches.load(Ordering::SeqCst), 2);
    assert!(matches!(panel.event, Some(EditorEvent::Saved {id,created:false,..}) if id=="album"));
}
