use super::{style, tr, widgets::label};
use crate::icons;
use eframe::egui::{self, pos2, vec2, Rect, Sense, Ui, Vec2};
use musicfs_player_core::Status;
use std::{f64::consts::PI, time::Duration};

pub(super) fn show(ui: &mut Ui, rect: Rect, status: Status, number: usize) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let title = match status {
        Status::Playing => tr("正在播放"),
        Status::Paused => tr("已暂停"),
        Status::Loading => tr("正在加载…"),
        _ => {
            label(
                ui,
                rect,
                "row-number",
                &number.to_string(),
                style::muted(ui.visuals().dark_mode),
                12.,
            );
            return;
        }
    };
    let center = rect.center();
    let response = ui.interact(rect, ui.id().with("playback-indicator"), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Image, true, title));
    response.on_hover_text(title);
    let ink = style::accent(ui);
    if status == Status::Paused {
        icons::paint(
            ui,
            "pause",
            Rect::from_center_size(center, Vec2::splat(14.)),
            ink,
        );
        return;
    }
    let time = (ui.style().animation_time > 0.).then(|| ui.input(|i| i.time));
    for i in 0..3 {
        let (height, bottom) = if status == Status::Playing {
            (bar_height(i, time), 6.)
        } else {
            (3., 1.5 + dot_offset(i, time))
        };
        let left = center.x - 6.5 + i as f32 * 5.;
        let top = center.y + bottom - height;
        ui.painter().rect_filled(
            Rect::from_min_size(pos2(left, top), vec2(3., height)),
            2,
            ink,
        );
    }
    if time.is_some() {
        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }
}

// 与 Web 的三条音柱、三点加载节奏一致。减弱动效时保留可区分的静态形状。
fn bar_height(index: usize, time: Option<f64>) -> f32 {
    let Some(time) = time else {
        return [6.6, 12., 4.2][index];
    };
    let (duration, advance) = [(0.62, 0.), (0.47, 0.28), (0.55, 0.16)][index];
    7.5 - 4.5 * (PI * (time + advance) / duration).cos() as f32
}

fn dot_offset(index: usize, time: Option<f64>) -> f32 {
    let Some(time) = time else { return 0. };
    let phase = (time - index as f64 * 0.12).rem_euclid(0.9) / 0.9;
    if phase >= 0.6 {
        2.
    } else {
        2.5 * (PI * phase / 0.3).cos() as f32 - 0.5
    }
}
