use super::{Menu, SystemAction, SystemSender, SystemState};
use eframe::egui::Color32;
use ksni::{menu::StandardItem, Icon, MenuItem, Tray, TrayMethods};
use std::time::Duration;
use tokio::sync::watch;

struct Item {
    sender: SystemSender,
    menu: Menu,
    icon: Icon,
}

impl Tray for Item {
    fn id(&self) -> String {
        "MusicFS".into()
    }
    fn title(&self) -> String {
        "MusicFS".into()
    }
    fn icon_pixmap(&self) -> Vec<Icon> {
        vec![self.icon.clone()]
    }
    fn activate(&mut self, _: i32, _: i32) {
        self.sender.send(SystemAction::Show);
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        self.menu
            .entries()
            .into_iter()
            .map(|(label, action, enabled)| {
                StandardItem {
                    label: label.to_owned(),
                    enabled,
                    activate: Box::new(move |item: &mut Self| item.sender.send(action)),
                    ..Default::default()
                }
                .into()
            })
            .collect()
    }
}

fn icon(accent: Color32) -> Icon {
    let mut image = crate::icons::app_icon(accent, 32);
    for pixel in image.rgba.chunks_exact_mut(4) {
        pixel.rotate_right(1);
    }
    Icon {
        width: image.width as i32,
        height: image.height as i32,
        data: image.rgba,
    }
}

pub(super) async fn run(sender: SystemSender, mut states: watch::Receiver<Option<SystemState>>) {
    while states.borrow().is_none() {
        if states.changed().await.is_err() {
            return;
        }
    }
    let presentation = |state: &SystemState| (Menu::from(state), state.accent);
    loop {
        let Some((mut menu, mut accent)) = states.borrow_and_update().as_ref().map(presentation)
        else {
            return;
        };
        let item = Item {
            sender: sender.clone(),
            menu: menu.clone(),
            icon: icon(accent),
        };
        if let Ok(handle) = item.assume_sni_available(true).spawn().await {
            loop {
                if states.changed().await.is_err() {
                    handle.shutdown().await;
                    return;
                }
                let Some((next_menu, next_accent)) =
                    states.borrow_and_update().as_ref().map(presentation)
                else {
                    continue;
                };
                if menu != next_menu || accent != next_accent {
                    let new_icon = (accent != next_accent).then(|| icon(next_accent));
                    menu = next_menu.clone();
                    accent = next_accent;
                    let updated = handle
                        .update(move |item| {
                            item.menu = next_menu;
                            if let Some(icon) = new_icon {
                                item.icon = icon;
                            }
                        })
                        .await;
                    if updated.is_none() {
                        break;
                    }
                } else if handle.is_closed() {
                    break;
                }
            }
        }
        if states.has_changed().is_err() {
            return;
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}
