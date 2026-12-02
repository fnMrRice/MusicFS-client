use super::{
    api::{get, list, path_id, Load},
    directories::{Config, Editor, Event},
    Services, CD_ALBUM_PLUGIN,
};
use crate::{i18n::tr, ui::style};
use eframe::egui;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SourcePlugin {
    plugin: PluginIdentity,
    configured_enabled: bool,
    instances: Vec<Instance>,
}

#[derive(Deserialize)]
struct PluginIdentity {
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Instance {
    instance_id: String,
    name: String,
    configured_enabled: bool,
}

fn cd_instances(plugins: Vec<SourcePlugin>) -> Vec<Instance> {
    let Some(plugin) = plugins.into_iter().find(|p| p.plugin.id == CD_ALBUM_PLUGIN) else {
        return Vec::new();
    };
    plugin
        .instances
        .into_iter()
        .map(|mut instance| {
            instance.configured_enabled &= plugin.configured_enabled;
            instance
        })
        .collect()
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
                    self.editor = Some(Editor::cd_draft(config, instance.configured_enabled));
                }
            }
            if let Some(editor) = &mut self.editor {
                return match editor.show(ui, svc, &instance.instance_id, false) {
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
                        Ok(cd_instances(list(&server, "/admin/plugins").await?))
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
                    } else if instances.is_empty() {
                        ui.label(tr("请在服务端启用 CD 专辑插件的抓轨来源。"));
                    } else {
                        for (index, instance) in instances.iter().enumerate() {
                            let mut label = format!("{} · {}", instance.name, instance.instance_id);
                            if !instance.configured_enabled {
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
            {"plugin":{"id":"musicfs.plugin.source.localfiles"},"configuredEnabled":true,"instances":[{"instanceId":"local","name":"Music","configuredEnabled":true}]},
            {"plugin":{"id":CD_ALBUM_PLUGIN},"configuredEnabled":true,"instances":[
                {"instanceId":"cd-a","name":"Discs A","configuredEnabled":true},{"instanceId":"cd-b","name":"Discs B","configuredEnabled":false}]}
        ]);
        let sources = cd_instances(serde_json::from_value(items.clone()).unwrap());
        assert_eq!(
            sources
                .iter()
                .map(|s| s.instance_id.as_str())
                .collect::<Vec<_>>(),
            ["cd-a", "cd-b"]
        );
        assert!(sources[0].configured_enabled);
        assert!(!sources[1].configured_enabled);
        let mut off = items;
        off[1]["configuredEnabled"] = false.into();
        assert!(cd_instances(serde_json::from_value(off).unwrap())
            .iter()
            .all(|s| !s.configured_enabled));
    }
}
