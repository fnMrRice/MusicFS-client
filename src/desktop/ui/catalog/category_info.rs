use super::{style, Catalog, CategoryTab, Services, TrackQuery};
use crate::{browse::resource::Resource, i18n::tr, icons};
use eframe::egui::{self, RichText};
use musicfs_server_adapter::category_info::{AlbumInfo, AlbumNotes, ArtistInfo};

#[cfg(test)]
#[path = "../../../../tests/native/category_info.rs"]
mod tests;

#[derive(Default)]
pub(super) struct CategoryInfo {
    tab: CategoryTab,
    id: String,
    album: Resource<AlbumInfo>,
    artist: Resource<ArtistInfo>,
    notes: Resource<Option<AlbumNotes>>,
    pub(super) expanded: bool,
    overlay: bool,
}

impl CategoryInfo {
    fn select(&mut self, tab: CategoryTab, id: &str) {
        if self.tab != tab || self.id != id {
            *self = Self {
                tab,
                id: id.into(),
                ..Default::default()
            };
        }
    }

    fn load(&mut self, ui: &mut egui::Ui, svc: Services<'_>) {
        let server = svc.server;
        match self.tab {
            CategoryTab::Album => {
                if !self.album.started
                    || (self.expanded && self.album.status(ui, tr("正在读取专辑信息…")))
                {
                    let (id, server) = (self.id.clone(), server.clone());
                    self.album.start(ui.ctx(), svc.runtime, async move {
                        server.library_album_info(&id).await
                    });
                }
                if self.expanded
                    && (!self.notes.started || self.notes.status(ui, tr("正在读取在线资料…")))
                {
                    let (id, server) = (self.id.clone(), server.clone());
                    self.notes.start(ui.ctx(), svc.runtime, async move {
                        server.saved_album_notes(&id).await
                    });
                }
            }
            CategoryTab::Artist => {
                if !self.artist.started
                    || (self.expanded && self.artist.status(ui, tr("正在读取歌手信息…")))
                {
                    let (id, server) = (self.id.clone(), server.clone());
                    self.artist.start(ui.ctx(), svc.runtime, async move {
                        server.library_artist_info(&id).await
                    });
                }
            }
            _ => {}
        }
    }

    fn details(&self, ui: &mut egui::Ui) {
        ui.spacing_mut().interact_size.y = 20.;
        ui.spacing_mut().item_spacing.y = 4.;
        let notes = self.notes.value.as_ref().and_then(Option::as_ref);
        if let Some(album) = &self.album.value {
            field(ui, tr("专辑名称"), Some(&album.name));
            if album.original_name != album.name {
                field(ui, tr("原名"), Some(&album.original_name));
            }
            field(
                ui,
                tr("发行商"),
                album
                    .publisher
                    .as_deref()
                    .or_else(|| notes?.publisher.as_deref()),
            );
            field(
                ui,
                tr("发行日期"),
                album
                    .release_date
                    .as_deref()
                    .or_else(|| notes?.date.as_deref()),
            );
            field(ui, tr("来源编号"), album.external_id.as_deref());
            for link in &album.source_links {
                if let Ok(url) = url::Url::parse(&link.url) {
                    if matches!(url.scheme(), "https" | "http") && url.has_host() {
                        ui.hyperlink_to(url.host_str().unwrap_or(&link.url), url.as_str())
                            .on_hover_text(&link.url);
                    }
                }
            }
        }
        if let Some(notes) = notes {
            field(ui, tr("歌手"), notes.artist.as_deref());
            field(ui, tr("音乐风格"), notes.genre.as_deref());
            field(ui, tr("简介"), notes.description.as_deref());
        }
        if let Some(artist) = &self.artist.value {
            field(ui, tr("歌手"), Some(&artist.name));
            for name in &artist.localized_names {
                field(ui, &name.language, Some(&name.title));
            }
        }
    }
}

fn field(ui: &mut egui::Ui, label: &str, value: Option<&str>) {
    if let Some(value) = value.filter(|v| !v.trim().is_empty()) {
        ui.horizontal_top(|ui| {
            let width = (ui.available_width() * 0.32).min(100.);
            ui.allocate_ui(egui::vec2(width, 20.), |ui| {
                ui.set_width(width);
                ui.weak(label);
            });
            ui.add(egui::Label::new(value).wrap());
        });
    }
}

impl Catalog {
    pub(in crate::ui) fn leave_category_info(&mut self) {
        self.info = CategoryInfo::default();
    }

    pub(in crate::ui) fn dismiss_info_overlay(&mut self) -> bool {
        if !self.info.overlay {
            return false;
        }
        self.info.expanded = false;
        self.info.overlay = false;
        true
    }

    pub(in crate::ui) fn expand_category_info(&mut self) {
        if let Some((id, _)) = &self.category {
            self.info.select(self.tabs, id);
            self.info.expanded = true;
        }
    }

    pub(super) fn category_header(
        &mut self,
        ui: &mut egui::Ui,
        svc: Services<'_>,
        id: &str,
        name: &str,
    ) -> bool {
        let tab = self.tabs;
        self.info.select(tab, id);
        self.info.album.poll();
        self.info.artist.poll();
        self.info.notes.poll();
        let info_label = match tab {
            CategoryTab::Album if !id.is_empty() => Some(tr("专辑信息")),
            CategoryTab::Artist if !id.is_empty() => Some(tr("歌手信息")),
            _ => None,
        };
        let known = self.categories.items.iter().find(|item| item.id == id);
        let count = known.map(|item| item.track_count).or_else(|| {
            // 只在当前实体的完整、未筛选曲目已到齐时，使用表格中的数量。
            let same = matches!(&self.query, Some(TrackQuery::Category { tab: active, id: key, query })
                if *active == tab && key == id && query.is_empty());
            (same && self.tracks.started && !self.tracks.busy() && self.tracks.next.is_none() && self.tracks.error.is_none())
                .then_some(self.tracks.items.len() as u64)
        });
        let album = self.info.album.value.as_ref();
        let artist = self.info.artist.value.as_ref();
        let title = album
            .map(|a| a.name.as_str())
            .or_else(|| artist.map(|a| a.name.as_str()))
            .unwrap_or(name);
        let cover = match album {
            Some(album) => album.cover_path.as_deref(),
            None => known.and_then(|item| item.cover_path.as_deref()),
        };
        let compact = ui.ctx().screen_rect().height() < 620.;
        let mut back = false;
        ui.horizontal(|ui| {
            back = icons::button(ui, "back", tr("返回"), 30., 15.).clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(label) = info_label {
                    if style::selectable(ui, self.info.expanded, label).clicked() {
                        self.info.expanded = !self.info.expanded;
                    }
                }
                if tab == CategoryTab::Album && !compact {
                    self.album_cover.show(ui, svc, id, cover);
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if matches!(tab, CategoryTab::Album | CategoryTab::Artist) {
                        let (rect, _) = ui.allocate_exact_size(
                            egui::Vec2::splat(if compact { 42. } else { 54. }),
                            egui::Sense::hover(),
                        );
                        if tab == CategoryTab::Album {
                            self.artwork.paint(ui, rect, svc, cover);
                        } else {
                            ui.painter().rect_filled(
                                rect,
                                8,
                                style::surface(ui.visuals().dark_mode),
                            );
                            icons::paint(
                                ui,
                                "user",
                                rect.shrink(12.),
                                style::muted(ui.visuals().dark_mode),
                            );
                        }
                    }
                    ui.vertical(|ui| {
                        let title = if title.is_empty() {
                            tr("未知{0}").replace("{0}", tab.label())
                        } else {
                            title.to_owned()
                        };
                        ui.add(
                            egui::Label::new(RichText::new(&title).font(style::bold(ui, 20.)))
                                .truncate(),
                        )
                        .on_hover_text(title);
                        let count = count.map(|n| tr("{0} 首").replace("{0}", &n.to_string()));
                        let (publisher, date) = if let Some(a) = album {
                            (a.publisher.as_deref(), a.release_date.as_deref())
                        } else {
                            (
                                known.and_then(|a| a.publisher.as_deref()),
                                known.and_then(|a| a.release_date.as_deref()),
                            )
                        };
                        let caption = [count.as_deref(), publisher, date]
                            .into_iter()
                            .flatten()
                            .collect::<Vec<_>>()
                            .join(" · ");
                        if !caption.is_empty() {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&caption)
                                        .color(style::muted(ui.visuals().dark_mode)),
                                )
                                .truncate(),
                            )
                            .on_hover_text(caption);
                        }
                    });
                });
            });
        });
        self.info.overlay = compact && self.info.expanded && info_label.is_some();
        if let Some(label) = info_label {
            if self.info.overlay {
                let path = cover.map(str::to_owned);
                let ctx = ui.ctx();
                let room = ctx.screen_rect().shrink(16.).size();
                let modal = egui::Modal::new(egui::Id::new("category-info-dialog"))
                    .frame(egui::Frame::window(ui.style()).inner_margin(16))
                    .show(ctx, |ui| {
                        ui.set_width((room.x - 34.).clamp(1., 450.));
                        let heading = ui.horizontal(|ui| {
                            ui.label(RichText::new(label).font(style::bold(ui, 18.)));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                icons::button(ui, "close", tr("关闭"), 32., 16.).clicked()
                            })
                            .inner
                        });
                        ui.separator();
                        let height =
                            (room.y - heading.response.rect.height() - 60.).clamp(1., 340.);
                        egui::ScrollArea::vertical()
                            .id_salt(("category-info-overlay", tab == CategoryTab::Album, id))
                            .min_scrolled_height(height)
                            .max_height(height)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                self.info.load(ui, svc);
                                self.info.details(ui);
                                if tab == CategoryTab::Album {
                                    self.album_cover.show(ui, svc, id, path.as_deref());
                                }
                            });
                        heading.inner
                    });
                if modal.inner || modal.should_close() {
                    self.dismiss_info_overlay();
                }
            } else if self.info.expanded {
                egui::Frame::new()
                    .fill(style::surface(ui.visuals().dark_mode))
                    .corner_radius(8)
                    .inner_margin(10)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::vertical()
                            .id_salt(("category-metadata", tab == CategoryTab::Album, id))
                            .max_height((ui.ctx().screen_rect().height() * 0.22).clamp(60., 180.))
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                self.info.load(ui, svc);
                                self.info.details(ui);
                            });
                    });
            } else {
                self.info.load(ui, svc);
            }
        }
        back
    }
}
