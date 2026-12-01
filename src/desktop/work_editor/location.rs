use crate::{
    browse::resource::Resource,
    i18n::tr,
    icons,
    ui::{style, Services},
};
use eframe::egui;
use musicfs_server_adapter::cd_album::{CdDirectories, CdInspection, CdLocation, CdSource};

pub(super) enum Change {
    Select(Option<CdLocation>),
    Unavailable,
    Inspect(CdInspection),
    Configure,
}

#[derive(Default)]
pub(super) struct Location {
    sources: Resource<Vec<CdSource>>,
    listing: Resource<CdDirectories>,
    inspection: Resource<CdInspection>,
    pub selected: Option<CdLocation>,
    cursor: Option<CdLocation>,
    restore: Option<CdLocation>,
    restoring: bool,
    picking: bool,
}

impl Location {
    pub fn new(restore: Option<CdLocation>) -> Self {
        Self {
            restore,
            ..Default::default()
        }
    }
    pub fn busy(&self) -> bool {
        self.inspection.busy()
            || self.restoring
            || self.restore.is_some() && self.sources.error.is_none()
    }
    pub fn reload(&mut self) {
        self.restore = self.selected.take().or_else(|| self.restore.take());
        self.sources = Resource::default();
        self.listing = Resource::default();
        self.inspection = Resource::default();
        self.cursor = None;
        self.restoring = false;
        self.picking = false;
    }

    fn browse(&mut self, ui: &egui::Ui, svc: Services<'_>, next: CdLocation) {
        self.cursor = Some(next.clone());
        self.listing = Resource::default();
        let server = svc.server.clone();
        self.listing.start(ui.ctx(), svc.runtime, async move {
            server.cd_directories(&next).await
        });
    }

    pub fn show(&mut self, ui: &mut egui::Ui, svc: Services<'_>) -> Option<Change> {
        let mut change = None;
        let configure = ui
            .horizontal(|ui| {
                let (icon, _) =
                    ui.allocate_exact_size(egui::Vec2::splat(18.), egui::Sense::hover());
                icons::paint(ui, "folder", icon, style::muted(ui.visuals().dark_mode));
                ui.label(egui::RichText::new(tr("专辑目录")).font(style::bold(ui, 15.)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    style::add_button(
                        ui,
                        true,
                        egui::Button::new(
                            egui::RichText::new(tr("设置抓轨目录")).color(style::accent(ui)),
                        )
                        .frame(false),
                    )
                    .clicked()
                })
                .inner
            })
            .inner;
        self.sources.poll();
        if !self.sources.started || self.sources.status(ui, tr("正在读取本地来源…")) {
            let server = svc.server.clone();
            self.sources.start(
                ui.ctx(),
                svc.runtime,
                async move { server.cd_sources().await },
            );
        }
        if let (Some(sources), Some(location)) = (&self.sources.value, self.restore.as_ref()) {
            let valid = sources.iter().any(|source| {
                source.provider_instance_id == location.provider_instance_id
                    && source.roots.iter().any(|root| root.id == location.root_id)
            });
            let saved = self.restore.take().unwrap();
            if valid {
                self.restoring = true;
                self.browse(ui, svc, saved);
            } else {
                self.listing.error = Some(tr("上次选择的目录当前不可用。").to_owned());
                change = Some(Change::Unavailable);
            }
        }
        let loaded = self.listing.poll();
        if self.restoring && !self.listing.busy() {
            self.restoring = false;
            if loaded
                && self.listing.value.as_ref().map(|listing| &listing.path)
                    == self.cursor.as_ref().map(|location| &location.path)
            {
                self.selected = self.cursor.clone();
            } else {
                self.cursor = None;
                change = Some(Change::Unavailable);
            }
        }
        if self.inspection.poll() {
            change = self.inspection.value.take().map(Change::Inspect);
        }
        if let Some(selected) = &self.selected {
            let root = self
                .sources
                .value
                .iter()
                .flatten()
                .find(|s| s.provider_instance_id == selected.provider_instance_id)
                .and_then(|s| s.roots.iter().find(|r| r.id == selected.root_id));
            ui.label(format!(
                "{} / {}",
                root.map_or("", |r| &r.name),
                selected.path
            ));
        }
        let available = self
            .sources
            .value
            .iter()
            .flatten()
            .any(|source| !source.roots.is_empty());
        if !available && self.sources.value.is_some() {
            ui.label(
                egui::RichText::new(tr("暂无可用目录，可直接创建专辑。"))
                    .size(13.)
                    .color(style::muted(ui.visuals().dark_mode)),
            );
        }
        if available || self.selected.is_some() {
            ui.horizontal_wrapped(|ui| {
                if style::add_button(
                    ui,
                    available && !self.restoring,
                    egui::Button::new(tr("选择目录")),
                )
                .clicked()
                {
                    self.inspection = Resource::default();
                    let first = self.sources.value.iter().flatten().find_map(|s| {
                        s.roots.first().map(|r| CdLocation {
                            provider_instance_id: s.provider_instance_id.clone(),
                            root_id: r.id.clone(),
                            path: ".".into(),
                        })
                    });
                    if let Some(start) = self.selected.clone().or(first) {
                        self.picking = true;
                        self.browse(ui, svc, start);
                    }
                }
                if self.selected.is_some() && style::button(ui, tr("清除目录")).clicked() {
                    self.selected = None;
                    self.inspection = Resource::default();
                    self.picking = false;
                    change = Some(Change::Select(None));
                }
                if self.selected.is_some()
                    && style::add_button(
                        ui,
                        !self.busy() && !self.picking,
                        egui::Button::new(tr("自动配置")),
                    )
                    .clicked()
                {
                    let selected = self.selected.clone().unwrap();
                    let server = svc.server.clone();
                    self.inspection.start(ui.ctx(), svc.runtime, async move {
                        server.inspect_cd(&selected).await
                    });
                }
            });
        }
        if self.picking {
            if let Some(result) = self.picker(ui, svc) {
                change = Some(result);
            }
        } else if let Some(error) = &self.listing.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        if let Some(error) = &self.inspection.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        if self.busy() {
            ui.spinner();
        }
        if configure {
            self.inspection = Resource::default();
            return Some(Change::Configure);
        }
        change
    }

    fn picker(&mut self, ui: &mut egui::Ui, svc: Services<'_>) -> Option<Change> {
        let cursor = self.cursor.clone()?;
        let mut next = None;
        let sources = self.sources.value.as_deref().unwrap_or_default();
        let source = sources
            .iter()
            .find(|s| s.provider_instance_id == cursor.provider_instance_id)?;
        let root = source.roots.iter().find(|r| r.id == cursor.root_id)?;
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_label(tr("本地来源"))
                .selected_text(&source.name)
                .show_ui(ui, |ui| {
                    for item in sources {
                        if let Some(root) = item.roots.first() {
                            if ui
                                .selectable_label(
                                    item.provider_instance_id == source.provider_instance_id,
                                    &item.name,
                                )
                                .clicked()
                            {
                                next = Some(CdLocation {
                                    provider_instance_id: item.provider_instance_id.clone(),
                                    root_id: root.id.clone(),
                                    path: ".".into(),
                                });
                            }
                        }
                    }
                });
            egui::ComboBox::from_label(tr("来源根目录"))
                .selected_text(&root.name)
                .show_ui(ui, |ui| {
                    for item in &source.roots {
                        if ui
                            .selectable_label(item.id == root.id, &item.name)
                            .clicked()
                        {
                            next = Some(CdLocation {
                                root_id: item.id.clone(),
                                path: ".".into(),
                                ..cursor.clone()
                            });
                        }
                    }
                });
        });
        ui.label(&cursor.path);
        if ui
            .add_enabled(cursor.path != ".", egui::Button::new(tr("上一级目录")))
            .clicked()
        {
            let path = cursor
                .path
                .rsplit_once('/')
                .map_or(".", |(parent, _)| parent);
            next = Some(CdLocation {
                path: path.into(),
                ..cursor.clone()
            });
        }
        if self.listing.status(ui, tr("正在读取目录…")) {
            next = Some(cursor.clone());
        }
        if let Some(list) = &self.listing.value {
            egui::ScrollArea::vertical()
                .id_salt("draft-children")
                .max_height(125.)
                .show(ui, |ui| {
                    for item in &list.directories {
                        if style::button(ui, &item.name).clicked() {
                            next = Some(CdLocation {
                                path: item.path.clone(),
                                ..cursor.clone()
                            });
                        }
                    }
                });
        }
        if let Some(next) = next {
            self.browse(ui, svc, next);
        }
        let mut change = None;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.listing.value.is_some() && !self.listing.busy(),
                    egui::Button::new(tr("选择当前目录")),
                )
                .clicked()
            {
                self.picking = false;
                if self.selected != self.cursor {
                    self.selected = self.cursor.clone();
                    change = Some(Change::Select(self.selected.clone()));
                }
            }
            if style::button(ui, tr("取消选择")).clicked() {
                self.picking = false;
            }
        });
        change
    }
}
