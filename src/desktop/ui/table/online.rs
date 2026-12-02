use super::CategoryTab;
use super::{
    header,
    layout::Columns,
    time, view,
    widgets::{contents, credit, entry_origin, label, origin_link, title_control, TitleControl},
};
use crate::ui::CreditLink;
use crate::{
    i18n::tr,
    ui::{playlist_tracks::Order, style},
};
use eframe::egui;
use musicfs_server_adapter::RecommendedPlaylistDetail;

pub(crate) enum OnlineRowAction {
    Play(usize),
    Next(usize),
    Credit(CreditLink),
    Origin(musicfs_player_core::PlaybackOrigin),
}

pub(crate) fn online_tracks(
    ui: &mut egui::Ui,
    scroll: egui::ScrollArea,
    detail: &RecommendedPlaylistDetail,
    order: &[usize],
    sort: (Order, bool),
    source_name: &str,
    can_play: bool,
    has_more: bool,
    mut paint_cover: impl FnMut(&egui::Ui, egui::Rect, Option<&str>),
) -> (Option<OnlineRowAction>, bool, Option<Order>) {
    let mut action = None;
    let mut more_visible = false;
    let mut sort_column = None;
    let width = view::width(ui);
    view::show(
        ui,
        scroll,
        width,
        Columns::online,
        order.len() + usize::from(has_more),
        |ui, rect, columns, slot| {
            let Some(slot) = slot else {
                sort_column = header::show(ui, rect, columns, Some(sort), |_, _| {});
                return;
            };
            let Some(&index) = order.get(slot) else {
                more_visible = ui.is_rect_visible(rect);
                return;
            };
            let entry = &detail.entries[index];
            let track = entry.track.as_ref();
            let playable = can_play && !entry.unavailable && track.is_some();
            let row = view::row_background(ui, rect, false);
            let [_, number, title, artist, album, source, _, duration, buttons] =
                columns.cells(rect);
            let fg = ui.visuals().text_color();
            let muted = style::muted(ui.visuals().dark_mode);
            label(
                ui,
                number,
                "number",
                &entry.position.saturating_add(1).to_string(),
                muted,
                12.,
            );

            let (cover, mut name_rect, mut subtitle_rect) = view::title_rects(title);
            paint_cover(ui, cover, track.and_then(|t| t.cover_url.as_deref()));
            let track_title = track.map(|t| t.title.as_str()).filter(|s| !s.is_empty());
            let artists = track.map(|t| t.artists.join(" / ")).unwrap_or_default();
            let compact_detail = if columns.artist == 0. && !artists.is_empty() {
                artists.as_str()
            } else if columns.provider == 0. {
                source_name
            } else {
                ""
            };
            let (name, subtitle) = match (track_title, entry.unavailable) {
                (None, true) => (tr("曲目已失效"), entry.external_track_id.as_str()),
                (Some(title), true) => (title, tr("曲目已失效")),
                (title, false) => (title.unwrap_or(&entry.external_track_id), compact_detail),
            };
            if let Some(origin) = entry_origin(entry.added_from.as_ref()) {
                if origin_link(ui, subtitle_rect, &origin) {
                    action = Some(OnlineRowAction::Origin(origin));
                }
            } else if subtitle.is_empty() {
                name_rect =
                    name_rect.translate(egui::vec2(0., rect.center().y - name_rect.center().y));
            } else {
                subtitle_rect.min.x += 11.;
                label(ui, subtitle_rect, "subtitle", subtitle, muted, 11.);
            }
            let button = title_control(
                ui,
                name_rect,
                TitleControl::Play {
                    enabled: playable,
                    current: false,
                },
                name,
                &tr("播放 {0}").replace("{0}", name),
            );
            if playable && (button.clicked() || row.double_clicked()) {
                action = Some(OnlineRowAction::Play(index));
            }
            let mut bar = contents(ui, buttons, "actions");
            if bar
                .add_enabled_ui(playable, |ui| {
                    crate::icons::button(ui, "next", tr("下一首播放"), 38., 18.)
                })
                .inner
                .clicked()
            {
                action = Some(OnlineRowAction::Next(index));
            }
            let names = track.map_or(&[][..], |t| t.artists.as_slice());
            let albums = track.map_or(&[][..], |t| t.album.as_slice());
            let (artist_link, _) = credit(ui, artist, &[], names, CategoryTab::Artist);
            let (album_link, _) = credit(ui, album, &[], albums, CategoryTab::Album);
            if let Some(link) = artist_link.or(album_link) {
                action = Some(OnlineRowAction::Credit(link));
            }
            label(ui, source, "provider", source_name, fg, 13.);
            label(
                ui,
                duration,
                "duration",
                &time(track.and_then(|t| t.duration_ms)),
                muted,
                13.,
            );
        },
    );
    (action, more_visible, sort_column)
}
