use super::*;

#[test]
fn selection_marker_belongs_to_the_destination() {
    let ctx = egui::Context::default();
    style::apply(&ctx, "dark", "miku");
    for (symbol, nested, expected) in [("▾", false, false), ("▸", false, false), ("♫", true, true)]
    {
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                entry(ui, "Library", symbol, true, nested);
            });
        });
        let marker = output.shapes.iter().any(|s| {
            matches!(&s.shape,
                egui::Shape::Rect(r) if r.rect.width() == 3. && r.rect.height() == 18.
            )
        });
        assert_eq!(marker, expected, "Unexpected selection marker for {symbol}");
    }
}

#[test]
fn active_destination_and_collapsed_parent_share_the_solid_accent() {
    for theme in ["dark", "light"] {
        let ctx = egui::Context::default();
        style::apply(&ctx, theme, "miku");
        ctx.style_mut(|s| s.animation_time = 0.);
        for (symbol, filled) in [("⌕", true), ("▸", true), ("▾", false)] {
            let output = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    entry(ui, "Section", symbol, true, false);
                });
            });
            let solid = output.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Rect(r) if r.fill == style::resolved_accent(&ctx) && r.rect.height() == 46.
            ));
            assert_eq!(solid, filled);
        }
    }
}

#[test]
fn tabs_animate_in_place_and_remain_visible_after_resizing() {
    let ctx = egui::Context::default();
    style::apply(&ctx, "dark", "miku");
    let mut time = 0.;
    let mut frame = |width, selected| {
        time += 1. / 60.;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 300.),
            )),
            time: Some(time),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                style::tabs(
                    ui,
                    "test-tabs",
                    selected,
                    &[(0, "Tracks"), (1, "Albums"), (2, "Artists"), (3, "Folders")],
                );
            });
        });
        output
            .shapes
            .into_iter()
            .find_map(|s| match s.shape {
                egui::Shape::Rect(r)
                    if r.rect.height() == 3. && r.fill == style::resolved_accent(&ctx) =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .unwrap()
    };
    let start = frame(600., 0);
    frame(600., 3);
    let moving = frame(600., 3);
    for _ in 0..20 {
        frame(600., 3);
    }
    let end = frame(600., 3);
    assert!(start.left() < moving.left() && moving.left() < end.left());
    for _ in 0..40 {
        frame(240., 3);
    }
    let small = frame(240., 3);
    assert!(
        small.left() >= 0. && small.right() < 240. - 44.,
        "Tab outside strip: {small:?}"
    );
    ctx.style_mut(|s| s.animation_time = 0.);
    let instant = frame(600., 0);
    assert_eq!(instant.width(), start.width());
}
