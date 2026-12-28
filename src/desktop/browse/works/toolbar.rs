use super::Works;
use crate::{i18n::tr, icons, model::WorkView, ui::style};
use eframe::egui;
use musicfs_server_adapter::WorkType;

#[derive(Default)]
pub(super) struct Toolbar {
    pub reload: bool,
    pub create: bool,
}

impl Works {
    pub(super) fn toolbar(
        &mut self,
        ui: &mut egui::Ui,
        kind: &WorkType,
        view: &mut WorkView,
    ) -> Toolbar {
        let width = ui.available_width();
        let compact = width < 780.;
        let narrow = width < 390.;
        let mut result = Toolbar::default();
        let mut submit = false;
        let create = match kind.id.as_str() {
            "cd_album" => "创建专辑",
            "asmr" => "创建 ASMR 作品",
            "radio" => "创建电台",
            _ => "创建作品",
        };
        let has_filter = !self.draft.is_empty()
            || !self.tag_draft.is_empty()
            || !self.query.is_empty()
            || !self.tag.is_empty();
        let mut filters = |ui: &mut egui::Ui| {
            let budget = if compact {
                width
            } else {
                (width - 430.).min(500.)
            };
            let available = (budget - ui.spacing().item_spacing.x).max(80.);
            let keyword = filter(ui, &mut self.draft, "作品关键词", available * 0.6, 256);
            let tag = filter(ui, &mut self.tag_draft, "标签筛选", available * 0.4, 64);
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
                keyword.request_focus();
            }
            (keyword.lost_focus() || tag.lost_focus())
                && ui.input(|i| i.key_pressed(egui::Key::Enter))
        };
        let actions = |ui: &mut egui::Ui, result: &mut Toolbar| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                result.create = style::primary(ui, tr(create), true).clicked();
                result.reload = icons::button(ui, "refresh", tr("刷新列表"), 34., 18.).clicked();
            });
        };
        let mut clear = false;
        if compact {
            submit = ui.horizontal(&mut filters).inner;
        }
        ui.horizontal(|ui| {
            if !compact {
                submit = filters(ui);
            }
            submit |= style::button(ui, tr("筛选")).clicked();
            for (mode, icon, label) in [
                (WorkView::Masonry, "masonry", "瀑布流视图"),
                (WorkView::List, "queue", "列表视图"),
                (WorkView::Cards, "grid", "卡片视图"),
            ] {
                if icons::selectable_button(ui, icon, tr(label), 32., 17., mode == *view).clicked()
                {
                    *view = mode;
                }
            }
            if has_filter {
                clear = icons::button(ui, "close", tr("清除筛选"), 30., 15.).clicked();
            }
            if !narrow {
                actions(ui, &mut result);
            }
        });
        if narrow {
            ui.horizontal(|ui| actions(ui, &mut result));
        }
        if clear {
            self.draft.clear();
            self.tag_draft.clear();
            submit = true;
        }
        if submit {
            self.query = self.draft.trim().to_owned();
            self.tag = self.tag_draft.trim().to_owned();
            result.reload = true;
        }
        ui.add_space(4.);
        ui.separator();
        ui.add_space(6.);
        result
    }
}

fn filter(
    ui: &mut egui::Ui,
    text: &mut String,
    label: &str,
    width: f32,
    limit: usize,
) -> egui::Response {
    ui.add_sized(
        [width, 34.],
        egui::TextEdit::singleline(text)
            .hint_text(tr(label))
            .char_limit(limit)
            .margin(egui::Margin::symmetric(8, 5))
            .vertical_align(egui::Align::Center),
    )
    .on_hover_text(tr(label))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_and_refresh_stay_visible_at_desktop_and_narrow_widths() {
        let kind = WorkType {
            id: "asmr".into(),
            plugin_id: "fixture.audio".into(),
            name: "ASMR".into(),
            icon: "headphones".into(),
            separate_history: false,
            track_list_optional: false,
            credit_roles: vec![],
            external_id_namespaces: vec![],
        };
        for width in [960., 640., 345.] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut works = Works::default();
            let mut view = WorkView::Masonry;
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 600.));
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| works.toolbar(ui, &kind, &mut view));
                },
            );
            let tree = output.platform_output.accesskit_update.unwrap();
            let bounds = |label| {
                tree.nodes
                    .iter()
                    .find(|(_, node)| node.label() == Some(tr(label)))
                    .unwrap_or_else(|| panic!("missing toolbar control: {label}"))
                    .1
                    .bounds()
                    .unwrap()
            };
            let filter = bounds("筛选");
            let masonry = bounds("瀑布流视图");
            let cards = bounds("卡片视图");
            let refresh = bounds("刷新列表");
            let create = bounds("创建 ASMR 作品");
            assert!(filter.x1 <= masonry.x0 && masonry.x1 <= cards.x0);
            assert!(refresh.x1 <= create.x0 && create.x1 <= f64::from(width));
            assert!((refresh.y0 - create.y0).abs() < 10.);
            if width >= 390. {
                assert!(cards.x1 <= refresh.x0);
            }
        }
    }
}
