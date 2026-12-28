use super::{fields, location, save, Dialog, EditorEvent};
use crate::{
    i18n::tr,
    ui::{style, Services},
};
use eframe::egui::{self, Frame, Margin, TextEdit, Ui};

impl Dialog {
    fn load_detail(&mut self, ui: &mut Ui, svc: Services<'_>) -> bool {
        let Some(request) = &mut self.detail else {
            return true;
        };
        request.poll();
        if let Some(detail) = request.value.take() {
            self.disc_editor.set_sources(
                detail
                    .packages
                    .iter()
                    .flat_map(|package| package.audio.iter().map(|node| node.relative_path())),
            );
            self.data = super::CdAlbumInput::from(&detail.work);
            self.tags = super::tags::format(&self.data.tags);
            self.original = Some(detail.work);
            self.detail = None;
            return true;
        }
        if !request.started || request.status(ui, tr("正在读取作品…")) {
            let id = self.original.as_ref().unwrap().work_id.clone();
            let server = svc.server.clone();
            request.start(ui.ctx(), svc.runtime, async move {
                let detail = server.work_detail(&id).await?;
                if detail.work.content_type != "cd_album" {
                    return Err("Unexpected work content type.".into());
                }
                Ok(detail)
            });
        }
        false
    }

    pub(super) fn form(
        &mut self,
        ui: &mut Ui,
        svc: Services<'_>,
        compact: bool,
        recent_tags: &[String],
    ) -> Option<EditorEvent> {
        if !self.load_detail(ui, svc) {
            return None;
        }
        let cd = self.cd_draft();
        let event = if cd {
            let change = Frame::new()
                .fill(style::background(ui.visuals().dark_mode))
                .stroke(ui.visuals().window_stroke)
                .corner_radius(9)
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add_enabled_ui(!self.cover.busy() && !self.disc_editor.busy(), |ui| {
                        self.location.show(ui, svc)
                    })
                    .inner
                })
                .inner;
            ui.add_space(8.);
            self.location_changed(change)
        } else {
            None
        };
        let has_cover = cd || !self.data.discs.is_empty();
        if has_cover && ui.available_width() >= 510. {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 20.;
                ui.allocate_ui_with_layout(
                    egui::vec2(
                        if !self.data.discs.is_empty() {
                            108.
                        } else if compact {
                            120.
                        } else {
                            144.
                        },
                        0.,
                    ),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        self.disc_editor
                            .artwork(ui, svc, &mut self.cover, &mut self.data, cd)
                    },
                );
                ui.vertical(|ui| self.summary(ui, cd, compact));
            });
        } else {
            if !cd {
                ui.weak(format!("{} · {}", tr("内容类型"), tr(&self.kind.name)));
            }
            ui.scope(|ui| self.summary(ui, cd, compact));
            if has_cover {
                ui.add_space(8.);
                self.disc_editor
                    .artwork(ui, svc, &mut self.cover, &mut self.data, cd);
            }
        }

        if self.kind.id == "cd_album" {
            self.disc_editor.show(ui, &mut self.data);
        }
        if self.kind.track_list_optional {
            ui.add_space(4.);
            ui.scope(|ui| {
                style::checkbox_style(ui);
                style::checkbox(
                    ui,
                    &mut self.data.show_in_track_list,
                    tr("在曲目列表中显示本专辑的曲目"),
                );
            });
        }
        ui.add_space(8.);
        if cd {
            ui.visuals_mut().collapsing_header_frame = true;
            style::collapsing(
                ui,
                egui::CollapsingHeader::new(tr("署名、编号和标签"))
                    .id_salt("cd-album-extra-fields"),
                |ui| fields::metadata(ui, &mut self.data, &self.kind, &mut self.tags, recent_tags),
            );
            return event;
        }
        fields::metadata(ui, &mut self.data, &self.kind, &mut self.tags, recent_tags);
        None
    }

    fn summary(&mut self, ui: &mut Ui, cd: bool, compact: bool) {
        let dark = ui.visuals().dark_mode;
        ui.visuals_mut().widgets.inactive.bg_stroke.color = style::choice_border(dark);
        ui.visuals_mut().extreme_bg_color = style::background(dark);
        let label = ui.label(if cd {
            tr("专辑名")
        } else {
            tr("作品标题")
        });
        ui.add(
            TextEdit::singleline(&mut self.data.title)
                .id_salt("work-title")
                .desired_width(f32::INFINITY)
                .margin(Margin::symmetric(10, 8))
                .char_limit(256),
        )
        .labelled_by(label.id);
        ui.add_space(4.);
        let label = ui.label(if cd {
            tr("专辑内容")
        } else {
            tr("作品简介")
        });
        ui.add(
            TextEdit::multiline(&mut self.data.description)
                .id_salt("work-description")
                .desired_width(f32::INFINITY)
                .desired_rows(if compact || !self.data.discs.is_empty() {
                    2
                } else {
                    3
                })
                .margin(Margin::symmetric(10, 8))
                .char_limit(16384),
        )
        .labelled_by(label.id);
    }

    pub(super) fn location_changed(
        &mut self,
        change: Option<location::Change>,
    ) -> Option<EditorEvent> {
        let change = change?;
        if matches!(change, location::Change::Select(_)) {
            if let Some(last) = self.inspected.take() {
                fields::clear_inspection(&mut self.data, last);
            }
            self.disc_editor = Default::default();
        }
        match change {
            location::Change::Select(value) => Some(EditorEvent::Location(value)),
            location::Change::Inspect(mut new) => {
                if !self.data.title.trim().is_empty() {
                    new.title.clear();
                }
                if !self.data.description.trim().is_empty() {
                    new.description.clear();
                }
                if !self.data.credits.is_empty() {
                    new.credits.clear();
                }
                if self.data.cover_image.is_some() || self.data.cover_url.is_some() {
                    new.cover_image = None;
                }
                if !new.discs.is_empty() {
                    self.disc_editor.set_sources(
                        new.discs
                            .iter()
                            .flat_map(|disc| disc.tracks.iter().map(|track| track.source.clone())),
                    );
                    new.description.clear();
                }
                fields::apply_inspection(&mut self.data, &new);
                self.inspected = Some(new);
                None
            }
            location::Change::Configure => Some(EditorEvent::ConfigureRoots {
                plugin_id: self.kind.plugin_id.clone(),
            }),
        }
    }

    pub(super) fn submit(&mut self, ui: &Ui, svc: Services<'_>) {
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
}
