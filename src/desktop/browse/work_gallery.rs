mod masonry;

use crate::{
    i18n::tr,
    icons,
    model::WorkView,
    ui::{style, Artwork, Services},
};
use eframe::egui::{self, Color32, FontId, Rect, RichText, Stroke, StrokeKind};
use musicfs_server_adapter::{Work, WorkType};

pub(super) fn type_icon(kind: &WorkType) -> &str {
    match kind.icon.as_str() {
        "disc" | "headphones" | "radio" => &kind.icon,
        _ => "album",
    }
}

pub(super) fn mark(ui: &egui::Ui, rect: Rect, icon: &str) {
    ui.painter().rect_filled(rect, 9, style::accent_soft(ui));
    let side = (rect.width().min(rect.height()) * 0.55).min(52.);
    let glyph = Rect::from_center_size(rect.center(), egui::Vec2::splat(side));
    icons::paint(ui, icon, glyph, style::accent(ui));
}

pub(super) fn panel(ui: &egui::Ui) -> egui::Frame {
    let dark = ui.visuals().dark_mode;
    egui::Frame::new()
        .fill(style::surface(dark))
        .stroke(Stroke::new(1_f32, style::line(dark)))
        .corner_radius(10)
        .inner_margin(18)
}

pub(super) fn message(
    ui: &mut egui::Ui,
    icon: &str,
    title: &str,
    note: &str,
    action: Option<&str>,
) -> bool {
    panel(ui)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.add_space(16.);
                let (rect, _) =
                    ui.allocate_exact_size(egui::Vec2::splat(52.), egui::Sense::hover());
                mark(ui, rect, icon);
                ui.add_space(4.);
                ui.label(RichText::new(title).font(style::bold(ui, 20.)));
                if !note.is_empty() {
                    ui.label(RichText::new(note).color(style::muted(ui.visuals().dark_mode)));
                }
                let clicked = action.is_some_and(|label| {
                    ui.add_space(4.);
                    style::button(ui, label).clicked()
                });
                ui.add_space(16.);
                clicked
            })
            .inner
        })
        .inner
}

#[derive(Clone, Copy)]
pub(super) enum EntryAction {
    Open,
    Edit,
    Search,
    Delete,
}

fn menu(ui: &mut egui::Ui, is_cd: bool) -> Option<EntryAction> {
    for (label, action) in [
        ("查看详情", EntryAction::Open),
        ("编辑作品资料", EntryAction::Edit),
        ("搜索在线资料", EntryAction::Search),
        ("删除作品", EntryAction::Delete),
    ] {
        if matches!(action, EntryAction::Search) && !is_cd {
            continue;
        }
        if style::button(ui, tr(label)).clicked() {
            ui.close_menu();
            return Some(action);
        }
    }
    None
}

#[derive(Default)]
pub(super) struct Gallery {
    // 纹理可以被 LRU 淘汰；已知宽高比保留到本次列表刷新，向下翻页时布局稳定。
    aspects: std::collections::HashMap<String, f32>,
}

const CAPTION_GAP: f32 = 8.;

fn tile_padding(view: WorkView, width: f32) -> f32 {
    let padding: f32 = if view == WorkView::Masonry { 10. } else { 8. };
    padding.min(((width - 1.) / 2.).max(0.))
}

impl Gallery {
    fn tiles(
        &mut self,
        ui: &egui::Ui,
        items: &[Work],
        view: WorkView,
        artwork: &Artwork,
    ) -> (Vec<(Rect, f32)>, egui::Vec2) {
        let width = ui.available_width().max(1.);
        let gap = 12.;
        let columns = if view == WorkView::List {
            1
        } else {
            ((width + gap) / (190. + gap)).floor().max(1.) as usize
        };
        let cell = (width - (columns - 1) as f32 * gap) / columns as f32;
        let padding = tile_padding(view, cell);
        let content_width = cell - 2. * padding;
        let mut bottoms = vec![0.; columns];
        let mut tiles = Vec::with_capacity(items.len());
        for (index, work) in items.iter().enumerate() {
            let col = if view == WorkView::Masonry {
                (0..columns)
                    .min_by(|a, b| f32::total_cmp(&bottoms[*a], &bottoms[*b]))
                    .unwrap()
            } else {
                index % columns
            };
            let cover_height = match view {
                WorkView::List => 48.,
                WorkView::Cards => content_width,
                WorkView::Masonry => {
                    if let Some(ratio) = artwork.work_aspect(work) {
                        if self.aspects.get(&work.work_id) != Some(&ratio) {
                            self.aspects.insert(work.work_id.clone(), ratio);
                        }
                    }
                    content_width / self.aspects.get(&work.work_id).copied().unwrap_or(1.)
                }
            };
            let height = match view {
                WorkView::List => 64.,
                WorkView::Cards => cover_height + 62.,
                WorkView::Masonry => {
                    2. * padding
                        + cover_height
                        + CAPTION_GAP
                        + layout_lines(
                            ui,
                            &work.title,
                            style::bold(ui, 15.),
                            content_width,
                            usize::MAX,
                        )
                        .size()
                        .y
                }
            };
            let at = egui::pos2(col as f32 * (cell + gap), bottoms[col]);
            tiles.push((
                Rect::from_min_size(at, egui::vec2(cell, height)),
                cover_height,
            ));
            bottoms[col] += height + gap;
        }
        let height = (bottoms.into_iter().fold(0.0, f32::max) - gap).max(0.);
        (tiles, egui::vec2(width, height))
    }

    pub(super) fn show<'a>(
        &mut self,
        ui: &mut egui::Ui,
        items: &'a [Work],
        kind: &WorkType,
        view: WorkView,
        svc: Services<'_>,
        artwork: &mut Artwork,
    ) -> Option<(EntryAction, &'a Work)> {
        if items.is_empty() {
            return None;
        }
        let (tiles, size) = self.tiles(ui, items, view, artwork);
        let (grid_id, body) = ui.allocate_space(size);
        let mut chosen = None;
        for (work, (rect, cover_height)) in items.iter().zip(tiles) {
            let rect = rect.translate(body.min.to_vec2());
            let id = grid_id.with(&work.work_id);
            let response = ui.interact(rect, id, egui::Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &work.title)
            });
            if response.gained_focus() {
                response.scroll_to_me(None);
            }
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let inner = rect.shrink(tile_padding(view, rect.width()));
            let cover = Rect::from_min_size(
                inner.min,
                egui::vec2(
                    if view == WorkView::List {
                        cover_height
                    } else {
                        inner.width()
                    },
                    cover_height,
                ),
            );
            let dark = ui.visuals().dark_mode;
            let masonry = view == WorkView::Masonry;
            let motion = style::interaction_with_hover(
                ui,
                &response,
                masonry && ui.rect_contains_pointer(rect),
            );
            let base = if masonry {
                Color32::TRANSPARENT
            } else {
                style::surface(dark)
            };
            let fill = motion.color(base, style::hovered(dark), style::accent_soft(ui));
            let edge = if response.has_focus() {
                Stroke::new(2_f32, style::accent(ui))
            } else {
                Stroke::NONE
            };
            ui.painter().rect(
                rect,
                if masonry { 12 } else { 9 },
                fill,
                edge,
                StrokeKind::Inside,
            );
            if !artwork.paint_work(ui, cover, svc, work) {
                mark(ui, cover, type_icon(kind));
            }
            if view == WorkView::List {
                let text = Rect::from_min_max(
                    egui::pos2(cover.right() + 12., inner.top() + 2.),
                    egui::pos2(inner.right() - 34., inner.bottom()),
                );
                lines(
                    ui,
                    text,
                    &work.title,
                    style::bold(ui, 15.),
                    style::text(dark),
                    1,
                );
                let credit = work
                    .credits
                    .iter()
                    .map(|person| person.name.as_str())
                    .collect::<Vec<_>>()
                    .join(" / ");
                let label = Rect::from_min_max(text.min + egui::vec2(0., 23.), text.max);
                lines(
                    ui,
                    label,
                    &credit,
                    FontId::proportional(13.),
                    style::muted(dark),
                    1,
                );
            } else {
                let caption = Rect::from_min_max(
                    cover.left_bottom() + egui::vec2(0., CAPTION_GAP),
                    inner.max,
                );
                let ink = if masonry {
                    motion.color(style::text(dark), style::highlight(dark), style::accent(ui))
                } else {
                    style::text(dark)
                };
                lines(
                    ui,
                    caption,
                    &work.title,
                    style::bold(ui, 15.),
                    ink,
                    if masonry { usize::MAX } else { 2 },
                );
            }
            if !masonry {
                response.clone().on_hover_text(&work.title);
            }
            if let Some(action) = entry_actions(ui, response, cover, view, kind.id == "cd_album") {
                chosen = Some((action, work));
            }
        }
        chosen
    }
}

fn entry_actions(
    ui: &mut egui::Ui,
    response: egui::Response,
    cover: Rect,
    view: WorkView,
    is_cd: bool,
) -> Option<EntryAction> {
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let mut chosen = response.clicked().then_some(EntryAction::Open);
    response.context_menu(|ui| {
        if let Some(action) = menu(ui, is_cd) {
            chosen = Some(action);
        }
    });
    let menu_at = match view {
        WorkView::List => response.rect.right_center() + egui::vec2(-38., -14.),
        WorkView::Cards => cover.right_top() + egui::vec2(-32., 4.),
        WorkView::Masonry => cover.right_top() + egui::vec2(-masonry::MENU_SIDE - 8., 8.),
    };
    let mut overlay = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(response.id.with("menu"))
            .max_rect(Rect::from_min_size(menu_at, egui::vec2(28., 28.)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let more = if view == WorkView::Masonry {
        masonry::menu_button(&mut overlay, &response, |ui| menu(ui, is_cd))
    } else {
        style::menu_button(&mut overlay, "⋯", |ui| menu(ui, is_cd))
    };
    more.response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr("作品操作")));
    more.response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tr("作品操作"));
    more.inner.flatten().or(chosen)
}

fn layout_lines(
    ui: &egui::Ui,
    text: &str,
    font: FontId,
    width: f32,
    rows: usize,
) -> std::sync::Arc<egui::Galley> {
    let mut job =
        egui::text::LayoutJob::simple(text.to_owned(), font, Color32::PLACEHOLDER, width.max(1.));
    job.wrap.max_rows = rows;
    ui.fonts(|f| f.layout_job(job))
}

pub(super) fn lines(
    ui: &egui::Ui,
    rect: Rect,
    text: &str,
    font: FontId,
    color: Color32,
    rows: usize,
) -> bool {
    let galley = layout_lines(ui, text, font, rect.width(), rows);
    let elided = galley.elided;
    ui.painter_at(rect).galley(rect.min, galley, color);
    elided
}

#[cfg(test)]
#[path = "../../../tests/native/work_gallery.rs"]
mod tests;
