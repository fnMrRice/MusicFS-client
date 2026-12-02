use super::*;
use egui::accesskit::{Action, ActionRequest, Role};
use musicfs_player_core::Player;
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[path = "http_fixture.rs"]
mod http_fixture;

#[test]
fn choosing_a_disabled_cd_instance_opens_its_authorized_roots_without_a_scan() {
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = requests.clone();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let server = runtime.block_on(http_fixture::session(move |url| {
        let path = url.path();
        if path != "/api/v1/control" {
            seen.lock().unwrap().push(path.to_owned());
        }
        match path {
            "/api/v1/admin/plugins" => json!({"items":[{"plugin":{"id":CD_ALBUM_PLUGIN},"configuredEnabled":true,"instances":[
                {"instanceId":"cd-a","name":"Music A","configuredEnabled":true},{"instanceId":"cd-b","name":"Music B","configuredEnabled":false}
            ]}]}),
            "/api/v1/admin/plugin-instances/cd-b/configuration" => json!({"revision":"r1","roots":[]}),
            "/api/v1/admin/plugin-instances/cd-b/directories" => json!({"revision":"r1","items":[],"nextCursor":null}),
            _ => json!({}),
        }
    }));
    let activity = server.listen_activity(|| {});
    let player = Player::new(|_| Err("No playback expected".into())).unwrap();
    let svc = Services {
        runtime: runtime.handle(),
        server: &server,
        activity: &activity,
        player: &player,
    };
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    ctx.style_mut(|style| style.animation_time = 0.);
    let end = Instant::now() + Duration::from_secs(8);
    let mut events = Vec::new();
    let mut setup = CdRootSetup::default();
    loop {
        let input = egui::RawInput {
            events: std::mem::take(&mut events),
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 800.),
            )),
            ..Default::default()
        };
        let frame = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                setup.show(ui, svc);
            });
        });
        let tree = frame.platform_output.accesskit_update.unwrap();
        if let Some((id, _)) = tree.nodes.iter().find(|(_, n)| {
            n.role() == Role::Button && n.label().is_some_and(|label| label.contains("cd-b"))
        }) {
            events.push(egui::Event::AccessKitActionRequest(ActionRequest {
                target: *id,
                action: Action::Click,
                data: None,
            }));
        }
        let labels: Vec<_> = tree
            .nodes
            .iter()
            .flat_map(|(_, n)| [n.label(), n.value()])
            .flatten()
            .collect();
        if labels.contains(&tr("请先在服务端为此抓轨来源授权可访问的目录。")) {
            assert!(labels.contains(&tr(
                "此抓轨来源已禁用。可先设置目录，启用来源后再导入专辑。"
            )));
            assert!(!labels.contains(&tr("递归查找子目录")));
            assert!(!labels.contains(&tr("导入歌词")));
            break;
        }
        assert!(
            Instant::now() < end,
            "Missing CD directory permission notice: {labels:?}"
        );
        std::thread::sleep(Duration::from_millis(8));
    }
    assert_eq!(
        requests.lock().unwrap().as_slice(),
        [
            "/api/v1/admin/plugins",
            "/api/v1/admin/plugin-instances/cd-b/configuration",
            "/api/v1/admin/plugin-instances/cd-b/directories"
        ]
    );
}
