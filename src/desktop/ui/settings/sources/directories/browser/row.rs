use super::Item;
use crate::{i18n::tr, icons, ui::style};
use eframe::egui::{self, Color32, Rect, Sense, Ui, Vec2, WidgetInfo, WidgetType};

const HEIGHT: f32 = 32.;

pub(super) fn show(
    ui: &mut Ui,
    item: &Item,
    depth: usize,
    expanded: bool,
    leaf: bool,
    saved: bool,
    selected: bool,
) -> (bool, bool) {
    let width = ui.available_width();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.;
        ui.spacing_mut().interact_size.y = HEIGHT;
        let branch = item.available && !leaf;
        let can_select = item.available && !saved;
        let sense = if branch || can_select {
            Sense::click()
        } else {
            Sense::hover()
        };
        let size = egui::vec2((width - HEIGHT).max(1.), HEIGHT);
        let (rect, response) = ui.allocate_exact_size(size, sense);
        if branch {
            response.widget_info(|| {
                let label =
                    tr(if expanded { "收起 {0}" } else { "展开 {0}" }).replace("{0}", &item.name);
                WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label)
            });
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_expanded(expanded));
        } else {
            response.widget_info(|| {
                WidgetInfo::labeled(
                    if can_select {
                        WidgetType::Button
                    } else {
                        WidgetType::Label
                    },
                    ui.is_enabled(),
                    &item.name,
                )
            });
        }

        let dark = ui.visuals().dark_mode;
        let mut checked = selected || saved;
        if ui.is_rect_visible(rect) {
            let mut row = rect;
            row.set_right(row.left() + width);
            let idle = if selected {
                style::accent_soft(ui)
            } else {
                Color32::TRANSPARENT
            };
            let fill = style::interaction(ui, &response).color(
                idle,
                style::hovered(dark),
                style::accent_soft(ui),
            );
            ui.painter().rect_filled(row, 6, fill);
            if response.has_focus() {
                ui.painter().rect_stroke(
                    row,
                    6,
                    egui::Stroke::new(1.0_f32, style::accent(ui)),
                    egui::StrokeKind::Inside,
                );
            }
            let indent = (depth as f32 * 16.).min((rect.width() - 112.).max(0.));
            let arrow = rect.left_center() + egui::vec2(12. + indent, 0.);
            if branch {
                let icon = Rect::from_center_size(arrow, Vec2::splat(11.));
                egui::collapsing_header::paint_default_icon(
                    ui,
                    if expanded { 1. } else { 0. },
                    &response.clone().with_new_rect(icon),
                );
            }
            let folder = Rect::from_center_size(arrow + egui::vec2(19., 0.), Vec2::splat(17.));
            let ink = if item.available {
                style::text(dark)
            } else {
                style::muted(dark)
            };
            let folder_ink = if expanded || selected {
                style::accent(ui)
            } else {
                style::muted(dark)
            };
            icons::paint(ui, "folder", folder, folder_ink);
            let left = folder.right() + 7.;
            let name = egui::WidgetText::from(item.name.as_str()).into_galley(
                ui,
                Some(egui::TextWrapMode::Truncate),
                (rect.right() - left - 4.).max(1.),
                egui::TextStyle::Body,
            );
            ui.painter_at(rect).galley(
                egui::pos2(left, rect.center().y - name.size().y / 2.),
                name,
                ink,
            );
        }
        let open = if branch {
            let key = if expanded {
                egui::Key::ArrowLeft
            } else {
                egui::Key::ArrowRight
            };
            response.clicked()
                || response.has_focus()
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key))
        } else {
            false
        };
        let leaf_clicked = leaf && can_select && response.clicked();
        if branch || can_select {
            response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(&item.path);
        } else {
            response.on_hover_text(&item.path);
        }
        style::checkbox_style(ui);
        let checkbox = style::add_checkbox(
            ui,
            can_select,
            checked,
            egui::Checkbox::without_text(&mut checked),
        );
        checkbox.widget_info(|| {
            WidgetInfo::selected(
                WidgetType::Checkbox,
                checkbox.enabled(),
                checked,
                &item.name,
            )
        });
        (open, checkbox.changed() || leaf_clicked)
    })
    .inner
}
