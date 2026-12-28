mod toolbar;
#[cfg(test)]
#[path = "../../../tests/native/work_toolbar_scroll.rs"]
mod toolbar_scroll;

use super::{
    resource::{Pages, Resource},
    work_detail::Detail,
    work_gallery as gallery, ActiveRecording, BrowseAction,
};
use crate::{
    i18n::tr,
    model::WorkView,
    ui::{style, Artwork, Services},
};
use eframe::egui;
use musicfs_server_adapter::{Work, WorkHistoryEntry, WorkType};

#[derive(Default)]
pub(super) struct Works {
    kind: String,
    draft: String,
    tag_draft: String,
    query: String,
    tag: String,
    gallery: gallery::Gallery,
    pages: Pages<Work>,
    detail: Option<Detail>,
}

impl Works {
    pub(super) fn invalidate_audio(&mut self) {
        if let Some(detail) = &mut self.detail {
            detail.reload();
        }
    }

    pub(super) fn open(&mut self, kind: &str, id: &str) {
        *self = Self {
            kind: kind.into(),
            detail: Some(Detail::new(id.into())),
            ..Default::default()
        };
    }
    pub(super) fn saved(&mut self, kind: &str, id: &str, created: bool) {
        if self.kind != kind {
            if created {
                self.open(kind, id);
            }
            return;
        }
        self.invalidate(kind);
        if created {
            self.detail = Some(Detail::new(id.into()));
        } else if let Some(detail) = &mut self.detail {
            detail.saved(id);
        }
    }

    pub(super) fn invalidate(&mut self, kind: &str) {
        if self.kind == kind {
            self.pages = Pages::default();
            self.gallery = gallery::Gallery::default();
        }
    }

    pub(super) fn deleted(&mut self, kind: &str, id: &str) {
        self.invalidate(kind);
        if self.detail.as_ref().is_some_and(|detail| detail.id() == id) {
            self.detail = None;
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        svc: Services<'_>,
        artwork: &mut Artwork,
        kind: &WorkType,
        view: &mut WorkView,
        current: Option<ActiveRecording<'_>>,
    ) -> Option<BrowseAction> {
        if self.kind != kind.id {
            *self = Self {
                kind: kind.id.clone(),
                ..Default::default()
            };
        }
        if let Some(detail) = &mut self.detail {
            if style::button(ui, tr("‹  返回作品列表")).clicked() {
                self.detail = None;
            } else {
                ui.add_space(6.);
                return egui::ScrollArea::vertical()
                    .id_salt(("work-detail", detail.id()))
                    .show(ui, |ui| detail.show(ui, svc, artwork, kind, current))
                    .inner;
            }
        }
        self.pages.poll();
        let mut action = None;
        let toolbar = self.toolbar(ui, kind, view);
        if toolbar.create {
            action = Some(BrowseAction::CreateWork(kind.id.clone()));
        }
        if toolbar.reload {
            self.pages = Pages::default();
            self.gallery = gallery::Gallery::default();
            artwork.retry_failed();
        }
        artwork.poll(ui.ctx());
        if !self.pages.request.started {
            self.load(ui, svc);
        }
        egui::ScrollArea::vertical()
            .id_salt(("work-list", &kind.id, &self.query, &self.tag))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if let Some((selected, work)) =
                    self.gallery
                        .show(ui, &self.pages.items, kind, *view, svc, artwork)
                {
                    match selected {
                        gallery::EntryAction::Open => {
                            self.detail = Some(Detail::new(work.work_id.clone()))
                        }
                        gallery::EntryAction::Edit => {
                            action = Some(BrowseAction::EditWork(work.clone()))
                        }
                        gallery::EntryAction::Search => {
                            action = Some(BrowseAction::SearchWork(work.clone()))
                        }
                        gallery::EntryAction::Delete => {
                            action = Some(BrowseAction::DeleteWork(work.clone()))
                        }
                    }
                    ui.ctx().request_repaint();
                }
                if let Some(error) = &self.pages.request.error {
                    if gallery::message(
                        ui,
                        "server",
                        tr("作品列表读取失败"),
                        error,
                        Some(tr("重试")),
                    ) {
                        self.load(ui, svc);
                    }
                } else if self.pages.request.busy() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak(tr("正在读取作品…"));
                    });
                } else if self.pages.next.is_some() {
                    if crate::ui::page_end_visible(ui) {
                        self.load(ui, svc);
                    }
                } else if self.pages.items.is_empty() {
                    if self.query.is_empty() && self.tag.is_empty() {
                        empty_library(ui, kind);
                    } else {
                        if gallery::message(
                            ui,
                            "search",
                            tr("未找到作品"),
                            "",
                            Some(tr("清除搜索")),
                        ) {
                            self.query.clear();
                            self.draft.clear();
                            self.tag.clear();
                            self.tag_draft.clear();
                            self.pages = Pages::default();
                            ui.ctx().request_repaint();
                        }
                    }
                }
            });
        action
    }
    fn load(&mut self, ui: &egui::Ui, svc: Services<'_>) {
        let (server, kind, query, tag, next) = (
            svc.server.clone(),
            self.kind.clone(),
            self.query.clone(),
            self.tag.clone(),
            self.pages.next.clone(),
        );
        self.pages.request.start(ui.ctx(), svc.runtime, async move {
            server
                .works_filtered(&kind, &query, &tag, next.as_deref())
                .await
        });
    }
}

fn empty_library(ui: &mut egui::Ui, kind: &WorkType) {
    let title = match kind.id.as_str() {
        "cd_album" => "尚未收录专辑",
        "asmr" => "尚未收录音声作品",
        "radio" => "尚未收录电台节目",
        _ => "此作品库暂时为空。",
    };
    gallery::message(ui, gallery::type_icon(kind), tr(title), "", None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_new_works_navigate_on_save() {
        let mut works = Works {
            kind: "asmr".into(),
            tag: "voice".into(),
            ..Default::default()
        };
        works.saved("asmr", "edited", false);
        assert!(works.detail.is_none());
        assert_eq!(works.tag, "voice");
        works.saved("asmr", "new", true);
        assert_eq!(works.detail.as_ref().unwrap().id(), "new");
        works.saved("asmr", "elsewhere", false);
        assert_eq!(works.detail.as_ref().unwrap().id(), "new");
        works.saved("radio", "new-radio", true);
        assert_eq!(works.kind, "radio");
        assert_eq!(works.detail.as_ref().unwrap().id(), "new-radio");
    }
}

#[derive(Default)]
pub(super) struct History {
    kind: String,
    data: Resource<Vec<WorkHistoryEntry>>,
    detail: Option<Detail>,
}

impl History {
    pub(super) fn invalidate_audio(&mut self) {
        if let Some(detail) = &mut self.detail {
            detail.reload();
        }
    }

    pub(super) fn deleted(&mut self, kind: &str, id: &str) {
        if self.kind == kind {
            self.data = Resource::default();
            if self.detail.as_ref().is_some_and(|detail| detail.id() == id) {
                self.detail = None;
            }
        }
    }

    pub(super) fn saved(&mut self, kind: &str, id: &str) {
        if self.kind == kind {
            self.data = Resource::default();
            if let Some(detail) = &mut self.detail {
                detail.saved(id);
            }
        }
    }

    pub(super) fn open(&mut self, kind: &str, id: &str) {
        *self = Self {
            kind: kind.into(),
            detail: Some(Detail::new(id.into())),
            ..Default::default()
        };
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        svc: Services<'_>,
        artwork: &mut Artwork,
        kind: &WorkType,
        current: Option<ActiveRecording<'_>>,
    ) -> Option<BrowseAction> {
        if self.kind != kind.id {
            *self = Self {
                kind: kind.id.clone(),
                ..Default::default()
            };
        }
        if let Some(detail) = &mut self.detail {
            if style::button(ui, tr("‹  返回播放记录")).clicked() {
                self.detail = None;
            } else {
                ui.add_space(10.0);
                let origin = musicfs_player_core::PlaybackOrigin {
                    kind: musicfs_player_core::OriginKind::Recent,
                    id: detail.id().to_owned(),
                    local_route: kind.id.clone(),
                    ..Default::default()
                };
                return detail
                    .show(ui, svc, artwork, kind, current)
                    .map(|a| a.from_origin(&origin));
            }
        }
        self.data.poll();
        let refresh =
            style::add_button(ui, !self.data.busy(), egui::Button::new(tr("刷新播放记录")))
                .clicked();
        let retry = self.data.status(ui, tr("正在读取播放记录…"));
        if !self.data.started || refresh || retry {
            let (server, kind) = (svc.server.clone(), self.kind.clone());
            self.data.start(ui.ctx(), svc.runtime, async move {
                server.work_history(&kind).await
            });
        }
        ui.add_space(10.0);
        if let Some(entries) = &self.data.value {
            if entries.is_empty() {
                ui.weak(tr("暂无播放记录。"));
            }
            for entry in entries {
                ui.horizontal_wrapped(|ui| {
                    if style::link(ui, &entry.work_title).clicked() {
                        self.detail = Some(Detail::new(entry.work_id.clone()));
                        ui.ctx().request_repaint();
                    }
                    ui.label(&entry.track_title);
                    ui.weak(&entry.recorded_at);
                });
                ui.separator();
            }
        }
        None
    }
}
