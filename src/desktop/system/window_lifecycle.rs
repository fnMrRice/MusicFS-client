use crate::model::CloseAction;
use eframe::egui::{Context, ViewportCommand, ViewportId};

#[derive(Default)]
pub(super) struct RootWindow {
    quitting: bool,
}

impl RootWindow {
    pub(super) fn quit(&mut self, ctx: &Context) {
        // 显式退出也会在下一帧产生关闭事件，让该事件进入正常的 on_exit 收尾。
        self.quitting = true;
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
    }

    pub(super) fn handle_close(
        &self,
        ctx: &Context,
        action: CloseAction,
        prepare_tray_hide: impl FnOnce() -> bool,
    ) {
        if self.quitting
            || ctx.viewport_id() != ViewportId::ROOT
            || !ctx.input(|i| i.viewport().close_requested())
        {
            return;
        }
        let destination = match action {
            CloseAction::Quit => return,
            CloseAction::Tray if prepare_tray_hide() => ViewportCommand::Visible(false),
            CloseAction::Taskbar | CloseAction::Tray => ViewportCommand::Minimized(true),
        };
        ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        ctx.send_viewport_cmd(destination);
    }
}

#[cfg(test)]
#[path = "../../../tests/native/window_lifecycle.rs"]
mod tests;
