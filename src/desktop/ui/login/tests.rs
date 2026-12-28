use super::*;
use egui::{
    accesskit::{Action, ActionRequest, Node, NodeId, Role, Toggled, TreeUpdate},
    Event, FullOutput, Modifiers, PointerButton, Pos2, Rect,
};

fn frame(
    ctx: &egui::Context,
    login: &mut Login,
    state: &mut DesktopState,
    events: Vec<Event>,
) -> FullOutput {
    ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1232., 800.))),
            events,
            ..Default::default()
        },
        |ctx| {
            login.show(ctx, state);
        },
    )
}

fn field<'a>(tree: &'a TreeUpdate, role: Role, label: &str) -> &'a (NodeId, Node) {
    let label_id = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Label && node.value() == Some(tr(label)))
        .unwrap_or_else(|| panic!("Missing label: {label}"))
        .0;
    tree.nodes
        .iter()
        .find(|(_, node)| node.role() == role && node.labelled_by().contains(&label_id))
        .unwrap_or_else(|| panic!("Missing field: {label}"))
}

#[test]
fn login_fields_accept_clicks_in_the_padding_and_show_only_current_actions() {
    let ctx = egui::Context::default();
    crate::fonts::install(&ctx);
    style::apply(&ctx, "dark", "miku");
    ctx.enable_accesskit();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mut state = DesktopState::at_settings(runtime.handle().clone(), None);
    state.prefs.saved_login = Some("fixture".into());
    state.error = Some("Unable to reach the MusicFS server.".into());
    let mut login = Login::new(&state.prefs);
    frame(&ctx, &mut login, &mut state, vec![]);
    let output = frame(&ctx, &mut login, &mut state, vec![]);
    let tree = output.platform_output.accesskit_update.unwrap();
    let endpoint = field(&tree, Role::TextInput, "服务器地址")
        .1
        .bounds()
        .unwrap();
    let token = field(&tree, Role::PasswordInput, "登录令牌")
        .1
        .bounds()
        .unwrap();
    assert!(endpoint.height() >= 40. && token.height() >= 40.);
    assert!(endpoint.y1 < token.y0);
    assert!((endpoint.x0 - token.x0).abs() <= 1. && (endpoint.x1 - token.x1).abs() <= 1.);
    for label in [
        "连接音乐库",
        "使用服务器地址和管理员提供的令牌登录 MusicFS。",
        "重试已保存的登录",
        "忘记已保存的登录",
    ] {
        assert!(
            !tree
                .nodes
                .iter()
                .any(|(_, node)| node.label().or(node.value()) == Some(tr(label))),
            "Unexpected login content: {label}"
        );
    }
    assert!(output.shapes.iter().any(|clipped| {
        matches!(&clipped.shape, egui::Shape::Text(text)
            if text.galley.text() == tr("语言")
                && clipped.clip_rect.contains_rect(text.visual_bounding_rect()))
    }));

    let pos = egui::pos2(token.x1 as f32 - 4., token.y0 as f32 + 5.);
    let click = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(
        &ctx,
        &mut login,
        &mut state,
        vec![Event::PointerMoved(pos), click(true)],
    );
    frame(&ctx, &mut login, &mut state, vec![click(false)]);
    let output = frame(
        &ctx,
        &mut login,
        &mut state,
        vec![Event::Text("test".into())],
    );
    let tree = output.platform_output.accesskit_update.unwrap();
    assert_eq!(login.token, "test");
    assert_eq!(
        field(&tree, Role::PasswordInput, "登录令牌").1.value(),
        Some("••••")
    );
    #[cfg(windows)]
    {
        let quit = control(&tree, Role::Button, "退出 MusicFS").0;
        let input = egui::RawInput {
            events: action(quit, Action::Click),
            ..Default::default()
        };
        let mut quit_requested = false;
        let _ = ctx.run(input, |ctx| quit_requested |= login.show(ctx, &mut state));
        assert!(quit_requested);
        assert_eq!(state.prefs.saved_login.as_deref(), Some("fixture"));
    }
}

fn control<'a>(tree: &'a TreeUpdate, role: Role, label: &str) -> &'a (NodeId, Node) {
    tree.nodes
        .iter()
        .find(|(_, node)| node.role() == role && node.label() == Some(tr(label)))
        .unwrap_or_else(|| panic!("Missing control: {label}"))
}

fn action(target: NodeId, action: Action) -> Vec<Event> {
    vec![Event::AccessKitActionRequest(ActionRequest {
        target,
        action,
        data: None,
    })]
}

#[test]
fn staying_signed_in_requires_remembering_the_password() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mut state = DesktopState::at_settings(runtime.handle().clone(), None);
    let mut login = Login::new(&state.prefs);
    let mut draw = |events| {
        frame(&ctx, &mut login, &mut state, events)
            .platform_output
            .accesskit_update
            .unwrap()
    };
    let remember = "记住令牌";
    let stay = "保持登录";
    draw(vec![]);
    let mut tree = draw(vec![]);
    assert_eq!(
        control(&tree, Role::CheckBox, remember).1.toggled(),
        Some(Toggled::False)
    );
    assert_eq!(
        control(&tree, Role::CheckBox, stay).1.toggled(),
        Some(Toggled::False)
    );
    for (label, expected_remember, expected_stay) in [
        (stay, Toggled::True, Toggled::True),
        (stay, Toggled::True, Toggled::False),
        (stay, Toggled::True, Toggled::True),
        (remember, Toggled::False, Toggled::False),
        (remember, Toggled::True, Toggled::False),
    ] {
        draw(action(
            control(&tree, Role::CheckBox, label).0,
            Action::Click,
        ));
        tree = draw(vec![]);
        assert_eq!(
            control(&tree, Role::CheckBox, remember).1.toggled(),
            Some(expected_remember)
        );
        assert_eq!(
            control(&tree, Role::CheckBox, stay).1.toggled(),
            Some(expected_stay)
        );
    }
}

#[test]
fn editing_the_server_address_keeps_the_remembered_token_available() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mut state = DesktopState::at_settings(runtime.handle().clone(), None);
    state.prefs.saved_login = Some("fixture".into());
    state.prefs.password_only = true;
    state.error = Some("MusicFS authentication required (HTTP 401).".into());
    let saved_endpoint = state.prefs.endpoint.clone();
    let mut login = Login::new(&state.prefs);
    let mut draw = |events| {
        frame(&ctx, &mut login, &mut state, events)
            .platform_output
            .accesskit_update
            .unwrap()
    };
    draw(vec![]);
    let tree = draw(vec![]);
    assert_eq!(
        control(&tree, Role::CheckBox, "记住令牌").1.toggled(),
        Some(Toggled::True)
    );
    assert_eq!(
        control(&tree, Role::CheckBox, "保持登录").1.toggled(),
        Some(Toggled::False)
    );
    assert!(!control(&tree, Role::Button, "登录").1.is_disabled());
    assert_eq!(
        field(&tree, Role::PasswordInput, "登录令牌").1.value(),
        Some("")
    );

    draw(action(
        field(&tree, Role::TextInput, "服务器地址").0,
        Action::Focus,
    ));
    for endpoint in ["https://other.invalid", &saved_endpoint] {
        let tree = draw(vec![
            Event::Key {
                key: egui::Key::A,
                pressed: true,
                repeat: false,
                physical_key: None,
                modifiers: Modifiers::COMMAND,
            },
            Event::Paste(endpoint.into()),
        ]);
        assert_eq!(
            field(&tree, Role::TextInput, "服务器地址").1.value(),
            Some(endpoint)
        );
        assert_eq!(
            field(&tree, Role::PasswordInput, "登录令牌").1.value(),
            Some("")
        );
        assert!(!control(&tree, Role::Button, "登录").1.is_disabled());
    }
}

#[test]
fn enter_in_the_address_moves_to_the_token_without_submitting() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mut state = DesktopState::at_settings(runtime.handle().clone(), None);
    let mut login = Login::new(&state.prefs);
    let mut draw = |events| {
        frame(&ctx, &mut login, &mut state, events)
            .platform_output
            .accesskit_update
            .unwrap()
    };
    let tree = draw(vec![]);
    draw(action(
        field(&tree, Role::TextInput, "服务器地址").0,
        Action::Focus,
    ));
    draw(vec![Event::Key {
        key: egui::Key::Enter,
        pressed: true,
        repeat: false,
        physical_key: None,
        modifiers: Modifiers::NONE,
    }]);
    let tree = draw(vec![Event::Text("test".into())]);
    assert_eq!(login.token, "test");
    assert_eq!(
        field(&tree, Role::PasswordInput, "登录令牌").1.value(),
        Some("••••")
    );
    assert!(!state.busy);
}
