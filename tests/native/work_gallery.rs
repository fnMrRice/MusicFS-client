use super::*;

#[test]
fn work_views_place_portrait_and_landscape_covers_in_the_chosen_layout() {
    let ctx = egui::Context::default();
    let mut gallery = Gallery::default();
    let art = Artwork::default();
    let items: Vec<Work> = ["portrait", "landscape", "third", "fourth"]
        .map(|id| Work {
            work_id: id.into(),
            content_type: "cd_album".into(),
            title: id.into(),
            description: String::new(),
            credits: vec![],
            tags: vec![],
            cover_path: None,
            disc_toc: None,
            show_in_track_list: false,
            revision: 1,
            external_ids: vec![],
        })
        .into();
    gallery.aspects.insert("portrait".into(), 0.5);
    gallery.aspects.insert("landscape".into(), 2.0);
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(460., 600.),
        )),
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let (tiles, size) = gallery.tiles(ui, &items, WorkView::Masonry, &art);
            let (portrait, tall) = tiles[0];
            let (landscape, short) = tiles[1];
            assert_eq!(tall, portrait.width() * 2.);
            assert_eq!(short, landscape.width() / 2.);
            assert!(portrait.height() > tall && landscape.height() > short);
            assert!(tiles[2].0.top() < portrait.bottom());
            assert_eq!(tiles[2].0.left(), landscape.left());
            assert!(tiles
                .iter()
                .all(|(rect, _)| rect.bottom() <= size.y && rect.right() <= size.x));
            let (cards, _) = gallery.tiles(ui, &items, WorkView::Cards, &art);
            assert_eq!(cards[0].0.size(), cards[2].0.size());
            assert_eq!(cards[2].0.top(), cards[3].0.top());
            assert_eq!(cards[0].1, cards[0].0.width() - 16.);
            let (rows, _) = gallery.tiles(ui, &items, WorkView::List, &art);
            assert!(rows
                .windows(2)
                .all(|pair| pair[0].0.bottom() < pair[1].0.top()));
            assert!(rows
                .iter()
                .all(|(rect, thumb)| rect.width() == size.x && *thumb < rect.height()));
        });
    });
}

#[test]
fn right_click_and_keyboard_menu_offer_actions_for_the_same_entry() {
    use egui::accesskit::{Action, ActionRequest};
    for secondary in [true, false] {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let frame = |events| {
            let mut choice = None;
            let output = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let (rect, response) =
                            ui.allocate_exact_size(egui::vec2(240., 110.), egui::Sense::click());
                        choice = entry_actions(
                            ui,
                            response,
                            rect.right_top() + egui::vec2(-34., 4.),
                            "Album",
                            true,
                        );
                    });
                },
            );
            (output.platform_output.accesskit_update.unwrap(), choice)
        };
        let (initial, _) = frame(vec![]);
        let node = |tree: &egui::accesskit::TreeUpdate, label| {
            tree.nodes
                .iter()
                .find(|(_, node)| node.label() == Some(tr(label)))
                .map(|(id, _)| *id)
        };
        let activate = |target| {
            egui::Event::AccessKitActionRequest(ActionRequest {
                action: Action::Click,
                target,
                data: None,
            })
        };
        let events = if secondary {
            let at = egui::pos2(22., 35.);
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let _ = frame(vec![egui::Event::PointerMoved(at), button(true)]);
            vec![button(false)]
        } else {
            vec![activate(node(&initial, "作品操作").unwrap())]
        };
        let (opened, choice) = frame(events);
        assert!(choice.is_none());
        let (settled, _) = frame(vec![]);
        for label in ["查看详情", "搜索在线资料", "删除作品"] {
            assert!(
                node(&opened, label)
                    .or_else(|| node(&settled, label))
                    .is_some(),
                "{label} missing"
            );
        }
        let edit = node(&opened, "编辑作品资料")
            .or_else(|| node(&settled, "编辑作品资料"))
            .unwrap();
        let (_, choice) = frame(vec![activate(edit)]);
        assert!(matches!(choice, Some(EntryAction::Edit)));
    }
}
