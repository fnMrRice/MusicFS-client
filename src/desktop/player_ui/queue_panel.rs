use super::queue_list;
use crate::{i18n::tr, icons, ui::style};
use eframe::egui::{self, Align, Align2, FontId, Layout, RichText, Sense, Stroke, Ui, UiBuilder};
use musicfs_player_core::{PlayerCommand, PlayerSnapshot};

#[derive(Default)]
pub(super) struct PanelResponse {
    pub command: Option<PlayerCommand>,
    pub toggle_pin: bool,
    pub close: bool,
    pub start_drag: bool,
}

#[cfg(test)]
#[path = "../../../tests/native/queue_panel.rs"]
mod tests;

fn clear_button(ui: &mut Ui, enabled: bool) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let accent = style::accent(ui);
    let mut button = egui::Button::new(RichText::new(tr("清空队列")).size(12.)).frame(dark);
    if dark && !enabled {
        button = button.fill(egui::Color32::TRANSPARENT).stroke(Stroke::NONE);
    }
    ui.scope(|ui| {
        if dark && enabled {
            let base = style::surface(true);
            let widgets = &mut ui.visuals_mut().widgets;
            for (state, strength) in [(&mut widgets.hovered, 0.25), (&mut widgets.active, 0.50)] {
                state.weak_bg_fill = base.lerp_to_gamma(accent, strength);
                state.bg_stroke = Stroke::new(1_f32, accent);
                state.fg_stroke.color = style::highlight(true);
            }
        }
        let response = style::add_button(ui, enabled, button);
        if dark && enabled && response.has_focus() {
            ui.painter().rect_stroke(
                response.rect.expand(2.),
                8,
                Stroke::new(1.5_f32, accent),
                egui::StrokeKind::Inside,
            );
        }
        response
    })
    .inner
}

pub(super) fn show(
    ui: &mut Ui,
    snapshot: &PlayerSnapshot,
    pinned: bool,
    row_ui: &mut super::queue_row::RowUi,
) -> PanelResponse {
    let mut result = PanelResponse::default();
    ui.spacing_mut().item_spacing.y = 0.;
    let width = ui.available_width();
    let (header, _) = ui.allocate_exact_size(egui::vec2(width, 53.), Sense::hover());
    let dark = ui.visuals().dark_mode;
    let actions = header.shrink2(egui::vec2(8., 0.));
    let mut controls = ui.new_child(
        UiBuilder::new()
            .max_rect(actions)
            .layout(Layout::right_to_left(Align::Center)),
    );
    controls.spacing_mut().item_spacing.x = 4.;
    controls.spacing_mut().button_padding = egui::vec2(7., 4.);
    controls.spacing_mut().interact_size.y = 28.;
    let close = icons::button(&mut controls, "close", tr("关闭"), 28., 14.);
    result.close = close.clicked();
    let pin_label = tr(if pinned {
        "取消固定播放队列"
    } else {
        "固定播放队列"
    });
    let pin = icons::selectable_button(&mut controls, "pin", pin_label, 28., 15., pinned);
    result.toggle_pin = pin.clicked();
    let clear = clear_button(&mut controls, !snapshot.queue.is_empty());
    if clear.clicked() {
        result.command = Some(PlayerCommand::Clear);
    }

    let title_rect = header
        .with_max_x(clear.rect.left())
        .shrink2(egui::vec2(12., 0.));
    let mut title = ui.new_child(
        UiBuilder::new()
            .max_rect(title_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    title.spacing_mut().item_spacing.x = 7.;
    title.label(
        RichText::new(tr("播放队列"))
            .font(style::bold(ui, 17.))
            .color(style::text(dark)),
    );
    let count = snapshot.queue.len().to_string();
    let count_color = style::muted(dark);
    let count_text =
        ui.painter()
            .layout_no_wrap(count.clone(), FontId::proportional(12.), count_color);
    let (badge, count_response) = title.allocate_exact_size(
        egui::vec2((count_text.size().x + 12.).max(23.), 21.),
        Sense::hover(),
    );
    let count_label = tr("{0} 首曲目").replace("{0}", &count);
    count_response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &count_label));
    ui.painter().rect_filled(badge, 8, style::hovered(dark));
    ui.painter().galley(
        Align2::CENTER_CENTER
            .anchor_size(badge.center(), count_text.size())
            .min,
        count_text,
        count_color,
    );

    // 标题和留白都可拖动；从按钮上按下鼠标始终保留该按钮的点击行为。
    result.start_drag = pinned
        && ui.rect_contains_pointer(header)
        && ui.input(|input| {
            input.pointer.button_pressed(egui::PointerButton::Primary)
                && input.pointer.interact_pos().is_some_and(|pos| {
                    ![clear.rect, pin.rect, close.rect]
                        .iter()
                        .any(|rect| rect.contains(pos))
                })
        });
    ui.painter().hline(
        header.x_range(),
        header.bottom(),
        Stroke::new(
            1_f32,
            if dark {
                style::hovered(true)
            } else {
                style::line(false)
            },
        ),
    );
    ui.add_space(4.);
    if let Some(command) = queue_list::show(ui, snapshot, row_ui) {
        result.command = Some(command);
    }
    result
}
