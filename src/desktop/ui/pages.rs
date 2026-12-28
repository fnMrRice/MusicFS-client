use super::{
    catalog::CatalogAction,
    data::{Pages, Services, TrackQuery},
    navigation::Screen,
    style, table, SignedUi,
};
use crate::i18n::tr;
use eframe::egui;

impl SignedUi {
    pub(super) fn page(&mut self, ui: &mut egui::Ui, svc: Services<'_>) {
        let screen = self.screen.clone();
        // 复用播放栏快照，音源以实际打开的版本为准，分曲区间取自当前队列项。
        let current = || {
            crate::browse::ActiveRecording::new(
                self.player.status(),
                self.player.current_source_id(),
                self.player.current_track(),
            )
        };
        let query = match screen {
            Screen::IgnoredTracks => {
                self.ignored_sources_page(ui, svc);
                return;
            }
            Screen::Library | Screen::Search => {
                let action = if screen == Screen::Library {
                    self.catalog.library(ui, svc)
                } else {
                    self.catalog.search_page(ui, svc)
                };
                match action {
                    CatalogAction::Tracks(query) => query,
                    CatalogAction::OpenCategory(link) => {
                        self.open_category(link);
                        return;
                    }
                    CatalogAction::Back => {
                        self.back(ui.ctx().screen_rect().width() > 850.);
                        return;
                    }
                    CatalogAction::Stay => return,
                }
            }
            Screen::Favorites => TrackQuery::Favorites,
            Screen::History => {
                ui.horizontal_wrapped(|ui| {
                    style::selectable_value(ui, &mut self.history_type, String::new(), tr("音乐"));
                    for t in self.browse.types().iter().filter(|t| t.separate_history) {
                        style::selectable_value(
                            ui,
                            &mut self.history_type,
                            t.id.clone(),
                            tr(&t.name),
                        );
                    }
                });
                ui.separator();
                if !self.history_type.is_empty() {
                    let q = egui::ScrollArea::vertical()
                        .id_salt("work-history")
                        .show(ui, |ui| {
                            self.browse.history(
                                ui,
                                svc,
                                &mut self.catalog.artwork,
                                &self.history_type,
                                current(),
                            )
                        })
                        .inner;
                    self.browse_action(ui.ctx(), svc, q);
                    return;
                }
                TrackQuery::History
            }
            Screen::Playlists => {
                self.playlists(ui, svc);
                return;
            }
            Screen::SourcePlaylist(key) => {
                self.playlist_operations(ui, svc);
                let outcome = self.playlists.source_detail(
                    ui,
                    svc,
                    &mut self.catalog.artwork,
                    &self.lists,
                    &key,
                );
                if outcome.more_local {
                    self.load_lists(ui.ctx(), svc);
                }
                self.browse_action(ui.ctx(), svc, outcome.action);
                return;
            }
            Screen::Playlist(id) => {
                let Some(p) = self.lists.items.iter().find(|p| p.id == id) else {
                    if self.lists.busy() {
                        ui.spinner();
                    } else if let Some(error) = &self.lists.error {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                        if style::button(ui, tr("重试读取歌单")).clicked() {
                            self.lists = Pages::default();
                            ui.ctx().request_repaint();
                        }
                    } else if self.lists.next.is_some() {
                        self.load_lists(ui.ctx(), svc);
                        ui.spinner();
                    } else {
                        ui.weak(tr("此歌单已删除或无法访问。"));
                    }
                    if style::button(ui, tr("返回歌单列表")).clicked() {
                        self.navigate(Screen::Playlists);
                    }
                    return;
                };
                self.local_playlists.detail(ui, p);
                if p.stale {
                    ui.horizontal(|ui| {
                        ui.weak(tr("歌单有未应用的更改。"));
                        if style::add_button(
                            ui,
                            !self.actions.busy(),
                            egui::Button::new(tr("更新歌单内容")),
                        )
                        .clicked()
                        {
                            self.actions.rebuild(ui, svc, p);
                        }
                    });
                }
                TrackQuery::Playlist {
                    id,
                    revision: p.snapshot_revision,
                }
            }
            Screen::Recommendations => {
                let q = self
                    .browse
                    .recommendations(ui, svc, &mut self.catalog.artwork);
                self.browse_action(ui.ctx(), svc, q);
                return;
            }
            Screen::Works(id) => {
                self.catalog.artwork.poll(ui.ctx());
                let q = self.browse.works(
                    ui,
                    svc,
                    &mut self.catalog.artwork,
                    &id,
                    &mut self.work_windows.view,
                    current(),
                );
                self.browse_action(ui.ctx(), svc, q);
                return;
            }
            Screen::Settings => return,
        };
        let source = self.player.current_source_id();
        if let Some(link) = table::tracks(
            ui,
            svc,
            &mut self.catalog,
            &mut self.actions,
            query,
            &self.lists.items,
            source,
            self.player.status(),
        ) {
            self.open_credit(link);
        } else if let Some(origin) = self.catalog.origin_navigation.take() {
            self.open_origin(&origin);
        } else if std::mem::take(&mut self.catalog.open_ignored) {
            self.navigate(Screen::IgnoredTracks);
        }
    }
    pub(super) fn open_credit(&mut self, link: crate::ui::CreditLink) {
        if link.id.is_empty() {
            self.visit_library(|catalog| catalog.open_credit(link.tab, link.id, link.name));
        } else {
            self.open_category(link);
        }
    }

    fn open_category(&mut self, link: crate::ui::CreditLink) {
        if self.screen == Screen::Library
            && self.catalog.tabs == link.tab
            && self
                .catalog
                .category
                .as_ref()
                .is_some_and(|(id, _)| id == &link.id)
        {
            if link.show_info {
                self.catalog.expand_category_info();
            }
            return;
        }
        self.visit_library(|catalog| catalog.open_category(link));
    }

    pub(super) fn browse_action(
        &mut self,
        ctx: &egui::Context,
        svc: Services<'_>,
        request: Option<crate::browse::BrowseAction>,
    ) {
        use crate::browse::BrowseAction;
        if let Some(request) = request {
            let result = match request {
                BrowseAction::IgnoreSource(id) => {
                    self.actions.set_source_ignored(ctx, svc, id, true);
                    return;
                }
                BrowseAction::CreateWork(kind) => {
                    if let Some(kind) = self.browse.types().iter().find(|t| t.id == kind) {
                        self.work_windows.create(kind);
                    }
                    return;
                }
                BrowseAction::DeleteWork(work) => {
                    self.work_windows.delete(work);
                    return;
                }
                BrowseAction::EditWork(work) => {
                    if let Some(kind) = self
                        .browse
                        .types()
                        .iter()
                        .find(|t| t.id == work.content_type)
                    {
                        self.work_windows.editor.edit(kind, &work);
                    }
                    return;
                }
                BrowseAction::SearchWork(work) => {
                    if let Some(kind) = self
                        .browse
                        .types()
                        .iter()
                        .find(|t| t.id == work.content_type)
                    {
                        self.work_windows.editor.search(kind, &work);
                    }
                    return;
                }
                BrowseAction::OpenOrigin(origin) => {
                    self.open_origin(&origin);
                    return;
                }
                BrowseAction::OpenCredit(link) => {
                    self.open_credit(link);
                    return;
                }
                BrowseAction::Play(track) => svc.player.play_track(track).map(|_| ()),
                BrowseAction::Next(track) => svc.player.play_next(track),
                BrowseAction::PlayAll(tracks) => svc.player.set_queue(tracks, 0).map(|_| ()),
            };
            if let Err(error) = result {
                self.actions.notice = Some((error, true));
            }
        }
    }
}
