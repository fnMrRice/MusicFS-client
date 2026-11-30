use super::{resource::Resource, BrowseAction};
use crate::{
    i18n::tr,
    ui::{
        online_tracks,
        playlist_tracks::{Metadata, PlaylistTools},
        Artwork, Services,
    },
};
use eframe::egui;
use musicfs_server_adapter::{
    online_playlists::OnlinePlaylist, RecommendedPlaylistDetail, TrackInfo,
};
use std::collections::HashSet;

enum Playback {
    Play,
    Next,
    All,
}

pub(crate) struct Detail {
    pub(super) recommendation: bool,
    instance: String,
    account: String,
    source_name: String,
    external: String,
    cover_url: Option<String>,
    can_play: bool,
    request: Resource<RecommendedPlaylistDetail>,
    playback: Resource<BrowseAction>,
    details: Option<RecommendedPlaylistDetail>,
    seen: HashSet<String>,
    tools: PlaylistTools,
    order: Vec<usize>,
    sort_changed: bool,
}

impl Detail {
    pub fn new(
        instance: &str,
        account: &str,
        external: &str,
        cover_url: Option<String>,
        can_play: bool,
        source_name: String,
    ) -> Self {
        Self {
            recommendation: false,
            instance: instance.into(),
            account: account.into(),
            source_name: if source_name.trim().is_empty() || source_name == instance {
                tr("未知来源").to_owned()
            } else {
                source_name
            },
            external: external.into(),
            cover_url,
            can_play,
            request: Resource::default(),
            playback: Resource::default(),
            details: None,
            seen: HashSet::new(),
            tools: Default::default(),
            order: Vec::new(),
            sort_changed: false,
        }
    }

    pub fn playlist(&self) -> Option<&OnlinePlaylist> {
        self.details.as_ref().map(|d| &d.playlist)
    }

    pub fn key(&self) -> (&str, &str) {
        (&self.instance, &self.external)
    }

    fn load(&mut self, ctx: &egui::Context, svc: Services<'_>) {
        let (server, instance, external) = (
            svc.server.clone(),
            self.instance.clone(),
            self.external.clone(),
        );
        let next = self.details.as_ref().and_then(|p| p.next_cursor.clone());
        self.request.start(ctx, svc.runtime, async move {
            server
                .recommendation_playlist(&instance, &external, next.as_deref())
                .await
        });
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        svc: Services<'_>,
        artwork: &mut Artwork,
        actions: impl FnOnce(&mut egui::Ui, &OnlinePlaylist),
    ) -> Option<BrowseAction> {
        self.playback.poll();
        let result = self.playback.value.take();
        let mut first_new = None;
        if self.request.poll() {
            if let Some(mut page) = self.request.value.take() {
                if page
                    .next_cursor
                    .as_ref()
                    .is_some_and(|cursor| !self.seen.insert(cursor.clone()))
                {
                    self.request.error = Some(tr("歌单分页已发生变化，请返回后重新打开。").into());
                } else {
                    first_new = Some(self.details.as_ref().map_or(0, |old| old.entries.len()));
                    if let Some(old) = &mut self.details {
                        old.entries.append(&mut page.entries);
                        std::mem::swap(&mut old.entries, &mut page.entries);
                    }
                    self.details = Some(page);
                }
            }
        }
        let Some(detail) = &self.details else {
            let retry = self.request.status(ui, tr("正在读取在线歌单…"));
            if !self.request.started || retry {
                self.load(ui.ctx(), svc);
            }
            return result;
        };
        let mut play_all = false;
        ui.horizontal_top(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(76.), egui::Sense::hover());
            if ui.is_rect_visible(rect) {
                artwork.paint(
                    ui,
                    rect,
                    svc,
                    detail
                        .playlist
                        .cover_url
                        .as_deref()
                        .or(self.cover_url.as_deref()),
                );
            }
            ui.vertical(|ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.heading(&detail.playlist.title);
                    let ready = self.can_play
                        && !self.playback.busy()
                        && (!self.tools.active() || detail.next_cursor.is_none())
                        && (detail.next_cursor.is_some()
                            || detail
                                .entries
                                .iter()
                                .any(|e| !e.unavailable && e.track.is_some()));
                    play_all = crate::ui::style::primary(ui, tr("播放全部"), ready).clicked();
                    actions(ui, &detail.playlist);
                });
                ui.horizontal_wrapped(|ui| {
                    if let Some(creator) = &detail.playlist.creator {
                        ui.label(creator);
                    }
                    ui.weak(detail.playlist.track_count.map_or_else(
                        || tr("已读取 {0} 首").replace("{0}", &detail.entries.len().to_string()),
                        |n| tr("{0} 首").replace("{0}", &n.to_string()),
                    ));
                    ui.weak(detail.observed_at.get(..10).unwrap_or(&detail.observed_at));
                });
            });
        });
        if !detail.complete {
            ui.weak(tr("来源只返回了部分曲目。"));
        }
        ui.add_space(10.0);
        let changed = ui.horizontal(|ui| self.tools.show(ui)).inner || self.sort_changed;
        self.sort_changed = false;
        if changed {
            self.order.clear();
            first_new = Some(0);
        }
        if let Some(start) = first_new {
            let metadata = |i: usize| {
                let entry = &detail.entries[i];
                match &entry.track {
                    Some(track) => Metadata {
                        title: &track.title,
                        artists: &track.artists,
                        album: track.album.as_deref(),
                        duration_ms: track.duration_ms,
                    },
                    None => Metadata {
                        title: &entry.external_track_id,
                        artists: &[],
                        album: None,
                        duration_ms: None,
                    },
                }
            };
            self.order.extend(
                (start..detail.entries.len()).filter(|&i| self.tools.matches(&metadata(i))),
            );
            if self.tools.sorted() {
                self.order.sort_by_cached_key(|&i| {
                    self.tools.sort_key(detail.entries[i].position, metadata(i))
                });
            }
        }
        let has_more = detail.next_cursor.is_some();
        let retry = has_more && self.request.status(ui, tr("正在读取在线歌单…"));
        if self.playback.busy() {
            ui.spinner();
        }
        if let Some(error) = &self.playback.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        if self.order.is_empty() && !has_more {
            ui.vertical_centered(|ui| {
                ui.add_space(70.);
                ui.weak(if self.tools.searching() {
                    tr("没有找到相关曲目")
                } else {
                    tr("此歌单暂无可见曲目。")
                });
            });
            return result;
        }
        let mut scroll =
            egui::ScrollArea::vertical().id_salt(("online-playlist-tracks", self.key()));
        if changed {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        let (selected, at_end, sort_column) = online_tracks(
            ui,
            scroll,
            detail,
            &self.order,
            self.tools.sort_state(),
            &self.source_name,
            self.can_play && !self.playback.busy(),
            has_more && self.request.error.is_none(),
            |ui, rect, url| artwork.paint(ui, rect, svc, url),
        );
        if let Some(column) = sort_column {
            self.tools.toggle_sort(column);
            self.sort_changed = true;
            ui.ctx().request_repaint();
        }
        let play = match selected {
            Some(crate::ui::OnlineRowAction::Play(i)) => detail.entries[i]
                .track
                .clone()
                .map(|track| (track, Playback::Play)),
            Some(crate::ui::OnlineRowAction::Next(i)) => detail.entries[i]
                .track
                .clone()
                .map(|track| (track, Playback::Next)),
            Some(crate::ui::OnlineRowAction::Origin(origin)) => {
                return Some(BrowseAction::OpenOrigin(origin))
            }
            Some(crate::ui::OnlineRowAction::Credit(link)) => {
                return Some(BrowseAction::OpenCredit(link))
            }
            None => None,
        };
        if play_all {
            let entries = self
                .order
                .iter()
                .filter_map(|&i| {
                    let entry = &detail.entries[i];
                    entry.track.clone().filter(|_| !entry.unavailable)
                })
                .collect();
            self.playlist_playback(ui, svc, entries, detail.next_cursor.clone(), Playback::All);
            return result;
        }
        if has_more
            && (retry
                || (!self.request.busy()
                    && self.request.error.is_none()
                    && (self.tools.active() || at_end)))
        {
            self.load(ui.ctx(), svc);
        }
        if let Some((track, action)) = play {
            self.playlist_playback(ui, svc, vec![track], None, action);
        }
        result
    }

    fn playlist_playback(
        &mut self,
        ui: &egui::Ui,
        svc: Services<'_>,
        mut entries: Vec<TrackInfo>,
        mut cursor: Option<String>,
        action: Playback,
    ) {
        let server = svc.server.clone();
        let (instance, account, external) = (
            self.instance.clone(),
            self.account.clone(),
            self.external.clone(),
        );
        use musicfs_player_core::{OriginKind, PlaybackOrigin};
        let origin = PlaybackOrigin {
            kind: if self.recommendation {
                OriginKind::Recommendation
            } else {
                OriginKind::Playlist
            },
            name: self.playlist().map(|p| p.title.clone()).unwrap_or_default(),
            provider_instance_id: instance.clone(),
            platform_id: external.clone(),
            local_route: account.clone(),
            ..Default::default()
        };
        self.playback.start(ui.ctx(), svc.runtime, async move {
            let mut seen = HashSet::new();
            while let Some(after) = cursor.take() {
                if !seen.insert(after.clone()) {
                    return Err(tr("服务器分页未向前推进。").into());
                }
                let page = server
                    .recommendation_playlist(&instance, &external, Some(&after))
                    .await?;
                cursor = page.next_cursor;
                entries.extend(
                    page.entries
                        .into_iter()
                        .filter(|entry| !entry.unavailable)
                        .filter_map(|entry| entry.track),
                );
            }
            if entries.is_empty() {
                return Err(tr("列表中没有可播放的音源。").into());
            }
            let ids = server
                .playlist_track_ids(&instance, &account, &entries)
                .await?;
            let mut tracks = ids.into_iter().zip(entries).map(|(id, entry)| {
                crate::ui::online_playlist_track(id, entry).from_origin(&origin)
            });
            let mut first = || {
                tracks
                    .next()
                    .ok_or_else(|| "Missing registered playlist track.".to_owned())
            };
            match action {
                Playback::Play => first().map(BrowseAction::Play),
                Playback::Next => first().map(BrowseAction::Next),
                Playback::All => Ok(BrowseAction::PlayAll(tracks.collect())),
            }
        });
    }
}
