use super::RootWindow;
use crate::{model::CloseAction, system::show_main_window};
use eframe::egui::{
    Context, FullOutput, RawInput, ViewportBuilder, ViewportCommand, ViewportEvent, ViewportId,
};

fn frame(ctx: &Context, id: ViewportId, close: bool, update: impl FnMut(&Context)) -> FullOutput {
    let mut input = RawInput {
        viewport_id: id,
        ..Default::default()
    };
    let viewport = input.viewports.entry(id).or_default();
    if id != ViewportId::ROOT {
        viewport.parent = Some(ViewportId::ROOT);
    }
    if close {
        viewport.events.push(ViewportEvent::Close);
    }
    ctx.run(input, update)
}

#[test]
fn root_close_uses_the_selected_destination_and_recovers_from_a_missing_tray() {
    use ViewportCommand::{CancelClose, Minimized, Visible};
    let ctx = Context::default();
    let window = RootWindow::default();
    for (action, tray, expected) in [
        (CloseAction::Taskbar, true, Minimized(true)),
        (CloseAction::Tray, true, Visible(false)),
        (CloseAction::Tray, false, Minimized(true)),
    ] {
        // 自绘关闭按钮和系统 Alt+F4 都通过这个根视口事件交给应用。
        let output = frame(&ctx, ViewportId::ROOT, true, |ctx| {
            window.handle_close(ctx, action, || tray)
        });
        let commands = &output.viewport_output[&ViewportId::ROOT].commands;
        assert!(commands.contains(&CancelClose));
        assert!(commands.contains(&expected));
        assert!(!commands.contains(&ViewportCommand::Close));

        let restored = frame(&ctx, ViewportId::ROOT, false, show_main_window);
        assert_eq!(
            restored.viewport_output[&ViewportId::ROOT].commands,
            [Visible(true), Minimized(false), ViewportCommand::Focus]
        );
    }
}

#[test]
fn explicit_exit_and_quit_preference_allow_native_shutdown() {
    let ctx = Context::default();
    let window = RootWindow::default();
    let preferred = frame(&ctx, ViewportId::ROOT, true, |ctx| {
        window.handle_close(ctx, CloseAction::Quit, || {
            panic!("Quitting must not query the tray")
        })
    });
    assert!(preferred.viewport_output[&ViewportId::ROOT]
        .commands
        .is_empty());

    let mut window = RootWindow::default();
    let quit = frame(&ctx, ViewportId::ROOT, false, |ctx| window.quit(ctx));
    assert!(quit.viewport_output[&ViewportId::ROOT]
        .commands
        .contains(&ViewportCommand::Close));
    let confirmed = frame(&ctx, ViewportId::ROOT, true, |ctx| {
        window.handle_close(ctx, CloseAction::Tray, || {
            panic!("Explicit exit must not query the tray")
        })
    });
    assert!(confirmed.viewport_output[&ViewportId::ROOT]
        .commands
        .is_empty());
}

#[test]
fn closing_a_companion_window_does_not_background_the_player() {
    let ctx = Context::default();
    ctx.set_embed_viewports(false);
    let child = ViewportId::from_hash_of("musicfs-mini");
    let _ = ctx.run(RawInput::default(), |ctx| {
        ctx.show_viewport_deferred(child, ViewportBuilder::default(), |_, _| {});
    });
    let window = RootWindow::default();
    let output = frame(&ctx, child, true, |ctx| {
        window.handle_close(ctx, CloseAction::Tray, || {
            panic!("Closing a companion window must not query the tray")
        })
    });
    assert!(output
        .viewport_output
        .values()
        .all(|v| v.commands.is_empty()));
}
