use super::{tr, AudioSettingsUi, HostAction, Preferences, Services};
use crate::{model::DesktopState, ui::http_fixture};
use eframe::egui::{
    self,
    accesskit::{Action, ActionData, ActionRequest, Node, NodeId, Role, TreeUpdate},
};
use musicfs_player_core::{FadeSettings, Player};

fn duration<'a>(tree: &'a TreeUpdate, name: &str) -> &'a (NodeId, Node) {
    let label = tree
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Label && n.value() == Some(tr(name)))
        .unwrap_or_else(|| panic!("Missing fade label: {name}"))
        .0;
    tree.nodes
        .iter()
        .find(|(_, n)| n.role() == Role::SpinButton && n.labelled_by().contains(&label))
        .unwrap_or_else(|| panic!("Missing fade duration: {name}"))
}

#[test]
fn track_fade_controls_clamp_independently_and_retain_values_while_disabled() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let server = runtime.block_on(http_fixture::session(|_| serde_json::json!({})));
    let activity = server.listen_activity(|| {});
    let player = Player::new(|_| Err("Unexpected playback".into())).unwrap();
    let services = Services {
        runtime: runtime.handle(),
        activity: &activity,
        server: &server,
        player: &player,
    };
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut settings = AudioSettingsUi::default();
    let mut frame = |prefs: &Preferences, events| {
        let mut action = None;
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                settings.playback(ui, services, prefs, &mut action);
            });
        });
        (output.platform_output.accesskit_update.unwrap(), action)
    };
    let mut prefs = Preferences::default();
    prefs.fades = FadeSettings {
        enabled: true,
        track_ms: 125,
        pause_ms: 250,
        seek_ms: 375,
    };
    for (name, input, expected) in [
        ("切歌", -1., [0, 250, 375]),
        ("切歌", 2001., [2000, 250, 375]),
        ("暂停", 55., [2000, 55, 375]),
        ("跳转", 90., [2000, 55, 90]),
        ("切歌", 800., [800, 55, 90]),
    ] {
        let (tree, idle) = frame(&prefs, vec![]);
        assert!(idle.is_none());
        let (id, control) = duration(&tree, name);
        assert!(!control.is_disabled());
        assert_eq!(control.min_numeric_value(), Some(0.));
        assert_eq!(control.max_numeric_value(), Some(2000.));
        let edit = egui::Event::AccessKitActionRequest(ActionRequest {
            target: *id,
            action: Action::SetValue,
            data: Some(ActionData::NumericValue(input)),
        });
        let Some(HostAction::Fades(fades)) = frame(&prefs, vec![edit]).1 else {
            panic!("Expected a fade update for {name}")
        };
        assert!(fades.enabled);
        assert_eq!([fades.track_ms, fades.pause_ms, fades.seek_ms], expected);
        prefs.fades = fades;
    }

    for enabled in [false, true] {
        let (tree, _) = frame(&prefs, vec![]);
        let toggle = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::CheckBox && n.label() == Some(tr("淡出淡入")))
            .unwrap()
            .0;
        let click = egui::Event::AccessKitActionRequest(ActionRequest {
            target: toggle,
            action: Action::Click,
            data: None,
        });
        let Some(HostAction::Fades(fades)) = frame(&prefs, vec![click]).1 else {
            panic!("Expected the fade toggle to change")
        };
        assert_eq!(
            fades,
            FadeSettings {
                enabled,
                ..prefs.fades
            }
        );
        prefs.fades = fades;
        let (tree, idle) = frame(&prefs, vec![]);
        assert!(idle.is_none());
        for (name, expected) in [("切歌", 800.), ("暂停", 55.), ("跳转", 90.)] {
            let (_, field) = duration(&tree, name);
            assert_eq!(field.is_disabled(), !enabled);
            assert_eq!(field.numeric_value(), Some(expected));
        }
    }
}

#[test]
fn track_fade_settings_survive_saving_and_reopening_the_preferences_file() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("preferences.json");
    let load = || DesktopState::at_settings(runtime.handle().clone(), Some(path.clone()));
    let mut state = load();
    for (enabled, track_ms, expected) in [
        (false, 0, 0),
        (true, 150, 150),
        (false, 2000, 2000),
        (true, 2001, 2000),
    ] {
        state.prefs.fades = FadeSettings {
            enabled,
            track_ms,
            pause_ms: 460,
            seek_ms: 30,
        };
        state.save_preferences();
        assert!(state.error.is_none(), "{:?}", state.error);
        let restored = load();
        assert_eq!(
            restored.prefs.fades,
            FadeSettings {
                track_ms: expected,
                ..state.prefs.fades
            }
        );
        state = restored;
    }
}
