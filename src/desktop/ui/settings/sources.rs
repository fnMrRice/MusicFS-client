use crate::{i18n::tr, ui::style};
mod accounts;
mod album;
mod anonymous;
mod api;
mod cd_roots;
mod directories;
pub(in crate::ui) use cd_roots::CdRootSetup;
mod local;
mod scans;
mod watch;

use super::Services;
use api::{list, name, text, Load};
use eframe::egui;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[cfg(test)]
#[path = "../../../../tests/native/source_action_rows.rs"]
mod action_row_tests;

fn action_row(
    ui: &mut egui::Ui,
    description: impl FnOnce(&mut egui::Ui),
    buttons: impl FnOnce(&mut egui::Ui),
) {
    ui.columns_const(|[info, actions]| {
        info.horizontal_wrapped(description);
        actions.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        actions.horizontal_wrapped(buttons);
    });
}

#[derive(Default)]
pub(super) struct Sources {
    providers: Load<Vec<Value>>,
    online: Load<Vec<Value>>,
    plugins: Load<Vec<Value>>,
    locals: HashMap<String, local::Local>,
    accounts: HashMap<String, accounts::Account>,
    searches: HashMap<String, anonymous::Search>,
    album: album::Order,
    directory_request: Option<String>,
    capability_revision: Option<u64>,
}

impl Sources {
    pub(super) fn open_search(&mut self, provider: &str, query: &str) {
        self.searches
            .entry(provider.into())
            .or_default()
            .restore(query);
    }
    pub(super) fn open_directory(&mut self, id: String) {
        self.directory_request = Some(id);
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, svc: Services<'_>, cd_plugin: Option<&str>) {
        let refresh = style::button(ui, tr("刷新音乐源")).clicked();
        self.providers.poll();
        self.online.poll();
        self.plugins.poll();
        let revision = svc.activity.revisions().capabilities;
        let idle = !self.providers.busy() && !self.online.busy() && !self.plugins.busy();
        let changed = idle
            && self
                .capability_revision
                .replace(revision)
                .is_some_and(|old| old != revision);
        for (key, path, load) in [
            ("providers", "/provider-instances", &mut self.providers),
            ("online", "/online-instances", &mut self.online),
            ("plugins", "/admin/plugins", &mut self.plugins),
        ] {
            let retry = ui.push_id(key, |ui| load.status(ui)).inner;
            if load.initial() || retry || refresh || changed {
                let server = svc.server.clone();
                load.start(ui, svc, async move { list(&server, path).await });
            }
        }
        let online = self.online.value.as_deref().unwrap_or_default();
        let providers = self.providers.value.as_deref().unwrap_or_default();
        let mut visible = HashSet::new();
        for instance in online.iter().filter(|v| is_source(v)) {
            let id = text(instance, "instanceId");
            visible.insert(id);
            ui.push_id(("online", id), |ui| {
                ui.heading(name(instance));
                if text(instance, "authentication") == "anonymous" {
                    ui.weak(tr("匿名访问公开内容，无需平台登录。"));
                    self.searches
                        .entry(id.into())
                        .or_default()
                        .show(ui, svc, instance);
                } else {
                    self.accounts
                        .entry(id.into())
                        .or_default()
                        .show(ui, svc, instance, refresh);
                }
                ui.separator();
            });
        }
        let plugins = self.plugins.value.as_deref().unwrap_or_default();
        for plugin in plugins.iter().filter(|p| is_directory_plugin(p)) {
            let kind = DirectoryKind::from_declaration(
                text(&plugin["plugin"], "id"),
                plugin["plugin"]["type"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str),
                cd_plugin,
            );
            for instance in plugin["instances"].as_array().into_iter().flatten() {
                let id = text(instance, "instanceId");
                if !visible.insert(id) {
                    continue;
                }
                let open = self.directory_request.as_deref() == Some(id);
                if open {
                    self.directory_request = None;
                }
                let provider = providers.iter().find(|p| text(p, "id") == id);
                ui.push_id(("local", id), |ui| {
                    let title = ui.heading(name(plugin));
                    if open {
                        title.scroll_to_me(Some(egui::Align::Min));
                    }
                    self.locals
                        .entry(id.into())
                        .or_default()
                        .show(ui, svc, instance, provider, open, refresh, kind);
                    ui.separator();
                });
            }
        }
        for provider in providers.iter().filter(|p| is_source(p)) {
            if visible.insert(text(provider, "id")) {
                ui.heading(name(provider));
                ui.weak(
                    if matches!(text(provider, "availability"), "available" | "online") {
                        tr("可用")
                    } else {
                        tr("暂不可用")
                    },
                );
                ui.separator();
            }
        }
        if visible.is_empty() && !self.providers.busy() && !self.online.busy() {
            ui.weak(tr("暂无音乐来源"));
        }
        self.album.show(ui, svc);
    }
}
fn is_source(v: &Value) -> bool {
    v.pointer("/plugin/type")
        .and_then(Value::as_array)
        .is_some_and(|types| types.iter().any(|t| t == "music-source"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DirectoryKind {
    Music,
    CdAlbum,
    Other,
}

impl DirectoryKind {
    pub(super) fn from_declaration<'a>(
        id: &str,
        types: impl Iterator<Item = &'a str>,
        cd_plugin: Option<&str>,
    ) -> Self {
        if !id.is_empty() && Some(id) == cd_plugin {
            return Self::CdAlbum;
        }
        let mut kind = Self::Other;
        for role in types {
            match role {
                // 内容插件的专用导入流程由对应的作品库负责。声明尚未加载时也要避免误发自动扫描。
                "content-type" => return Self::Other,
                "music-source" => kind = Self::Music,
                _ => {}
            }
        }
        kind
    }

    pub(super) fn prompt(self) -> &'static str {
        tr(match self {
            Self::CdAlbum => "请选择「本地文件读取」插件授权的可读目录或其子目录。",
            Self::Music => {
                "可从「本地文件读取」授权的本机目录或其他资源插件提供的远程位置选择音乐目录。"
            }
            Self::Other => "只能选择服务端允许访问的目录或其子目录。这里显示的是服务端的文件夹。",
        })
    }
}

fn is_directory_plugin(plugin: &Value) -> bool {
    plugin
        .pointer("/plugin/features")
        .and_then(Value::as_array)
        .is_some_and(|items| items.iter().any(|item| item == "directory-source"))
}
