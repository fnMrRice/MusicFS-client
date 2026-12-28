use super::{accent, bold, interaction, line, muted, text, transition};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Ui};

// 点击区覆盖标签间的留白。下划线只跟随文字，滚动时和标签使用同一局部坐标。
pub(in crate::ui) fn tabs<T: Copy + PartialEq>(
    ui: &mut Ui,
    salt: &'static str,
    current: T,
    labels: &[(T, &str)],
) -> Option<T> {
    let dark = ui.visuals().dark_mode;
    let id = ui.make_persistent_id(salt);
    let mut next = None;
    let mut span = ui.available_rect_before_wrap().intersect(ui.clip_rect());
    let normal = FontId::proportional(16.);
    let strong = bold(ui, 16.);
    let widths = ui.fonts(|fonts| {
        labels
            .iter()
            .map(|&(_, label)| {
                let measure = |font| {
                    fonts
                        .layout_no_wrap(label.into(), font, text(dark))
                        .size()
                        .x
                };
                measure(normal.clone()).max(measure(strong.clone())) + 36.
            })
            .collect::<Vec<_>>()
    });
    if widths.iter().sum::<f32>() > span.width() {
        // 窄窗口下可直接点选屏外的分区，不依赖横向滚轮。
        span.max.x -= 44.;
        let rect = Rect::from_min_size(
            span.right_top() + egui::vec2(8., 6.),
            egui::Vec2::splat(36.),
        );
        let mut more = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .id_salt(id.with("more")),
        );
        let button = crate::icons::button(&mut more, "more", crate::i18n::tr("更多操作"), 36., 18.);
        let popup = id.with("choices");
        if button.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup));
        }
        egui::popup_below_widget(
            ui,
            popup,
            &button,
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                ui.set_min_width(160.);
                ui.spacing_mut().item_spacing.y = 2.;
                for &(key, label) in labels {
                    if super::selectable(ui, key == current, label).clicked() && key != current {
                        next = Some(key);
                    }
                }
            },
        );
    }
    egui::ScrollArea::horizontal()
        .id_salt(salt)
        .max_width(span.width().max(1.))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                let origin = ui.cursor().left();
                let mut indicator = None;
                for (index, &(key, label)) in labels.iter().enumerate() {
                    let active = current == key;
                    let width = widths[index];
                    let (r, hit) = ui.allocate_exact_size(egui::vec2(width, 48.), Sense::click());
                    hit.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel,
                            true,
                            active,
                            label,
                        )
                    });
                    if hit.clicked() && !active {
                        next = Some(key);
                    }
                    // 切换语言和缩窄窗口也可能把当前标签挤出视口。手动横滚时不抢回位置。
                    let moved = active
                        && ui.data_mut(|d| {
                            let bounds = (
                                index,
                                span.width().round(),
                                (r.left() - origin).round(),
                                width,
                            );
                            let changed = d.get_temp(id) != Some(bounds);
                            if changed {
                                d.insert_temp(id, bounds);
                            }
                            changed
                        });
                    if hit.gained_focus() || moved {
                        hit.scroll_to_me(None);
                    }
                    let progress = transition(ui, hit.id.with("current"), active, 0.15);
                    let motion = interaction(ui, &hit);
                    let ink = motion.color(
                        muted(dark).lerp_to_gamma(text(dark), progress),
                        text(dark),
                        accent(ui),
                    );
                    ui.painter().text(
                        r.center() - egui::vec2(0., 2.),
                        Align2::CENTER_CENTER,
                        label,
                        if active {
                            strong.clone()
                        } else {
                            normal.clone()
                        },
                        ink,
                    );
                    if hit.has_focus() {
                        ui.painter().rect_stroke(
                            r.shrink(4.),
                            6,
                            (2., accent(ui)),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if active {
                        indicator = Some(r.shrink2(egui::vec2(14., 0.)));
                    }
                    hit.on_hover_cursor(egui::CursorIcon::PointingHand);
                }
                if let Some(r) = indicator {
                    let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(span));
                    let bottom = r.bottom();
                    painter.hline(span.x_range(), bottom - 0.5, (1., line(dark)));
                    let edge = |name, x: f32| {
                        if ui.style().animation_time <= 0. {
                            return x;
                        }
                        origin
                            + ui.ctx()
                                .animate_value_with_time(id.with(name), x - origin, 0.15)
                    };
                    let bar = Rect::from_min_max(
                        egui::pos2(edge("left", r.left()), bottom - 3.),
                        egui::pos2(edge("right", r.right()), bottom),
                    );
                    painter.rect_filled(bar, 2, accent(ui));
                }
            });
        });
    ui.add_space(10.);
    next
}
