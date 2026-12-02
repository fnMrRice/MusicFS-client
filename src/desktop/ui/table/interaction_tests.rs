use super::{
    widgets::{credit, title_control, TitleControl},
    *,
};
use eframe::egui::{
    accesskit::{Action, ActionRequest, Role, TreeUpdate},
    Context, Event, Rect,
};
use musicfs_server_adapter::TrackCredit;

#[test]
fn favorited_heart_uses_the_theme_color_without_a_permanent_tile() {
    for theme in ["dark", "light"] {
        for saved in [false, true] {
            let ctx = Context::default();
            style::apply(&ctx, theme, "miku");
            let mut target = Rect::NOTHING;
            let mut ink = egui::Color32::TRANSPARENT;
            let output = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    target = widgets::favorite_button(ui, saved, "Favorite").rect;
                    ink = if saved {
                        style::accent_fill(ui)
                    } else {
                        style::text(ui.visuals().dark_mode)
                    };
                });
            });
            assert!(output.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Mesh(m) if !m.vertices.is_empty() && m.vertices.iter().all(|v| v.color == ink && target.contains(v.pos))
            )));
            assert!(!output.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Rect(r) if r.rect == target && r.fill != egui::Color32::TRANSPARENT
            )));
        }
    }
}

#[derive(Default)]
struct Clicks {
    play: bool,
    artist: Option<String>,
    artist_info: bool,
    disclosure: bool,
}

fn frame(ctx: &Context, events: Vec<Event>, enabled: bool) -> (TreeUpdate, Clicks) {
    let mut clicks = Clicks::default();
    let input = egui::RawInput {
        events,
        ..Default::default()
    };
    let output = ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let rect = |y: f32| Rect::from_min_size(egui::pos2(20., y), egui::vec2(210., 24.));
            clicks.play = title_control(
                ui,
                rect(25.),
                TitleControl::Play {
                    enabled,
                    current: false,
                },
                "Track",
                "Play Track",
            )
            .clicked();
            clicks.disclosure = title_control(
                ui,
                rect(56.),
                TitleControl::Versions { open: false },
                "2 sources",
                "Expand sources",
            )
            .clicked();
            let (credit_event, _) = credit(
                ui,
                rect(90.),
                &[TrackCredit {
                    id: "artist-42".into(),
                    name: "Artist".into(),
                }],
                &[],
                CategoryTab::Artist,
            );
            if let Some(link) = credit_event {
                assert!(link.tab == CategoryTab::Artist);
                clicks.artist_info = link.show_info;
                clicks.artist = Some(link.id);
            }
        });
    });
    (output.platform_output.accesskit_update.unwrap(), clicks)
}

#[test]
fn keyboard_accessible_row_controls_dispatch_only_their_own_action() {
    for (label, role) in [
        ("Play Track", Role::Button),
        ("Expand sources", Role::Button),
        ("Artist", Role::Link),
    ] {
        let ctx = Context::default();
        ctx.enable_accesskit();
        let (tree, _) = frame(&ctx, vec![], true);
        let (id, _) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == role && n.label() == Some(label))
            .unwrap();
        let (_, clicked) = frame(
            &ctx,
            vec![Event::AccessKitActionRequest(ActionRequest {
                action: Action::Click,
                target: *id,
                data: None,
            })],
            true,
        );
        assert_eq!(clicked.play, label == "Play Track");
        assert_eq!(clicked.disclosure, label == "Expand sources");
        assert!(!clicked.artist_info);
        assert_eq!(
            clicked.artist.as_deref(),
            (label == "Artist").then_some("artist-42")
        );
    }
}

#[test]
fn right_clicking_an_artist_credit_opens_information_for_that_credit() {
    let ctx = Context::default();
    ctx.enable_accesskit();
    let (tree, _) = frame(&ctx, vec![], true);
    let bounds = tree
        .nodes
        .iter()
        .find_map(|(_, n)| {
            (n.role() == Role::Link && n.label() == Some("Artist"))
                .then(|| n.bounds())
                .flatten()
        })
        .unwrap();
    let pos = egui::pos2(
        ((bounds.x0 + bounds.x1) * 0.5) as f32,
        ((bounds.y0 + bounds.y1) * 0.5) as f32,
    );
    let right = |pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Secondary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&ctx, vec![Event::PointerMoved(pos), right(true)], true);
    let (_, clicked) = frame(&ctx, vec![right(false)], true);
    assert!(clicked.artist.is_none());
    let (menu, _) = frame(&ctx, vec![], true);
    let (id, _) = menu
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some(tr("歌手信息")))
        .unwrap();
    let (_, selected) = frame(
        &ctx,
        vec![Event::AccessKitActionRequest(ActionRequest {
            target: *id,
            action: Action::Click,
            data: None,
        })],
        true,
    );
    assert_eq!(selected.artist.as_deref(), Some("artist-42"));
    assert!(selected.artist_info);
    assert!(!selected.play && !selected.disclosure);
}

#[test]
fn playlist_headers_dispatch_sort_and_expose_the_current_direction() {
    use crate::ui::playlist_tracks::Order;
    use egui::accesskit::SortDirection;

    let ctx = Context::default();
    ctx.enable_accesskit();
    let render = |sort, events| {
        let mut clicked = None;
        let mut active_tint = egui::Color32::TRANSPARENT;
        let output = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    active_tint = style::accent(ui);
                    let rect = Rect::from_min_size(
                        egui::pos2(10., 10.),
                        egui::vec2(1000., layout::HEADER),
                    );
                    clicked =
                        header::show(ui, rect, &Columns::new(rect.width(), true), sort, |_, _| {});
                });
            },
        );
        let marks: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Mesh(mesh) => mesh.vertices.first().map(|v| v.color),
                _ => None,
            })
            .collect();
        assert_eq!(marks.len(), if sort.is_some() { 5 } else { 0 });
        assert_eq!(
            marks.iter().filter(|tint| **tint == active_tint).count(),
            usize::from(sort.is_some())
        );
        (output.platform_output.accesskit_update.unwrap(), clicked)
    };
    let (plain, _) = render(None, vec![]);
    assert!(!plain.nodes.iter().any(|(_, n)| n.role() == Role::Button));
    for (column, label) in [
        (Order::Original, "#"),
        (Order::Title, "曲名"),
        (Order::Artist, "歌手"),
        (Order::Album, "专辑"),
        (Order::Duration, "时长"),
    ] {
        for descending in [false, true] {
            let sort = Some((column, descending));
            let (tree, _) = render(sort, vec![]);
            let buttons: Vec<_> = tree
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == Role::Button)
                .collect();
            assert_eq!(buttons.len(), 5);
            let (target, active) = buttons
                .iter()
                .find(|(_, n)| n.label() == Some(tr(label)))
                .unwrap();
            let direction = if descending {
                SortDirection::Descending
            } else {
                SortDirection::Ascending
            };
            assert_eq!(active.sort_direction(), Some(direction));
            assert_eq!(
                buttons
                    .iter()
                    .filter(|(_, n)| n.sort_direction().is_some())
                    .count(),
                1
            );
            let (_, clicked) = render(
                sort,
                vec![Event::AccessKitActionRequest(ActionRequest {
                    action: Action::Click,
                    target: *target,
                    data: None,
                })],
            );
            assert!(clicked == Some(column));
        }
    }
}

#[test]
fn row_numbers_fit_in_compact_and_wide_tables() {
    for (width, number) in [(320., "999"), (1000., "99999")] {
        let ctx = Context::default();
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let row = Rect::from_min_size(egui::pos2(10., 10.), egui::vec2(width, HEIGHT));
                let number_cell = Columns::online(width).cells(row)[1];
                widgets::label(ui, number_cell, "number", number, egui::Color32::WHITE, 12.);
            });
        });
        assert!(output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.text() == number && !t.galley.elided)));
    }
}

#[test]
#[ignore = "requires an isolated MusicFS server with a single-source track"]
fn single_source_row_expands_and_collapses() {
    use musicfs_player_core::Player;
    use musicfs_server_adapter::ServerSession;

    let endpoint = std::env::var("MUSICFS_TEST_ENDPOINT").unwrap();
    assert!(endpoint.starts_with("http://127.0.0.1:"));
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt
        .block_on(ServerSession::login(
            &endpoint,
            &std::env::var("MUSICFS_TEST_TOKEN").unwrap(),
        ))
        .unwrap();
    let track = rt
        .block_on(server.sourced_tracks(None, None))
        .unwrap()
        .items
        .into_iter()
        .find(|t| t.sources.as_ref().is_some_and(|g| g.choices().count() == 1))
        .expect("Expected a single-source track");
    let player = Player::new(|_| Err("No playback requested".into())).unwrap();
    let activity = server.listen_activity(|| {});
    let svc = Services {
        runtime: rt.handle(),
        activity: &activity,
        server: &server,
        player: &player,
    };
    let ctx = Context::default();
    ctx.enable_accesskit();
    let mut catalog = Catalog::default();
    let mut actions = Actions::default();
    let name = track.title.clone();
    catalog.tracks.items.push(track);
    let mut frame = |catalog: &mut Catalog, events: Vec<Event>| {
        let tree = ctx
            .run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(960., HEIGHT), egui::Sense::hover());
                        let cols = Columns::new(rect.width(), false);
                        if let Some(event) = row::show(
                            ui,
                            rect,
                            &cols,
                            catalog,
                            &actions,
                            svc,
                            0,
                            1,
                            false,
                            None,
                            Status::Idle,
                        ) {
                            apply(ui, svc, catalog, &mut actions, &[], 0, event, false);
                        }
                    });
                },
            )
            .platform_output
            .accesskit_update
            .unwrap();
        (tree, catalog.versions.expanded(&catalog.tracks.items))
    };
    for (label, expanded) in [
        ("展开 {0} 的来源版本", true),
        ("收起 {0} 的来源版本", false),
    ] {
        let (tree, _) = frame(&mut catalog, vec![]);
        let label = tr(label).replace("{0}", &name);
        let (target, _) = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::Button && node.label() == Some(&label))
            .expect("Expected the source disclosure button");
        let (_, rows) = frame(
            &mut catalog,
            vec![Event::AccessKitActionRequest(ActionRequest {
                action: Action::Click,
                target: *target,
                data: None,
            })],
        );
        assert_eq!(rows, if expanded { vec![(0, 1)] } else { vec![] });
    }
    catalog.tracks.items[0].sources = None;
    let (tree, _) = frame(&mut catalog, vec![]);
    assert!(tree
        .nodes
        .iter()
        .any(|(_, node)| node.label() == Some(tr("暂无可用音源"))
            || node.value() == Some(tr("暂无可用音源"))));
}
