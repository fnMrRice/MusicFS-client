use super::*;

#[test]
fn work_views_place_portrait_and_landscape_covers_in_the_chosen_layout() {
    let ctx = egui::Context::default();
    let mut gallery = Gallery::default();
    let art = Artwork::default();
    let mut items: Vec<Work> = ["portrait", "landscape", "third", "fourth"]
        .map(|id| Work {
            discs: vec![],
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
    items[0].title = "A portrait album with a title that wraps onto a second line".into();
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
            let content = portrait.shrink(10.);
            assert_eq!(tall, content.width() * 2.);
            assert_eq!(short, landscape.shrink(10.).width() / 2.);
            let caption = layout_lines(
                ui,
                &items[0].title,
                style::bold(ui, 15.),
                content.width(),
                usize::MAX,
            );
            assert!(caption.rows.len() > 2 && !caption.elided);
            assert_eq!(content.height(), tall + 8. + caption.size().y);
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
fn masonry_menu_fits_the_card_and_opens_with_mouse_or_accessibility() {
    use egui::accesskit::{Action, ActionRequest};
    for pointer in [
        Some(egui::PointerButton::Primary),
        Some(egui::PointerButton::Secondary),
        None,
    ] {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        style::apply(&ctx, "dark", "default");
        let frame = |events| {
            let mut choice = None;
            let mut card = Rect::NOTHING;
            let output = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let (rect, response) =
                            ui.allocate_exact_size(egui::vec2(240., 110.), egui::Sense::click());
                        card = rect;
                        let cover = rect.shrink(tile_padding(WorkView::Masonry, rect.width()));
                        choice = entry_actions(ui, response, cover, WorkView::Masonry, true);
                    });
                },
            );
            (
                output.platform_output.accesskit_update.unwrap(),
                choice,
                card,
            )
        };
        let (initial, _, card) = frame(vec![]);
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
        let (more_id, more_node) = initial
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(tr("作品操作")))
            .unwrap();
        let bounds = more_node.bounds().unwrap();
        let more_rect = Rect::from_min_max(
            egui::pos2(bounds.x0 as f32, bounds.y0 as f32),
            egui::pos2(bounds.x1 as f32, bounds.y1 as f32),
        );
        assert_eq!(more_rect.size(), egui::Vec2::splat(28.));
        assert_eq!(
            more_rect.right_top(),
            card.right_top() + egui::vec2(-18., 18.)
        );
        let events = if let Some(pointer) = pointer {
            let at = if pointer == egui::PointerButton::Primary {
                more_rect.center()
            } else {
                card.center()
            };
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: pointer,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let _ = frame(vec![egui::Event::PointerMoved(at), button(true)]);
            vec![button(false)]
        } else {
            vec![activate(*more_id)]
        };
        let (opened, choice, _) = frame(events);
        assert!(choice.is_none());
        let (settled, _, _) = frame(vec![]);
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
        let (_, choice, _) = frame(vec![activate(edit)]);
        assert!(matches!(choice, Some(EntryAction::Edit)));
    }
}
