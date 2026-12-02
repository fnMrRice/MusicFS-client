use super::*;

impl Panel<'_> {
    pub(super) fn field_action(&mut self, label: &str, role: Role, action: Action) {
        let tree = self.frame(vec![]);
        let (label_id, _) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::Label && n.value() == Some(tr(label)))
            .unwrap_or_else(|| panic!("Missing field label: {label}"));
        let (field, _) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == role && n.labelled_by().contains(label_id))
            .unwrap_or_else(|| panic!("Missing labelled field: {label}"));
        self.frame(vec![egui::Event::AccessKitActionRequest(ActionRequest {
            target: *field,
            action,
            data: None,
        })]);
    }

    fn wait_for_item(
        &mut self,
        item: &str,
        matches: impl Fn(&egui::accesskit::Node) -> bool,
    ) -> egui::accesskit::Rect {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let tree = self.frame(vec![]);
            if let Some(bounds) = tree
                .nodes
                .iter()
                .find(|(_, node)| matches(node))
                .and_then(|(_, node)| node.bounds())
            {
                return bounds;
            }
            assert!(
                Instant::now() < deadline,
                "Missing search dialog item {item} at {:?}",
                self.viewport
            );
            std::thread::sleep(Duration::from_millis(8));
        }
    }

    pub(super) fn click_visible_button(&mut self, label: &str) {
        let bounds = self.wait_for_item(label, |n| {
            n.role() == Role::Button && n.label() == Some(tr(label)) && !n.is_disabled()
        });
        assert!(bounds.x0 >= 0. && bounds.x1 <= f64::from(self.viewport.x));
        assert!(bounds.y0 >= 0. && bounds.y1 <= f64::from(self.viewport.y));
        let pos = egui::pos2(
            ((bounds.x0 + bounds.x1) / 2.) as f32,
            ((bounds.y0 + bounds.y1) / 2.) as f32,
        );
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![egui::Event::PointerMoved(pos), button(true)]);
        self.frame(vec![button(false)]);
    }

    fn search_for_matches(&mut self) {
        self.click_visible_button("搜索");
        self.wait_for_item("first match", |node| {
            [node.label(), node.value()]
                .into_iter()
                .flatten()
                .any(|text| text.contains("Matched album 1"))
        });
        self.frame(vec![]);
        self.frame(vec![]);
    }
}

#[test]
fn online_search_actions_stay_clickable_before_and_after_long_results() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(http_fixture::session(|url| match url.path() {
        "/api/v1/scrapers" => json!({"items":[
            {"pluginId":"test.default", "name":"Default", "available":true, "fields":["albumDetails"]},
            {"pluginId":"test.bangumi", "name":"Bangumi", "available":true, "fields":["albumDetails"]}
        ]}),
        "/api/v1/scrapers/test.bangumi/search" => json!({"items": (1..=24).map(|i| {
            json!({"id":format!("id-{i}"), "title":format!("Matched album {i}"),
                "candidateToken":format!("candidate-{i}")})
        }).collect::<Vec<_>>()}),
        _ => json!({}),
    }));
    let activity = server.listen_activity(|| {});
    let player = Player::new(|_| Err("No playback expected".into())).unwrap();
    let work: Work = serde_json::from_value(json!({
        "workId":"album","revision":1,"contentType":"cd_album","title":"Theme Collection",
        "description":"","credits":[],"tags":[],"showInTrackList":false
    }))
    .unwrap();
    for size in [egui::vec2(660., 500.), egui::vec2(1232., 800.)] {
        let mut panel = Panel::new(Services {
            runtime: rt.handle(),
            server: &server,
            activity: &activity,
            player: &player,
        });
        panel.viewport = size;
        crate::fonts::install(&panel.ctx);
        crate::ui::style::apply(&panel.ctx, "dark", "default");
        panel.editor.search(&kind("cd_album"), &work);
        panel.wait_for_item("query input", |node| node.role() == Role::TextInput);
        // 异步加载后让弹窗完成排版，再用真实指针验证按钮没有被滚动区域裁掉。
        panel.frame(vec![]);
        panel.frame(vec![]);
        panel.field_action("资料来源", Role::ComboBox, Action::Click);
        panel.click("Bangumi");
        panel.field_action("标题或关键词", Role::TextInput, Action::Focus);
        let select_all = |pressed| egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        let keywords = "Edited query";
        panel.frame(vec![
            select_all(true),
            select_all(false),
            egui::Event::Text(keywords.into()),
        ]);
        panel.search_for_matches();
        panel.click_visible_button("修改搜索条件");
        panel.wait_for_item("edited keywords", |node| {
            node.role() == Role::TextInput && node.value() == Some(keywords)
        });
        // 只有手动选中的 Bangumi 返回候选，第二次成功查询也验证了来源仍然保留。
        panel.search_for_matches();
        panel.click_visible_button("取消");
        assert!(
            panel.editor.dialog.is_none(),
            "Cancel was clipped at {size:?}"
        );
    }
}
