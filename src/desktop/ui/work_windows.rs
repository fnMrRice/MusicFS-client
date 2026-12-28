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
                if let Some((location, path)) = setup.confirmed.take() {
                    self.work_windows
                        .editor
                        .select_folder(ui, svc, location.clone(), path);
                    self.work_windows.location = Some(location);
                    self.work_windows.location_changed = true;
                }
                self.work_windows.roots = None;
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
            Some(EditorEvent::ConfigureRoots { plugin_id }) => {
                self.work_windows.roots = Some(CdRootSetup::new(plugin_id));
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
        let modal = egui::Modal::new(egui::Id::new("delete-work"))
            .frame(egui::Frame::window(&ui.ctx().style()).inner_margin(20))
            .show(ui.ctx(), |ui| {
                let width = (ui.ctx().screen_rect().width() - 64.).clamp(120., 420.);
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 10.;
                ui.add_space(4.);
                ui.heading(egui::RichText::new(tr("删除作品")).font(style::bold(ui, 20.)));
                egui::Frame::new()
                    .fill(style::background(ui.visuals().dark_mode))
                    .corner_radius(7)
                    .inner_margin(12)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&work.title).font(style::bold(ui, 15.)),
                            )
                            .wrap(),
                        );
                    });
                ui.weak(tr("作品将从列表移除，清理数据库时永久删除。"));
                if let Some(error) = &request.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                ui.separator();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let busy = request.busy();
                    let confirm = egui::Button::new(
                        egui::RichText::new(tr("确认删除")).color(egui::Color32::WHITE),
                    )
                    .fill(egui::Color32::from_rgb(165, 52, 59))
                    .min_size(egui::vec2(88., 36.));
                    if ui.add_enabled(!busy, confirm).clicked() {
                        let server = svc.server.clone();
                        let id = work.work_id.clone();
                        request.start(ui.ctx(), svc.runtime, async move {
                            server.delete_work(&id).await
                        });
                    }
                    cancel = style::add_button(
                        ui,
                        !busy,
                        egui::Button::new(tr("取消")).min_size(egui::vec2(70., 36.)),
                    )
                    .clicked();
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
