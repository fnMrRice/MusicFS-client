mod cover;
mod fields;
mod location;
mod save;
mod search;
#[cfg(test)]
mod tests;

use crate::{
    i18n::tr,
    ui::{style, Services},
};
use eframe::egui;
use musicfs_server_adapter::{
    cd_album::{CdAlbumInput, CdInspection, CdLocation},
    Work, WorkType,
};

pub(crate) enum EditorEvent {
    Saved {
        kind: String,
        id: String,
        created: bool,
    },
    Refresh {
        kind: String,
    },
    Location(Option<CdLocation>),
    ConfigureRoots,
}

#[derive(Default)]
pub(crate) struct WorkEditor {
    dialog: Option<Dialog>,
}

struct Dialog {
    kind: WorkType,
    original: Option<Work>,
    data: CdAlbumInput,
    tags: String,
    location: location::Location,
    inspected: Option<CdInspection>,
    cover: cover::Cover,
    search: Option<search::Search>,
    save: Option<save::Save>,
    error: Option<String>,
}

impl WorkEditor {
    pub fn create(&mut self, kind: &WorkType, remembered: Option<CdLocation>) {
        if self.dialog.is_none() {
            self.dialog = Some(Dialog::new(kind, None, remembered));
        }
    }
    pub fn edit(&mut self, kind: &WorkType, work: &Work) {
        if self.dialog.is_none() {
            self.dialog = Some(Dialog::new(kind, Some(work), None));
        }
    }
    pub fn search(&mut self, kind: &WorkType, work: &Work) {
        if self.dialog.is_none() && kind.id == "cd_album" {
            let mut dialog = Dialog::new(kind, Some(work), None);
            dialog.search = Some(search::Search::new(&dialog.data));
            self.dialog = Some(dialog);
        }
    }
    pub fn reload_sources(&mut self) {
        if let Some(dialog) = &mut self.dialog {
            dialog.location.reload();
        }
    }
    pub fn show(&mut self, ui: &mut egui::Ui, svc: Services<'_>) -> Option<EditorEvent> {
        let dialog = self.dialog.as_mut()?;
        let mut event = None;
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::new("work-editor"))
            .frame(egui::Frame::popup(ui.style()))
            .show(ui.ctx(), |ui| {
                ui.set_width((ui.ctx().screen_rect().width() - 48.).clamp(180., 520.));
                ui.heading(dialog.title());
                egui::ScrollArea::vertical()
                    .id_salt("work-editor-body")
                    .max_height((ui.ctx().screen_rect().height() - 100.).max(100.))
                    .show(ui, |ui| {
                        if let Some(search) = &mut dialog.search {
                            match search.show(ui, svc, &mut dialog.data, dialog.original.as_ref()) {
                                Some(search::Outcome::Applied) => {
                                    if let Some(work) = &dialog.original {
                                        event = Some(dialog.saved(&work.work_id));
                                    }
                                    close = true;
                                }
                                Some(search::Outcome::Back) => {
                                    close = dialog.original.is_some();
                                    dialog.search = None;
                                    ui.ctx().request_repaint();
                                }
                                None => {}
                            }
                        } else if let Some(saving) = &mut dialog.save {
                            if let Some(id) = saving.poll(ui.ctx(), svc) {
                                close = true;
                                event = Some(dialog.saved(&id));
                            } else if saving.rejected {
                                dialog.error = saving.error.take();
                                dialog.save = None;
                                ui.ctx().request_repaint();
                            } else {
                                let (leave, id) = saving.status(ui, svc);
                                close = leave;
                                if let Some(id) = id {
                                    event = Some(dialog.saved(&id));
                                } else if leave {
                                    event = Some(EditorEvent::Refresh {
                                        kind: dialog.kind.id.clone(),
                                    });
                                }
                            }
                        } else {
                            let (leave, next) = dialog.form(ui, svc);
                            close = leave;
                            event = next;
                        }
                    });
            });
        if modal.should_close() && dialog.save.is_none() {
            if let Some(search) = &dialog.search {
                if !search.saving() {
                    close = dialog.original.is_some();
                    if let Some(work) = dialog.original.as_ref().filter(|_| search.unconfirmed()) {
                        event = Some(dialog.saved(&work.work_id));
                    }
                    dialog.search = None;
                }
            } else {
                close = true;
            }
        }
        if close {
            self.dialog = None;
            ui.ctx().request_repaint();
        }
        event
    }
}

impl Dialog {
    fn new(kind: &WorkType, original: Option<&Work>, remembered: Option<CdLocation>) -> Self {
        let data = original.map(CdAlbumInput::from).unwrap_or_default();
        Self {
            kind: kind.clone(),
            original: original.cloned(),
            tags: data.tags.join("\n"),
            data,
            location: location::Location::new(remembered),
            inspected: None,
            cover: Default::default(),
            search: None,
            save: None,
            error: None,
        }
    }
    fn saved(&self, id: &str) -> EditorEvent {
        EditorEvent::Saved {
            kind: self.kind.id.clone(),
            id: id.into(),
            created: self.original.is_none(),
        }
    }
    fn cd_draft(&self) -> bool {
        self.kind.id == "cd_album" && self.original.is_none()
    }
    fn submit_label(&self) -> &'static str {
        if self.original.is_some() {
            return tr("保存");
        }
        match self.kind.id.as_str() {
            "cd_album" => tr("创建专辑"),
            "asmr" => tr("创建 ASMR 作品"),
            "radio" => tr("创建电台"),
            _ => tr("创建作品"),
        }
    }
    fn title(&self) -> &'static str {
        if self.search.is_some() {
            return if self.original.is_some() {
                tr("搜索在线资料")
            } else {
                tr("搜索专辑信息")
            };
        }
        if self.original.is_some() {
            return tr("编辑作品资料");
        }
        if self.cd_draft() {
            return tr("新建专辑");
        }
        if matches!(self.kind.id.as_str(), "asmr" | "radio") {
            return self.submit_label();
        }
        tr("新建作品")
    }
    fn form(&mut self, ui: &mut egui::Ui, svc: Services<'_>) -> (bool, Option<EditorEvent>) {
        let cd = self.cd_draft();
        let mut event = None;
        if cd {
            match self.location.show(ui, svc) {
                Some(location::Change::Select(value)) => {
                    if let Some(last) = self.inspected.take() {
                        fields::clear_inspection(&mut self.data, last);
                    }
                    event = Some(EditorEvent::Location(value));
                }
                Some(location::Change::Unavailable) => {
                    if let Some(last) = self.inspected.take() {
                        fields::clear_inspection(&mut self.data, last);
                    }
                }
                Some(location::Change::Inspect(new)) => {
                    fields::apply_inspection(&mut self.data, &new);
                    self.inspected = Some(new);
                }
                Some(location::Change::Configure) => event = Some(EditorEvent::ConfigureRoots),
                None => {}
            }
            ui.separator();
        } else {
            ui.label(format!("{} · {}", tr("内容类型"), tr(&self.kind.name)));
        }
        let name_label = ui.label(if cd {
            tr("专辑名")
        } else {
            tr("作品标题")
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.data.title).char_limit(256))
                .labelled_by(name_label.id);
            if cd
                && ui
                    .add_enabled(
                        !self.location.busy() && !self.cover.busy(),
                        egui::Button::new(tr("搜索专辑信息")),
                    )
                    .clicked()
            {
                self.search = Some(search::Search::new(&self.data));
            }
        });
        let description_label = ui.label(if cd {
            tr("专辑内容")
        } else {
            tr("作品简介")
        });
        ui.add(
            egui::TextEdit::multiline(&mut self.data.description)
                .desired_width(f32::INFINITY)
                .desired_rows(3)
                .char_limit(16384),
        )
        .labelled_by(description_label.id);
        if cd {
            self.cover.show(ui, svc, &mut self.data);
        }
        if self.kind.track_list_optional {
            ui.checkbox(
                &mut self.data.show_in_track_list,
                tr("在曲目列表中显示本专辑的曲目"),
            );
        }
        fields::metadata(ui, &mut self.data, &self.kind, &mut self.tags);
        if let Some(err) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, err);
        }
        let mut close = false;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !(cd && (self.location.busy() || self.cover.busy())),
                    egui::Button::new(self.submit_label()),
                )
                .clicked()
            {
                match fields::normalized(&self.data, &self.tags) {
                    Ok(input) => {
                        let mut save = save::Save::new(
                            &self.kind.id,
                            input,
                            self.original.as_ref(),
                            self.location.selected.clone(),
                        );
                        save.run(ui.ctx(), svc);
                        self.save = Some(save);
                    }
                    Err(err) => self.error = Some(err),
                }
            }
            close = style::button(ui, tr("取消")).clicked();
        });
        (close, event)
    }
}
