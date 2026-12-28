use super::{
    api::{get, path_id, text, Load},
    directories::{Action, Config, Editor, Event},
    scans::Scans,
    DirectoryKind, Services,
};
use crate::{i18n::tr, ui::style};
use eframe::egui;
use serde_json::Value;

#[derive(Default)]
pub(super) struct Local {
    config: Load<Config>,
    stats: Load<Value>,
    scans: Scans,
    watch: super::watch::Watch,
    editor: Option<Editor>,
    queued: Option<Action>,
    error: Option<String>,
}
impl Local {
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        svc: Services<'_>,
        instance: &Value,
        provider: Option<&Value>,
        open: bool,
        refresh: bool,
        kind: DirectoryKind,
    ) {
        let id = text(instance, "instanceId");
        if open {
            self.queued = Some(Action::Add);
        }
        self.config.poll();
        self.stats.poll();
        let state = text(instance, "runtimeState");
        let supported = provider.is_some_and(super::scans::supports_scan);
        let ready = supported
            && state == "ready"
            && provider.is_some_and(|p| matches!(text(p, "availability"), "available" | "online"));
        let finished = self.scans.show(ui, svc, id, refresh, supported);
        let reload = self.config.status(ui) || self.config.initial() || refresh;
        if reload {
            let (s, id) = (svc.server.clone(), path_id(id));
            self.config.start(ui, svc, async move {
                get(&s, &format!("/admin/plugin-instances/{id}/configuration")).await
            });
        }
        let retry_stats = ui
            .push_id("root-statistics", |ui| self.stats.status(ui))
            .inner;
        if self.stats.initial() || retry_stats || finished || refresh {
            let (s, id) = (svc.server.clone(), path_id(id));
            self.stats.start(ui, svc, async move {
                get(&s, &format!("/provider-instances/{id}/root-statistics")).await
            });
        }
        let Some(config) = &self.config.value else {
            return;
        };
        let reload_watch = self.watch.show(ui, svc, id, config);
        let mut action = self.queued.take();
        ui.horizontal_wrapped(|ui| {
            if style::button(ui, tr("添加本地目录")).clicked() {
                action = Some(Action::Add);
            }
            if supported
                && style::add_button(
                    ui,
                    ready && config.roots.iter().any(|r| !self.scans.active(&r.id)),
                    egui::Button::new(tr("刷新全部目录")),
                )
                .clicked()
            {
                for r in &config.roots {
                    self.scans.refresh(ui, svc, id, &r.id, &r.name);
                }
            }
        });
        if kind == DirectoryKind::CdAlbum && state == "disabled" {
            ui.weak(tr("此抓轨来源已禁用。可先设置目录，启用来源后再导入专辑。"));
        } else if !ready
            && supported
            && kind != DirectoryKind::CdAlbum
            && state != "pending_configuration"
        {
            ui.weak(tr("音乐来源尚未就绪，请在插件管理中检查实例状态。"));
        }
        if config.roots.is_empty() {
            ui.weak(tr("暂无已添加目录"));
            if kind == DirectoryKind::Music {
                ui.weak(kind.prompt());
            }
        }
        for root in &config.roots {
            ui.push_id(&root.id, |ui| {
                super::action_row(
                    ui,
                    |ui| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(&root.name).strong()).truncate(),
                        );
                        if let Some(stats) = &self.stats.value {
                            let row = stats["roots"]
                                .as_array()
                                .and_then(|rows| rows.iter().find(|v| v["rootId"] == root.id));
                            let (n, b) = row
                                .map(|v| {
                                    (
                                        v["trackCount"].as_u64().unwrap_or(0),
                                        v["sizeBytes"].as_u64().unwrap_or(0),
                                    )
                                })
                                .unwrap_or((0, 0));
                            ui.weak(format!("{n} {} · {}", tr("首"), bytes(b)));
                        }
                    },
                    |ui| {
                        if style::button(ui, tr("编辑")).clicked() {
                            action = Some(Action::Edit(root.id.clone()));
                        }
                        if style::button(ui, tr("删除")).clicked() {
                            action = Some(Action::Remove(root.id.clone()));
                        }
                        if supported
                            && style::add_button(
                                ui,
                                ready && !self.scans.active(&root.id),
                                egui::Button::new(tr("刷新元数据")),
                            )
                            .clicked()
                        {
                            self.scans.refresh(ui, svc, id, &root.id, &root.name);
                        }
                    },
                );
            });
        }
        if let Some(a) = action {
            self.editor
                .get_or_insert_with(|| Editor::new(config.clone(), a));
        }
        if let Some(event) = self.editor.as_mut().and_then(|editor| {
            // 首次添加目录可能让待配置的来源获得扫描能力，保存成功后重新查询。
            editor.scan_after_save = kind == DirectoryKind::Music
                && state != "disabled"
                && (supported || provider.is_none() || state == "pending_configuration");
            editor.show(ui, svc, id, kind)
        }) {
            self.editor = None;
            match event {
                Event::Close => {}
                Event::Reload => {
                    self.config = Load::default();
                }
                Event::Saved(outcome) => {
                    self.config = Load::default();
                    self.stats = Load::default();
                    self.error = None;
                    if let Some(scan) = outcome.scan {
                        match scan {
                            Ok(id) => self.scans.monitor(id),
                            Err(e) => self.error = Some(e),
                        }
                    }
                }
            }
        }
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        if reload_watch {
            self.config = Load::default();
        }
    }
}
fn bytes(n: u64) -> String {
    let mut size = n as f64;
    let mut unit = 0;
    while size >= 1024. && unit < 4 {
        size /= 1024.;
        unit += 1;
    }
    format!("{size:.1} {}", ["B", "KiB", "MiB", "GiB", "TiB"][unit])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::http_fixture;
    use musicfs_player_core::Player;
    use serde_json::json;

    #[test]
    fn directory_controls_follow_roles_capabilities_and_current_configuration() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let server = runtime.block_on(http_fixture::session(|_| json!({})));
        let activity = server.listen_activity(|| {});
        let player = Player::new(|_| Err("Unexpected playback".into())).unwrap();
        let svc = Services {
            runtime: runtime.handle(),
            server: &server,
            activity: &activity,
            player: &player,
        };
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut local = Local::default();
        local.config.value = Some(
            serde_json::from_value(
                json!({"revision":"r1","roots":[{"id":"first","name":"Files"}]}),
            )
            .unwrap(),
        );
        local.stats.value = Some(json!({"roots":[]}));
        let music = DirectoryKind::from_declaration(
            "other.music",
            ["music-source"].into_iter(),
            Some("other.discs"),
        );
        let roles = ["music-source", "content-type"];
        let cd =
            DirectoryKind::from_declaration("other.discs", roles.into_iter(), Some("other.discs"));
        let pending = DirectoryKind::from_declaration("other.discs", roles.into_iter(), None);
        assert_eq!(
            (music, cd, pending),
            (
                DirectoryKind::Music,
                DirectoryKind::CdAlbum,
                DirectoryKind::Other
            )
        );

        // 编辑窗口打开后能力仍可能变化。抓轨目录保留手动刷新，但保存时只更新目录配置。
        for (kind, state, supported, scan_after_save) in [
            (music, "ready", false, false),
            (music, "pending_configuration", false, true),
            (music, "ready", true, true),
            (music, "disabled", true, false),
            (cd, "ready", true, false),
            (pending, "ready", true, false),
            (music, "ready", false, false),
        ] {
            let instance = json!({"instanceId":"custom","runtimeState":state});
            let capabilities = if supported {
                vec!["library.scan"]
            } else {
                vec![]
            };
            let provider = json!({"availability":"available","capabilities":capabilities});
            let output = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    local.show(ui, svc, &instance, Some(&provider), true, false, kind);
                });
            });
            let tree = output.platform_output.accesskit_update.unwrap();
            for label in ["刷新全部目录", "刷新元数据"] {
                let button = tree
                    .nodes
                    .iter()
                    .find(|(_, n)| n.label() == Some(tr(label)));
                assert_eq!(button.is_some(), supported);
                if let Some((_, button)) = button {
                    assert_eq!(button.is_disabled(), state != "ready");
                }
            }
            assert_eq!(
                local.editor.as_ref().unwrap().scan_after_save,
                scan_after_save
            );
        }
    }
}
