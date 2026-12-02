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

    pub(super) fn show(&mut self, ui: &mut egui::Ui, svc: Services<'_>) {
        let refresh = style::button(ui, tr("刷新音乐源")).clicked();
        for (key, path, load) in [
            ("providers", "/provider-instances", &mut self.providers),
            ("online", "/online-instances", &mut self.online),
            ("plugins", "/admin/plugins", &mut self.plugins),
        ] {
            load.poll();
            let retry = ui.push_id(key, |ui| load.status(ui)).inner;
            if load.initial() || retry || refresh {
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
                    self.locals.entry(id.into()).or_default().show(
                        ui,
                        svc,
                        instance,
                        provider,
                        open,
                        refresh,
                        text(&plugin["plugin"], "id"),
                    );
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

pub(super) const CD_ALBUM_PLUGIN: &str = "musicfs.plugin.content.cd_album";
pub(super) const LOCAL_MUSIC_PLUGIN: &str = "musicfs.plugin.source.localfiles";

pub(super) fn directory_prompt(plugin_id: &str) -> &'static str {
    tr(match plugin_id {
        CD_ALBUM_PLUGIN => "请选择「本地文件读取」插件授权的可读目录或其子目录。",
        LOCAL_MUSIC_PLUGIN => "可从「本地文件读取」授权的本机目录或其他资源插件提供的远程位置选择音乐目录。",
        _ => "只能选择服务端允许访问的目录或其子目录。这里显示的是服务端的文件夹。",
    })
}

fn is_directory_plugin(plugin: &Value) -> bool {
    plugin
        .pointer("/plugin/features")
        .and_then(Value::as_array)
        .is_some_and(|items| items.iter().any(|item| item == "directory-source"))
}
