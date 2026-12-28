use super::*;
use egui::accesskit::{Action, ActionRequest, Node, NodeId, Role, Toggled, TreeUpdate};
use musicfs_player_core::Player;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[path = "http_fixture.rs"]
mod http_fixture;

const DISC_A: &str = "resource://local/Disc A+B";
const DISC_B: &str = "resource://local/Disc B";
const NEXT: &str = "page+2=/A";

fn response(
    method: &str,
    path: &str,
    folder: Option<&str>,
    cursor: Option<&str>,
    with_read_root: bool,
) -> Value {
    match (method, path) {
        ("GET", "/api/v1/content-types") => json!({"items":[
            {"id":"radio","pluginId":"fixture.radio","name":"Radio","library":{"order":1,"icon":"radio"}},
            {"id":"cd_album","pluginId":"custom.rips","name":"CD","library":{"order":2,"icon":"disc"}}
        ]}),
        ("GET", "/api/v1/admin/plugins") => {
            let instances = if with_read_root {
                json!([{"instanceId":"cd-b","name":"Discs","runtimeState":"pending_configuration"}])
            } else {
                json!([
                    {"instanceId":"cd-a","name":"Music A","runtimeState":"pending_configuration"},
                    {"instanceId":"cd-b","name":"Music B","runtimeState":"disabled"}
                ])
            };
            json!({"items":[{"plugin":{"id":"fixture.radio","features":["directory-source"]}},
                {"plugin":{"id":"custom.rips","features":["directory-source"]},"runtime":{"permission":{
                "resource.file.read":{"granted":true},"resource.directory.list":{"granted":true}
            }},"configuredEnabled":true,"instances":instances}]})
        }
        ("GET", "/api/v1/admin/plugin-instances/cd-b/configuration") => {
            json!({"revision":"r1","roots":[{"id":"old-a","name":"Disc A+B"}]})
        }
        ("GET", "/api/v1/admin/plugin-instances/cd-b/directories") => {
            let items = match (folder, cursor) {
                (None, None) if with_read_root => json!([
                    {"name":"Disc A+B","path":DISC_A,"available":true,"configuredRootId":"old-a"},
                    {"name":"Disc B","path":DISC_B,"available":true},
                    {"name":"Offline","path":"resource://offline","available":false}
                ]),
                (Some(DISC_A), None) => {
                    return json!({"revision":"r1","items":[],"nextCursor":NEXT});
                }
                (Some(DISC_A), Some(NEXT)) => {
                    json!([{"name":"Part 1","path":format!("{DISC_A}/Part 1"),"available":true}])
                }
                (Some(DISC_B), None) => {
                    json!([{"name":"Part 2","path":format!("{DISC_B}/Part 2"),"available":true}])
                }
                _ => json!([]),
            };
            json!({"revision":"r1","items":items,"nextCursor":null})
        }
        ("PUT", "/api/v1/admin/plugin-instances/cd-b/configuration") => {
            json!({"operationId":"select-folders","status":"succeeded"})
        }
        _ => json!({}),
    }
}

struct Picker<'a> {
    setup: CdRootSetup,
    ctx: egui::Context,
    svc: Services<'a>,
    background: egui::Pos2,
    background_clicks: usize,
    closed: bool,
}

impl Picker<'_> {
    fn frame(&mut self, events: Vec<egui::Event>) -> TreeUpdate {
        let input = egui::RawInput {
            events,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1100., 800.),
            )),
            ..Default::default()
        };
        let frame = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let background = ui.button("Background action");
                self.background = background.rect.center();
                if background.clicked() {
                    self.background_clicks += 1;
                }
                self.closed |= self.setup.show(ui, self.svc);
            });
        });
        frame.platform_output.accesskit_update.unwrap()
    }

    fn wait(&mut self, description: &str, matches: impl Fn(&Node) -> bool) -> TreeUpdate {
        let end = Instant::now() + Duration::from_secs(8);
        loop {
            let tree = self.frame(vec![]);
            if tree.nodes.iter().any(|(_, node)| matches(node)) {
                assert!(self.ctx.memory(|m| m.top_modal_layer().is_some()));
                return tree;
            }
            assert!(
                Instant::now() < end,
                "Missing directory picker item: {description}"
            );
            std::thread::sleep(Duration::from_millis(8));
        }
    }

    fn click(&mut self, role: Role, label: &str) {
        let tree = self.wait(label, |n| n.role() == role && n.label() == Some(label));
        let (id, node) = control(&tree, role, label);
        assert!(
            !node.is_disabled(),
            "Disabled directory picker item: {label}"
        );
        self.click_id(*id);
    }

    fn click_id(&mut self, id: NodeId) {
        self.frame(vec![egui::Event::AccessKitActionRequest(ActionRequest {
            target: id,
            action: Action::Click,
            data: None,
        })]);
    }

    fn click_background(&mut self) {
        let pos = self.background;
        let pointer = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![egui::Event::PointerMoved(pos), pointer(true)]);
        self.frame(vec![pointer(false)]);
        assert_eq!(
            self.background_clicks, 0,
            "Background accepted a modal click"
        );
    }
}

fn control<'a>(tree: &'a TreeUpdate, role: Role, label: &str) -> &'a (NodeId, Node) {
    tree.nodes
        .iter()
        .find(|(_, n)| n.role() == role && n.label() == Some(label))
        .unwrap_or_else(|| panic!("Missing directory picker control: {label}"))
}

#[test]
fn choosing_a_disabled_cd_instance_opens_its_authorized_roots_without_a_scan() {
    check_folder_picker(false);
}

#[test]
fn cd_folder_tree_selects_one_leaf_and_reuses_loaded_children() {
    check_folder_picker(true);
}

fn check_folder_picker(with_read_root: bool) {
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = requests.clone();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let server = runtime.block_on(http_fixture::session_with_response(move |method, url| {
        let path = url.path();
        let param = |key: &str| {
            url.query_pairs()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value)
        };
        let folder = param("path");
        let cursor = param("cursor");
        if path != "/api/v1/control" {
            let query = folder
                .as_deref()
                .map(|s| format!("?path={s}"))
                .unwrap_or_default();
            let page = cursor
                .as_deref()
                .map(|s| format!("&cursor={s}"))
                .unwrap_or_default();
            seen.lock()
                .unwrap()
                .push(format!("{method} {path}{query}{page}"));
        }
        let body = response(
            method,
            path,
            folder.as_deref(),
            cursor.as_deref(),
            with_read_root,
        );
        ("200 OK", "application/json", body.to_string().into_bytes())
    }));
    let activity = server.listen_activity(|| {});
    let player = Player::new(|_| Err("No playback expected".into())).unwrap();
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    ctx.style_mut(|s| s.animation_time = 0.);
    let types = runtime.block_on(server.content_types()).unwrap();
    let cd = types.into_iter().find(|t| t.id == "cd_album").unwrap();
    let mut picker = Picker {
        setup: CdRootSetup::new(cd.plugin_id),
        ctx,
        background: egui::Pos2::ZERO,
        background_clicks: 0,
        closed: false,
        svc: Services {
            runtime: runtime.handle(),
            server: &server,
            activity: &activity,
            player: &player,
        },
    };
    let confirm = tr("选择目录");
    if with_read_root {
        let tree = picker.wait("Disc A+B", |n| {
            n.role() == Role::CheckBox && n.label() == Some("Disc A+B")
        });
        let saved = &control(&tree, Role::CheckBox, "Disc A+B").1;
        assert_eq!(saved.toggled(), Some(Toggled::False));
        assert!(!saved.is_disabled());
        assert!(control(&tree, Role::CheckBox, "Offline").1.is_disabled());
        assert!(control(&tree, Role::Button, confirm).1.is_disabled());

        let expand = |name| tr("展开 {0}").replace("{0}", name);
        let collapse = |name| tr("收起 {0}").replace("{0}", name);
        picker.click(Role::Button, &expand("Disc A+B"));
        picker.click(Role::CheckBox, "Part 1");
        picker.click(Role::Button, &collapse("Disc A+B"));
        picker.click(Role::Button, &expand("Disc B"));
        picker.click(Role::Button, &expand("Part 2"));
        picker.wait("selected leaf", |n| {
            n.role() == Role::CheckBox
                && n.label() == Some("Part 2")
                && n.toggled() == Some(Toggled::True)
        });
        picker.click(Role::Button, &expand("Disc A+B"));

        let tree = picker.wait("Part 1", |n| {
            n.role() == Role::CheckBox && n.label() == Some("Part 1")
        });
        for name in ["Part 1", "Part 2"] {
            assert_eq!(
                control(&tree, Role::CheckBox, name).1.toggled(),
                Some(if name == "Part 2" {
                    Toggled::True
                } else {
                    Toggled::False
                })
            );
        }
        picker.click(Role::Button, confirm);
        let end = Instant::now() + Duration::from_secs(8);
        while !picker.closed {
            picker.frame(vec![]);
            assert!(Instant::now() < end, "Selected folders were not saved");
            std::thread::sleep(Duration::from_millis(8));
        }
        let (location, path) = picker.setup.confirmed.unwrap();
        assert_eq!(location.provider_instance_id, "cd-b");
        assert_eq!(path, format!("{DISC_B}/Part 2"));
    } else {
        let instance = |n: &Node| {
            n.role() == Role::Button && n.label().is_some_and(|label| label.contains("cd-b"))
        };
        let tree = picker.wait("disabled instance", instance);
        picker.click_id(tree.nodes.iter().find(|(_, n)| instance(n)).unwrap().0);
        let tree = picker.wait("empty folders", |n| n.value() == Some(tr("暂无可选目录")));
        let labels: Vec<_> = tree
            .nodes
            .iter()
            .flat_map(|(_, n)| [n.label(), n.value()])
            .flatten()
            .collect();
        assert!(labels.contains(&tr("已禁用")));
        assert!(!labels.contains(&tr("递归查找子目录")));
        assert!(!labels.contains(&tr("导入歌词")));
        assert!(control(&tree, Role::Button, confirm).1.is_disabled());
        picker.click_background();
    }
    let base = "/api/v1/admin/plugin-instances/cd-b";
    let mut expected = vec![
        "GET /api/v1/content-types".to_owned(),
        "GET /api/v1/admin/plugins".to_owned(),
        format!("GET {base}/configuration"),
        format!("GET {base}/directories"),
    ];
    if with_read_root {
        expected.push(format!("GET {base}/directories?path={DISC_A}"));
        expected.push(format!(
            "GET {base}/directories?path={DISC_A}&cursor={NEXT}"
        ));
        expected.push(format!("GET {base}/directories?path={DISC_B}"));
        expected.push(format!("GET {base}/directories?path={DISC_B}/Part 2"));
        expected.push(format!("PUT {base}/configuration"));
    }
    assert_eq!(*requests.lock().unwrap(), expected);
}
