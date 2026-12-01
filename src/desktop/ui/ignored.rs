use super::{page_end_visible, style, Services, SignedUi};
use crate::i18n::tr;
use eframe::egui;

#[cfg(test)]
#[path = "../../../tests/native/ignored_sources.rs"]
mod tests;

impl SignedUi {
    pub(super) fn ignored_sources_page(&mut self, ui: &mut egui::Ui, svc: Services<'_>) {
        self.ignored_tracks.poll();
        self.catalog.providers.sync(ui, svc);
        let mut load = !self.ignored_tracks.started;
        if let Some(error) = &self.ignored_tracks.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
            load |= style::button(ui, tr("重试加载曲目")).clicked();
        } else if self.ignored_tracks.busy() {
            ui.spinner();
        } else if !load
            && self.ignored_tracks.items.is_empty()
            && self.ignored_tracks.next.is_none()
        {
            ui.weak(tr("暂无已忽略音乐"));
        }
        let mut restore = None;
        egui::ScrollArea::vertical()
            .id_salt("ignored-tracks")
            .show(ui, |ui| {
                for track in &self.ignored_tracks.items {
                    let Some(group) = &track.sources else {
                        continue;
                    };
                    ui.strong(&track.title);
                    if !track.artists.is_empty() {
                        ui.weak(track.artists.join(" / "));
                    }
                    for source in group.choices() {
                        ui.push_id((&track.id, &source.source_track_id), |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(&source.display_name);
                                ui.weak(self.catalog.providers.label(&source.provider_instance_id));
                                if style::add_button(
                                    ui,
                                    !self.actions.busy(),
                                    egui::Button::new(tr("取消忽略")),
                                )
                                .clicked()
                                {
                                    restore = Some(source.source_track_id.clone());
                                }
                            });
                        });
                    }
                    ui.separator();
                }
                load |= self.ignored_tracks.can_load_more() && page_end_visible(ui);
            });
        if let Some(id) = restore {
            self.actions.set_source_ignored(ui.ctx(), svc, id, false);
        }
        if load {
            let cursor = self.ignored_tracks.request_cursor();
            let server = svc.server.clone();
            self.ignored_tracks.load(ui.ctx(), svc.runtime, async move {
                server.ignored_tracks(cursor.as_deref()).await
            });
        }
    }
}
