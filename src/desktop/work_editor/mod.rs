mod cover;
mod dialog;
mod disc_editor;
mod fields;
mod form;
mod location;
mod save;
mod search;
mod tags;
pub(crate) use cover::Preview as DiscCoverPreview;
#[cfg(test)]
mod tests;

// 专辑表单与抓轨目录选择器交替占用同一模态层，切换时保留背景遮罩。
pub(crate) const MODAL_ID: &str = "work-editor";

use crate::{browse::resource::Resource, i18n::tr, ui::Services};
use eframe::egui;
use musicfs_server_adapter::{
    cd_album::{CdAlbumInput, CdInspection, CdLocation},
    Work, WorkDetail, WorkType,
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
    ConfigureRoots {
        plugin_id: String,
    },
}

#[derive(Default)]
pub(crate) struct WorkEditor {
    dialog: Option<Dialog>,
    pub(crate) recent_tags: Vec<String>,
}

struct Dialog {
    kind: WorkType,
    original: Option<Work>,
    detail: Option<Resource<WorkDetail>>,
    data: CdAlbumInput,
    tags: String,
    location: location::Location,
    inspected: Option<CdInspection>,
    cover: cover::Cover,
    disc_editor: disc_editor::Editor,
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
            let mut dialog = Dialog::new(kind, Some(work), None);
            // 列表不携带分碟资料。两个编辑入口都先读取详情与可关联的文件。
            if kind.id == "cd_album" {
                dialog.detail = Some(Resource::default());
            }
            self.dialog = Some(dialog);
        }
    }
    pub fn search(&mut self, kind: &WorkType, work: &Work) {
        if self.dialog.is_none() && kind.id == "cd_album" {
            let mut dialog = Dialog::new(kind, Some(work), None);
            dialog.search = Some(search::Search::new(&dialog.data));
            self.dialog = Some(dialog);
        }
    }
    pub fn select_folder(
        &mut self,
        ui: &egui::Ui,
        svc: Services<'_>,
        location: CdLocation,
        path: String,
    ) {
        if let Some(dialog) = &mut self.dialog {
            dialog.location_changed(Some(location::Change::Select(Some(location.clone()))));
            dialog.location.select(ui, svc, location, path);
        }
    }
    pub fn show(&mut self, ui: &mut egui::Ui, svc: Services<'_>) -> Option<EditorEvent> {
        let dialog = self.dialog.as_mut()?;
        if let Some(search) = &mut dialog.search {
            let outcome = search.show(ui.ctx(), svc, &mut dialog.data, dialog.original.as_ref())?;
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
            detail: None,
            tags: tags::format(&data.tags),
            data,
            location: location::Location::new(remembered),
            inspected: None,
            cover: Default::default(),
            disc_editor: Default::default(),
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
