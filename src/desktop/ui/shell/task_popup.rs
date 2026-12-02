use super::{task_row, Queue, Services};
use crate::{i18n::tr, icons, ui::style};
use eframe::egui::{self, Align, Frame, Layout, Margin, RichText, Ui};

impl Queue {
    pub(super) fn show_popup(&mut self, ui: &mut Ui, svc: Services<'_>) {
        let open = super::super::popup_open(ui, "tasks");
        let button = icons::selectable_button(ui, "queue", tr("任务队列"), 36., 22., open);
        if self.page.active_count > 0 {
            let center = button.rect.right_top() + egui::vec2(-4., 6.);
            let fill = style::accent_fill(ui);
            ui.painter().circle_filled(center, 8., fill);
            ui.painter().text(
                center,
                egui::Align2::CENTER_CENTER,
                self.page.active_count.min(99),
                egui::FontId::proportional(10.),
                style::on_accent(fill),
            );
        }
        let screen = ui.ctx().screen_rect();
        let width = (screen.width() - 28.).clamp(1., 390.);
        let height = (screen.bottom() - button.rect.bottom() - 74.).clamp(1., 408.);
        super::super::popup(ui, "tasks", &button, width, |ui| {
            // 弹窗尺寸会沿用上一帧；列表增加或错误信息换行时，可继续向窗口底部扩展。
            ui.set_max_height((screen.bottom() - ui.max_rect().top() - 14.).max(1.));
            Frame::new()
                .inner_margin(Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(tr("任务队列")).font(style::bold(ui, 18.)));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icons::button(ui, "close", tr("关闭"), 28., 14.).clicked() {
                                ui.memory_mut(|m| m.close_popup());
                            }
                        });
                    });
                });
            ui.add(egui::Separator::default().spacing(1.));
            let mut requested = None;
            egui::ScrollArea::vertical()
                .id_salt("task-list")
                .auto_shrink([false, true])
                .max_height(height)
                .show(ui, |ui| {
                    Frame::new().inner_margin(4).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if let Some(message) = &self.subscription_error {
                            task_row::error_message(ui, message);
                            if style::button(ui, tr("重试")).clicked() {
                                self.subscribe(svc);
                            }
                        } else if self.page.items.is_empty() {
                            ui.vertical_centered(|ui| {
                                ui.add_space(15.);
                                if self.waiting {
                                    ui.spinner();
                                }
                                ui.label(
                                    RichText::new(tr(if self.waiting {
                                        "正在读取任务…"
                                    } else {
                                        "暂无任务"
                                    }))
                                    .color(style::muted(ui.visuals().dark_mode)),
                                );
                                ui.add_space(15.);
                            });
                        }
                        for task in self.page.items.iter().chain(&self.history) {
                            let action = ui
                                .push_id(&task.id, |ui| {
                                    task_row::show(
                                        ui,
                                        task,
                                        self.action_pending(&task.id),
                                        self.action_error(&task.id),
                                    )
                                })
                                .inner;
                            if let Some(action) = action {
                                requested = Some((task.id.clone(), action));
                            }
                        }
                        self.history_footer(ui, svc);
                    });
                });
            if let Some((id, action)) = requested {
                self.start_action(ui, svc, id, action);
            }
        });
    }
}
