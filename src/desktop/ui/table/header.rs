use super::{
    layout::Columns,
    widgets::{check_rect, label},
};
use crate::{
    i18n::tr,
    icons,
    ui::{playlist_tracks::Order, style},
};
use eframe::egui::{self, pos2, Rect, RichText, Sense, Vec2};

pub(super) fn show(
    ui: &mut egui::Ui,
    rect: Rect,
    c: &Columns,
    sort: Option<(Order, bool)>,
    checkbox: impl FnOnce(&mut egui::Ui, Rect),
) -> Option<Order> {
    let dark = ui.visuals().dark_mode;
    ui.painter().rect_filled(
        rect,
        egui::CornerRadius {
            nw: 10,
            ne: 10,
            sw: 0,
            se: 0,
        },
        style::surface(dark),
    );
    let cells = c.cells(rect);
    if c.check > 0. {
        checkbox(ui, check_rect(cells[0]));
    }
    let mut clicked = None;
    for (idx, name, column) in [
        (1, "#", Some(Order::Original)),
        (2, "曲名", Some(Order::Title)),
        (3, "歌手", Some(Order::Artist)),
        (4, "专辑", Some(Order::Album)),
        (5, "来源", None),
        (6, "格式", None),
        (7, "时长", Some(Order::Duration)),
    ] {
        let mut r = cells[idx];
        if r.width() <= 0. {
            continue;
        }
        if let (Some((active, descending)), Some(column)) = (sort, column) {
            let inset = if idx == 2 { 14. } else { 8. };
            if sort_heading(ui, r, name, inset, (active == column).then_some(descending)) {
                clicked = Some(column);
            }
            continue;
        }
        if idx == 2 {
            r.min.x += 6.;
        }
        label(ui, r, name, tr(name), style::muted(dark), 13.);
    }
    clicked
}

fn sort_heading(
    ui: &mut egui::Ui,
    rect: Rect,
    name: &str,
    inset: f32,
    descending: Option<bool>,
) -> bool {
    let dark = ui.visuals().dark_mode;
    let response = ui.interact(rect, ui.id().with(("playlist-sort", name)), Sense::click());
    let text = tr(name);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, text));
    let motion = style::interaction(ui, &response);
    let color = if descending.is_some() {
        style::accent(ui)
    } else {
        motion.color(style::muted(dark), style::accent(ui), style::text(dark))
    };
    super::view::focus_outline(ui, &response);
    let width = (rect.width() - inset - 14.).max(0.);
    let galley = egui::WidgetText::from(RichText::new(text).size(13.).color(color)).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        width,
        egui::TextStyle::Body,
    );
    let x = rect.left() + inset;
    let y = rect.center().y;
    let text_width = galley.size().x;
    ui.painter_at(rect)
        .galley(pos2(x, y - galley.size().y / 2.), galley, color);
    let (icon, tint) = if let Some(descending) = descending {
        use egui::accesskit::SortDirection;
        let (icon, direction) = if descending {
            ("chevron", SortDirection::Descending)
        } else {
            ("chevron-up", SortDirection::Ascending)
        };
        ui.ctx()
            .accesskit_node_builder(response.id, |n| n.set_sort_direction(direction));
        (icon, color)
    } else {
        ("chevron", color.gamma_multiply(0.70))
    };
    let center = pos2((x + text_width + 7.).min(rect.right() - 5.), y);
    icons::paint(
        ui,
        icon,
        Rect::from_center_size(center, Vec2::splat(10. - motion.press)),
        tint,
    );
    response
        .on_hover_text(text)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}
