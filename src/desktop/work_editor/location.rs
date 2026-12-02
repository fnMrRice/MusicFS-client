use crate::{
    browse::resource::Resource,
    i18n::tr,
    icons,
    ui::{style, Services},
};
use eframe::egui;
use musicfs_server_adapter::cd_album::{CdInspection, CdLocation};

pub(super) enum Change {
    Select(Option<CdLocation>),
    Inspect(CdInspection),
    Configure,
}

#[derive(Default)]
pub(super) struct Location {
    inspection: Resource<(String, CdInspection)>,
    pub selected: Option<CdLocation>,
    label: String,
    restore: Option<CdLocation>,
}

impl Location {
    pub fn new(restore: Option<CdLocation>) -> Self {
        Self {
            restore,
            ..Default::default()
        }
    }

    pub fn busy(&self) -> bool {
        self.inspection.busy() || !self.inspection.started && self.restore.is_some()
    }

    pub fn select(&mut self, ui: &egui::Ui, svc: Services<'_>, location: CdLocation, path: String) {
        if path.is_empty() {
            self.restore = Some(location.clone());
            self.selected = None;
        } else {
            self.restore = None;
            self.selected = Some(location.clone());
        }
        self.label = path.clone();
        self.inspection = Resource::default();
        let server = svc.server.clone();
        self.inspection.start(ui.ctx(), svc.runtime, async move {
            let label = if path.is_empty() {
                let sources = server.cd_sources().await?;
                let root = sources
                    .iter()
                    .find(|s| s.provider_instance_id == location.provider_instance_id)
                    .and_then(|s| s.roots.iter().find(|r| r.id == location.root_id))
                    .ok_or_else(|| tr("上次选择的目录当前不可用。").to_owned())?;
                if location.path == "." {
                    root.name.clone()
                } else {
                    format!("{} / {}", root.name, location.path)
                }
            } else {
                path
            };
            Ok((label, server.inspect_cd(&location).await?))
        });
    }

    pub fn show(&mut self, ui: &mut egui::Ui, svc: Services<'_>) -> Option<Change> {
        let mut change = None;
        if !self.inspection.started {
            if let Some(location) = self.restore.take() {
                self.select(ui, svc, location, String::new());
            }
        }
        if self.inspection.poll() {
            if let Some((label, found)) = self.inspection.value.take() {
                if let Some(location) = self.restore.take() {
                    self.selected = Some(location);
                }
                self.label = label;
                change = Some(Change::Inspect(found));
            }
        }
        ui.horizontal_wrapped(|ui| {
            let (icon, _) = ui.allocate_exact_size(egui::Vec2::splat(18.), egui::Sense::hover());
            icons::paint(ui, "folder", icon, style::muted(ui.visuals().dark_mode));
            ui.label(egui::RichText::new(tr("专辑目录")).font(style::bold(ui, 15.)));
            if style::button(ui, tr("选择目录")).clicked() {
                change = Some(Change::Configure);
            }
        });
        if self.selected.is_some() {
            ui.horizontal_wrapped(|ui| {
                if !self.label.is_empty() {
                    ui.label(&self.label);
                }
                if icons::button(ui, "close", tr("清除目录"), 24., 14.).clicked() {
                    *self = Self::default();
                    change = Some(Change::Select(None));
                }
            });
        }
        if self.inspection.status(ui, tr("正在读取目录…")) {
            if let Some(location) = self.selected.clone().or_else(|| self.restore.clone()) {
                self.select(ui, svc, location, self.label.clone());
            }
        }
        change
    }
}
