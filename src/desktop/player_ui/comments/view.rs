use super::{style, tr, Artwork, Draft, Panel, Services, Sort, Source, Thread};
use crate::{icons, ui::style::ComboBoxMotion};
use eframe::egui::{self, Label, RichText, Ui};
use musicfs_server_adapter::comments::{valid_comment, Account, Comment, MAX_CHARS};
use std::time::{SystemTime, UNIX_EPOCH};

impl Panel {
    pub(super) fn content(&mut self, ui: &mut Ui, svc: Services<'_>, art: &mut Artwork) {
        let mut index = self.selected;
        let mut sort = self.thread.sort;
        let mut refresh = false;
        ui.add_enabled_ui(self.thread.write.is_none(), |ui| {
            ui.horizontal(|ui| {
                style::selectable_value(ui, &mut sort, Sort::Hot, tr("热门"));
                style::selectable_value(ui, &mut sort, Sort::Latest, tr("最新"));
                if let Some(page) = &self.thread.page {
                    ui.weak(page.total.to_string());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    refresh = icons::button(ui, "refresh", tr("刷新"), 26., 16.).clicked();
                    let label = source_label(&self.sources, index);
                    if self.sources.len() == 1 {
                        ui.add(Label::new(label).truncate());
                    } else {
                        egui::ComboBox::from_id_salt("track-comment-source")
                            .width(ui.available_width().min(220.))
                            .truncate()
                            .selected_text(label)
                            .show_animated(ui, |ui| {
                                for i in 0..self.sources.len() {
                                    style::selectable_value(
                                        ui,
                                        &mut index,
                                        i,
                                        source_label(&self.sources, i),
                                    );
                                }
                            });
                    }
                });
            });
        });
        if index != self.selected {
            self.selected = index;
            self.thread = Thread {
                sort,
                ..Thread::default()
            };
            self.thread.load(ui.ctx(), svc, &self.sources[index], false);
        } else if refresh
            && (self.sources[index].availability != "available" || self.thread.page.is_none())
        {
            self.discover(ui.ctx(), svc, self.track.clone());
            return;
        } else if refresh || self.thread.sort != sort {
            self.thread.sort = sort;
            self.thread.load(ui.ctx(), svc, &self.sources[index], false);
        }
        ui.separator();
        let source = &self.sources[index];
        ui.push_id(
            (&self.track, &source.instance_id, &source.external_id),
            |ui| {
                self.thread.content(ui, svc, source, art);
            },
        );
    }
}

fn source_label(sources: &[Source], index: usize) -> String {
    let source = &sources[index];
    let name = if source.name.is_empty() {
        &source.platform
    } else {
        &source.name
    };
    if sources
        .iter()
        .any(|s| s.instance_id == source.instance_id && s.external_id != source.external_id)
    {
        format!("{name} · {}", source.external_id)
    } else if sources
        .iter()
        .any(|s| s.instance_id != source.instance_id && s.name == source.name)
    {
        format!(
            "{name} · {} · {}",
            source.platform,
            source.instance_id.chars().take(8).collect::<String>()
        )
    } else {
        name.to_owned()
    }
}

impl Thread {
    fn content(&mut self, ui: &mut Ui, svc: Services<'_>, source: &Source, art: &mut Artwork) {
        if let Some(status) = self.status {
            ui.colored_label(
                if status == "评论已发送" {
                    style::accent(ui)
                } else {
                    ui.visuals().error_fg_color
                },
                tr(status),
            );
        }
        if let Some(error) = self.load_error {
            ui.colored_label(ui.visuals().error_fg_color, tr(error));
        }
        let Some(page) = &self.page else {
            if self.read.is_some() {
                ui.spinner();
            }
            return;
        };
        let mut send = false;
        if let Some(account) = &page.account {
            if page.can_post || page.can_reply {
                egui::TopBottomPanel::bottom(ui.id().with("composer"))
                    .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(0, 6)))
                    .resizable(false)
                    .show_inside(ui, |ui| {
                        ui.add_enabled_ui(self.write.is_none(), |ui| {
                            let allowed = if self.draft.reply.is_some() {
                                page.can_reply
                            } else {
                                page.can_post
                            };
                            if allowed {
                                send =
                                    self.draft
                                        .composer(ui, svc, art, account, self.read.is_none());
                            } else {
                                ui.weak(tr("选择一条评论进行回复"));
                            }
                        });
                    });
            } else {
                ui.weak(tr("此评论区仅支持浏览"));
            }
        }
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("comments-list")
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.reset_scroll) {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        let mut more = false;
        scroll.show(ui, |ui| {
            if self.read.is_some() && !self.loading_more {
                ui.spinner();
                return;
            }
            if page.items.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.weak(tr("暂无评论"));
                });
            }
            for item in &page.items {
                let can_reply = page.can_reply && self.write.is_none();
                if ui
                    .push_id(&item.id, |ui| row(ui, svc, art, item, can_reply))
                    .inner
                {
                    self.draft.reply = Some((item.id.clone(), item.author.name.clone()));
                    self.draft.focus = true;
                    self.status = None;
                }
                ui.separator();
            }
            if page.next_cursor.is_some() && self.write.is_none() {
                ui.vertical_centered(|ui| {
                    if self.read.is_some() {
                        ui.spinner();
                    } else {
                        more = style::button(ui, tr("加载更多")).clicked();
                    }
                });
            }
        });
        if send {
            self.send(ui.ctx(), svc, source);
        } else if more {
            self.load(ui.ctx(), svc, source, true);
        }
    }
}

impl Draft {
    fn composer(
        &mut self,
        ui: &mut Ui,
        svc: Services<'_>,
        art: &mut Artwork,
        user: &Account,
        ready: bool,
    ) -> bool {
        let mut send = false;
        ui.horizontal_top(|ui| {
            avatar(ui, svc, art, user.avatar_url.as_deref());
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                let name = if user.display_name.is_empty() {
                    &user.account_id
                } else {
                    &user.display_name
                };
                ui.add(
                    Label::new(RichText::new(tr("以 {0} 公开发布").replace("{0}", name)).strong())
                        .truncate(),
                );
                if let Some((_, name)) = &self.reply {
                    let mut cancel = false;
                    ui.horizontal(|ui| {
                        cancel = style::small_button(ui, tr("取消回复")).clicked();
                        ui.add(Label::new(tr("回复 {0}").replace("{0}", name)).truncate());
                    });
                    if cancel {
                        self.reply = None;
                    }
                }
                egui::ScrollArea::vertical()
                    .id_salt("comment-editor")
                    .max_height(74.)
                    .show(ui, |ui| {
                        let edit = ui.add(
                            egui::TextEdit::multiline(&mut self.content)
                                .id_salt(("comment-draft", &user.account_id, &user.revision))
                                .desired_rows(2)
                                .desired_width(f32::INFINITY)
                                .hint_text(tr("写下你的评论…")),
                        );
                        if std::mem::take(&mut self.focus) {
                            edit.request_focus();
                        }
                    });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if !ui.is_enabled() {
                        "正在发送…"
                    } else if self.reply.is_some() {
                        "发送回复"
                    } else {
                        "发送评论"
                    };
                    send = style::primary_sized(
                        ui,
                        tr(label),
                        ready && valid_comment(&self.content),
                        egui::vec2(86., 28.),
                    )
                    .clicked();
                    let length = self.content.chars().count();
                    let count = format!("{length}/{MAX_CHARS}");
                    if length > MAX_CHARS {
                        ui.colored_label(ui.visuals().error_fg_color, count);
                    } else {
                        ui.weak(count);
                    }
                });
            });
        });
        send
    }
}

fn avatar(ui: &mut Ui, svc: Services<'_>, art: &mut Artwork, path: Option<&str>) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(36.), egui::Sense::hover());
    art.avatar(ui, rect, svc, path);
}

fn row(ui: &mut Ui, svc: Services<'_>, art: &mut Artwork, item: &Comment, can_reply: bool) -> bool {
    let mut reply = false;
    ui.horizontal_top(|ui| {
        avatar(ui, svc, art, item.author.avatar_url.as_deref());
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 5.;
            ui.add(Label::new(RichText::new(&item.author.name).strong()).truncate());
            ui.add(Label::new(&item.content).wrap());
            if let Some(quote) = &item.reply_to {
                egui::Frame::new()
                    .inner_margin(8)
                    .corner_radius(6)
                    .fill(style::sidebar(ui.visuals().dark_mode))
                    .show(ui, |ui| {
                        ui.add(
                            Label::new(
                                RichText::new(format!("{}  ·  {}", quote.name, quote.content))
                                    .weak(),
                            )
                            .wrap(),
                        );
                    });
            }
            ui.horizontal(|ui| {
                ui.weak(elapsed(item.time_ms));
                if item.like_count != 0 {
                    ui.weak(tr("{0} 赞").replace("{0}", &item.like_count.to_string()));
                }
                if can_reply {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        reply = style::link(ui, tr("回复")).clicked();
                    });
                }
            });
        });
    });
    reply
}

fn elapsed(time_ms: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let seconds = now.saturating_sub(time_ms / 1000);
    let (key, value) = match seconds {
        0..60 => return tr("刚刚").to_owned(),
        60..3600 => ("{0} 分钟前", seconds / 60),
        3600..86400 => ("{0} 小时前", seconds / 3600),
        _ => ("{0} 天前", seconds / 86400),
    };
    tr(key).replace("{0}", &value.to_string())
}
