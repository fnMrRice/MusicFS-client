mod dialog;

use super::{
    api::{decode, get, list, path_id, text, Load},
    directories::{Config, Editor, Event},
    is_directory_plugin, Services,
};
use crate::{i18n::tr, ui::style};
use eframe::egui;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SourcePlugin {
    instances: Vec<Instance>,
    runtime: Runtime,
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

fn cd_instances(plugins: Vec<Value>, owner: &str) -> Result<Vec<Instance>, String> {
    // 只解析当前作品类型声明的目录插件。其他插件的运行时结构可以不同。
    let mut owners = plugins
        .into_iter()
        .filter(|p| !owner.trim().is_empty() && text(&p["plugin"], "id") == owner);
    let selected = owners
        .next()
        .filter(|plugin| is_directory_plugin(plugin) && owners.next().is_none())
        .ok_or_else(|| tr("服务端没有提供 CD 专辑插件。").to_owned())?;
    let plugin: SourcePlugin = decode(selected)?;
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

pub(in crate::ui) struct CdRootSetup {
    plugin_id: String,
    pub(in crate::ui) confirmed: Option<(musicfs_server_adapter::cd_album::CdLocation, String)>,
    sources: Load<Vec<Instance>>,
    config: Load<Config>,
    selected: Option<usize>,
    editor: Option<Editor>,
}

impl CdRootSetup {
    pub(in crate::ui) fn new(plugin_id: String) -> Self {
        Self {
            plugin_id,
            confirmed: None,
            sources: Load::default(),
            config: Load::default(),
            selected: None,
            editor: None,
        }
    }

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
        }
        self.dialog(ui.ctx(), svc)
    }

    fn pick_instance(&mut self, ui: &mut egui::Ui, svc: Services<'_>) {
        if self.sources.status(ui) || self.sources.initial() {
            let server = svc.server.clone();
            let owner = self.plugin_id.clone();
            self.sources.start(ui, svc, async move {
                cd_instances(list(&server, "/admin/plugins").await?, &owner)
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
    }
}

#[cfg(test)]
#[path = "../../../../../tests/native/cd_root_setup.rs"]
mod panel_tests;

#[cfg(test)]
mod tests {
    use super::*;
    const OWNER: &str = "fixture.albums";

    #[test]
    fn cd_setup_lists_only_the_selected_plugin_instances_even_when_disabled() {
        let items = serde_json::json!([
            {"plugin":{"id":"fixture.codec"}},
            {"plugin":{"id":"musicfs.plugin.content.cd_album","features":["directory-source"]},"runtime":{"permission":{}},"instances":[{"instanceId":"local","name":"Music","runtimeState":"ready"}]},
            {"plugin":{"id":OWNER,"features":["directory-source"]},"runtime":{"permission":{
                "resource.file.read":{"granted":true,"scope":[]},"resource.directory.list":{"granted":true,"scope":[]}
            }},"configuredEnabled":true,"instances":[
                {"instanceId":"cd-a","name":"Discs A","runtimeState":"pending_configuration"},{"instanceId":"cd-b","name":"Discs B","runtimeState":"disabled"}]}
        ]);
        let sources = cd_instances(serde_json::from_value(items).unwrap(), OWNER).unwrap();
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
            cd_instances(serde_json::from_value(items).unwrap(), OWNER)
                .err()
                .unwrap()
        }
        assert_eq!(
            error(serde_json::json!([])),
            tr("服务端没有提供 CD 专辑插件。")
        );
        let mut items = serde_json::json!([{
            "plugin":{"id":OWNER,"features":["directory-source"]},"runtime":{"permission":{"resource.file.read":{"granted":true}}},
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

    #[test]
    fn directory_picker_requires_one_unambiguous_owner_with_the_directory_feature() {
        let mut plugin = serde_json::json!({"plugin":{"id":OWNER},"runtime":{"permission":{
            "resource.file.read":{"granted":true},"resource.directory.list":{"granted":true}
        }},"instances":[{"instanceId":"disc","name":"CD","runtimeState":"ready"}]});
        assert!(cd_instances(vec![plugin.clone()], OWNER).is_err());
        plugin["plugin"]["features"] = serde_json::json!(["directory-source"]);
        assert!(cd_instances(vec![plugin.clone()], "").is_err());
        assert!(cd_instances(vec![plugin.clone(), plugin], OWNER).is_err());
    }
}
