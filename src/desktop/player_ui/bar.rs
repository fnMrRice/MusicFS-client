use super::{controls::TimeDisplay, sliders, BarChange, PlayerUi};
use crate::{i18n::tr, icons, ui::style};
#[cfg(test)]
use eframe::egui::Color32;
use eframe::egui::{self, Align, Layout, Rect, RichText, Ui, UiBuilder};
use musicfs_player_core::{PlaybackFormat, Player, PlayerCommand, Status, Track};

#[cfg(test)]
#[path = "../../../tests/native/player_timeline.rs"]
mod tests;

fn format_label(format: Option<&PlaybackFormat>, channels: Option<u16>) -> String {
    let Some(format) = format else {
        return tr("暂无编码信息").into();
    };
    let mut parts = Vec::new();
    if let Some(codec) = format
        .codec
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let codec = codec.to_ascii_uppercase();
        parts.push(if codec.starts_with("PCM_") {
            "PCM".into()
        } else {
            codec
        });
    }
    if let Some(rate) = format.sample_rate.filter(|&hz| hz > 0) {
        parts.push(format!("{} kHz", f64::from(rate) / 1000.0));
    }
    if let Some(bitrate) = format.bitrate_bps.filter(|&bps| bps > 0) {
        let kbps = (f64::from(bitrate) / 100.0).round() / 10.0;
        parts.push(format!("{kbps} kbps"));
    }
    if let Some(n) = channels {
        parts.push(tr("{0} 声道").replace("{0}", &n.to_string()));
    }
    if parts.is_empty() {
        return tr("暂无编码信息").into();
    }
    parts.join(" · ")
}

impl PlayerUi {
    pub(super) fn bar(
        &mut self,
        ui: &mut Ui,
        player: &Player,
        volume: f32,
        last_volume: f32,
        change: &mut Option<BarChange>,
        favorite: impl FnOnce(&mut Ui, &Track),
    ) -> egui::Response {
        let width = ui.available_width();
        let (bar, _) = ui.allocate_exact_size(egui::vec2(width, 105.), egui::Sense::hover());
        if let Some(position_ms) = self.timeline(ui, bar) {
            self.run(player, PlayerCommand::Seek { position_ms });
        }
        let narrow = width <= 850.;
        let compact = width <= 1150.;
        let padding = if compact { 18. } else { 27. };
        let row = bar
            .shrink2(egui::vec2(padding, 0.))
            .with_min_y(bar.top() + 7.);
        let gap = if narrow {
            2.
        } else if compact {
            8.
        } else {
            18.
        };
        let middle = row
            .with_min_x(row.center().x - 26. - 2. * (36. + gap))
            .with_max_x(
                row.center().x
                    + 26.
                    + 36.
                    + gap
                    + if narrow { 0. } else { TimeDisplay::WIDTH + gap },
            );
        let mut info = ui.new_child(
            UiBuilder::new()
                .max_rect(row.with_max_x(middle.left() - 8.))
                .layout(Layout::left_to_right(Align::Center)),
        );
        self.track_info(&mut info, narrow, favorite);
        let mut transport = ui.new_child(
            UiBuilder::new()
                .max_rect(middle)
                .layout(Layout::left_to_right(Align::Center)),
        );
        transport.spacing_mut().item_spacing.x = gap;
        if let Some(mode) =
            super::controls::playback_mode_menu(&mut transport, self.snapshot.playback_mode)
        {
            *change = Some(BarChange::PlaybackMode(mode));
        }
        self.transport(&mut transport, player, narrow);
        let mut extras = ui.new_child(
            UiBuilder::new()
                .max_rect(row.with_min_x(middle.right() + 6.))
                .layout(Layout::right_to_left(Align::Center)),
        );
        extras.spacing_mut().item_spacing.x = if compact { 2. } else { 7. };
        self.extras(&mut extras, volume, last_volume, change, compact, narrow)
    }

    fn track_info(&self, ui: &mut Ui, narrow: bool, favorite: impl FnOnce(&mut Ui, &Track)) {
        ui.spacing_mut().item_spacing.x = 13.;
        let side = if narrow { 44. } else { 56. };
        let (art, _) = ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::hover());
        if let Some(texture) = &self.cover.texture {
            egui::Image::new((texture.id(), art.size()))
                .corner_radius(6)
                .paint_at(ui, art);
        } else {
            let dark = ui.visuals().dark_mode;
            ui.painter().rect_filled(art, 6, style::hovered(dark));
            icons::paint(
                ui,
                "music",
                Rect::from_center_size(art.center(), egui::Vec2::splat(22.)),
                style::muted(dark),
            );
        }
        let track = self.current_track();
        let artist = track.map(|t| t.artists.join(" / ")).unwrap_or_default();
        let label = track
            .map(|t| t.title.as_str())
            .unwrap_or_else(|| tr("暂无音频"));
        let output = self
            .snapshot
            .active_format
            .as_ref()
            .filter(|_| track.is_some())
            .map(|format| format_label(Some(format), self.snapshot.output.output_channels))
            .unwrap_or_default();
        let height = 24.
            + if artist.is_empty() { 0. } else { 17. }
            + if output.is_empty() { 0. } else { 15. };
        let max = ui.available_rect_before_wrap();
        let bounds = Rect::from_center_size(max.center(), egui::vec2(max.width().max(0.), height));
        let mut text = ui.new_child(
            UiBuilder::new()
                .max_rect(bounds)
                .layout(Layout::top_down(Align::Min)),
        );
        text.spacing_mut().item_spacing.y = 2.;
        let title = RichText::new(label).font(style::bold(&text, 14.)).strong();
        text.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            if let Some(track) = track {
                let mut bounds = ui.available_rect_before_wrap();
                bounds.max.x = (bounds.right() - 28.).max(bounds.left());
                ui.scope_builder(UiBuilder::new().max_rect(bounds), |ui| {
                    ui.add(egui::Label::new(title).truncate())
                        .on_hover_text(label);
                });
                ui.push_id(("playing-favorite", track.source_only, &track.id), |ui| {
                    favorite(ui, track);
                });
            } else {
                ui.add(egui::Label::new(title).truncate());
            }
        });
        for (line, size) in [(artist, 12.), (output, 10.)] {
            if line.is_empty() {
                continue;
            }
            text.add(egui::Label::new(RichText::new(&line).size(size).weak()).truncate())
                .on_hover_text(line);
        }
    }

    fn transport(&mut self, ui: &mut Ui, player: &Player, narrow: bool) {
        let index = self.snapshot.index;
        let prev = ui
            .add_enabled_ui(self.snapshot.can_previous, |ui| {
                icons::button(ui, "previous", tr("上一首"), 36., 22.)
            })
            .inner;
        if prev.clicked() {
            self.run(player, PlayerCommand::Previous);
        }
        let playing = matches!(self.snapshot.status, Status::Playing | Status::Loading);
        if super::controls::play_button(ui, playing, index.is_some(), 52.).clicked() {
            self.run(player, PlayerCommand::Toggle);
        }
        let next = ui
            .add_enabled_ui(self.snapshot.can_next, |ui| {
                icons::button(ui, "next", tr("下一首"), 36., 22.)
            })
            .inner;
        if next.clicked() {
            self.run(player, PlayerCommand::Next);
        }
        if !narrow && index.is_some() {
            self.time_display.show(
                ui,
                self.seek_draft.unwrap_or(self.snapshot.position_ms),
                self.snapshot.duration_ms,
            );
        }
    }

    fn extras(
        &mut self,
        ui: &mut Ui,
        mut volume: f32,
        last_volume: f32,
        change: &mut Option<BarChange>,
        compact: bool,
        narrow: bool,
    ) -> egui::Response {
        let slider_width = if narrow {
            45.
        } else if compact {
            54.
        } else {
            76.
        };
        if sliders::volume(ui, &mut volume, slider_width) {
            *change = Some(BarChange::Volume(volume));
        }
        let muted = volume == 0.;
        if icons::selectable_button(
            ui,
            if muted { "volume-muted" } else { "volume" },
            tr(if muted { "取消静音" } else { "静音" }),
            36.,
            21.,
            muted,
        )
        .clicked()
        {
            *change = Some(BarChange::Volume(if muted { last_volume } else { 0. }));
        }
        if icons::selectable_button(
            ui,
            "lyrics",
            tr("桌面歌词"),
            36.,
            21.,
            self.windows.lyrics_open(),
        )
        .clicked()
        {
            self.windows.open_lyrics(ui.ctx());
        }
        let active = self.comments.open;
        if ui
            .add_enabled_ui(active || self.current_source_id().is_some(), |ui| {
                icons::selectable_button(ui, "comments", tr("歌曲评论"), 36., 21., active)
            })
            .inner
            .clicked()
        {
            if active {
                self.comments = Default::default();
            } else {
                self.comments.open = true;
            }
        }
        icons::selectable_button(
            ui,
            "queue",
            tr("播放队列"),
            36.,
            21.,
            !matches!(self.queue, super::queue_window::QueueView::Hidden),
        )
    }
}
