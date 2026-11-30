use super::{navigation::Screen, settings::CdRootSetup, Services, SignedUi};
use crate::{
    model::{Preferences, WorkView},
    work_editor::{EditorEvent, WorkEditor},
};
use eframe::egui;
use musicfs_server_adapter::{cd_album::CdLocation, WorkType};

#[cfg(test)]
#[path = "../../../tests/native/cd_album_desktop.rs"]
mod tests;

#[derive(Default)]
pub(super) struct WorkWindows {
    pub view: WorkView,
    pub editor: WorkEditor,
    roots: Option<CdRootSetup>,
    instance: String,
    location: Option<CdLocation>,
    location_changed: bool,
}

impl WorkWindows {
    pub fn new(prefs: &Preferences, instance: &str) -> Self {
        Self {
            view: prefs.work_view,
            location: prefs.cd_locations.get(instance).cloned(),
            instance: instance.into(),
            ..Default::default()
        }
    }
    pub fn create(&mut self, kind: &WorkType) {
        self.editor.create(kind, self.location.clone());
    }
    pub fn store_changes(&mut self, prefs: &mut Preferences) -> bool {
        let changed = prefs.work_view != self.view || self.location_changed;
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
}
