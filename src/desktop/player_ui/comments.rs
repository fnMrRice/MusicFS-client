mod search;
mod view;

#[cfg(test)]
#[path = "../../../tests/native/comments.rs"]
mod tests;

use crate::{
    i18n::tr,
    task::Task,
    ui::{style, Artwork, Services},
};
use eframe::egui::{self, Context};
use musicfs_server_adapter::comments::{Page, Sort, Source};
use search::Search;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Panel {
    pub(super) open: bool,
    track: Option<String>,
    sources: Vec<Target>,
    search: Search,
    selected: usize,
    directory: Option<Task<Vec<Source>>>,
    directory_failed: bool,
    thread: Thread,
}

struct Target {
    source: Source,
    // 已关联的版本沿用正在播放的标题，手选的版本需单独显示目标曲目。
    title: Option<String>,
}

#[derive(Default)]
struct Thread {
    sort: Sort,
    loaded_sort: Sort,
    page: Option<Page>,
    read: Option<Task<Page>>,
    write: Option<Task<()>>,
    loading_more: bool,
    load_error: Option<&'static str>,
    status: Option<&'static str>,
    draft: Draft,
    reset_scroll: bool,
}

#[derive(Default)]
struct Draft {
    content: String,
    reply: Option<(String, String)>,
    focus: bool,
}

impl Panel {
    fn discover(&mut self, ctx: &Context, svc: Services<'_>, track: Option<String>) {
        // 切歌或重新选择来源后，旧请求的接收端一并释放，旧草稿不能带到另一首歌。
        *self = Self {
            open: true,
            track: track.clone(),
            ..Self::default()
        };
        if let Some(track) = track {
            self.search.discover(ctx, svc);
            let server = svc.server.clone();
            self.directory = Some(Task::spawn(svc.runtime, ctx, async move {
                server.comment_sources(&track).await
            }));
        }
    }

    fn select(&mut self, ctx: &Context, svc: Services<'_>, index: usize) {
        self.selected = index;
        self.thread = Thread {
            sort: self.thread.sort,
            ..Thread::default()
        };
        self.thread
            .load(ctx, svc, &self.sources[index].source, false);
    }

    pub(super) fn show(
        &mut self,
        ctx: &Context,
        svc: Services<'_>,
        art: &mut Artwork,
        track: Option<String>,
        title: &str,
    ) {
        if self.track != track {
            self.discover(ctx, svc, track);
        }
        if let Some(result) = self.directory.as_mut().and_then(Task::poll) {
            self.directory = None;
            match result {
                Ok(sources) => {
                    self.sources = sources
                        .into_iter()
                        .map(|source| Target {
                            source,
                            title: None,
                        })
                        .collect();
                    if !self.sources.is_empty() {
                        self.select(ctx, svc, 0);
                    }
                }
                Err(_) => self.directory_failed = true,
            }
        }
        if self.directory.is_none() {
            self.search.poll(&self.sources);
        }
        if let Some(target) = self.sources.get(self.selected) {
            self.thread.poll(ctx, svc, &target.source);
        }
        let screen = ctx.screen_rect();
        let height = (screen.height() - 194.).clamp(280., 640.);
        let mut open = self.open;
        egui::Window::new(tr("歌曲评论"))
            .id(egui::Id::new("track-comments"))
            .default_pos(egui::pos2(
                screen.right() - 582.,
                screen.bottom() - height - 166.,
            ))
            .default_size([540., height])
            .min_size([365., 280.])
            .max_height((screen.height() - 80.).max(280.))
            .collapsible(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 7.;
                if self.track.is_none() {
                    ui.weak(tr("等待播放"));
                    return;
                }
                if self.search_view(ui, svc, title) {
                    return;
                }
                if self.directory.is_some() {
                    ui.spinner();
                } else if self.sources.is_empty() {
                    ui.weak(tr(if self.directory_failed {
                        "未能加载评论来源"
                    } else {
                        "这首歌暂无可用的评论区"
                    }));
                    if style::button(ui, tr("刷新")).clicked() {
                        self.discover(ctx, svc, self.track.clone());
                    }
                } else {
                    self.content(ui, svc, art);
                }
            });
        if !open {
            *self = Self::default();
        }
    }
}

impl Thread {
    fn load(&mut self, ctx: &Context, svc: Services<'_>, source: &Source, more: bool) {
        self.load_error = None;
        self.loading_more = more;
        if source.availability != "available" {
            self.load_error = Some(if source.availability == "loginRequired" {
                "请在设置中登录此音乐来源"
            } else {
                "评论来源暂不可用"
            });
            return;
        }
        let cursor = if more {
            self.page.as_ref().and_then(|page| page.next_cursor.clone())
        } else {
            None
        };
        let (server, source, sort) = (svc.server.clone(), source.clone(), self.sort);
        self.read = Some(Task::spawn(svc.runtime, ctx, async move {
            server
                .track_comments(&source, sort, cursor.as_deref())
                .await
        }));
    }

    fn send(&mut self, ctx: &Context, svc: Services<'_>, source: &Source) {
        let Some(page) = &self.page else { return };
        let Some(account) = page.account.clone() else {
            return;
        };
        let reply = self.draft.reply.as_ref().map(|(id, _)| id.clone());
        if self.read.is_some()
            || self.write.is_some()
            || !(if reply.is_some() {
                page.can_reply
            } else {
                page.can_post
            })
        {
            return;
        }
        let content = self.draft.content.clone();
        let (server, source) = (svc.server.clone(), source.clone());
        self.status = None;
        self.write = Some(Task::spawn(svc.runtime, ctx, async move {
            server
                .post_track_comment(&source, &account, &content, reply.as_deref())
                .await
        }));
    }

    fn poll(&mut self, ctx: &Context, svc: Services<'_>, source: &Source) {
        if let Some(result) = self.write.as_mut().and_then(Task::poll) {
            self.write = None;
            match result {
                Ok(()) => {
                    *self = Self {
                        sort: Sort::Latest,
                        status: Some("评论已发送"),
                        ..Self::default()
                    };
                    self.load(ctx, svc, source, false);
                }
                Err(error) if account_changed(&error) => self.reject_stale_account(),
                Err(error) if error.contains("RISK_CONTROL") => {
                    self.status = Some("平台要求额外验证，请前往官方客户端");
                }
                Err(error) if error.contains("ACCESS_DENIED") || error.contains("RATE_LIMIT") => {
                    self.status = Some("平台暂时拒绝发送，请稍后再试");
                }
                Err(_) => self.status = Some("未确认发送结果，请先查看最新评论"),
            }
        }
        if let Some(result) = self.read.as_mut().and_then(Task::poll) {
            self.read = None;
            match result {
                Ok(page) => self.receive(page),
                Err(error) if account_changed(&error) => self.reject_stale_account(),
                Err(_) => {
                    self.sort = self.loaded_sort;
                    self.load_error = Some("未能加载评论");
                }
            }
        }
    }

    fn reject_stale_account(&mut self) {
        *self = Self {
            load_error: Some("账号已变化，请刷新评论区"),
            ..Self::default()
        };
    }

    fn receive(&mut self, mut page: Page) {
        if let Some(current) = &mut self.page {
            if current.identity() != page.identity() {
                self.reject_stale_account();
                return;
            }
            if self.loading_more {
                let mut items = std::mem::take(&mut current.items);
                let mut seen: HashSet<_> = items.iter().map(|item| item.id.clone()).collect();
                items.extend(
                    page.items
                        .into_iter()
                        .filter(|item| seen.insert(item.id.clone())),
                );
                page.items = items;
            }
        }
        self.reset_scroll = !self.loading_more;
        self.loaded_sort = self.sort;
        self.page = Some(page);
    }
}

fn account_changed(error: &str) -> bool {
    error.contains("RESOURCE_CHANGED") || error.contains("PLATFORM_AUTH_REQUIRED")
}
