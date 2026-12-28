use super::queue_row::{track_row, RowUi};
use crate::{i18n::tr, icons, ui::style};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Ui};
use musicfs_player_core::{PlayerCommand, PlayerSnapshot};

pub(super) const ROW_HEIGHT: f32 = 47.;
const BOTTOM_PADDING: f32 = 12.;

pub(super) fn show(
    ui: &mut Ui,
    snapshot: &PlayerSnapshot,
    row_ui: &mut RowUi,
) -> Option<PlayerCommand> {
    let scroll_key = egui::Id::new("musicfs-queue-scroll-position");
    if snapshot.queue.is_empty() {
        ui.data_mut(|d| d.remove::<(egui::Id, f32)>(scroll_key));
        let rect = ui.available_rect_before_wrap();
        let dark = ui.visuals().dark_mode;
        let center = rect.center() - egui::vec2(0., 14.);
        let tile = Rect::from_center_size(center, egui::Vec2::splat(42.));
        ui.painter()
            .circle_filled(center, 21., style::accent_soft(ui));
        icons::paint(ui, "queue", tile.shrink(11.), style::accent(ui));
        let label = tr("队列为空");
        let response = ui.allocate_rect(rect, Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label));
        ui.painter().text(
            center + egui::vec2(0., 32.),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(13.),
            style::muted(dark),
        );
        return None;
    }

    ui.spacing_mut().scroll.floating = false;
    ui.spacing_mut().item_spacing.y = 1.;
    let id = ui.make_persistent_id(egui::Id::new("queue-tracks"));
    let saved = ui.data(|d| d.get_temp::<(egui::Id, f32)>(scroll_key));
    let height = (ui.available_height() - BOTTOM_PADDING).max(0.);
    let mut area = egui::ScrollArea::vertical()
        .id_salt("queue-tracks")
        .max_height(height)
        .min_scrolled_height(0.)
        .auto_shrink([false, false]);
    // 首次打开时定位到当前曲目，之后保留用户的阅读位置，包括在弹层和独立窗口间切换时。
    if let Some((last_id, y)) = saved {
        if last_id != id {
            area = area.vertical_scroll_offset(y);
        }
    } else {
        let top =
            snapshot.index.unwrap_or_default() as f32 * (ROW_HEIGHT + ui.spacing().item_spacing.y);
        let offset = if top + ROW_HEIGHT > height {
            top - (height - ROW_HEIGHT) / 2.
        } else {
            0.
        };
        area = area.vertical_scroll_offset(offset);
    }
    let mut command = None;
    let area = area.show_rows(ui, ROW_HEIGHT, snapshot.queue.len(), |ui, range| {
        for index in range {
            let current = snapshot.index == Some(index);
            if let Some(cmd) = ui
                .push_id(("queue-entry", index, &snapshot.queue[index].id), |ui| {
                    track_row(
                        ui,
                        &snapshot.queue[index],
                        index,
                        current,
                        snapshot.status,
                        row_ui,
                    )
                })
                .inner
            {
                command = Some(cmd);
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(scroll_key, (id, area.state.offset.y)));
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padding_is_outside_the_scrollbar_and_the_last_selectable_row() {
        let size = egui::vec2(320., 240.);
        for count in [2, 1000] {
            let track: musicfs_player_core::Track = serde_json::from_value(serde_json::json!({
                "id": "track", "title": "A", "artists": []
            }))
            .unwrap();
            let snapshot = PlayerSnapshot {
                queue: vec![track; count].into(),
                ..Default::default()
            };
            let ctx = egui::Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let frame = |events, jump_to_end: bool| {
                let mut command = None;
                let mut offset = 0.;
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| {
                                let id = ui.make_persistent_id(egui::Id::new("queue-tracks"));
                                if jump_to_end {
                                    let mut state =
                                        egui::scroll_area::State::load(ctx, id).unwrap();
                                    state.offset.y = ROW_HEIGHT * count as f32 * 2.;
                                    state.store(ctx, id);
                                }
                                command = show(ui, &snapshot, &mut RowUi::default());
                                offset = egui::scroll_area::State::load(ctx, id).unwrap().offset.y;
                            });
                    },
                );
                (command, offset)
            };
            let click = |pos| {
                let button = |pressed| egui::Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                };
                frame(vec![egui::Event::PointerMoved(pos), button(true)], false);
                frame(vec![button(false)], false)
            };
            frame(vec![], false);
            let footer_y = size.y - BOTTOM_PADDING / 2.;
            // 空白区域中的点击不能拖动滚动条，也不能选中末行。
            assert_eq!(click(egui::pos2(size.x - 2., footer_y)).1, 0.);
            let (_, offset) = frame(vec![], true);
            let viewport_height = size.y - BOTTOM_PADDING;
            let content_height = (ROW_HEIGHT + 1.) * count as f32 - 1.;
            assert!((offset - (content_height - viewport_height).max(0.)).abs() < 1.);
            frame(vec![], false);
            let last_bottom = viewport_height.min(content_height);
            let (selected, _) = click(egui::pos2(30., last_bottom - ROW_HEIGHT / 2.));
            assert!(
                matches!(selected, Some(PlayerCommand::Select { index }) if index == count - 1),
                "The last row was not selected in a queue of {count}"
            );
            assert!(click(egui::pos2(30., footer_y)).0.is_none());
        }
    }

    #[test]
    fn short_and_long_titles_keep_the_scrollbar_at_the_right_edge() {
        for title in ["A".to_owned(), "Long track title ".repeat(80)] {
            let track: musicfs_player_core::Track = serde_json::from_value(serde_json::json!({
                "id": "track",
                "title": title,
                "artists": ["Artist"]
            }))
            .unwrap();
            let snapshot = PlayerSnapshot {
                queue: vec![track; 60].into(),
                ..Default::default()
            };
            let ctx = egui::Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let frame = |events| {
                let mut offset = 0.;
                let mut edge = egui::Pos2::ZERO;
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(300., 240.),
                    )),
                    events,
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let bounds = ui.available_rect_before_wrap();
                        edge = bounds.right_bottom() - egui::vec2(2., BOTTOM_PADDING + 4.);
                        show(ui, &snapshot, &mut RowUi::default());
                        assert!(ui.min_rect().right() <= bounds.right() + 0.5);
                        let id = ui.make_persistent_id(egui::Id::new("queue-tracks"));
                        offset = egui::scroll_area::State::load(ctx, id).unwrap().offset.y;
                    });
                });
                (offset, edge)
            };
            frame(vec![]);
            let (top, edge) = frame(vec![]);
            assert_eq!(top, 0.);
            let (scrolled, _) = frame(vec![
                egui::Event::PointerMoved(edge),
                egui::Event::PointerButton {
                    pos: edge,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
            assert!(scrolled > 0.);
        }
    }
}
