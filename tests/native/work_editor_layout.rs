use super::*;
use egui::accesskit::Rect;

fn button_bounds(tree: &TreeUpdate, label: &str) -> Rect {
    tree.nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Button && node.label() == Some(tr(label)))
        .and_then(|(_, node)| node.bounds())
        .unwrap_or_else(|| panic!("Missing album editor button: {label}"))
}

fn footer(tree: &TreeUpdate, viewport: egui::Vec2) -> [Rect; 2] {
    let buttons = ["取消", "创建专辑"].map(|label| button_bounds(tree, label));
    for rect in &buttons {
        assert!(rect.x0 >= 0. && rect.x1 <= f64::from(viewport.x));
        assert!(rect.y0 >= 0. && rect.y1 <= f64::from(viewport.y));
    }
    buttons
}

fn has_tags_field(tree: &TreeUpdate) -> bool {
    tree.nodes.iter().any(|(id, label)| {
        label.role() == Role::Label
            && label.value() == Some(tr("标签"))
            && tree.nodes.iter().any(|(_, field)| {
                field.role() == Role::MultilineTextInput && field.labelled_by().contains(id)
            })
    })
}

#[test]
fn metadata_rows_and_recent_tag_buttons_update_the_draft() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(http_fixture::session(|_| json!({})));
    let activity = server.listen_activity(|| {});
    let player = Player::new(|_| Err("No playback expected".into())).unwrap();
    let mut panel = Panel::new(Services {
        runtime: rt.handle(),
        server: &server,
        activity: &activity,
        player: &player,
    });
    let mut work_type = kind("asmr");
    work_type
        .credit_roles
        .push(serde_json::from_value(json!({"id":"artist","name":"Artist"})).unwrap());
    work_type
        .external_id_namespaces
        .push(serde_json::from_value(json!({"id":"catalog","name":"Catalog"})).unwrap());
    panel.editor.recent_tags = vec!["Archive".into()];
    panel.editor.create(&work_type, None);
    panel.editor.dialog.as_mut().unwrap().data.title = "Test work".into();
    panel.click("添加署名");
    panel.click("添加编号");
    let draft = panel.editor.dialog.as_ref().unwrap();
    assert_eq!(draft.data.credits[0].role, "artist");
    assert_eq!(draft.data.external_ids[0].namespace, "catalog");
    panel.click("移除署名");
    panel.click("移除编号");

    panel.field_action("标签", Role::MultilineTextInput, Action::Focus);
    panel.frame(vec![egui::Event::Paste(
        "Live，Vocal, Live\nAmbient".into(),
    )]);
    panel.click("Archive");
    let tree = panel.frame(vec![]);
    assert!(tree.nodes.iter().any(|(_, node)| {
        node.role() == Role::Button && node.label() == Some("Archive") && node.is_disabled()
    }));
    let draft = panel.editor.dialog.as_ref().unwrap();
    assert!(draft.data.credits.is_empty() && draft.data.external_ids.is_empty());
    assert_eq!(
        fields::normalized(&draft.data, &draft.tags).unwrap().tags,
        ["Live", "Vocal", "Ambient", "Archive"]
    );
}

#[test]
fn cd_draft_actions_stay_visible_while_the_form_scrolls() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(http_fixture::session(|url| match url.path() {
        "/api/v1/cd-album-draft/package-sources" => json!({"items":[]}),
        "/api/v1/works" => json!({
            "workId":"album", "revision":1, "contentType":"cd_album", "title":"Layout test",
            "description":"", "credits":[], "tags":[], "showInTrackList":false
        }),
        _ => json!({}),
    }));
    let activity = server.listen_activity(|| {});
    let player = Player::new(|_| Err("No playback expected".into())).unwrap();
    let svc = Services {
        runtime: rt.handle(),
        server: &server,
        activity: &activity,
        player: &player,
    };
    for viewport in [egui::vec2(1232., 800.), egui::vec2(660., 500.)] {
        let mut panel = Panel::new(svc);
        panel.viewport = viewport;
        crate::fonts::install(&panel.ctx);
        crate::ui::style::apply(&panel.ctx, "dark", "default");
        panel.editor.create(&kind("cd_album"), None);
        panel.frame(vec![]);
        let end = Instant::now() + Duration::from_secs(5);
        let tree = loop {
            let tree = panel.frame(vec![]);
            if !tree
                .nodes
                .iter()
                .any(|(_, node)| node.value() == Some(tr("正在读取本地来源…")))
            {
                break tree;
            }
            assert!(Instant::now() < end, "CD sources did not load");
            std::thread::sleep(Duration::from_millis(8));
        };
        button_bounds(&tree, "选择封面图片");
        footer(&tree, viewport);
        assert!(!has_tags_field(&tree));
        let advanced = "署名、编号和标签";
        panel.click_visible_button(advanced);
        for _ in 0..12 {
            panel.frame(vec![]);
        }
        assert!(
            has_tags_field(&panel.frame(vec![])),
            "Could not expand metadata at {viewport:?}"
        );
        panel.click_visible_button(advanced);
        for _ in 0..12 {
            panel.frame(vec![]);
        }
        assert!(
            !has_tags_field(&panel.frame(vec![])),
            "Could not collapse metadata at {viewport:?}"
        );
        panel.field_action("专辑名", Role::TextInput, Action::Focus);
        panel.frame(vec![egui::Event::Text("Layout test".into())]);
        let draft = panel.editor.dialog.as_mut().unwrap();
        assert_eq!(draft.data.title, "Layout test");
        // 长曲目单让大、小窗口都有足够内容滚动。
        draft.data.description = "Track title\n".repeat(48);
        for _ in 0..4 {
            panel.frame(vec![]);
        }
        let before = panel.frame(vec![]);
        let fixed = footer(&before, viewport);
        let cover = button_bounds(&before, "选择封面图片");
        panel.frame(vec![
            egui::Event::PointerMoved(egui::Pos2::ZERO + viewport * 0.5),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., -180.),
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        for _ in 0..24 {
            panel.frame(vec![]);
        }
        let after = panel.frame(vec![]);
        let moved = button_bounds(&after, "选择封面图片");
        assert!(
            moved.y0 < cover.y0 - 40.,
            "Form did not scroll at {viewport:?}: {cover:?} -> {moved:?}"
        );
        assert_eq!(footer(&after, viewport), fixed);
        panel.click_visible_button("创建专辑");
        let end = Instant::now() + Duration::from_secs(5);
        while panel.editor.dialog.is_some() {
            panel.frame(vec![]);
            assert!(Instant::now() < end, "Create action failed at {viewport:?}");
            std::thread::sleep(Duration::from_millis(8));
        }
        assert!(matches!(
            panel.event,
            Some(EditorEvent::Saved { created: true, .. })
        ));
        panel.editor.create(&kind("cd_album"), None);
        for _ in 0..3 {
            panel.frame(vec![]);
        }
        panel.click_visible_button("取消");
        assert!(
            panel.editor.dialog.is_none(),
            "Cancel failed at {viewport:?}"
        );
    }
}

#[test]
fn cd_track_table_edits_individual_fields_and_deletes_only_the_selected_row() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(http_fixture::session(|_| json!({})));
    let activity = server.listen_activity(|| {});
    let player = Player::new(|_| Err("No playback".into())).unwrap();
    let mut panel = Panel::new(Services {
        runtime: rt.handle(),
        server: &server,
        activity: &activity,
        player: &player,
    });
    panel.editor.create(&kind("cd_album"), None);
    panel.click("添加曲目");
    panel.field_action("曲名", Role::TextInput, Action::Focus);
    panel.frame(vec![egui::Event::Text("Opening".into())]);
    panel.field_action("作曲", Role::TextInput, Action::Focus);
    panel.frame(vec![egui::Event::Text("Composer".into())]);
    let first = &panel.editor.dialog.as_ref().unwrap().data.discs[0].tracks[0];
    assert_eq!(
        (&*first.title, &*first.composer, first.number),
        ("Opening", "Composer", 1)
    );
    panel.click("添加碟片");
    panel.click("添加曲目");
    panel.click("删除曲目");
    let discs = &panel.editor.dialog.as_ref().unwrap().data.discs;
    assert_eq!(discs.len(), 2);
    assert!(discs[1].tracks.is_empty());
    assert_eq!(discs[0].tracks[0].title, "Opening");
}
