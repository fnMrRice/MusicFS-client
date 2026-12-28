use super::cover::Cover;
use crate::{
    i18n::tr,
    icons,
    ui::{style, Services},
};
use eframe::egui::{self, Ui};
use musicfs_server_adapter::cd_album::{AlbumDisc, CdAlbumInput, DiscTrack};

#[derive(Default)]
pub(super) struct Editor {
    current: usize,
    confirm_remove: bool,
    sources: Vec<String>,
    disc_cover: bool,
    cover: Cover,
}

fn disc_name(number: u16) -> String {
    if number == 0 {
        tr("未编号").to_owned()
    } else {
        format!("Disc {number}")
    }
}

impl Editor {
    pub fn set_sources(&mut self, paths: impl Iterator<Item = String>) {
        self.sources = paths.filter(|path| !path.is_empty()).collect();
        self.sources.sort_unstable();
        self.sources.dedup();
    }

    pub fn busy(&self) -> bool {
        self.cover.busy()
    }

    pub fn artwork(
        &mut self,
        ui: &mut Ui,
        svc: Services<'_>,
        album_cover: &mut Cover,
        data: &mut CdAlbumInput,
        creating: bool,
    ) {
        self.current = self.current.min(data.discs.len().saturating_sub(1));
        if let Some(disc) = data.discs.get_mut(self.current) {
            if !creating {
                self.cover.field(
                    ui,
                    svc,
                    &mut disc.cover_image,
                    &mut None,
                    tr("分碟封面"),
                    true,
                );
                return;
            }
            ui.add_enabled_ui(!self.busy() && !album_cover.busy(), |ui| {
                egui::ComboBox::from_id_salt("cover-target")
                    .selected_text(if self.disc_cover {
                        disc_name(disc.number)
                    } else {
                        tr("专辑封面").into()
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.disc_cover, false, tr("专辑封面"));
                        ui.selectable_value(&mut self.disc_cover, true, disc_name(disc.number));
                    });
            });
            if self.disc_cover {
                self.cover
                    .field(ui, svc, &mut disc.cover_image, &mut None, "", true);
                return;
            }
            album_cover.field(
                ui,
                svc,
                &mut data.cover_image,
                &mut data.cover_url,
                "",
                true,
            );
            return;
        }
        album_cover.show(ui, svc, data);
    }

    pub fn show(&mut self, ui: &mut Ui, data: &mut CdAlbumInput) {
        self.current = self.current.min(data.discs.len().saturating_sub(1));
        let previous = self.current;
        ui.horizontal_wrapped(|ui| {
            ui.strong(tr("曲目"));
            if data.discs.is_empty() && style::small_button(ui, tr("添加曲目")).clicked() {
                data.discs.push(AlbumDisc {
                    number: 1,
                    tracks: vec![DiscTrack {
                        number: 1,
                        ..Default::default()
                    }],
                    cover_image: None,
                });
            }
            for (i, d) in data.discs.iter().enumerate() {
                ui.add_enabled_ui(!self.busy(), |ui| {
                    ui.selectable_value(&mut self.current, i, disc_name(d.number))
                });
            }
            if data.discs.len() < 99
                && !self.busy()
                && icons::button(ui, "plus", tr("添加碟片"), 26., 14.).clicked()
            {
                let n = (1..=999)
                    .find(|n| data.discs.iter().all(|d| d.number != *n))
                    .unwrap();
                data.discs.push(AlbumDisc {
                    number: n,
                    ..Default::default()
                });
                self.current = data.discs.len() - 1;
            }
        });
        if self.current != previous {
            self.confirm_remove = false;
            self.cover = Cover::default();
        }
        let Some(disc) = data.discs.get_mut(self.current) else {
            return;
        };
        let mut remove_disc = false;
        ui.horizontal_wrapped(|ui| {
            let label = ui.label(tr("碟号"));
            ui.add(egui::DragValue::new(&mut disc.number).range(0..=999))
                .labelled_by(label.id)
                .on_hover_text(tr("填 0 表示未编号。"));
            ui.add_enabled_ui(!self.busy(), |ui| {
                if self.confirm_remove {
                    remove_disc = style::small_button(ui, tr("确认移除碟片")).clicked();
                    if style::small_button(ui, tr("取消")).clicked() {
                        self.confirm_remove = false;
                    }
                } else if style::small_button(ui, tr("移除碟片")).clicked() {
                    self.confirm_remove = true;
                }
            });
        });
        if remove_disc {
            data.discs.remove(self.current);
            self.current = self.current.min(data.discs.len().saturating_sub(1));
            self.confirm_remove = false;
            self.cover = Cover::default();
            if data.discs.is_empty() {
                self.disc_cover = false;
            }
            return;
        }
        let gap = 5.;
        let with_sources = !self.sources.is_empty()
            || disc
                .tracks
                .iter()
                .any(|t| !t.source.is_empty() || t.cue.is_some());
        let source_width = if with_sources {
            (ui.available_width() * 0.24).clamp(72., 148.)
        } else {
            0.
        };
        let space = (ui.available_width()
            - 28.
            - 46.
            - 3. * gap
            - source_width
            - if with_sources { gap } else { 0. })
        .max(56.);
        let composer = (space * 0.33).floor();
        let title = space - composer;
        let headers = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let mut labels = Vec::new();
                for (label, width) in [
                    (tr("删除"), 28.),
                    (tr("序号"), 46.),
                    (tr("作曲"), composer),
                    (tr("曲名"), title),
                    (tr("关联音频"), source_width),
                ] {
                    if width == 0. {
                        continue;
                    }
                    labels.push(
                        ui.add_sized(
                            [width, 20.],
                            egui::Label::new(egui::RichText::new(label).weak()),
                        )
                        .id,
                    );
                }
                labels
            })
            .inner;
        let mut remove = None;
        for (i, track) in disc.tracks.iter_mut().enumerate() {
            ui.push_id(("disc-track", self.current, i), |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    if icons::button(ui, "close", tr("删除曲目"), 28., 14.).clicked() {
                        remove = Some(i);
                    }
                    ui.add_sized(
                        [46., 28.],
                        egui::DragValue::new(&mut track.number).range(1..=999),
                    )
                    .labelled_by(headers[1]);
                    ui.add_sized(
                        [composer, 28.],
                        egui::TextEdit::singleline(&mut track.composer).char_limit(256),
                    )
                    .labelled_by(headers[2]);
                    ui.add_sized(
                        [title, 28.],
                        egui::TextEdit::singleline(&mut track.title).char_limit(256),
                    )
                    .labelled_by(headers[3]);
                    if with_sources {
                        source_selector(ui, track, &self.sources, source_width)
                            .labelled_by(headers[4]);
                    }
                })
            });
        }
        if let Some(i) = remove {
            disc.tracks.remove(i);
        }
        if disc.tracks.len() < 999 && style::small_button(ui, tr("添加曲目")).clicked() {
            let number = disc
                .tracks
                .iter()
                .map(|t| t.number)
                .max()
                .unwrap_or(0)
                .saturating_add(1);
            let number = if number > 999 {
                (1..=999)
                    .find(|n| disc.tracks.iter().all(|t| t.number != *n))
                    .unwrap()
            } else {
                number
            };
            disc.tracks.push(DiscTrack {
                number,
                ..Default::default()
            });
        }
    }
}

fn cue_time(frames: u32) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        frames / 4500,
        frames / 75 % 60,
        frames % 75
    )
}

fn source_selector(
    ui: &mut Ui,
    track: &mut DiscTrack,
    paths: &[String],
    width: f32,
) -> egui::Response {
    let caption = if let Some(cue) = track.cue {
        format!("CUE {}", cue_time(cue.start_frames))
    } else if track.source.is_empty() {
        tr("未关联音频").to_owned()
    } else {
        track
            .source
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_owned()
    };
    let response = egui::ComboBox::from_id_salt("track-source")
        .width(width)
        .truncate()
        .selected_text(&caption)
        .show_ui(ui, |ui| {
            ui.set_max_width((ui.ctx().screen_rect().width() - 32.).clamp(72., 460.));
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            if ui
                .selectable_label(track.source.is_empty(), tr("解除关联"))
                .clicked()
            {
                track.source.clear();
                track.cue = None;
                ui.memory_mut(|m| m.close_popup());
            }
            for path in paths {
                if ui
                    .selectable_label(track.source == *path, path)
                    .on_hover_text(path)
                    .clicked()
                {
                    if track.source != *path {
                        track.source.clone_from(path);
                        track.cue = None;
                    }
                    ui.memory_mut(|m| m.close_popup());
                }
            }
        })
        .response;
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_value(caption));
    if let Some(cue) = track.cue {
        response.on_hover_ui(|ui| {
            let end = cue
                .end_frames
                .map(cue_time)
                .unwrap_or_else(|| tr("文件末尾").into());
            ui.label(format!(
                "{}\nCUE {} – {end}",
                track.source,
                cue_time(cue.start_frames)
            ));
        })
    } else if track.source.is_empty() {
        response
    } else {
        response.on_hover_text(&track.source)
    }
}
