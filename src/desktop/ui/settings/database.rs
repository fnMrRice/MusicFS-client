use super::{style, tr, Services};
use crate::browse::resource::Resource;
use eframe::egui;

#[derive(Default)]
pub(super) struct Database {
    confirm: bool,
    cleanup: Resource<usize>,
}

impl Database {
    pub(super) fn show(&mut self, ui: &mut egui::Ui, svc: Services<'_>) {
        self.cleanup.poll();
        ui.label(tr("清理会永久移除已标记删除的作品记录，保留本地文件。"));
        if self.cleanup.busy() {
            ui.spinner();
        } else if self.confirm {
            ui.horizontal(|ui| {
                if style::button(ui, tr("取消")).clicked() {
                    self.confirm = false;
                }
                if style::button(ui, tr("确认清理")).clicked() {
                    self.confirm = false;
                    let server = svc.server.clone();
                    self.cleanup.start(ui.ctx(), svc.runtime, async move {
                        server.cleanup_database().await
                    });
                }
            });
        } else if style::button(ui, tr("清理数据库")).clicked() {
            self.cleanup = Resource::default();
            self.confirm = true;
        }
        if let Some(count) = self.cleanup.value {
            ui.label(tr("已清理 {0} 个作品。").replace("{0}", &count.to_string()));
        }
        if let Some(error) = &self.cleanup.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
    }
}
