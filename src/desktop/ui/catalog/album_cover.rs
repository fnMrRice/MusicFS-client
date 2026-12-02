use super::{style, Artwork, Services, Task};
use crate::i18n::tr;
use eframe::egui;

#[cfg(test)]
#[path = "../../../../tests/native/album_cover.rs"]
mod tests;

#[derive(Default)]
pub(super) struct AlbumCover {
    updating: Option<(String, Task<()>)>,
    outcome: Option<(String, Result<(), String>)>,
}

impl AlbumCover {
    pub(super) fn poll(&mut self, artwork: &mut Artwork) {
        let Some((path, task)) = self.updating.as_mut() else {
            return;
        };
        let Some(result) = task.poll() else { return };
        if result.is_ok() {
            artwork.invalidate(path);
        }
        self.outcome = Some((path.clone(), result));
        self.updating = None;
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        svc: Services<'_>,
        id: &str,
        path: Option<&str>,
    ) {
        let Some(path) = path else { return };
        if id.is_empty() || !path.starts_with("/api/v1/library/albums/") {
            return;
        }
        if style::add_button(
            ui,
            self.updating.is_none(),
            egui::Button::new(tr("更新封面")),
        )
        .clicked()
        {
            let server = svc.server.clone();
            let album = id.to_owned();
            self.outcome = None;
            self.updating = Some((
                path.to_owned(),
                Task::spawn(svc.runtime, ui.ctx(), async move {
                    server.refresh_album_cover(&album).await
                }),
            ));
        }
        if self
            .updating
            .as_ref()
            .is_some_and(|(target, _)| target == path)
        {
            ui.spinner();
        }
        if let Some((_, result)) = self.outcome.as_ref().filter(|(target, _)| target == path) {
            match result {
                Ok(()) => ui.weak(tr("封面已更新")),
                Err(error) => ui.colored_label(ui.visuals().error_fg_color, error),
            };
        }
    }
}
