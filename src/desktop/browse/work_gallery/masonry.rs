use super::{icons, style};
use eframe::egui::{self, Color32, Rect, Response, Stroke, Ui, Vec2};

pub(super) const MENU_SIDE: f32 = 28.;

pub(super) fn menu_button<R>(
    ui: &mut Ui,
    card: &Response,
    contents: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<Option<R>> {
    // 始终注册菜单按钮，键盘和读屏可以直接访问；仅绘制随悬停和焦点淡入。
    let button = egui::Button::new("")
        .small()
        .frame(false)
        .min_size(Vec2::splat(MENU_SIDE));
    let more = egui::menu::menu_custom_button(ui, button, contents);
    let response = &more.response;
    let reveal = ui.rect_contains_pointer(card.rect)
        || card.has_focus()
        || response.has_focus()
        || more.inner.is_some()
        || card.context_menu_opened();
    let opacity = ui
        .ctx()
        .animate_bool_with_time(response.id.with("reveal"), reveal, 0.14);
    if opacity > 0. {
        let center = response.rect.center();
        let radius = MENU_SIDE / 2.;
        let fill = style::interaction(ui, response).color(
            Color32::from_black_alpha(170),
            Color32::from_black_alpha(215),
            Color32::BLACK,
        );
        ui.painter()
            .circle_filled(center, radius, fill.gamma_multiply(opacity));
        if response.has_focus() {
            ui.painter()
                .circle_stroke(center, radius - 1., Stroke::new(2_f32, style::accent(ui)));
        }
        icons::paint(
            ui,
            "more",
            Rect::from_center_size(center, Vec2::splat(17.)),
            Color32::WHITE.gamma_multiply(opacity),
        );
    }
    more
}
