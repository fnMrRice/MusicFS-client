use super::super::{
    actions::Actions,
    data::{queue_version, Services},
    matching::Matching,
    style,
};
use super::providers::Providers;
use crate::{i18n::tr, icons, task::Task};
use eframe::egui;
use musicfs_server_adapter::Track;
use std::collections::BTreeMap;
use uuid::Uuid;

#[cfg(test)]
#[path = "../../../tests/native/version_controls.rs"]
mod tests;

enum ResultKind {
    Revision(u64),
    Default(u64, Option<Track>),
}
pub(super) enum Refresh {
    Track(Track),
    Catalog,
}

enum Choice {
    Play,
    Next,
    Default,
    Ignore,
}

#[derive(Default)]
pub struct Versions {
    pub origin: musicfs_player_core::PlaybackOrigin,
    expanded: BTreeMap<usize, (String, usize)>,
    pending: Option<Task<ResultKind>>,
    revision: Option<u64>,
    error: Option<String>,
    retry: Option<(String, Option<String>, u64, String)>,
}
impl Versions {
    pub fn clear_expanded(&mut self) {
        self.expanded.clear();
    }

    pub fn expanded(&self, rows: &[Track]) -> Vec<(usize, usize)> {
        self.expanded
            .iter()
            .filter_map(|(&i, (id, n))| rows.get(i).filter(|t| &t.id == id).map(|_| (i, *n)))
            .collect()
    }
    pub fn is_open(&self, i: usize) -> bool {
        self.expanded.contains_key(&i)
    }
    pub fn toggle(&mut self, ui: &egui::Ui, svc: Services<'_>, i: usize, track: &Track) {
        if self.expanded.remove(&i).is_some() {
            return;
        }
        let Some(group) = &track.sources else { return };
        self.expanded
            .insert(i, (track.id.clone(), group.choices().count()));
        if self.revision.is_none() && self.pending.is_none() {
            self.load_revision(ui, svc);
        }
    }
    fn load_revision(&mut self, ui: &egui::Ui, svc: Services<'_>) {
        self.error = None;
        let server = svc.server.clone();
        self.pending = Some(Task::spawn(svc.runtime, ui.ctx(), async move {
            server.matching_revision().await.map(ResultKind::Revision)
        }));
    }
    pub(super) fn poll(&mut self, ui: &mut egui::Ui, svc: Services<'_>) -> Option<Refresh> {
        if let Some(result) = self.pending.as_mut().and_then(Task::poll) {
            self.pending = None;
            match result {
                Ok(ResultKind::Revision(r)) => self.revision = Some(r),
                Ok(ResultKind::Default(revision, track)) => {
                    self.revision = Some(revision);
                    self.retry = None;
                    self.error = None;
                    return Some(track.map_or(Refresh::Catalog, Refresh::Track));
                }
                Err(e) => {
                    if e.contains("HTTP 409") || e.contains("HTTP 412") {
                        self.revision = None;
                        self.retry = None;
                    }
                    self.error = Some(e);
                }
            }
        }
        if let Some(error) = &self.error {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(ui.visuals().error_fg_color, error);
            });
            if self.revision.is_none()
                && self.pending.is_none()
                && style::button(ui, tr("刷新")).clicked()
            {
                self.load_revision(ui, svc);
            }
        }
        None
    }
    pub fn source(
        &mut self,
        ui: &mut egui::Ui,
        svc: Services<'_>,
        rows: &[Track],
        i: usize,
        index: usize,
        providers: &Providers,
        matching: Option<&mut Matching>,
        actions: &mut Actions,
    ) {
        let t = &rows[i];
        let Some(group) = &t.sources else { return };
        let Some(src) = group.choices().nth(index) else {
            return;
        };
        let selected = t.forced_source_track_id.as_ref() == Some(&src.source_track_id);
        let default = group.default.source_track_id == src.source_track_id;
        let manual = group.manual_source_track_id.as_ref() == Some(&src.source_track_id);
        let available = src.availability == "available";
        let busy = self.pending.is_some();
        let mut meta = vec![providers.label(&src.provider_instance_id).to_owned()];
        if let Some(codec) = src.container.as_ref().or(src.codec.as_ref()) {
            meta.push(codec.to_uppercase());
        }
        if let Some(hz) = src.sample_rate_hz {
            meta.push(format!("{} kHz", hz as f32 / 1000.));
        }
        if let Some(bps) = src.bitrate_bps {
            meta.push(format!("{} kbps", bps / 1000));
        }
        if manual || default {
            meta.push(tr(if manual { "默认(手动)" } else { "默认" }).into());
        }
        if selected {
            meta.push(tr("已固定").into());
        }
        if !available {
            meta.push(tr("不可用").into());
        }
        let mut choice = None;
        ui.horizontal_centered(|ui| {
            ui.add_space(25.);
            let menu = matching.filter(|_| group.choices().count() > 1);
            let name_w = (ui.available_width() - 4. * (30. + ui.spacing().item_spacing.x)).max(40.);
            ui.allocate_ui_with_layout(
                egui::vec2(name_w, 48.),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(name_w);
                    ui.add(
                        egui::Label::new(egui::RichText::new(&src.display_name).size(14.))
                            .truncate(),
                    )
                    .on_hover_text(&src.display_name);
                    let label = meta.join("  ·  ");
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&label)
                                .size(12.)
                                .color(style::muted(ui.visuals().dark_mode)),
                        )
                        .truncate(),
                    )
                    .on_hover_text(label);
                },
            );
            let toggle = tr(if manual {
                "取消默认"
            } else {
                "设为默认版本"
            });
            if ui
                .add_enabled_ui(!busy && self.revision.is_some(), |ui| {
                    icons::selectable_button(ui, "pin", toggle, 30., 16., manual)
                })
                .inner
                .clicked()
            {
                choice = Some(Choice::Default);
            }
            if ui
                .add_enabled_ui(available, |ui| {
                    icons::button(ui, "play", tr("播放此版本"), 30., 16.)
                })
                .inner
                .clicked()
            {
                choice = Some(Choice::Play);
            }
            if ui
                .add_enabled_ui(available, |ui| {
                    icons::button(ui, "next", tr("下一首播放"), 30., 16.)
                })
                .inner
                .clicked()
            {
                choice = Some(Choice::Next);
            }
            let more = icons::button(ui, "more", tr("更多操作"), 30., 18.);
            let popup = more.id.with("source-menu");
            if more.clicked() {
                ui.memory_mut(|m| m.toggle_popup(popup));
            }
            egui::popup_below_widget(
                ui,
                popup,
                &more,
                egui::PopupCloseBehavior::CloseOnClick,
                |ui| {
                    ui.set_min_width(146.);
                    if style::add_button(
                        ui,
                        !actions.busy() && !busy,
                        egui::Button::new(tr("忽略此来源")),
                    )
                    .clicked()
                    {
                        choice = Some(Choice::Ignore);
                        ui.close_menu();
                    }
                    if let Some(manager) = menu {
                        manager.unlink_button(ui, src, t);
                    }
                },
            );
        });
        match choice {
            Some(Choice::Ignore) => {
                actions.set_source_ignored(ui.ctx(), svc, src.source_track_id.clone(), true);
            }
            Some(action @ (Choice::Play | Choice::Next)) => {
                if let Some(item) = queue_version(t, Some(&src.source_track_id)) {
                    let item = item.from_origin(&self.origin);
                    let result = match action {
                        Choice::Play => svc.player.play_track(item).map(|_| ()),
                        _ => svc.player.play_next(item),
                    };
                    if let Err(error) = result {
                        actions.notice = Some((error, true));
                    }
                }
            }
            Some(Choice::Default) => {
                let Some(revision) = self.revision else {
                    return;
                };
                let recording = group.recording_id.clone().unwrap_or_else(|| t.id.clone());
                let pin = (!manual).then(|| src.source_track_id.clone());
                let key = self
                    .retry
                    .as_ref()
                    .filter(|(id, p, r, _)| id == &recording && p == &pin && *r == revision)
                    .map(|(_, _, _, k)| k.clone())
                    .unwrap_or_else(|| Uuid::new_v4().to_string());
                self.retry = Some((recording.clone(), pin.clone(), revision, key.clone()));
                let track_id = t.id.clone();
                let server = svc.server.clone();
                self.pending = Some(Task::spawn(svc.runtime, ui.ctx(), async move {
                    let revision = server
                        .choose_default_source(&recording, pin.as_deref(), revision, &key)
                        .await?;
                    Ok(ResultKind::Default(
                        revision,
                        server.library_track(&track_id).await.ok(),
                    ))
                }));
            }
            None => {}
        }
    }
}
