mod form;
mod results;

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

const FOOTER_PADDING: i8 = 12;
const BUTTON_HEIGHT: f32 = 36.;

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
    fn current_source(&self) -> Option<&CdScraper> {
        self.sources
            .value
            .as_ref()?
            .iter()
            .find(|s| s.plugin_id == self.selected)
    }

    fn load_sources(&mut self, ctx: &egui::Context, svc: Services<'_>) {
        let server = svc.server.clone();
        self.sources
            .start(ctx, svc.runtime, async move { server.cd_scrapers().await });
    }

    fn poll_sources(&mut self, data: &CdAlbumInput) {
        if !self.sources.poll() {
            return;
        }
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
                sources
                    .iter()
                    .find(|s| s.available && !s.requires_disc_toc && s.fields.contains(&self.field))
            })
            .or_else(|| sources.iter().find(|s| s.available))
            .or(sources.first())
            .cloned();
        if let Some(first) = first {
            self.set_source(&first, data);
        }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        svc: Services<'_>,
        data: &mut CdAlbumInput,
        existing: Option<&Work>,
    ) -> Option<Outcome> {
        if self.writing.poll() {
            return Some(Outcome::Applied);
        }
        if self.pending.is_some()
            && self.writing.error.as_ref().is_some_and(|e| {
                e.contains("HTTP 4") && !e.contains("HTTP 409") && !e.contains("HTTP 410")
            })
        {
            self.pending = None;
            self.results = Default::default();
            self.pictures.clear();
        }
        let opening = !self.sources.started;
        if opening {
            self.load_sources(ctx, svc);
        }
        self.poll_sources(data);
        let received = self.results.poll();

        let frame = egui::Frame::window(&ctx.style()).inner_margin(0);
        let room = ctx.screen_rect().shrink(12.).size() - frame.total_margin().sum();
        let modal = egui::Modal::new(egui::Id::new("work-metadata-search"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(room.x.clamp(1., 580.));
                ui.spacing_mut().item_spacing.y = 0.;
                let header = form::header(ui, existing.is_some(), &data.title);
                ui.add(egui::Separator::default().spacing(1.));
                let footer_height = BUTTON_HEIGHT + 2. * f32::from(FOOTER_PADDING);
                let body_height = (room.y - header.height() - footer_height - 2.).clamp(1., 460.);
                // 加载来源时内容很短，滚动区的可用高度应随窗口计算，不能沿用上一帧的弹窗高度。
                let mut scroll = egui::ScrollArea::vertical()
                    .id_salt(("metadata-search-body", self.has_matches()))
                    .auto_shrink([false, true])
                    .min_scrolled_height(body_height)
                    .max_height(body_height);
                if opening || received {
                    scroll = scroll.vertical_scroll_offset(0.);
                }
                let outcome = scroll
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .inner_margin(egui::Margin::symmetric(22, 16))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing = egui::vec2(14., 6.);
                                self.body(ui, svc, data, existing)
                            })
                            .inner
                    })
                    .inner;
                ui.add(egui::Separator::default().spacing(1.));
                let radius = ui.visuals().window_corner_radius;
                let footer = egui::Frame::new()
                    .fill(style::sidebar(ui.visuals().dark_mode))
                    .corner_radius(egui::CornerRadius {
                        nw: 0,
                        ne: 0,
                        ..radius
                    })
                    .inner_margin(egui::Margin::symmetric(22, FOOTER_PADDING))
                    .show(ui, |ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(ui.available_width(), BUTTON_HEIGHT),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| self.footer(ui, svc, existing),
                        )
                        .inner
                    })
                    .inner;
                outcome.or(footer)
            });
        if modal.inner.is_none() && modal.should_close() && !self.writing.busy() {
            Some(self.leave())
        } else {
            modal.inner
        }
    }

    fn has_matches(&self) -> bool {
        self.results
            .value
            .as_ref()
            .is_some_and(|list| !list.is_empty())
    }

    fn body(
        &mut self,
        ui: &mut egui::Ui,
        svc: Services<'_>,
        data: &mut CdAlbumInput,
        existing: Option<&Work>,
    ) -> Option<Outcome> {
        if let Some(error) = &self.writing.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        if self.writing.busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr("正在保存…"));
            });
        }
        if self.pending.is_some() {
            return None;
        }
        if self.sources.status(ui, tr("正在读取资料来源…")) {
            self.load_sources(ui.ctx(), svc);
        }
        let Some(source) = self.current_source().cloned() else {
            if self.sources.value.is_some() {
                ui.weak(tr("暂无在线刮削插件。"));
            }
            return None;
        };
        if self.has_matches() {
            return self.candidates(ui, svc, &source, data, existing);
        }
        let submit = self.form(ui, &source, data);
        if (submit && self.can_query(&source)) || self.results.status(ui, tr("正在查询资料…"))
        {
            self.query(ui, svc, &source);
        }
        if self.results.value.as_ref().is_some_and(Vec::is_empty) {
            ui.add_space(6.);
            ui.label(tr("没有匹配的资料。"));
        }
        None
    }

    fn leave(&self) -> Outcome {
        if self.pending.is_some() {
            Outcome::Applied
        } else {
            Outcome::Back
        }
    }

    fn footer(
        &mut self,
        ui: &mut egui::Ui,
        svc: Services<'_>,
        existing: Option<&Work>,
    ) -> Option<Outcome> {
        if self.pending.is_some() {
            if let (Some(error), Some(work)) = (&self.writing.error, existing) {
                if error.contains("HTTP 409") || error.contains("HTTP 410") {
                    if style::primary(ui, tr("刷新资料"), true).clicked() {
                        return Some(Outcome::Applied);
                    }
                } else if style::primary(ui, tr("重试确认保存"), true).clicked() {
                    self.apply(ui, svc, work);
                }
            }
        } else if self.has_matches() {
            if style::button(ui, tr("修改搜索条件")).clicked() {
                self.results = Default::default();
                self.pictures.clear();
                ui.ctx().request_repaint();
            }
        } else {
            let source = self.current_source().filter(|s| self.can_query(s)).cloned();
            if style::primary(ui, tr("搜索"), source.is_some()).clicked() {
                if let Some(source) = source {
                    self.query(ui, svc, &source);
                }
            }
        }
        let close = if self.pending.is_some() {
            tr("关闭")
        } else {
            tr("取消")
        };
        let button = egui::Button::new(close).min_size(egui::vec2(72., BUTTON_HEIGHT));
        style::add_button(ui, !self.writing.busy(), button)
            .clicked()
            .then(|| self.leave())
    }

    fn can_query(&self, source: &CdScraper) -> bool {
        source.available
            && !self.results.busy()
            && (!source.requires_external_id || !self.external.trim().is_empty())
            && if source.requires_disc_toc {
                !self.toc.trim().is_empty()
            } else {
                !self.title.trim().is_empty() || !self.external.trim().is_empty()
            }
    }
}
