use super::Services;
use crate::ui::style;
use crate::{
    i18n::{language_tags, tr},
    task::Task,
};
use eframe::egui;
use musicfs_server_adapter::online_playlists::PluginIdentity;
use serde::Deserialize;

#[derive(Deserialize)]
struct Root {
    id: String,
    name: String,
}
#[derive(Deserialize)]
struct Provider {
    id: String,
    name: String,
    plugin: Option<PluginIdentity>,
    #[serde(default)]
    roots: Option<Vec<Root>>,
}
impl Provider {
    fn label(&self) -> &str {
        let Some(plugin) = &self.plugin else {
            return if self.name.is_empty() || self.name == self.id {
                tr("未知来源")
            } else {
                &self.name
            };
        };
        plugin.label(language_tags())
    }
}
#[derive(Default)]
pub struct Providers {
    items: Vec<Provider>,
    task: Option<Task<Vec<Provider>>>,
    started: bool,
    error: Option<String>,
}
impl Providers {
    pub fn root_label(&self, provider: &str, root: &str) -> Option<&str> {
        self.items
            .iter()
            .find(|p| p.id == provider)?
            .roots
            .as_ref()?
            .iter()
            .find(|r| r.id == root)
            .map(|r| r.name.as_str())
    }
    pub fn sync(&mut self, ui: &egui::Ui, svc: Services<'_>) {
        if let Some(result) = self.task.as_mut().and_then(Task::poll) {
            self.task = None;
            match result {
                Ok(items) => self.items = items,
                Err(e) => self.error = Some(e),
            }
        }
        if !self.started {
            self.started = true;
            let server = svc.server.clone();
            self.task = Some(Task::spawn(svc.runtime, ui.ctx(), async move {
                #[derive(Deserialize)]
                struct Page {
                    items: Vec<Provider>,
                }
                let value = server
                    .settings_json("GET", "/provider-instances", None, &[])
                    .await?;
                serde_json::from_value::<Page>(value)
                    .map(|p| p.items)
                    .map_err(|_| "Invalid provider list.".into())
            }));
        }
    }
    pub fn label(&self, id: &str) -> &str {
        self.items
            .iter()
            .find(|p| p.id == id)
            .map_or(tr("未知来源"), Provider::label)
    }
    pub fn refresh(&mut self) {
        self.started = false;
        self.error = None;
    }
    pub fn status(&mut self, ui: &mut egui::Ui) {
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
            if style::button(ui, tr("重试")).clicked() {
                self.started = false;
                self.error = None;
            }
        }
    }
}
