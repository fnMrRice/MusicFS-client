use super::*;
use egui::accesskit::{Action, ActionRequest, NodeId, Role, TreeUpdate};
use egui::{Event, Modifiers, PointerButton};
use musicfs_player_core::Player;

#[path = "http_fixture.rs"]
mod http_fixture;

fn button(tree: &TreeUpdate, label: &str) -> (NodeId, egui::Pos2) {
    let (id, node) = tree
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Button && n.label() == Some(label))
        .unwrap_or_else(|| panic!("Missing category action: {label}"));
    let bounds = node.bounds().unwrap();
    (
        *id,
        egui::pos2(
            ((bounds.x0 + bounds.x1) * 0.5) as f32,
            ((bounds.y0 + bounds.y1) * 0.5) as f32,
        ),
    )
}

#[test]
fn album_cards_rows_and_artist_cards_open_the_target_information() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(http_fixture::session(|_| serde_json::json!({})));
    let player = Player::new(|_| Err("No playback requested".into())).unwrap();
    let activity = server.listen_activity(|| {});
    let svc = Services {
        runtime: rt.handle(),
        server: &server,
        activity: &activity,
        player: &player,
    };
    let items = ["First", "Second"].map(|name| Category {
        id: format!("{name}-id"),
        name: name.into(),
        track_count: 3,
        cover_path: None,
        publisher: None,
        release_date: None,
    });
    for (tab, list, keyboard) in [
        (CategoryTab::Album, false, false),
        (CategoryTab::Album, true, true),
        (CategoryTab::Artist, false, false),
    ] {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut artwork = Artwork::default();
        let mut frame = |events, modifiers| {
            let mut nav = None;
            let output = ctx.run(
                egui::RawInput {
                    events,
                    modifiers,
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(760., 560.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        nav =
                            Catalog::category_collection(ui, svc, &items, tab, list, &mut artwork);
                    });
                },
            );
            (output.platform_output.accesskit_update.unwrap(), nav)
        };
        let (tree, _) = frame(vec![], Modifiers::NONE);
        let (target, pos) = button(&tree, "Second");
        let request = |target, action| {
            Event::AccessKitActionRequest(ActionRequest {
                target,
                action,
                data: None,
            })
        };
        if keyboard {
            frame(vec![request(target, Action::Focus)], Modifiers::NONE);
            frame(
                vec![Event::Key {
                    key: egui::Key::F10,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::SHIFT,
                }],
                Modifiers::SHIFT,
            );
        } else {
            let right = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(vec![Event::PointerMoved(pos), right(true)], Modifiers::NONE);
            assert!(frame(vec![right(false)], Modifiers::NONE).1.is_none());
        }
        let (menu, _) = frame(vec![], Modifiers::NONE);
        let (info, _) = button(&menu, credit_menu::info_label(tab));
        button(&menu, tr("查看曲目"));
        button(&menu, tr("复制名称"));
        let (_, selected) = frame(vec![request(info, Action::Click)], Modifiers::NONE);
        let selected = selected.expect("Information menu item should open the selected category");
        assert!(selected.tab == tab && selected.show_info);
        assert_eq!(selected.id, "Second-id");
        assert_eq!(selected.name, "Second");
    }
}
