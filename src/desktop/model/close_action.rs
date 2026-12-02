use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum CloseAction {
    #[default]
    Taskbar,
    Tray,
    Quit,
}

#[cfg(test)]
mod tests {
    use super::CloseAction;
    use crate::model::DesktopState;

    #[test]
    fn close_action_defaults_to_taskbar_and_survives_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.json");
        std::fs::write(&path, br#"{"theme":"light"}"#).unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let load = || DesktopState::at_settings(runtime.handle().clone(), Some(path.clone()));
        let mut state = load();
        assert_eq!(state.prefs.close_action, CloseAction::Taskbar);
        for action in [CloseAction::Tray, CloseAction::Quit, CloseAction::Taskbar] {
            state.prefs.close_action = action;
            state.save_preferences();
            state = load();
            assert_eq!(state.prefs.close_action, action);
            assert_eq!(state.prefs.theme, "light");
        }
    }
}
