mod audio;
mod database;
mod plugins;
mod sources;
pub(super) use sources::CdRootSetup;

use super::{data::Services, themes, HostAction};
use crate::{
    i18n::tr,
    model::Preferences,
    ui::style::{self, ComboBoxMotion},
};
use eframe::egui;

const SECTIONS: [&str; 8] = [
    "音乐源",
    "插件管理",
    "播放配置",
    "音效与输出",
    "外观与语言",
    "服务器连接",
    "数据库",
    "关于",
];

#[derive(Default)]
pub(super) struct Settings {
    tab: usize,
    audio: audio::AudioSettingsUi,
    database: database::Database,
    plugins: plugins::Plugins,
    sources: sources::Sources,
}

pub(super) fn language_menu(ui: &mut egui::Ui, current: &str) -> Option<String> {
    let options = [
        ("system", tr("跟随系统")),
        ("en", "English"),
        ("zh-CN", "简体中文"),
        ("zh-TW", "繁體中文"),
        ("ja", "日本語"),
    ];
    let mut selected = current;
    egui::ComboBox::from_label(tr("语言"))
        .selected_text(
            options
                .iter()
                .find(|(id, _)| *id == current)
                .unwrap_or(&options[0])
                .1,
        )
        .show_animated(ui, |ui| {
            for (value, label) in options {
                style::selectable_value(ui, &mut selected, value, label);
            }
        });
    (selected != current).then(|| selected.to_owned())
}

#[cfg(windows)]
fn close_action_menu(ui: &mut egui::Ui, current: crate::model::CloseAction) -> Option<HostAction> {
    use crate::model::CloseAction;

    let label = ui.label(tr("关闭主窗口时"));
    let choices = ui.horizontal_wrapped(|ui| {
        let mut selected = current;
        for (value, text) in [
            (CloseAction::Tray, "隐藏到系统托盘"),
            (CloseAction::Quit, "退出 MusicFS"),
        ] {
            style::radio_value(ui, &mut selected, value, tr(text));
        }
        (selected != current).then_some(HostAction::CloseAction(selected))
    });
    choices.response.labelled_by(label.id);
    choices.inner
}

impl Settings {
    pub(super) fn open_online_search(&mut self, provider: &str, query: &str) {
        self.tab = 0;
        self.sources.open_search(provider, query);
    }
    pub(super) fn open_sources(&mut self) {
        self.tab = 0;
    }
    pub(super) fn open_plugins(&mut self) {
        self.tab = 1;
    }
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        svc: Services<'_>,
        prefs: &Preferences,
        work_types: &[musicfs_server_adapter::WorkType],
        busy: bool,
        action: &mut Option<HostAction>,
    ) {
        let cd_plugin = work_types
            .iter()
            .find(|t| t.id == "cd_album")
            .map(|t| t.plugin_id.as_str());
        let labels = std::array::from_fn::<_, { SECTIONS.len() }, _>(|i| (i, tr(SECTIONS[i])));
        if let Some(index) = style::tabs(ui, "settings-tabs", self.tab, &labels) {
            self.tab = index;
        }
        egui::ScrollArea::vertical()
            .id_salt(("settings", self.tab))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let info = &svc.server.info;
                match self.tab {
                    0 => self.sources.show(ui, svc, cd_plugin),
                    1 => {
                        self.plugins.show(ui, svc, cd_plugin);
                        if let Some(id) = self.plugins.take_directory_request() {
                            self.sources.open_directory(id);
                            self.tab = 0;
                        }
                    }
                    2 => self.audio.playback(ui, svc, prefs, action),
                    3 => self
                        .audio
                        .local_dsp(ui, svc.player, svc.runtime, prefs, action),
                    4 => {
                        ui.horizontal_wrapped(|ui| {
                            for (value, label) in themes() {
                                if style::appearance_choice(
                                    ui,
                                    prefs.theme == value,
                                    tr(label),
                                    None,
                                )
                                .clicked()
                                {
                                    *action = Some(HostAction::Theme(value.into()));
                                }
                            }
                        });
                        if let Some(value) = style::accent_choices(ui, &prefs.accent) {
                            *action = Some(HostAction::Accent(value));
                        }
                        ui.add_space(10.);
                        if let Some(value) = language_menu(ui, &prefs.language) {
                            *action = Some(HostAction::Language(value));
                        }
                        #[cfg(windows)]
                        {
                            ui.add_space(10.);
                            if let Some(change) = close_action_menu(ui, prefs.close_action) {
                                *action = Some(change);
                            }
                        }
                    }
                    5 => {
                        ui.label(&info.endpoint);
                        if style::add_button(ui, !busy, egui::Button::new(tr("退出登录"))).clicked()
                        {
                            *action = Some(HostAction::Logout);
                        }
                    }
                    6 => self.database.show(ui, svc),
                    _ => {
                        egui::Grid::new("about").spacing([20., 12.]).show(ui, |ui| {
                            for (label, value) in [
                                ("音乐服务", info.endpoint.as_str()),
                                ("服务端版本", &info.server_version),
                                ("桌面端版本", env!("CARGO_PKG_VERSION")),
                                ("实例", &info.instance_id),
                                ("协议", "MusicFS API v1"),
                            ] {
                                ui.weak(tr(label));
                                ui.label(value);
                                ui.end_row();
                            }
                        });
                    }
                }
            });
    }
}
