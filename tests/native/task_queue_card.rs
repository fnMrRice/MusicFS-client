use super::*;
use egui::accesskit::{Action, ActionRequest, Role};
use serde_json::json;

#[test]
fn narrow_cards_show_only_available_actions_and_dispatch_the_clicked_action() {
    for (theme, state, pausable, cancellable, buttons) in [
        (
            "dark",
            "running",
            true,
            true,
            vec![("暂停", TaskAction::Pause), ("取消", TaskAction::Cancel)],
        ),
        (
            "light",
            "running",
            false,
            true,
            vec![("取消", TaskAction::Cancel)],
        ),
        (
            "dark",
            "paused",
            false,
            true,
            vec![("继续", TaskAction::Resume), ("取消", TaskAction::Cancel)],
        ),
        (
            "light",
            "failed",
            false,
            false,
            vec![("删除记录", TaskAction::Delete)],
        ),
        ("dark", "pausing", false, false, vec![]),
    ] {
        let task = serde_json::from_value(json!({
            "id": "task", "kind": "albumAutoScrape", "status": state,
            "pausable": pausable, "cancellable": cancellable,
            "progress": {"completed": 1147, "total": 1149},
            "result": {"updated": 1141, "retained": 0, "notFound": 5, "failed": 1}
        }))
        .unwrap();
        let ctx = egui::Context::default();
        style::apply(&ctx, theme, "miku");
        ctx.enable_accesskit();
        let frame = |events, pending| {
            let mut action = None;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(252., 360.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        action = show(ui, &task, pending, None);
                        assert!(ui.min_rect().right() <= 252.);
                    });
                },
            );
            (output.platform_output.accesskit_update.unwrap(), action)
        };
        let (tree, _) = frame(vec![], false);
        let controls: Vec<_> = tree
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == Role::Button)
            .collect();
        assert_eq!(controls.len(), buttons.len());
        for (label, action) in buttons {
            let (id, node) = controls
                .iter()
                .copied()
                .find(|(_, n)| n.label() == Some(tr(label)))
                .unwrap();
            let bounds = node.bounds().unwrap();
            assert!(bounds.x0 >= 0. && bounds.x1 <= 252.);
            let click = || {
                vec![egui::Event::AccessKitActionRequest(ActionRequest {
                    target: *id,
                    action: Action::Click,
                    data: None,
                })]
            };
            assert_eq!(frame(click(), false).1, Some(action));
            assert_eq!(frame(click(), true).1, None);
        }
    }
}
