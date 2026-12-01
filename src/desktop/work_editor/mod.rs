mod cover;
mod dialog;
mod fields;
mod form;
mod location;
mod save;
mod search;
mod tags;
#[cfg(test)]
mod tests;

use crate::{i18n::tr, ui::Services};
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
    pub(crate) recent_tags: Vec<String>,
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
        if dialog.search.is_some() {
            let outcome = dialog.show_search(ui, svc)?;
            dialog.search = None;
            let event = match outcome {
                search::Outcome::Applied => {
                    dialog.original.as_ref().map(|w| dialog.saved(&w.work_id))
                }
                search::Outcome::Back => None,
            };
            if dialog.original.is_some() {
                self.dialog = None;
            }
            ui.ctx().request_repaint();
            return event;
        }
        let (close, event) = dialog.show(ui.ctx(), svc, &mut self.recent_tags);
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
            tags: tags::format(&data.tags),
            data,
            location: location::Location::new(remembered),
            inspected: None,
            cover: Default::default(),
            search: None,
            save: None,
            error: None,
        }
    }
    fn show_search(&mut self, ui: &egui::Ui, svc: Services<'_>) -> Option<search::Outcome> {
        let search = self.search.as_mut()?;
        let modal = egui::Modal::new(egui::Id::new("work-metadata-search"))
            .frame(egui::Frame::popup(ui.style()))
            .show(ui.ctx(), |ui| {
                ui.set_width((ui.ctx().screen_rect().width() - 48.).clamp(180., 520.));
                ui.heading(if self.original.is_some() {
                    tr("搜索在线资料")
                } else {
                    tr("搜索专辑信息")
                });
                egui::ScrollArea::vertical()
                    .id_salt("work-metadata-search-body")
                    .max_height((ui.ctx().screen_rect().height() - 100.).max(100.))
                    .show(ui, |ui| {
                        search.show(ui, svc, &mut self.data, self.original.as_ref())
                    })
                    .inner
            });
        if modal.inner.is_none() && modal.should_close() && !search.saving() {
            return Some(if search.unconfirmed() {
                search::Outcome::Applied
            } else {
                search::Outcome::Back
            });
        }
        modal.inner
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
}
