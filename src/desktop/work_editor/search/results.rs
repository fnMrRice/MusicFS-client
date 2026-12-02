use super::{field_name, Outcome, Search};
use crate::{
    i18n::tr,
    ui::{style, Services},
};
use eframe::egui::{self, text::LayoutJob, FontId, TextFormat};
use musicfs_server_adapter::{
    cd_album::{CdAlbumInput, CdCandidate, CdScraper, CdTrack},
    Work,
};
use uuid::Uuid;

impl Search {
    pub(super) fn candidates(
        &mut self,
        ui: &mut egui::Ui,
        svc: Services<'_>,
        source: &CdScraper,
        data: &mut CdAlbumInput,
        existing: Option<&Work>,
    ) -> Option<Outcome> {
        let list = self.results.value.as_deref()?;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(tr("搜索结果")).font(style::bold(ui, 16.)));
            ui.weak(list.len().to_string());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let source_label = format!("{} · {}", source.name, field_name(&self.field));
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&source_label)
                            .size(13.)
                            .color(style::muted(ui.visuals().dark_mode)),
                    )
                    .truncate(),
                )
                .on_hover_text(&source_label);
            });
        });

        let gd3 = source.external_id_namespace.as_deref() == Some("gd3");
        let mut choose = None;
        let mut full = None;
        for (index, item) in list.iter().enumerate() {
            let mut heading = candidate_heading(ui, item);
            // 折叠标题默认按单行延伸，先按箭头和内边距后的宽度排版。
            heading.wrap.max_width =
                (ui.available_width() - ui.spacing().indent - ui.spacing().button_padding.x)
                    .max(1.);
            let header = egui::CollapsingHeader::new(ui.fonts(|fonts| fonts.layout_job(heading)))
                .id_salt(("candidate", &item.candidate_token))
                .default_open(index == 0);
            ui.scope(|ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui.visuals_mut().collapsing_header_frame = true;
                style::collapsing(ui, header, |ui| {
                    if !item.album.is_empty() && !item.title.is_empty() && item.album != item.title
                    {
                        ui.strong(&item.album);
                    }
                    let image = item
                        .image_url
                        .as_deref()
                        .filter(|url| url.starts_with("https://"));
                    ui.horizontal_wrapped(|ui| {
                        let label = if existing.is_some() {
                            tr("选用这项资料")
                        } else {
                            tr("填入专辑")
                        };
                        let enabled = self.field != "artwork" || image.is_some();
                        if style::primary(ui, label, enabled).clicked() {
                            choose = Some(item.clone());
                        }
                        if gd3
                            && item.tracks.is_empty()
                            && self.external != item.id
                            && style::button(ui, tr("读取此发行的完整资料")).clicked()
                        {
                            full = Some(item.id.clone());
                        }
                    });
                    if let Some(url) = image {
                        self.pictures
                            .entry(url.to_owned())
                            .or_default()
                            .show(ui, svc, Some(url));
                    }
                    if !item.description.is_empty() {
                        ui.label(&item.description);
                    }
                    if !item.tracks.is_empty() {
                        ui.horizontal(|ui| {
                            ui.strong(tr("专辑曲目"));
                            ui.weak(item.tracks.len().to_string());
                        });
                        for track in &item.tracks {
                            ui.label(track_line(ui, track));
                        }
                    }
                });
            });
        }
        if let Some(id) = full {
            self.external = id;
            self.query(ui, svc, source);
        }
        if let Some(item) = choose {
            if let Some(work) = existing {
                self.pending = Some((item, Uuid::new_v4().to_string()));
                self.apply(ui, svc, work);
            } else {
                data.apply_candidate(
                    &self.field,
                    &item,
                    source.requires_disc_toc.then_some(self.toc.as_str()),
                );
                return Some(Outcome::Back);
            }
        }
        None
    }
}

fn candidate_heading(ui: &egui::Ui, item: &CdCandidate) -> LayoutJob {
    let mut text = LayoutJob::default();
    let dark = ui.visuals().dark_mode;
    let title = if item.title.is_empty() {
        &item.album
    } else {
        &item.title
    };
    if !title.is_empty() {
        text.append(
            title,
            0.,
            TextFormat::simple(style::bold(ui, 15.), style::text(dark)),
        );
        text.append("\n", 0., TextFormat::default());
    }
    let muted = TextFormat::simple(FontId::proportional(12.), style::muted(dark));
    if !item.artist.is_empty() {
        text.append(&item.artist, 0., muted.clone());
        text.append("  ·  ", 0., muted.clone());
    }
    text.append(&format!("{}  {}", tr("来源编号"), item.id), 0., muted);
    text
}

fn track_line(ui: &egui::Ui, track: &CdTrack) -> LayoutJob {
    let mut line = LayoutJob::default();
    let dark = ui.visuals().dark_mode;
    let muted = TextFormat::simple(FontId::proportional(13.), style::muted(dark));
    if let Some(number) = track.number {
        let position = track
            .disc
            .map_or_else(|| number.to_string(), |disc| format!("{disc}.{number}"));
        line.append(&format!("{position}   "), 0., muted.clone());
    }
    line.append(
        &track.title,
        0.,
        TextFormat::simple(FontId::proportional(14.), style::text(dark)),
    );
    if !track.artist.is_empty() {
        line.append(&format!("  ·  {}", track.artist), 0., muted);
    }
    line
}
