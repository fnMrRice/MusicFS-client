use crate::ui::style;
#[path = "icons/app.rs"]
mod app;
pub use app::{app_icon, viewport_icon};
use eframe::egui::{
    self, Color32, ColorImage, Id, Rect, Response, Sense, TextureHandle, TextureOptions, Ui, Vec2,
    WidgetInfo, WidgetType,
};

// 名称与 controls.svg 中从左到右、从上到下的原画顺序一致。
const NAMES: &[&str] = &[
    "music",
    "search",
    "home",
    "folder",
    "calendar",
    "heart",
    "clock",
    "settings",
    "server",
    "theme",
    "back",
    "next",
    "previous",
    "play",
    "pause",
    "stop",
    "grid",
    "queue",
    "repeat",
    "repeat-one",
    "sequence",
    "shuffle",
    "volume",
    "volume-muted",
    "plus",
    "more",
    "chevron",
    "refresh",
    "user",
    "close",
    "pin",
    "album",
    "disc",
    "headphones",
    "radio",
    "lyrics",
    "heart-filled",
    "mini",
    "brand",
];
const COLUMNS: usize = 8;

fn atlas(ui: &Ui) -> TextureHandle {
    let id = Id::new("musicfs-control-atlas");
    if let Some(texture) = ui.ctx().data(|data| data.get_temp::<TextureHandle>(id)) {
        return texture;
    }
    let rgba = image::load_from_memory(include_bytes!("../app/icons/controls.png"))
        .expect("Invalid application icon atlas")
        .into_rgba8();
    let image = ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    );
    let texture = ui
        .ctx()
        .load_texture("MusicFS controls", image, TextureOptions::LINEAR);
    ui.ctx()
        .data_mut(|data| data.insert_temp(id, texture.clone()));
    texture
}

pub fn paint(ui: &Ui, name: &str, rect: Rect, tint: Color32) {
    if name == "comments" {
        let p = |x: f32, y: f32| rect.min + egui::vec2(x, y) * (rect.width() / 24.);
        let stroke = egui::Stroke::new((rect.width() / 12.).max(1.), tint);
        ui.painter().add(egui::Shape::closed_line(
            vec![
                p(5., 3.),
                p(19., 3.),
                p(21., 4.),
                p(22., 6.),
                p(22., 15.),
                p(21., 17.),
                p(19., 18.),
                p(12., 18.),
                p(6., 22.),
                p(6., 18.),
                p(5., 18.),
                p(3., 17.),
                p(2., 15.),
                p(2., 6.),
                p(3., 4.),
            ],
            stroke,
        ));
        for x in [7., 12., 17.] {
            ui.painter()
                .circle_filled(p(x, 10.5), rect.width() / 17., tint);
        }
        return;
    }
    if name == "queue-add" {
        let point = |x: f32, y: f32| rect.min + egui::vec2(x, y) * (rect.width() / 24.);
        let stroke = egui::Stroke::new((rect.width() / 12.).max(1.), tint);
        for (x, y, right, bottom) in [
            (3., 5., 19., 5.),
            (3., 11., 14., 11.),
            (3., 17., 10., 17.),
            (18., 13., 18., 21.),
            (14., 17., 22., 17.),
        ] {
            ui.painter()
                .line_segment([point(x, y), point(right, bottom)], stroke);
        }
        return;
    }
    if name == "masonry" {
        for (left, top, right, bottom) in [
            (0.05, 0.05, 0.42, 0.62),
            (0.05, 0.73, 0.42, 0.95),
            (0.55, 0.05, 0.92, 0.32),
            (0.55, 0.43, 0.92, 0.95),
        ] {
            let at = |x, y| rect.min + egui::vec2(rect.width() * x, rect.height() * y);
            ui.painter().rect_stroke(
                Rect::from_min_max(at(left, top), at(right, bottom)),
                1,
                egui::Stroke::new(1.4_f32, tint),
                egui::StrokeKind::Inside,
            );
        }
        return;
    }
    if name == "link" {
        let point =
            |x: f32, y: f32| rect.min + egui::vec2(x * rect.width() / 16., y * rect.height() / 16.);
        let stroke = egui::Stroke::new((rect.width() / 10.).max(1.), tint);
        for points in [
            &[
                (6., 6.),
                (9., 3.),
                (11., 2.5),
                (13., 3.),
                (14., 5.),
                (13.5, 7.),
                (10., 10.),
            ][..],
            &[
                (6., 6.),
                (2.5, 9.5),
                (2., 11.5),
                (3., 13.),
                (5., 14.),
                (7., 13.5),
                (10., 10.),
            ][..],
            &[(5.5, 10.5), (10.5, 5.5)][..],
        ] {
            ui.painter().add(egui::Shape::line(
                points.iter().map(|&(x, y)| point(x, y)).collect(),
                stroke,
            ));
        }
        return;
    }
    if !ui.is_rect_visible(rect) {
        return;
    }
    let flip = name == "chevron-up";
    let icon = if flip { "chevron" } else { name };
    let index = NAMES.iter().position(|item| *item == icon).unwrap_or(0);
    let rows = NAMES.len().div_ceil(COLUMNS) as f32;
    let x = (index % COLUMNS) as f32;
    let y = (index / COLUMNS) as f32;
    let mut uv = Rect::from_min_max(
        egui::pos2(x / COLUMNS as f32, y / rows),
        egui::pos2((x + 1.) / COLUMNS as f32, (y + 1.) / rows),
    );
    if flip {
        std::mem::swap(&mut uv.min.y, &mut uv.max.y);
    }
    ui.painter().image(atlas(ui).id(), rect, uv, tint);
}

pub fn button(ui: &mut Ui, name: &str, label: &str, target: f32, glyph: f32) -> Response {
    icon_button(ui, name, label, target, glyph, None)
}

pub fn selectable_button(
    ui: &mut Ui,
    name: &str,
    label: &str,
    target: f32,
    glyph: f32,
    selected: bool,
) -> Response {
    icon_button(ui, name, label, target, glyph, Some(selected))
}

fn icon_button(
    ui: &mut Ui,
    name: &str,
    label: &str,
    target: f32,
    glyph: f32,
    selected: Option<bool>,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(target), Sense::click());
    response.widget_info(|| match selected {
        Some(selected) => WidgetInfo::selected(
            WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            label,
        ),
        None => WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label),
    });
    let motion = style::interaction(ui, &response);
    let dark = ui.visuals().dark_mode;
    let selection = selected.map_or(0., |value| {
        ui.ctx()
            .animate_bool(response.id.with("icon-selected"), value)
    });
    let tint = ui.visuals().selection.bg_fill;
    let fill = motion.color(
        Color32::TRANSPARENT.lerp_to_gamma(style::accent_soft(ui), selection),
        style::hovered(dark).lerp_to_gamma(tint, selection),
        tint.lerp_to_gamma(style::accent_fill(ui), selection * 0.22),
    );
    let ink = if name == "theme" {
        style::accent(ui)
    } else {
        style::text(dark).lerp_to_gamma(style::highlight(dark), selection)
    };
    ui.painter().rect_filled(rect.shrink(motion.press), 7, fill);
    paint(
        ui,
        name,
        Rect::from_center_size(
            rect.center(),
            Vec2::splat(glyph * (1. - 0.06 * motion.press)),
        ),
        ink,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}
