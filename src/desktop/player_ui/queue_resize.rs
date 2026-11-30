use eframe::egui::{
    self, viewport::ResizeDirection, Align2, CursorIcon, PointerButton, Sense, Ui, ViewportCommand,
};

pub(super) const EDGE_WIDTH: f32 = 5.;

// 无边框原生窗口由系统执行缩放。把命中区域放在内容外沿，标题和滚动条仍各自处理拖动。
pub(super) fn show(ui: &mut Ui) -> bool {
    use CursorIcon::{ResizeHorizontal, ResizeNeSw, ResizeNwSe, ResizeVertical};
    use ResizeDirection::*;

    let bounds = ui.ctx().screen_rect();
    let corner = egui::Vec2::splat(ui.style().interaction.resize_grab_radius_corner);
    let horizontal = egui::vec2((bounds.width() - 2. * corner.x).max(0.), EDGE_WIDTH);
    let vertical = egui::vec2(EDGE_WIDTH, (bounds.height() - 2. * corner.y).max(0.));
    let handles = [
        (Align2::LEFT_CENTER, vertical, West, ResizeHorizontal),
        (Align2::RIGHT_CENTER, vertical, East, ResizeHorizontal),
        (Align2::CENTER_TOP, horizontal, North, ResizeVertical),
        (Align2::CENTER_BOTTOM, horizontal, South, ResizeVertical),
        (Align2::LEFT_TOP, corner, NorthWest, ResizeNwSe),
        (Align2::RIGHT_BOTTOM, corner, SouthEast, ResizeNwSe),
        (Align2::RIGHT_TOP, corner, NorthEast, ResizeNeSw),
        (Align2::LEFT_BOTTOM, corner, SouthWest, ResizeNeSw),
    ];
    let sense = Sense::drag() - Sense::focusable_noninteractive();
    let (pointer, pressed) = ui.input(|i| {
        (
            i.pointer.interact_pos(),
            i.pointer.button_pressed(PointerButton::Primary),
        )
    });
    let mut started = false;
    for (anchor, size, direction, cursor) in handles {
        let rect = anchor.anchor_size(anchor.pos_in_rect(&bounds), size);
        let response = ui.interact(rect, ui.id().with(("queue-resize", anchor)), sense);
        // egui 会扩大附近控件的点击范围；原生缩放只占实际边缘，避免吃掉滚动条点击。
        if !pointer.is_some_and(|pos| rect.contains(pos)) {
            continue;
        }
        let response = response.on_hover_and_drag_cursor(cursor);
        if pressed && response.is_pointer_button_down_on() {
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::BeginResize(direction));
            started = true;
        }
    }
    started
}

#[cfg(test)]
#[path = "../../../tests/native/queue_resize.rs"]
mod tests;
