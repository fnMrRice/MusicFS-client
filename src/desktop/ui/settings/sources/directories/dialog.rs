use super::{options_ui, visibility_options, Action, Editor, Event, Services};
use crate::{i18n::tr, ui::style};
use eframe::egui;

impl Editor {
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        svc: Services<'_>,
        instance: &str,
        plugin_id: &str,
    ) -> Option<Event> {
        if self.save.poll() {
            return self.save.value.take().map(Event::Saved);
        }
        let title = match self.action {
            Action::Add => "添加本地目录",
            Action::Edit(_) => "编辑目录配置",
            Action::Remove(_) => "删除本地目录",
        };
        let mut event = None;
        egui::Window::new(tr(title))
            .id(egui::Id::new(("edit-music-directory", instance)))
            .collapsible(false)
            .default_width(495.)
            .max_height((ui.ctx().screen_rect().height() - 90.).max(180.))
            .vscroll(true)
            .show(ui.ctx(), |ui| {
                ui.add_enabled_ui(self.can_edit(), |ui| {
                    match self.action {
                        Action::Add => {
                            ui.weak(super::super::directory_prompt(plugin_id));
                            self.browser.show(ui, svc, instance, &self.config.roots, &mut self.selected, plugin_id);
                        }
                        Action::Edit(_) => {
                            ui.label(tr("目录名称"));
                            ui.text_edit_singleline(&mut self.name);
                        }
                        Action::Remove(_) => {
                            ui.label(format!("{} · {}", tr("删除本地目录"), self.name));
                            ui.weak(tr("仅移除此音乐导入目录，磁盘文件和已有曲库记录会保留，允许访问的目录不受影响。"));
                        }
                    }
                    if !matches!(self.action, Action::Remove(_)) {
                        options_ui(ui, &mut self.options);
                    }
                    let (label, enabled) = match &self.action {
                        Action::Add => (tr("选择目录"), !self.selected.is_empty()),
                        Action::Remove(id) => (tr("删除"), self.config.roots.iter().any(|r| &r.id == id)),
                        Action::Edit(id) => (tr("保存"), self.config.roots.iter().find(|r| &r.id == id).is_some_and(|r|
                            !self.name.trim().is_empty() && (self.name.trim() != r.name || self.options != self.original_options(r)))),
                    };
                    if style::add_button(ui, enabled, egui::Button::new(label)).clicked() {
                        self.submit(ui, svc, instance);
                    }
                });
                event = self.save_status(ui, svc, instance);
                if !self.save.busy() && style::button(ui, tr("取消")).clicked() {
                    event = Some(Event::Close);
                }
            });
        event
    }

    pub(in crate::ui::settings::sources) fn can_edit(&self) -> bool {
        !self.save.busy() && self.sent.is_none()
    }

    pub(in crate::ui::settings::sources) fn cd_body(
        &mut self,
        ui: &mut egui::Ui,
        svc: Services<'_>,
        instance: &str,
    ) -> Option<Event> {
        if self.save.poll() {
            return self.save.value.take().map(Event::Saved);
        }
        if !self.can_edit() {
            return self.save_status(ui, svc, instance);
        }
        let previous = self.selected.first().map(|v| v.0.clone());
        self.browser.show(
            ui,
            svc,
            instance,
            &self.config.roots,
            &mut self.selected,
            super::super::CD_ALBUM_PLUGIN,
        );
        let current = self.selected.first().map(|v| &v.0);
        if previous.as_ref() != current {
            self.options = self
                .config
                .roots
                .iter()
                .find(|r| Some(&r.id) == current)
                .map(|r| self.original_options(r))
                .unwrap_or_else(|| {
                    self.config
                        .import_options
                        .clone()
                        .unwrap_or_default()
                        .import_defaults
                });
        }
        ui.add_space(6.);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 18.;
            style::checkbox_style(ui);
            visibility_options(ui, &mut self.options);
        });
        None
    }

    pub(in crate::ui::settings::sources) fn cd_actions(
        &mut self,
        ui: &mut egui::Ui,
        svc: Services<'_>,
        instance: &str,
    ) -> Option<Event> {
        if style::primary(
            ui,
            tr("选择目录"),
            self.can_edit() && !self.browser.resolving_leaf() && !self.selected.is_empty(),
        )
        .clicked()
        {
            if self
                .config
                .roots
                .iter()
                .any(|r| r.id == self.selected[0].0 && self.options == self.original_options(r))
            {
                return Some(Event::Saved(super::Outcome { scan: None }));
            }
            self.submit(ui, svc, instance);
        }
        let cancel = egui::Button::new(tr("取消")).min_size(egui::vec2(70., 36.));
        let close = style::add_button(ui, !self.save.busy(), cancel).clicked();
        if let Some((_, name, _)) = self.selected.first() {
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(name).color(style::muted(ui.visuals().dark_mode)),
                    )
                    .truncate(),
                );
            });
        }
        close.then_some(Event::Close)
    }

    fn save_status(
        &mut self,
        ui: &mut egui::Ui,
        svc: Services<'_>,
        instance: &str,
    ) -> Option<Event> {
        if self.save.busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak(tr("正在应用目录设置…"));
            });
        } else if let Some(err) = &self.save.error {
            ui.colored_label(ui.visuals().error_fg_color, err);
            if ["HTTP 412", "HTTP 409", "superseded", "failed"]
                .iter()
                .any(|&value| err.contains(value))
            {
                if style::button(ui, tr("重新读取配置并放弃未保存选择")).clicked() {
                    return Some(Event::Reload);
                }
            } else if style::button(ui, tr("继续确认保存结果")).clicked() {
                self.submit(ui, svc, instance);
            }
        }
        None
    }
}
