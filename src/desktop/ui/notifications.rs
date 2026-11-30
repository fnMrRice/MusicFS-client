use crate::{i18n::tr, icons};
use eframe::egui;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct ImportNotifications {
    messages: VecDeque<String>,
    expires: Option<Instant>,
}

impl ImportNotifications {
    pub(super) fn push(
        &mut self,
        playlist: String,
        reason: String,
        notify: impl FnOnce(&str, &str),
    ) {
        let body = match (playlist.is_empty(), reason.is_empty()) {
            (true, _) => reason,
            (_, true) => playlist,
            _ => format!("{playlist}\n{reason}"),
        };
        notify(tr("歌单导入失败"), &body);
        self.messages.push_back(body);
    }

    pub(super) fn show(&mut self, ctx: &egui::Context, top: f32) {
        let Some(message) = self.messages.front() else {
            return;
        };
        let now = Instant::now();
        let expires = *self.expires.get_or_insert(now + Duration::from_secs(8));
        let mut close = false;
        egui::Area::new(egui::Id::new("playlist-import-notification"))
            .order(egui::Order::Foreground)
            .movable(false)
            .anchor(egui::Align2::RIGHT_TOP, [-16., top + 4.])
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(12)
                    .show(ui, |ui| {
                        ui.set_width(300.);
                        ui.horizontal(|ui| {
                            ui.colored_label(
                                ui.visuals().error_fg_color,
                                egui::RichText::new(tr("歌单导入失败")).strong(),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    close =
                                        icons::button(ui, "close", tr("关闭"), 24., 12.).clicked();
                                },
                            );
                        });
                        if !message.is_empty() {
                            egui::ScrollArea::vertical()
                                .max_height(144.)
                                .show(ui, |ui| {
                                    ui.label(message);
                                });
                        }
                    });
            });
        if close || expires <= now {
            self.messages.pop_front();
            self.expires = None;
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(expires - now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_send_once_and_display_in_order_at_the_top_right() {
        let mut notices = ImportNotifications::default();
        let mut sent = Vec::new();
        let mut notify = |_: &str, body: &str| sent.push(body.to_owned());
        notices.push("First".into(), "reason".into(), &mut notify);
        notices.push("Second".into(), String::new(), &mut notify);

        let ctx = egui::Context::default();
        let frame = |notices: &mut ImportNotifications| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900., 650.),
                )),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| notices.show(ctx, 72.));
        };
        frame(&mut notices);
        frame(&mut notices);
        let bounds = ctx
            .memory(|m| m.area_rect(egui::Id::new("playlist-import-notification")))
            .unwrap();
        assert!((bounds.right() - 884.).abs() <= 1.);
        assert!((bounds.top() - 76.).abs() <= 1.);
        assert_eq!(notices.messages.front().unwrap(), "First\nreason");
        notices.expires = Some(Instant::now());
        frame(&mut notices);
        assert_eq!(notices.messages.front().unwrap(), "Second");
        assert_eq!(sent, ["First\nreason", "Second"]);
    }
}
