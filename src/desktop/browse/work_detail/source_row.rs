use super::{gallery, queue_track, style, tr, Artwork, AudioNode, BrowseAction, Services};
use eframe::egui::{self, FontId};

pub(super) fn show(
    ui: &mut egui::Ui,
    svc: Services<'_>,
    artwork: &mut Artwork,
    node: &AudioNode,
    index: usize,
) -> Option<BrowseAction> {
    ui.horizontal(|ui| {
        let menu_width = if node.source_track_id.is_some() {
            32. + ui.spacing().item_spacing.x
        } else {
            0.
        };
        let width = (ui.available_width() - menu_width).max(0.);
        if track_row(ui, svc, artwork, node, index, width) {
            return queue_track(node).map(BrowseAction::Play);
        }
        let source = node.source_track_id.as_ref()?;
        let more = crate::icons::button(ui, "more", tr("更多操作"), 32., 17.);
        let menu = more.id.with("audio-menu");
        if more.clicked() {
            ui.memory_mut(|m| m.toggle_popup(menu));
        }
        egui::popup_below_widget(
            ui,
            menu,
            &more,
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| style::button(ui, tr("忽略此来源")).clicked(),
        )
        .filter(|ignored| *ignored)
        .map(|_| BrowseAction::IgnoreSource(source.clone()))
    })
    .inner
}

fn duration(ms: Option<u64>) -> String {
    ms.map(|v| format!("{}:{:02}", v / 60_000, v / 1000 % 60))
        .unwrap_or_else(|| "—".into())
}

fn track_row(
    ui: &mut egui::Ui,
    svc: Services<'_>,
    artwork: &mut Artwork,
    node: &AudioNode,
    index: usize,
    width: f32,
) -> bool {
    let can_play = node.source_track_id.is_some();
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width, 54.),
        if can_play {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, can_play, &node.title));
    if !ui.is_rect_visible(rect) {
        return false;
    }
    let dark = ui.visuals().dark_mode;
    let muted = style::muted(dark);
    let fill = if can_play {
        style::interaction(ui, &response).color(
            style::surface(dark),
            style::hovered(dark),
            style::accent_soft(ui),
        )
    } else {
        style::surface(dark)
    };
    ui.painter().rect_filled(rect, 6, fill);
    ui.painter().text(
        egui::pos2(rect.left() + 18., rect.center().y),
        egui::Align2::CENTER_CENTER,
        index.to_string(),
        FontId::proportional(13.),
        muted,
    );
    let cover = egui::Rect::from_min_size(rect.min + egui::vec2(38., 7.), egui::Vec2::splat(40.));
    artwork.paint(ui, cover, svc, node.cover_object_id.as_deref());
    let right = rect.right() - 86.;
    let title_y = if node.artists.is_empty() {
        rect.center().y - 10.
    } else {
        rect.top() + 6.
    };
    let text_area = |y| {
        egui::Rect::from_min_max(
            egui::pos2(cover.right() + 12., y),
            egui::pos2(right, rect.bottom()),
        )
    };
    gallery::lines(
        ui,
        text_area(title_y),
        &node.title,
        style::bold(ui, 15.),
        if can_play { style::text(dark) } else { muted },
        1,
    );
    if !node.artists.is_empty() {
        gallery::lines(
            ui,
            text_area(rect.top() + 29.),
            &node.artists.join(" / "),
            FontId::proportional(12.),
            muted,
            1,
        );
    }
    let end = if can_play {
        duration(node.duration_ms)
    } else {
        tr("不可播放").into()
    };
    ui.painter().text(
        egui::pos2(rect.right() - 12., rect.center().y),
        egui::Align2::RIGHT_CENTER,
        end,
        FontId::proportional(13.),
        muted,
    );
    can_play
        && response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tr("从此曲目播放"))
            .clicked()
}
