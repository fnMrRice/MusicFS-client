use super::{navigation::Screen, settings::CdRootSetup, style, Services, SignedUi};
use crate::{
    browse::resource::Resource,
    i18n::tr,
    model::{Preferences, WorkView},
    work_editor::{EditorEvent, WorkEditor},
};
use eframe::egui;
use musicfs_server_adapter::{cd_album::CdLocation, Work, WorkType};

#[cfg(test)]
#[path = "../../../tests/native/cd_album_desktop.rs"]
mod tests;

#[derive(Default)]
pub(super) struct WorkWindows {
    pub view: WorkView,
    pub editor: WorkEditor,
    deletion: Option<(Work, Resource<()>)>,
    roots: Option<CdRootSetup>,
    instance: String,
    location: Option<CdLocation>,
    location_changed: bool,
}

impl WorkWindows {
    pub fn new(prefs: &Preferences, instance: &str) -> Self {
        let mut editor = WorkEditor::default();
        if let Some(tags) = prefs.recent_work_tags.get(instance) {
            editor.recent_tags.clone_from(tags);
        }
        Self {
            editor,
            view: prefs.work_view,
            location: prefs.cd_locations.get(instance).cloned(),
            instance: instance.into(),
            ..Default::default()
        }
    }
    pub fn create(&mut self, kind: &WorkType) {
        self.editor.create(kind, self.location.clone());
    }
    pub fn delete(&mut self, work: Work) {
        self.deletion = Some((work, Resource::default()));
    }
    pub fn store_changes(&mut self, prefs: &mut Preferences) -> bool {
        let stored_tags = prefs
            .recent_work_tags
            .get(&self.instance)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let tags_changed = stored_tags != self.editor.recent_tags.as_slice();
        if tags_changed {
            prefs
                .recent_work_tags
                .insert(self.instance.clone(), self.editor.recent_tags.clone());
        }
        let changed = prefs.work_view != self.view || self.location_changed || tags_changed;
        prefs.work_view = self.view;
        if std::mem::take(&mut self.location_changed) {
            if let Some(location) = self.location.clone() {
                prefs.cd_locations.insert(self.instance.clone(), location);
            } else {
                prefs.cd_locations.remove(&self.instance);
            }
        }
        changed
    }
}

impl SignedUi {
    pub(super) fn work_dialogs(&mut self, ui: &mut egui::Ui, svc: Services<'_>) {
        if self.work_windows.deletion.is_some() {
            self.delete_work_dialog(ui, svc);
            return;
        }
        if let Some(setup) = &mut self.work_windows.roots {
            if setup.show(ui, svc) {
                self.work_windows.roots = None;
                self.work_windows.editor.reload_sources();
                ui.ctx().request_repaint();
            }
            return;
        }
        match self.work_windows.editor.show(ui, svc) {
            Some(EditorEvent::Saved { kind, id, created }) => {
                self.catalog.invalidate_library();
                self.catalog.artwork.retry_failed();
                self.browse.work_saved(&kind, &id, created);
                if created {
                    self.navigate(Screen::Works(kind));
                }
                ui.ctx().request_repaint();
            }
            Some(EditorEvent::Location(value)) => {
                self.work_windows.location = value;
                self.work_windows.location_changed = true;
            }
            Some(EditorEvent::Refresh { kind }) => {
                self.catalog.invalidate_library();
                self.browse.work_list_changed(&kind);
                ui.ctx().request_repaint();
            }
            Some(EditorEvent::ConfigureRoots) => {
                self.work_windows.roots = Some(Default::default());
                ui.ctx().request_repaint();
            }
            None => {}
        }
    }

    fn delete_work_dialog(&mut self, ui: &egui::Ui, svc: Services<'_>) {
        let Some((work, request)) = &mut self.work_windows.deletion else {
            return;
        };
        if request.poll() {
            self.browse.work_deleted(&work.content_type, &work.work_id);
            self.catalog.invalidate_library();
            self.actions.notice = Some((tr("作品已标记删除。").into(), false));
            self.work_windows.deletion = None;
            ui.ctx().request_repaint();
            return;
        }
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::new("delete-work")).show(ui.ctx(), |ui| {
            ui.heading(tr("删除作品"));
            ui.label(tr("将「{0}」标记为删除？").replace("{0}", &work.title));
            ui.weak(tr("作品将从列表中移除。清理数据库时会永久删除作品记录。"));
            if let Some(error) = &request.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.horizontal(|ui| {
                let busy = request.busy();
                cancel = style::add_button(ui, !busy, egui::Button::new(tr("取消"))).clicked();
                if style::add_button(ui, !busy, egui::Button::new(tr("确认删除"))).clicked() {
                    let server = svc.server.clone();
                    let id = work.work_id.clone();
                    request.start(ui.ctx(), svc.runtime, async move {
                        server.delete_work(&id).await
                    });
                }
                if busy {
                    ui.spinner();
                }
            });
        });
        if !request.busy() && (cancel || modal.should_close()) {
            self.work_windows.deletion = None;
        }
    }
}
