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
    check_folder_picker(false);
}

#[test]
fn single_cd_instance_opens_the_local_readers_folder_before_any_scan() {
    check_folder_picker(true);
}

fn check_folder_picker(with_read_root: bool) {
    const READ_ROOT: &str = "resource://local/Disc A+B";
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = requests.clone();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let server = runtime.block_on(http_fixture::session(move |url| {
        let path = url.path();
        let folder = url.query_pairs().find(|(name, _)| name == "path").map(|(_, value)| value);
        if path != "/api/v1/control" {
            seen.lock().unwrap().push(match &folder {
                Some(folder) => format!("{path}?path={folder}"),
                None => path.to_owned(),
            });
        }
        match path {
            "/api/v1/admin/plugins" => {
                let instances = if with_read_root {
                    json!([{"instanceId":"cd-b","name":"Discs","configuredEnabled":true,"runtimeState":"pending_configuration"}])
                } else {
                    json!([
                        {"instanceId":"cd-a","name":"Music A","configuredEnabled":true,"runtimeState":"pending_configuration"},
                        {"instanceId":"cd-b","name":"Music B","configuredEnabled":false,"runtimeState":"disabled"}
                    ])
                };
                json!({"items":[{"plugin":{"id":CD_ALBUM_PLUGIN},"runtime":{"permission":{
                    "resource.file.read":{"granted":true},"resource.directory.list":{"granted":true}
                }},"configuredEnabled":true,"instances":instances}]})
            }
            "/api/v1/admin/plugin-instances/cd-b/configuration" => json!({"revision":"r1","roots":[]}),
            "/api/v1/admin/plugin-instances/cd-b/directories" if with_read_root && folder.is_none() => json!({
                "revision":"r1","items":[{"name":"My permitted folder","path":READ_ROOT,"available":true}],"nextCursor":null
            }),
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
        if with_read_root && labels.contains(&"My permitted folder") {
            let (id, _) = tree
                .nodes
                .iter()
                .find(|(_, n)| n.role() == Role::Button && n.label() == Some(tr("打开")))
                .unwrap();
            events.push(egui::Event::AccessKitActionRequest(ActionRequest {
                target: *id,
                action: Action::Click,
                data: None,
            }));
        }
        let finished = if with_read_root {
            "此目录没有可浏览的子目录。"
        } else {
            "请在插件管理的「本地文件读取」配置中添加可读目录。"
        };
        if labels.contains(&tr(finished)) {
            assert_eq!(
                labels.contains(&tr(
                    "此抓轨来源已禁用。可先设置目录，启用来源后再导入专辑。"
                )),
                !with_read_root
            );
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
    let mut expected = vec![
        "/api/v1/admin/plugins".to_owned(),
        "/api/v1/admin/plugin-instances/cd-b/configuration".to_owned(),
        "/api/v1/admin/plugin-instances/cd-b/directories".to_owned(),
    ];
    if with_read_root {
        expected.push(format!(
            "/api/v1/admin/plugin-instances/cd-b/directories?path={READ_ROOT}"
        ));
    }
    assert_eq!(*requests.lock().unwrap(), expected);
}
