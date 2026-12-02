use super::{icons, lines, style};
use eframe::egui::{self, Color32, Rect, Response, Stroke, StrokeKind, Ui, Vec2};

pub(super) const MENU_SIDE: f32 = 28.;

pub(super) fn paint(ui: &Ui, card: &Response, cover: Rect, has_cover: bool, title: &str) {
    let dark = ui.visuals().dark_mode;
    let accent = style::accent(ui);
    let motion = style::interaction_with_hover(ui, card, ui.rect_contains_pointer(card.rect));
    let edge = if card.has_focus() {
        Stroke::new(2_f32, accent)
    } else {
        Stroke::new(
            1_f32,
            motion.color(Color32::TRANSPARENT, accent.gamma_multiply(0.55), accent),
        )
    };
    ui.painter().rect_stroke(
        cover,
        if has_cover { 6 } else { 9 },
        edge,
        StrokeKind::Inside,
    );

    let caption = Rect::from_min_max(cover.left_bottom() + egui::vec2(0., 8.), card.rect.max);
    let ink = motion.color(style::text(dark), style::highlight(dark), accent);
    let elided = lines(ui, caption, title, style::bold(ui, 15.), ink, 2);
    if elided && ui.rect_contains_pointer(caption) {
        card.clone().on_hover_text(title);
    }
}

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
