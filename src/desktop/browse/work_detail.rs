mod cd;
mod cd_rows;
mod source_row;

use super::{resource::Resource, work_gallery as gallery, ActiveRecording, BrowseAction};
use crate::ui::style::ComboBoxMotion;
use crate::{
    i18n::tr,
    ui::{style, Artwork, Services},
};
use eframe::egui::{self, RichText};
use musicfs_player_core::Track;
use musicfs_server_adapter::{AudioNode, PackageAudio, Work, WorkDetail, WorkType};
use std::collections::{HashMap, HashSet};

pub(super) struct Detail {
    id: String,
    data: Resource<WorkDetail>,
    copy: usize,
    cd: Option<(usize, cd::Album)>,
    disc_cover: crate::work_editor::DiscCoverPreview,
}

impl Detail {
    pub fn new(id: String) -> Self {
        Self {
            id,
            data: Resource::default(),
            copy: 0,
            cd: None,
            disc_cover: Default::default(),
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub(super) fn saved(&mut self, id: &str) {
        if self.id == id {
            self.reload();
        }
    }

    pub(super) fn reload(&mut self) {
        self.data = Resource::default();
        self.cd = None;
    }

    fn load(&mut self, ui: &egui::Ui, svc: Services<'_>) {
        let (server, id) = (svc.server.clone(), self.id.clone());
        self.data.start(ui.ctx(), svc.runtime, async move {
            server.work_detail(&id).await
        });
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        svc: Services<'_>,
        artwork: &mut Artwork,
        kind: &WorkType,
        current: Option<ActiveRecording<'_>>,
    ) -> Option<BrowseAction> {
        self.data.poll();
        if !self.data.started {
            self.load(ui, svc);
        }
        if let Some(error) = &self.data.error {
            if gallery::message(
                ui,
                "server",
                tr("作品资料读取失败"),
                error,
                Some(tr("重试")),
            ) {
                self.load(ui, svc);
            }
            return None;
        }
        let Some(data) = self.data.value.as_ref() else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak(tr("正在读取作品…"));
            });
            return None;
        };
        if data.work.content_type != kind.id {
            gallery::message(
                ui,
                gallery::type_icon(kind),
                tr("此作品未收录在当前作品库中。"),
                "",
                None,
            );
            return None;
        }
        artwork.poll(ui.ctx());
        self.copy = self.copy.min(data.packages.len().saturating_sub(1));
        if !data.packages.is_empty() && (kind.id != "cd_album" || data.packages.len() > 1) {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("本地副本")).font(style::bold(ui, 18.)));
                egui::ComboBox::from_id_salt(("work-copy", &self.id))
                    .selected_text(&data.packages[self.copy].name)
                    .width(210.)
                    .show_animated(ui, |ui| {
                        for (index, copy) in data.packages.iter().enumerate() {
                            style::selectable_value(ui, &mut self.copy, index, &copy.name);
                        }
                    });
            });
            ui.add_space(6.);
        }
        let empty = PackageAudio {
            id: String::new(),
            name: String::new(),
            kind: String::new(),
            audio: vec![],
        };
        let copy = data.packages.get(self.copy).unwrap_or(&empty);
        if kind.id == "cd_album"
            && self
                .cd
                .as_ref()
                .is_none_or(|(index, _)| *index != self.copy)
        {
            let mut album = cd::Album::from_work(copy, &data.work);
            if let Some((_, previous)) = self
                .cd
                .as_ref()
                .filter(|(_, previous)| album.discs.contains_key(&previous.current))
            {
                album.preferred.clone_from(&previous.preferred);
                album.select(previous.current);
            }
            self.cd = Some((self.copy, album));
        }
        let hide_list = self
            .cd
            .as_ref()
            .is_some_and(|(_, album)| album.matches_description);
        summary(ui, &data.work, kind, hide_list, |ui, rect| {
            if let Some(image) = self
                .cd
                .as_ref()
                .and_then(|(_, album)| data.work.discs.iter().find(|d| d.number == album.current))
                .and_then(|d| d.cover_image.as_deref())
            {
                if self.disc_cover.paint(ui, rect, svc, image) {
                    return;
                }
            }
            if !artwork.paint_work(ui, rect, svc, &data.work) {
                let cover = if let Some((_, album)) = &self.cd {
                    album
                        .discs
                        .get(&album.current)
                        .into_iter()
                        .flatten()
                        .flat_map(|track| &track.versions)
                        .find_map(|v| copy.audio[v.index].cover_object_id.as_deref())
                } else {
                    copy.audio
                        .iter()
                        .find_map(|node| node.cover_object_id.as_deref())
                };
                if cover.is_some() {
                    artwork.paint(ui, rect, svc, cover);
                } else {
                    gallery::mark(ui, rect, gallery::type_icon(kind));
                }
            }
        });
        let action = ui
            .horizontal_wrapped(|ui| {
                if style::button(ui, tr("编辑作品资料")).clicked() {
                    return Some(BrowseAction::EditWork(data.work.clone()));
                }
                if kind.id == "cd_album" && style::button(ui, tr("搜索在线资料")).clicked() {
                    return Some(BrowseAction::SearchWork(data.work.clone()));
                }
                if style::button(ui, tr("删除作品")).clicked() {
                    return Some(BrowseAction::DeleteWork(data.work.clone()));
                }
                None
            })
            .inner;
        if action.is_some() {
            return action;
        }
        ui.add_space(12.);
        if data.packages.is_empty() {
            if data.work.discs.is_empty() || kind.id != "cd_album" {
                gallery::message(ui, "folder", tr("此作品尚未关联本地副本。"), "", None);
                return None;
            }
            ui.weak(tr("此作品尚未关联本地副本。"));
        }
        ui.add_space(6.);
        let origin = musicfs_player_core::PlaybackOrigin {
            kind: musicfs_player_core::OriginKind::Library,
            id: data.work.work_id.clone(),
            name: data.work.title.clone(),
            local_route: format!("work/{}", kind.id),
            ..Default::default()
        };
        ui.push_id(&copy.id, |ui| {
            if let Some((_, album)) = self.cd.as_mut().filter(|(_, a)| !a.discs.is_empty()) {
                let action = cd_rows::show(ui, copy, album, current);
                if !album.unlisted.is_empty() {
                    // 整轨 CUE 的原始文件仍可按目录播放，避免把已关联的分轨重复列出。
                    let local = egui::CollapsingHeader::new(tr("本地副本"))
                        .default_open(album.unlisted.len() == copy.audio.len())
                        .show(ui, |ui| {
                            show_audio(ui, copy, svc, artwork, Some(&album.unlisted))
                        })
                        .body_returned
                        .flatten();
                    return action.or(local);
                }
                return action;
            }
            show_audio(ui, copy, svc, artwork, None)
        })
        .inner
        .map(|a| a.from_origin(&origin))
    }
}

fn summary(
    ui: &mut egui::Ui,
    work: &Work,
    kind: &WorkType,
    hide_list: bool,
    cover: impl FnOnce(&egui::Ui, egui::Rect),
) {
    gallery::panel(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(76.), egui::Sense::hover());
            cover(ui, rect);
            ui.add_space(4.);
            ui.vertical(|ui| {
                ui.label(RichText::new(&work.title).font(style::bold(ui, 23.)));
                if !work.external_ids.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        for id in &work.external_ids {
                            ui.weak(format!(
                                "{}  {}",
                                tr(kind.namespace_label(&id.namespace)),
                                id.value
                            ));
                        }
                    });
                }
                if kind.id == "cd_album" {
                    cd_rows::credits(ui, work, kind);
                } else if !work.credits.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        for credit in &work.credits {
                            ui.label(format!(
                                "{}  {}",
                                tr(kind.role_label(&credit.role)),
                                credit.name
                            ));
                        }
                    });
                }
            });
        });
        if !work.tags.is_empty() || !hide_list && !work.description.is_empty() {
            ui.add_space(5.);
            ui.separator();
            ui.add_space(4.);
            if !hide_list && !work.description.is_empty() {
                if kind.id == "cd_album" {
                    cd_rows::description(ui, work);
                } else {
                    ui.label(&work.description);
                }
            }
            if !work.tags.is_empty() {
                ui.colored_label(style::accent(ui), work.tags.join("   ·   "));
            }
        }
    });
}

fn queue_track(node: &AudioNode) -> Option<Track> {
    let source = node.source_track_id.as_ref()?;
    Some(Track {
        id: source.clone(),
        artist_ids: vec![],
        playback_origin: None,
        source_only: true,
        cue: None,
        title: node.title.clone(),
        artists: node.artists.clone(),
        album: node.album.clone(),
        source_track_id: Some(source.clone()),
        version_name: None,
        forced_source_track_id: None,
        duration_ms: node.duration_ms,
        cover_object_id: node.cover_object_id.clone(),
        online_cover_path: None,
    })
}

fn show_audio(
    ui: &mut egui::Ui,
    pack: &PackageAudio,
    svc: Services<'_>,
    artwork: &mut Artwork,
    included: Option<&HashSet<usize>>,
) -> Option<BrowseAction> {
    if pack.audio.is_empty() {
        gallery::message(ui, "music", tr("此副本暂无音轨。"), "", None);
        return None;
    }
    // 目录按清单顺序显示，目录内按服务端定义的音轨序号播放。
    let mut groups: Vec<Vec<&AudioNode>> = Vec::new();
    let mut indexes = HashMap::new();
    for (i, node) in pack.audio.iter().enumerate() {
        if included.is_some_and(|set| !set.contains(&i)) {
            continue;
        }
        let index = *indexes.entry(node.group.as_str()).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[index].push(node);
    }
    let mut choice = None;
    for nodes in &mut groups {
        nodes.sort_by_key(|n| n.order);
        let directory = &nodes[0].directory;
        let name = if directory.is_empty() {
            &pack.name
        } else {
            directory
        };
        ui.push_id(&nodes[0].group, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).font(style::bold(ui, 15.)));
                ui.weak(tr("{0} 条音轨").replace("{0}", &nodes.len().to_string()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if style::add_button(
                        ui,
                        nodes.iter().any(|n| n.source_track_id.is_some()),
                        egui::Button::new(tr("播放此目录")),
                    )
                    .clicked()
                    {
                        choice = Some(BrowseAction::PlayAll(
                            nodes.iter().filter_map(|n| queue_track(n)).collect(),
                        ));
                    }
                });
            });
            for (index, node) in nodes.iter().enumerate() {
                if let Some(action) = ui
                    .push_id(&node.id, |ui| {
                        source_row::show(ui, svc, artwork, node, index + 1)
                    })
                    .inner
                {
                    choice = Some(action);
                }
            }
            ui.add_space(8.);
        });
    }
    choice
}
