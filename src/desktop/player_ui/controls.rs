use super::lyrics::time;
use crate::{i18n::tr, icons, ui::style};
use eframe::egui::{self, Response, RichText, Ui};
use musicfs_player_core::PlaybackMode;

#[cfg(test)]
#[path = "../../../tests/native/playback_mode_menu.rs"]
mod tests;

pub(crate) const PLAYBACK_MODES: [(PlaybackMode, &str); 4] = [
    (PlaybackMode::Sequence, "顺序播放"),
    (PlaybackMode::RepeatOne, "单曲循环"),
    (PlaybackMode::Shuffle, "随机循环"),
    (PlaybackMode::RepeatAll, "列表循环"),
];

pub(super) fn playback_mode_menu(ui: &mut Ui, current: PlaybackMode) -> Option<PlaybackMode> {
    let icon = match current {
        PlaybackMode::Sequence => "sequence",
        PlaybackMode::RepeatOne => "repeat-one",
        PlaybackMode::Shuffle => "shuffle",
        PlaybackMode::RepeatAll => "repeat",
    };
    let (_, label) = PLAYBACK_MODES.iter().find(|(mode, _)| *mode == current)?;
    let hint = tr("播放顺序：{0}").replace("{0}", tr(label));
    let id = ui.next_auto_id().with("playback-order");
    let open = ui.memory(|m| m.is_popup_open(id));
    let button = icons::selectable_button(ui, icon, &hint, 36., 21., open);
    if button.clicked() {
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    let mut changed = None;
    egui::popup_above_or_below_widget(
        ui,
        id,
        &button,
        egui::AboveOrBelow::Above,
        egui::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            ui.set_min_width(136.);
            let mut selected = current;
            for (mode, label) in PLAYBACK_MODES {
                let option = style::radio_value(ui, &mut selected, mode, tr(label));
                if button.clicked() && button.has_focus() && mode == current {
                    option.request_focus();
                }
                if option.clicked() {
                    if mode != current {
                        changed = Some(mode);
                    }
                    ui.memory_mut(|m| m.close_popup());
                    button.request_focus();
                }
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                button.request_focus();
            }
        },
    );
    changed
}

pub(super) fn play_button(ui: &mut Ui, playing: bool, enabled: bool, size: f32) -> Response {
    let label = crate::i18n::tr(if playing { "暂停" } else { "播放" });
    let response = ui
        .add_enabled_ui(enabled, |ui| {
            let (rect, r) = ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
            let motion = style::interaction(ui, &r);
            let diameter = size * (1. - 0.06 * motion.press);
            let fill = motion.primary_fill(ui);
            ui.painter()
                .circle_filled(rect.center(), diameter / 2., fill);
            if r.has_focus() {
                ui.painter().circle_stroke(
                    rect.center(),
                    size / 2. + 3.,
                    egui::Stroke::new(1.5_f32, style::accent(ui)),
                );
            }
            icons::paint(
                ui,
                if playing { "pause" } else { "play" },
                egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(diameter * 0.46)),
                style::on_accent(fill),
            );
            r
        })
        .inner;
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

#[derive(Default)]
pub(super) struct TimeDisplay {
    left_remaining: bool,
    right_remaining: bool,
}

impl TimeDisplay {
    pub(super) const WIDTH: f32 = 114.;

    pub(super) fn show(&mut self, ui: &mut Ui, position: u64, duration: Option<u64>) {
        let (bounds, _) =
            ui.allocate_exact_size(egui::vec2(Self::WIDTH, 30.), egui::Sense::hover());
        let muted = style::muted(ui.visuals().dark_mode);
        ui.painter().text(
            bounds.center(),
            egui::Align2::CENTER_CENTER,
            "/",
            egui::FontId::monospace(11.),
            muted,
        );
        let remaining = duration
            .map(|ms| format!("-{}", time(ms.saturating_sub(position))))
            .unwrap_or_else(|| "—".into());
        for (left, show_remaining) in [
            (true, &mut self.left_remaining),
            (false, &mut self.right_remaining),
        ] {
            let hint = tr(match (left, *show_remaining) {
                (true, false) => "当前时间，点击显示剩余时间",
                (true, true) => "剩余时间，点击显示当前时间",
                (false, false) => "总时间，点击显示剩余时间",
                (false, true) => "剩余时间，点击显示总时间",
            });
            let value = if *show_remaining {
                remaining.clone()
            } else if left {
                time(position)
            } else {
                duration.map(time).unwrap_or_else(|| "—".into())
            };
            let rect = if left {
                bounds.with_max_x(bounds.center().x - 5.)
            } else {
                bounds.with_min_x(bounds.center().x + 5.)
            };
            let response = ui
                .interact(
                    rect,
                    ui.id().with(("player-time", left)),
                    egui::Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(hint);
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Button, true, *show_remaining, hint)
            });
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_description(value.clone()));
            let motion = style::interaction(ui, &response);
            let dark = ui.visuals().dark_mode;
            ui.painter().rect_filled(
                rect,
                3,
                motion.color(
                    egui::Color32::TRANSPARENT,
                    style::hovered(dark),
                    style::accent_soft(ui),
                ),
            );
            if response.has_focus() {
                ui.painter().rect_stroke(
                    rect,
                    3,
                    egui::Stroke::new(1.5_f32, style::accent(ui)),
                    egui::StrokeKind::Inside,
                );
            }
            ui.painter_at(rect).text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                value,
                egui::FontId::monospace(11.),
                if left { style::text(dark) } else { muted },
            );
            if response.clicked() {
                *show_remaining = !*show_remaining;
            }
        }
    }
}

pub(super) fn heading(ui: &mut Ui, title: &str, artists: &[String]) {
    ui.add(egui::Label::new(RichText::new(title).size(16.).strong()).truncate());
    if !artists.is_empty() {
        ui.add(egui::Label::new(RichText::new(artists.join(" / ")).weak().size(12.)).truncate());
    }
}
