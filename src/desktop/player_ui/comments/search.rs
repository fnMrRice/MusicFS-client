use super::{style, tr, Panel, Services, Source, Target, Task};
use crate::{i18n::language_tags, ui::style::ComboBoxMotion};
use eframe::egui::{self, Context, Label, RichText, Ui};
use musicfs_server_adapter::{
    online_playlists::{Directory, OnlineSource},
    Page, TrackInfo,
};
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Search {
    request: Option<Task<Directory>>,
    failed: bool,
    choices: Vec<OnlineSource>,
    picker: Option<Picker>,
}

impl Search {
    pub(super) fn discover(&mut self, ctx: &Context, svc: Services<'_>) {
        let server = svc.server.clone();
        self.failed = false;
        self.request = Some(Task::spawn(svc.runtime, ctx, async move {
            server.playlist_sources().await
        }));
    }

    pub(super) fn poll(&mut self, targets: &[Target]) {
        let Some(result) = self.request.as_mut().and_then(Task::poll) else {
            return;
        };
        self.request = None;
        match result {
            Ok(mut directory) => {
                directory.items.retain(|s| {
                    s.available("comments.list")
                        && s.supports("search.tracks")
                        && !targets
                            .iter()
                            .any(|t| t.title.is_none() && t.source.instance_id == s.instance_id)
                });
                self.choices = directory.items;
            }
            Err(_) => self.failed = true,
        }
    }
}

impl Panel {
    pub(super) fn search_view(&mut self, ui: &mut Ui, svc: Services<'_>, title: &str) -> bool {
        let current = self.sources.get(self.selected);
        let heading = current.and_then(|t| t.title.as_deref()).unwrap_or(title);
        let search = &mut self.search;
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if search.failed {
                    if style::link(ui, tr("重新加载来源")).clicked() {
                        search.discover(ui.ctx(), svc);
                    }
                } else if search.picker.is_some() {
                    if style::link(ui, tr("返回")).clicked() {
                        search.picker = None;
                    }
                } else if !search.choices.is_empty()
                    && self.thread.write.is_none()
                    && style::link(ui, tr("搜索其他版本")).clicked()
                {
                    let selected = search
                        .choices
                        .iter()
                        .position(|s| {
                            current.is_some_and(|t| t.source.instance_id == s.instance_id)
                        })
                        .unwrap_or_default();
                    search.picker = Some(Picker {
                        selected,
                        query: title.trim().to_owned(),
                        ..Picker::default()
                    });
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(Label::new(RichText::new(heading).size(17.).strong()).truncate())
                        .on_hover_text(heading);
                });
            });
        });
        let Some(picker) = &mut search.picker else {
            return false;
        };
        if let Some(target) = picker.show(ui, svc, &search.choices) {
            // 每个未关联来源只保留最近一次手选的曲目，关闭窗口后即丢弃。
            let index = self
                .sources
                .iter()
                .position(|item| {
                    item.title.is_some() && item.source.instance_id == target.source.instance_id
                })
                .unwrap_or(self.sources.len());
            if index == self.sources.len() {
                self.sources.push(target);
            } else {
                self.sources[index] = target;
            }
            self.search.picker = None;
            self.select(ui.ctx(), svc, index);
            ui.ctx().request_repaint();
        }
        true
    }
}

#[derive(Default)]
struct Picker {
    selected: usize,
    query: String,
    results: Results,
}

#[derive(Default)]
struct Results {
    pending: Option<Task<Page<TrackInfo>>>,
    tracks: Vec<TrackInfo>,
    seen: HashSet<String>,
    next: Option<String>,
    empty: bool,
    failed: bool,
}

impl Results {
    fn poll(&mut self) {
        let Some(result) = self.pending.as_mut().and_then(Task::poll) else {
            return;
        };
        self.pending = None;
        match result {
            Ok(page) => {
                self.tracks.extend(
                    page.items
                        .into_iter()
                        .filter(|t| self.seen.insert(t.external_id.clone())),
                );
                self.empty = self.tracks.is_empty();
                self.next = page.next_cursor;
            }
            Err(_) => self.failed = true,
        }
    }
}

impl Picker {
    fn show(&mut self, ui: &mut Ui, svc: Services<'_>, choices: &[OnlineSource]) -> Option<Target> {
        let old_source = self.selected;
        let mut submit = false;
        let mut changed = false;
        ui.horizontal(|ui| {
            let width = (ui.available_width() * 0.35).min(182.);
            egui::ComboBox::from_id_salt("comment-search-source")
                .width(width)
                .truncate()
                .selected_text(choices[self.selected].label(language_tags()))
                .show_animated(ui, |ui| {
                    for (i, choice) in choices.iter().enumerate() {
                        style::selectable_value(
                            ui,
                            &mut self.selected,
                            i,
                            choice.label(language_tags()),
                        );
                    }
                });
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .desired_width((ui.available_width() - 84.).max(50.))
                    .char_limit(256)
                    .hint_text(tr("搜索歌曲、歌手或专辑")),
            );
            changed = edit.changed();
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let valid = !self.query.trim().is_empty() && self.query.trim().len() <= 256;
            submit = style::add_button(ui, valid, egui::Button::new(tr("搜索"))).clicked()
                || valid && enter;
        });
        // 更换插件或关键词立即销毁上次请求的接收端，避免旧结果在新来源下被选中。
        if changed || old_source != self.selected || submit {
            self.results = Results::default();
        }
        if self.query.trim().len() > 256 {
            ui.weak(tr("请缩短搜索词"));
        }
        let provider = &choices[self.selected];
        let results = &mut self.results;
        results.poll();
        ui.separator();
        let mut chosen = None;
        let mut more = false;
        egui::ScrollArea::vertical()
            .id_salt("comment-search-results")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for song in &results.tracks {
                    let label = song_label(song);
                    let clicked = ui
                        .push_id((&provider.instance_id, &song.external_id), |ui| {
                            song_row(ui, &label)
                        })
                        .inner;
                    if clicked {
                        chosen = Some(Target {
                            source: Source {
                                instance_id: provider.instance_id.clone(),
                                external_id: song.external_id.clone(),
                                name: provider.label(language_tags()),
                                platform: provider.platform.clone(),
                                availability: provider.availability.clone(),
                            },
                            title: Some(label),
                        });
                    }
                    ui.separator();
                }
                if results.pending.is_some() {
                    ui.spinner();
                } else if results.failed {
                    ui.weak(tr("搜索失败，请重试"));
                    more = style::button(ui, tr("重试")).clicked();
                } else if results.next.is_some() {
                    more = style::button(ui, tr("加载更多")).clicked();
                } else if results.empty {
                    ui.weak(tr("没有搜索结果"));
                }
            });
        if submit || more {
            let server = svc.server.clone();
            let instance = provider.instance_id.clone();
            let query = self.query.trim().to_owned();
            let cursor = results.next.clone();
            results.failed = false;
            results.pending = Some(Task::spawn(svc.runtime, ui.ctx(), async move {
                server
                    .search_online_tracks(&instance, &query, cursor.as_deref())
                    .await
            }));
        }
        chosen
    }
}

fn song_row(ui: &mut Ui, label: &str) -> bool {
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let clicked = style::button(ui, tr("查看评论")).clicked();
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(Label::new(label).truncate()).on_hover_text(label);
            });
            clicked
        })
        .inner
    })
    .inner
}

fn song_label(song: &TrackInfo) -> String {
    let mut label = vec![song.title.clone()];
    if !song.artists.is_empty() {
        label.push(song.artists.join(" / "));
    }
    if let Some(album) = song.album.as_ref().filter(|s| !s.is_empty()) {
        label.push(album.clone());
    }
    if let Some(ms) = song.duration_ms {
        label.push(format!("{}:{:02}", ms / 60_000, ms / 1000 % 60));
    }
    label.join(" · ")
}
