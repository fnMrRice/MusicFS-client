use super::cover::Preview;
use crate::{
    browse::resource::Resource,
    i18n::tr,
    ui::{style, Services},
};
use eframe::egui;
use musicfs_server_adapter::{
    cd_album::{CdAlbumInput, CdCandidate, CdScraper},
    Work,
};
use std::collections::HashMap;
use uuid::Uuid;

pub(super) enum Outcome {
    Back,
    Applied,
}

pub(super) struct Search {
    sources: Resource<Vec<CdScraper>>,
    results: Resource<Vec<CdCandidate>>,
    writing: Resource<u64>,
    pending: Option<(CdCandidate, String)>,
    selected: String,
    field: String,
    title: String,
    toc: String,
    external: String,
    pictures: HashMap<String, Preview>,
}

fn field_name(key: &str) -> &str {
    match key {
        "albumDetails" => tr("专辑资料"),
        "albumTracks" => tr("专辑曲目"),
        "artwork" => tr("封面"),
        _ => key,
    }
}

impl Search {
    pub fn new(data: &CdAlbumInput) -> Self {
        Self {
            sources: Default::default(),
            results: Default::default(),
            writing: Default::default(),
            pending: None,
            selected: String::new(),
            field: "albumDetails".into(),
            title: data.title.clone(),
            toc: data.disc_toc.clone().unwrap_or_default(),
            external: String::new(),
            pictures: Default::default(),
        }
    }
    pub fn saving(&self) -> bool {
        self.writing.busy()
    }
    pub fn unconfirmed(&self) -> bool {
        self.pending.is_some()
    }
    fn set_source(&mut self, source: &CdScraper, data: &CdAlbumInput) {
        self.selected.clone_from(&source.plugin_id);
        if !source.fields.contains(&self.field) {
            self.field = source.fields.first().cloned().unwrap_or_default();
        }
        let mut ids = data
            .external_ids
            .iter()
            .filter(|id| Some(&id.namespace) == source.external_id_namespace.as_ref());
        self.external = ids
            .next()
            .filter(|_| ids.next().is_none())
            .map(|v| v.value.clone())
            .unwrap_or_default();
        self.results = Default::default();
        self.pictures.clear();
    }
    fn query(&mut self, ui: &egui::Ui, svc: Services<'_>, source: &CdScraper) {
        let server = svc.server.clone();
        let (source, field, title, toc, external) = (
            source.clone(),
            self.field.clone(),
            self.title.clone(),
            self.toc.clone(),
            self.external.clone(),
        );
        self.results = Default::default();
        self.writing = Default::default();
        self.pictures.clear();
        self.results.start(ui.ctx(), svc.runtime, async move {
            server
                .search_cd(&source, &field, &title, &toc, &external)
                .await
        });
    }
    fn apply(&mut self, ui: &egui::Ui, svc: Services<'_>, existing: &Work) {
        let Some((candidate, key)) = self.pending.clone() else {
            return;
        };
        let (id, rev, plugin, field) = (
            existing.work_id.clone(),
            existing.revision,
            self.selected.clone(),
            self.field.clone(),
        );
        let server = svc.server.clone();
        self.writing.start(ui.ctx(), svc.runtime, async move {
            server
                .select_cd_candidate(&id, rev, &plugin, &field, &candidate, &key)
                .await
        });
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        svc: Services<'_>,
        data: &mut CdAlbumInput,
        existing: Option<&Work>,
    ) -> Option<Outcome> {
        if self.writing.poll() {
            return Some(Outcome::Applied);
        }
        if let Some(work) = existing.filter(|_| self.pending.is_some()) {
            if self.writing.busy() {
                ui.spinner();
                ui.label(tr("正在保存…"));
                return None;
            }
            if let Some(error) = &self.writing.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
                let conflict = error.contains("HTTP 409") || error.contains("HTTP 410");
                if conflict {
                    if style::button(ui, tr("刷新资料")).clicked() {
                        return Some(Outcome::Applied);
                    }
                } else if !error.contains("HTTP 4") {
                    if style::button(ui, tr("重试确认保存")).clicked() {
                        self.apply(ui, svc, work);
                    }
                } else {
                    self.pending = None;
                    self.results = Default::default();
                }
            }
            if self.pending.is_some() {
                if style::button(ui, tr("关闭")).clicked() {
                    return Some(Outcome::Applied);
                }
                return None;
            }
        }
        if let Some(error) = &self.writing.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        let loaded = self.sources.poll();
        if !self.sources.started || self.sources.status(ui, tr("正在读取资料来源…")) {
            let server = svc.server.clone();
            self.sources.start(
                ui.ctx(),
                svc.runtime,
                async move { server.cd_scrapers().await },
            );
        }
        if loaded {
            let sources = self.sources.value.as_deref().unwrap_or_default();
            let first = sources
                .iter()
                .find(|s| {
                    s.available
                        && s.fields.contains(&self.field)
                        && data
                            .external_ids
                            .iter()
                            .any(|id| Some(&id.namespace) == s.external_id_namespace.as_ref())
                })
                .or_else(|| {
                    sources.iter().find(|s| {
                        s.available && !s.requires_disc_toc && s.fields.contains(&self.field)
                    })
                })
                .or_else(|| sources.iter().find(|s| s.available))
                .or(sources.first())
                .cloned();
            if let Some(first) = first {
                self.set_source(&first, data);
            }
        }
        self.results.poll();
        let sources = self.sources.value.as_deref().unwrap_or_default();
        if let Some(source) = sources
            .iter()
            .find(|s| s.plugin_id == self.selected)
            .cloned()
        {
            let mut new_source = None;
            egui::ComboBox::from_label(tr("资料来源"))
                .selected_text(&source.name)
                .show_ui(ui, |ui| {
                    for item in sources {
                        if ui
                            .selectable_label(self.selected == item.plugin_id, &item.name)
                            .clicked()
                        {
                            new_source = Some(item.clone());
                        }
                    }
                });
            if let Some(next) = new_source {
                self.set_source(&next, data);
                ui.ctx().request_repaint();
                return None;
            }
            let mut changed = false;
            egui::ComboBox::from_label(tr("刮削内容"))
                .selected_text(field_name(&self.field))
                .show_ui(ui, |ui| {
                    for field in &source.fields {
                        changed |= ui
                            .selectable_value(&mut self.field, field.clone(), field_name(field))
                            .changed();
                    }
                });
            if source.requires_disc_toc {
                let label = ui.label(tr("光盘目录（TOC）"));
                changed |= ui
                    .add(
                        egui::TextEdit::singleline(&mut self.toc)
                            .hint_text("0:14920:32845")
                            .char_limit(1024),
                    )
                    .labelled_by(label.id)
                    .changed();
                ui.weak(tr("按顺序用冒号分隔各轨起始扇区和结束扇区的下一扇区。"));
            } else if !source.requires_external_id {
                let label = ui.label(tr("标题或关键词"));
                changed |= ui
                    .add(egui::TextEdit::singleline(&mut self.title).char_limit(256))
                    .labelled_by(label.id)
                    .changed();
            }
            let gd3 = source.external_id_namespace.as_deref() == Some("gd3");
            if !source.requires_disc_toc || gd3 || source.requires_external_id {
                let label = ui.label(if gd3 {
                    tr("GD3 发行编号（可选）")
                } else {
                    tr("来源编号")
                });
                changed |= ui
                    .add(egui::TextEdit::singleline(&mut self.external).char_limit(256))
                    .labelled_by(label.id)
                    .changed();
            }
            if gd3 {
                ui.weak(tr("读取完整发行资料可能扣除 GD3 账号的查询额度。"));
            }
            if changed {
                self.results = Default::default();
                self.pictures.clear();
            }
            let valid = (!source.requires_external_id || !self.external.trim().is_empty())
                && if source.requires_disc_toc {
                    !self.toc.trim().is_empty()
                } else {
                    !self.title.trim().is_empty() || !self.external.trim().is_empty()
                };
            if !source.available {
                ui.weak(tr("此来源当前不可用，请检查服务端配置。"));
            }
            if ui
                .add_enabled(
                    valid && source.available && !self.results.busy(),
                    egui::Button::new(tr("搜索")),
                )
                .clicked()
            {
                self.query(ui, svc, &source);
            }
            if self.results.status(ui, tr("正在查询资料…")) {
                self.query(ui, svc, &source);
            }
            if let Some(list) = &self.results.value {
                if list.is_empty() {
                    ui.weak(tr("没有匹配的资料。"));
                }
                let mut choose = None;
                let mut full = None;
                for (i, item) in list.iter().enumerate() {
                    egui::CollapsingHeader::new(format!("{} · {}", item.title, item.id))
                        .id_salt(("candidate", &item.candidate_token))
                        .default_open(i == 0)
                        .show(ui, |ui| {
                            for value in [&item.album, &item.artist, &item.description] {
                                if !value.is_empty() {
                                    ui.label(value);
                                }
                            }
                            if let Some(url) = item
                                .image_url
                                .as_deref()
                                .filter(|url| url.starts_with("https://"))
                            {
                                self.pictures.entry(url.to_owned()).or_default().show(
                                    ui,
                                    svc,
                                    Some(url),
                                );
                            }
                            for track in &item.tracks {
                                let mut parts = Vec::new();
                                if let Some(n) = track.number {
                                    parts.push(
                                        track
                                            .disc
                                            .map_or(n.to_string(), |disc| format!("{disc}.{n}")),
                                    );
                                }
                                parts.push(track.title.clone());
                                if !track.artist.is_empty() {
                                    parts.push(track.artist.clone());
                                }
                                ui.label(parts.join(" · "));
                            }
                            if gd3
                                && item.tracks.is_empty()
                                && self.external != item.id
                                && style::button(ui, tr("读取此发行的完整资料")).clicked()
                            {
                                full = Some(item.id.clone());
                            }
                            let has_value = self.field != "artwork"
                                || item
                                    .image_url
                                    .as_ref()
                                    .is_some_and(|url| url.starts_with("https://"));
                            if ui
                                .add_enabled(
                                    has_value,
                                    egui::Button::new(if existing.is_some() {
                                        tr("选用这项资料")
                                    } else {
                                        tr("填入专辑")
                                    }),
                                )
                                .clicked()
                            {
                                choose = Some(item.clone());
                            }
                        });
                }
                if let Some(id) = full {
                    self.external = id;
                    self.query(ui, svc, &source);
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
            }
        } else if self.sources.value.is_some() {
            ui.weak(tr("暂无在线刮削插件。"));
        }
        if ui
            .add_enabled(!self.saving(), egui::Button::new(tr("取消")))
            .clicked()
        {
            return Some(Outcome::Back);
        }
        None
    }
}
