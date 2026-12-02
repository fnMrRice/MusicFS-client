use super::{
    api::{get, list, path_id, Load},
    directories::{Config, Editor, Event},
    Services, CD_ALBUM_PLUGIN,
};
use crate::{i18n::tr, ui::style};
use eframe::egui;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SourcePlugin {
    plugin: PluginIdentity,
    instances: Vec<Instance>,
    runtime: Runtime,
}

#[derive(Deserialize)]
struct PluginIdentity {
    id: String,
}

#[derive(Deserialize)]
struct Runtime {
    permission: BTreeMap<String, Grant>,
}

#[derive(Deserialize)]
struct Grant {
    granted: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Instance {
    instance_id: String,
    name: String,
    runtime_state: String,
}

fn cd_instances(plugins: Vec<SourcePlugin>) -> Result<Vec<Instance>, String> {
    let plugin = plugins
        .into_iter()
        .find(|p| p.plugin.id == CD_ALBUM_PLUGIN)
        .ok_or_else(|| tr("服务端没有提供 CD 专辑插件。").to_owned())?;
    if plugin.instances.is_empty() {
        return Err(tr("CD 专辑插件没有配置抓轨实例。").to_owned());
    }
    let permissions = &plugin.runtime.permission;
    if !["resource.file.read", "resource.directory.list"]
        .iter()
        .all(|key| permissions.get(*key).is_some_and(|grant| grant.granted))
    {
        return Err(tr(
            "CD 抓轨缺少文件读取或目录列表权限，请在插件管理中检查「本地文件读取」的状态。",
        )
        .to_owned());
    }
    Ok(plugin.instances)
}

#[derive(Default)]
pub(in crate::ui) struct CdRootSetup {
    sources: Load<Vec<Instance>>,
    config: Load<Config>,
    selected: Option<usize>,
    editor: Option<Editor>,
}

impl CdRootSetup {
    pub(in crate::ui) fn show(&mut self, ui: &mut egui::Ui, svc: Services<'_>) -> bool {
        if self.sources.poll()
            && self
                .sources
                .value
                .as_ref()
                .is_some_and(|items| items.len() == 1)
        {
            self.selected = Some(0);
        }
        let selected = self
            .selected
            .and_then(|i| self.sources.value.as_ref()?.get(i));
        if let Some(instance) = selected {
            if self.config.poll() {
                if let Some(config) = self.config.value.take() {
                    self.editor = Some(Editor::cd_draft(
                        config,
                        instance.runtime_state != "disabled",
                    ));
                }
            }
            if let Some(editor) = &mut self.editor {
                return match editor.show(ui, svc, &instance.instance_id, CD_ALBUM_PLUGIN) {
                    Some(Event::Close | Event::Saved(_)) => true,
                    Some(Event::Reload) => {
                        self.editor = None;
                        self.config = Load::default();
                        ui.ctx().request_repaint();
                        false
                    }
                    None => false,
                };
            }
        }
        let mut close = false;
        egui::Window::new(tr("设置抓轨目录"))
            .collapsible(false)
            .show(ui.ctx(), |ui| {
                if self.sources.status(ui) || self.sources.initial() {
                    let server = svc.server.clone();
                    self.sources.start(ui, svc, async move {
                        cd_instances(list(&server, "/admin/plugins").await?)
                    });
                }
                if let Some(instances) = &self.sources.value {
                    if let Some(instance) = self.selected.and_then(|i| instances.get(i)) {
                        if self.config.status(ui) || self.config.initial() {
                            let path = format!(
                                "/admin/plugin-instances/{}/configuration",
                                path_id(&instance.instance_id)
                            );
                            let server = svc.server.clone();
                            self.config
                                .start(ui, svc, async move { get(&server, &path).await });
                        }
                        if instances.len() > 1
                            && !self.config.busy()
                            && style::button(ui, tr("选择其他实例")).clicked()
                        {
                            self.config = Load::default();
                            self.selected = None;
                        }
                    } else {
                        for (index, instance) in instances.iter().enumerate() {
                            let mut label = format!("{} · {}", instance.name, instance.instance_id);
                            if instance.runtime_state == "disabled" {
                                label.push_str(&format!(" · {}", tr("已禁用")));
                            }
                            if style::button(ui, &label).clicked() {
                                self.selected = Some(index);
                            }
                        }
                    }
                }
                close = style::button(ui, tr("返回")).clicked();
            });
        close
    }
}

#[cfg(test)]
#[path = "../../../../../tests/native/cd_root_setup.rs"]
mod panel_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cd_setup_lists_only_the_selected_plugin_instances_even_when_disabled() {
        let items = serde_json::json!([
            {"plugin":{"id":"musicfs.plugin.source.localfiles"},"runtime":{"permission":{}},"configuredEnabled":true,"instances":[{"instanceId":"local","name":"Music","runtimeState":"ready"}]},
            {"plugin":{"id":CD_ALBUM_PLUGIN},"runtime":{"permission":{
                "resource.file.read":{"granted":true,"scope":[]},"resource.directory.list":{"granted":true,"scope":[]}
            }},"configuredEnabled":true,"instances":[
                {"instanceId":"cd-a","name":"Discs A","runtimeState":"pending_configuration"},{"instanceId":"cd-b","name":"Discs B","runtimeState":"disabled"}]}
        ]);
        let sources = cd_instances(serde_json::from_value(items).unwrap()).unwrap();
        assert_eq!(
            sources
                .iter()
                .map(|s| s.instance_id.as_str())
                .collect::<Vec<_>>(),
            ["cd-a", "cd-b"]
        );
        assert_eq!(sources[0].runtime_state, "pending_configuration");
        assert_eq!(sources[1].runtime_state, "disabled");
    }

    #[test]
    fn distinguishes_missing_plugin_instance_and_reader_permissions() {
        fn error(items: serde_json::Value) -> String {
            cd_instances(serde_json::from_value(items).unwrap())
                .err()
                .unwrap()
        }
        assert_eq!(
            error(serde_json::json!([])),
            tr("服务端没有提供 CD 专辑插件。")
        );
        let mut items = serde_json::json!([{
            "plugin":{"id":CD_ALBUM_PLUGIN},"runtime":{"permission":{"resource.file.read":{"granted":true}}},
            "configuredEnabled":true,"instances":[]
        }]);
        assert_eq!(error(items.clone()), tr("CD 专辑插件没有配置抓轨实例。"));
        items[0]["instances"] =
            serde_json::json!([{"instanceId":"cd","name":"Discs","runtimeState":"disabled"}]);
        assert_eq!(
            error(items),
            tr("CD 抓轨缺少文件读取或目录列表权限，请在插件管理中检查「本地文件读取」的状态。")
        );
    }
}
