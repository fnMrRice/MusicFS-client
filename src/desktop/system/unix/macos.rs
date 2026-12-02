use super::{mac_menu::StatusMenu, now_playing::NowPlaying, SystemSender, SystemState};
use eframe::{egui::Color32, icon_data::IconDataExt};
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSImage};
use objc2_foundation::NSData;

pub(crate) struct UnixDesktop {
    media: NowPlaying,
    menu: Option<StatusMenu>,
    main_thread: MainThreadMarker,
    dock_accent: Option<Color32>,
}

impl UnixDesktop {
    pub(crate) fn new(sender: SystemSender) -> Result<Self, String> {
        let main_thread =
            MainThreadMarker::new().ok_or("The macOS desktop requires the main thread.")?;
        let media = NowPlaying::new(sender.clone());
        let menu = StatusMenu::new(sender)
            .map_err(|e| eprintln!("MusicFS status menu: {e}"))
            .ok();
        Ok(Self {
            media,
            menu,
            main_thread,
            dock_accent: None,
        })
    }

    pub(crate) fn update(&mut self, state: &SystemState) {
        if self.dock_accent != Some(state.accent) {
            match set_dock_icon(self.main_thread, state.accent) {
                Ok(()) => self.dock_accent = Some(state.accent),
                Err(error) => log::warn!("Could not update Dock icon: {error}"),
            }
        }
        self.media.update(state);
        if let Some(menu) = &mut self.menu {
            menu.update(state);
        }
    }
}

fn set_dock_icon(main_thread: MainThreadMarker, accent: Color32) -> Result<(), String> {
    let png = crate::icons::app_icon(accent, 128).to_png_bytes()?;
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(&png))
        .ok_or("Invalid application icon")?;
    // AppKit 要求在主线程设置应用图标，传入的 NSImage 在调用期间有效。
    unsafe { NSApplication::sharedApplication(main_thread).setApplicationIconImage(Some(&image)) };
    Ok(())
}
