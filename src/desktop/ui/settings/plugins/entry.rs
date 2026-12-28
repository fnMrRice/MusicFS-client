use super::catalog::{localized, purpose, Instance, Online, Plugin};
use crate::{i18n::tr, ui::style};
use eframe::egui;
use std::collections::BTreeSet;

pub(super) enum Command {
    Configure,
    Directory(String),
    Switch {
        instance: Option<String>,
        enabled: bool,
    },
}

pub(super) fn show(
    ui: &mut egui::Ui,
    plugin: &Plugin,
    online: Option<&Online>,
    expanded: &mut bool,
    writable: bool,
    cd_plugin: Option<&str>,
) -> Option<Command> {
    let mut result = None;
    let directory_source = plugin
        .plugin
        .features
        .iter()
        .any(|feature| feature == "directory-source");
    ui.group(|ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            let arrow = if *expanded { "▾" } else { "▸" };
            if style::selectable(ui, *expanded, format!("{arrow}  {}", plugin.name())).clicked() {
                *expanded = !*expanded;
            }
            if let Some(storage) = &plugin.storage {
                ui.label(tr(if storage.selected {
                    "当前使用"
                } else {
                    "已启用，未选用"
                }));
                if storage.configuration_error.as_deref() == Some("INVALID_CONFIGURATION") {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        tr("数据库配置无效，请检查插件配置文件"),
                    );
                }
            }
            if let Some(count) = plugin
                .display_count
                .as_ref()
                .filter(|c| !c.unit.trim().is_empty())
            {
                ui.weak(format!(
                    "{} {}",
                    count.value,
                    localized(&count.unit, &count.localized_units)
                ));
            }
            if plugin.version.trim().is_empty() {
                ui.weak(tr("未知版本"));
            } else {
                ui.weak(tr("版本：{0}").replace("{0}", &plugin.version));
            }
            if plugin.settings_available && style::button(ui, tr("配置")).clicked() {
                result = Some(Command::Configure);
            }
        });
        if !*expanded {
            return;
        }
        ui.separator();
        let purposes = plugin.purposes();
        row(
            ui,
            tr("用途"),
            purposes
                .iter()
                .map(|v| tr(purpose(v)))
                .collect::<Vec<_>>()
                .join(" · "),
        );
        row(ui, tr("插件 ID"), &plugin.plugin.id);
        let description = musicfs_server_adapter::online_playlists::PluginIdentity::localized(
            &plugin.plugin.description,
            crate::i18n::language_tags(),
        );
        if !description.is_empty() {
            ui.label(description);
        }
        for missing in &plugin.missing_permissions {
            row(ui, tr("缺少权限"), &missing.permission);
            if !missing.providers.is_empty() {
                row(ui, tr("提供此权限的插件"), missing.providers.join(" · "));
            }
        }
        if purposes.contains("resource-acquisition") {
            if let Some(reader) = &plugin.builtin {
                if let Some(protocols) = &reader.capabilities {
                    row(ui, tr("支持的协议"), protocols.join(" · "));
                }
                if plugin.plugin.id == "musicfs.resource.local" {
                    ui.label(tr("可读目录"));
                    for id in &reader.location_ids {
                        ui.monospace(id);
                    }
                    ui.weak(tr("在「配置」中查看和修改可读目录与可写目录。"));
                } else {
                    ui.label(tr("资源位置"));
                    if reader.location_ids.is_empty() {
                        ui.weak(tr("尚未配置资源位置"));
                    }
                    for id in &reader.location_ids {
                        ui.monospace(format!("resource://{id}"));
                    }
                    ui.weak(tr(
                        "在对应读取插件 YAML 的 locations 中配置此插件可读取的位置。",
                    ));
                }
            }
        }
        if purposes.contains("scraper") {
            let fields: BTreeSet<_> = plugin
                .builtin
                .iter()
                .flat_map(|v| v.capabilities.iter().flatten())
                .chain(
                    plugin
                        .instances
                        .iter()
                        .filter(|v| v.role == "scraper")
                        .flat_map(|v| v.capabilities.iter().flatten()),
                )
                .map(|v| tr(field_name(v)))
                .collect();
            if !fields.is_empty() {
                row(
                    ui,
                    tr("支持刮削的内容"),
                    fields.into_iter().collect::<Vec<_>>().join(" · "),
                );
            }
        }
        if plugin.required {
            ui.strong(tr("必需"));
        }
        row(ui, tr("运行方式"), mode(&plugin.plugin.execution));
        if infrastructure(ui, plugin) {
            return;
        }
        let switchable = writable && plugin.state_mutable && !plugin.required;
        if switchable && switch(ui, plugin.configured_enabled, tr("插件开关")) {
            result = Some(Command::Switch {
                instance: None,
                enabled: !plugin.configured_enabled,
            });
        }
        ui.strong(tr("插件实例"));
        if plugin.instances.is_empty() {
            ui.weak(tr("暂无插件实例。"));
        }
        for instance in &plugin.instances {
            ui.push_id(&instance.instance_id, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(instance_name(plugin, instance, online));
                    ui.label(tr(state(&instance.runtime_state)));
                });
                if instance.reason.as_deref() == Some("RESTART_REQUIRED") {
                    ui.weak(tr("等待重启后停用。"));
                }
                if instance.runtime_state == "pending_configuration" {
                    ui.weak(if directory_source {
                        super::super::sources::DirectoryKind::from_declaration(
                            &plugin.plugin.id,
                            plugin.plugin.types.iter().map(String::as_str),
                            cd_plugin,
                        )
                        .prompt()
                    } else if plugin.plugin.id == "musicfs.plugin.decoder.ffmpeg" {
                        tr("请在服务端配置可用的 FFmpeg 和 ffprobe 路径。")
                    } else {
                        tr("请在服务端完成插件配置。")
                    });
                }
                if directory_source && style::link(ui, tr("管理音乐目录")).clicked() {
                    result = Some(Command::Directory(instance.instance_id.clone()));
                }
                if switchable && switch(ui, instance.configured_enabled, tr("实例开关")) {
                    result = Some(Command::Switch {
                        instance: Some(instance.instance_id.clone()),
                        enabled: !instance.configured_enabled,
                    });
                }
            });
        }
    });
    result
}

fn switch(ui: &mut egui::Ui, configured: bool, label: &str) -> bool {
    let mut value = configured;
    style::checkbox(ui, &mut value, label).changed()
}

fn instance_name(plugin: &Plugin, instance: &Instance, online: Option<&Online>) -> String {
    let name = plugin.name();
    if plugin.supports_multiple_instances {
        let account = instance
            .account_name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                let item = online?.items.iter().find(|o| {
                    o.instance_id == instance.instance_id
                        && o.account_id.as_ref().is_some_and(|s| !s.is_empty())
                })?;
                item.name.as_deref().map(str::trim).filter(|s| {
                    !s.is_empty()
                        && *s != name
                        && *s != instance.instance_id
                        && !plugin.plugin.name.values().any(|name| name == *s)
                })
            });
        if let Some(account) = account {
            return format!("{name} · {account}");
        }
    }
    name.to_owned()
}

fn row(ui: &mut egui::Ui, label: &str, value: impl Into<String>) {
    ui.horizontal_wrapped(|ui| {
        ui.weak(label);
        ui.label(value.into());
    });
}

fn infrastructure(ui: &mut egui::Ui, plugin: &Plugin) -> bool {
    if let Some(v) = &plugin.builtin {
        if !plugin.purposes().contains("resource-acquisition") {
            row(
                ui,
                tr("业务配置"),
                tr(if v.configured {
                    "已配置"
                } else {
                    "未配置"
                }),
            );
        }
    }
    if let Some(v) = &plugin.storage {
        ui.weak(tr(
            "数据库为服务端必需组件，不能停用。后端由服务端启动配置选择，修改后需重启服务端。",
        ));
        row(ui, tr("数据库后端"), &v.backend);
        if v.selected {
            row(ui, tr("健康状态"), tr(state(&v.runtime_state)));
        }
    }
    plugin.builtin.is_some() || plugin.storage.is_some()
}

fn mode(value: &str) -> &str {
    tr(match value {
        "native" => "原生执行",
        "sandbox" => "沙箱执行",
        _ => "未知",
    })
}

fn state(value: &str) -> &str {
    match value {
        "ready" => "可用",
        "disabled" => "已禁用",
        "pending_configuration" => "待配置",
        "starting" => "正在启动",
        "draining" => "正在停止",
        "failed" => "启动或运行失败",
        "unavailable" => "不可用",
        "unknown" => "未知",
        _ => "暂不可用",
    }
}

fn field_name(value: &str) -> &str {
    match value {
        "lyrics" => "歌词",
        "artwork" => "专辑封面",
        "albumDetails" => "专辑详情",
        "albumTracks" => "专辑曲目",
        "artistDetails" => "歌手资料",
        "artistImage" => "歌手图像",
        "recordingIdentity" => "录音识别",
        "trackDetails" => "曲目资料",
        "workDetails" => "作品资料",
        other => other,
    }
}
