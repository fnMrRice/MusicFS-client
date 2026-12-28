use super::{lyrics::time, queue_list::ROW_HEIGHT};
use crate::{
    i18n::tr,
    icons,
    ui::{origin_label, style},
};
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    Ui, UiBuilder,
};
use musicfs_player_core::{PlaybackOrigin, PlayerCommand, Status, Track};

pub(crate) enum RowAction {
    Origin(PlaybackOrigin),
    Artist(String, String),
    Favorite(Track),
    Add(Track),
    Next(Track),
}
impl RowAction {
    pub(super) fn opens_page(&self) -> bool {
        matches!(self, Self::Origin(_) | Self::Artist(..) | Self::Add(_))
    }
}

#[derive(Default)]
pub(super) struct RowUi<'a> {
    pub cover: Option<&'a mut dyn FnMut(&Ui, Rect, &Track)>,
    pub favorite: Option<&'a mut dyn FnMut(&Ui, &Track) -> Option<bool>>,
    pub action: Option<RowAction>,
}

fn line(ui: &Ui, text: &str, at: Pos2, right: f32, font: FontId, ink: Color32) {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, ink, (right - at.x).max(1.));
    job.wrap.max_rows = 1;
    let galley = ui.fonts(|f| f.layout_job(job));
    ui.painter()
        .galley(at - egui::vec2(0., galley.size().y * 0.5), galley, ink);
}

fn child(ui: &mut Ui, rect: Rect, id: &str) -> Ui {
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.set_clip_rect(ui.clip_rect().intersect(rect));
    child.spacing_mut().item_spacing.x = 1.;
    child
}

pub(super) fn track_row(
    ui: &mut Ui,
    track: &Track,
    index: usize,
    current: bool,
    status: Status,
    tools: &mut RowUi,
) -> Option<PlayerCommand> {
    let (full, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    let row = full.shrink2(egui::vec2(4., 0.));
    let version = track
        .version_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty() && *name != track.title);
    let artists = track.artists.join(" / ");
    let label = [Some(track.title.as_str()), Some(&artists), version]
        .into_iter()
        .flatten()
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, current, &label)
    });
    let dark = ui.visuals().dark_mode;
    let accent = style::accent(ui);
    let muted = style::muted(dark);
    let popup = ui.id().with("queue-more");
    let all_artists = ui.id().with("queue-artists");
    let focus_list = ui.id().with("queue-focus");
    let previous = ui
        .data(|d| d.get_temp::<Vec<egui::Id>>(focus_list))
        .unwrap_or_default();
    let focus = ui.memory(|m| m.focused());
    let revealed = ui.rect_contains_pointer(full)
        || response.has_focus()
        || focus.is_some_and(|id| previous.contains(&id))
        || ui.memory(|m| m.is_popup_open(popup) || m.is_popup_open(all_artists));
    let motion = style::interaction_with_hover(ui, &response, revealed);
    let fill = motion.color(
        if current {
            style::accent_soft(ui)
        } else {
            Color32::TRANSPARENT
        },
        style::hovered(dark),
        ui.visuals().selection.bg_fill,
    );
    ui.painter().rect_filled(row, 6, fill);
    if response.has_focus() {
        ui.painter()
            .rect_stroke(row, 6, Stroke::new(1_f32, accent), StrokeKind::Inside);
    }
    let cover = Rect::from_center_size(
        egui::pos2(row.left() + 24., row.center().y),
        egui::Vec2::splat(38.),
    );
    if let Some(paint) = &mut tools.cover {
        paint(ui, cover, track);
    } else {
        ui.painter().rect_filled(cover, 5, style::surface(dark));
        icons::paint(ui, "music", cover.shrink(9.), muted);
    }
    if current {
        let dot = Rect::from_center_size(
            cover.right_bottom() - egui::vec2(5., 5.),
            egui::Vec2::splat(15.),
        );
        let fill = style::accent_fill(ui);
        ui.painter().circle_filled(dot.center(), 7.5, fill);
        icons::paint(
            ui,
            if status == Status::Playing {
                "play"
            } else {
                "music"
            },
            dot.shrink(3.),
            style::on_accent(fill),
        );
    }
    let mut controls = Vec::new();
    let mut cmd = None;
    let left = cover.right() + 8.;
    let title_y = if artists.is_empty() && version.is_none() {
        row.center().y
    } else {
        row.center().y - 9.
    };
    let mut right = row.right() - 6.;
    if revealed {
        let rect = Rect::from_min_max(
            egui::pos2(right - 118., row.center().y - 14.),
            egui::pos2(right, row.center().y + 14.),
        );
        let mut bar = child(ui, rect, "buttons");
        bar.spacing_mut().item_spacing.x = 2.;
        let origin_label = track
            .playback_origin
            .as_ref()
            .map(|o| tr("来自 {0}").replace("{0}", &origin_label(o)))
            .unwrap_or_else(|| tr("未记录来源").into());
        let origin_button = bar
            .add_enabled_ui(track.playback_origin.is_some(), |ui| {
                icons::button(ui, "link", &origin_label, 28., 16.)
            })
            .inner
            .on_disabled_hover_text(tr("未记录来源"));
        if origin_button.clicked() {
            if let Some(o) = &track.playback_origin {
                tools.action = Some(RowAction::Origin(o.clone()));
            }
        }
        let saved = tools.favorite.as_mut().and_then(|lookup| lookup(ui, track));
        let fav = bar
            .add_enabled_ui(saved.is_some(), |ui| {
                icons::selectable_button(
                    ui,
                    if saved == Some(true) {
                        "heart-filled"
                    } else {
                        "heart"
                    },
                    tr(if saved == Some(true) {
                        "取消收藏"
                    } else {
                        "加入收藏"
                    }),
                    28.,
                    16.,
                    saved == Some(true),
                )
            })
            .inner;
        let add = icons::button(&mut bar, "plus", tr("加入歌单"), 28., 16.);
        let more = icons::button(&mut bar, "more", tr("更多操作"), 28., 16.);
        controls.extend([origin_button.id, fav.id, add.id, more.id]);
        if fav.clicked() {
            tools.action = Some(RowAction::Favorite(track.clone()));
        }
        if add.clicked() {
            tools.action = Some(RowAction::Add(track.clone()));
        }
        if more.clicked()
            || (response.has_focus()
                && ui.input(|i| i.modifiers.shift && i.key_pressed(egui::Key::F10)))
            || response.secondary_clicked()
        {
            ui.memory_mut(|m| m.toggle_popup(popup));
        }
        egui::popup_below_widget(
            ui,
            popup,
            &more,
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                if style::button(ui, tr("播放")).clicked() {
                    cmd = Some(PlayerCommand::Select { index });
                }
                if style::button(ui, tr("下一首播放")).clicked() {
                    tools.action = Some(RowAction::Next(track.clone()));
                }
                if style::button(ui, tr("从队列移除")).clicked() {
                    cmd = Some(PlayerCommand::Remove { index });
                }
            },
        );
        right = rect.left() - 4.;
    } else if let Some(ms) = track.duration_ms {
        let mark = ui.painter().text(
            egui::pos2(right, row.center().y),
            Align2::RIGHT_CENTER,
            time(ms),
            FontId::proportional(12.),
            muted,
        );
        right = mark.left() - 5.;
    }
    line(
        ui,
        &track.title,
        egui::pos2(left, title_y),
        right,
        if current {
            style::bold(ui, 14.)
        } else {
            FontId::proportional(14.)
        },
        if current { accent } else { style::text(dark) },
    );
    let meta_y = title_y + 19.;
    let meta = Rect::from_min_max(
        egui::pos2(left, meta_y - 9.),
        egui::pos2(right, meta_y + 9.),
    );
    let mut credits = child(ui, meta, "credits");
    let font = FontId::proportional(12.);
    let mut shown = 0;
    for (i, name) in track.artists.iter().enumerate() {
        let width = credits
            .painter()
            .layout_no_wrap(name.clone(), font.clone(), muted)
            .size()
            .x;
        let tail = if i + 1 < track.artists.len() { 24. } else { 0. };
        if width + tail + 4. > credits.available_width() {
            let more = icons::button(&mut credits, "more", tr("全部歌手"), 20., 12.);
            controls.push(more.id);
            if more.clicked() {
                credits.memory_mut(|m| m.toggle_popup(all_artists));
            }
            egui::popup_below_widget(
                &credits,
                all_artists,
                &more,
                egui::PopupCloseBehavior::CloseOnClick,
                |ui| {
                    for (j, artist) in track.artists.iter().enumerate() {
                        if style::link(ui, artist).clicked() {
                            tools.action = Some(RowAction::Artist(
                                track.artist_ids.get(j).cloned().unwrap_or_default(),
                                artist.clone(),
                            ));
                        }
                    }
                },
            );
            shown += 1;
            break;
        }
        if i > 0 {
            credits.label(RichText::new("/").size(12.).color(muted));
        }
        let (area, link) = credits.allocate_exact_size(egui::vec2(width, 17.), Sense::click());
        link.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Link, true, name));
        let active = link.hovered() || link.has_focus();
        line(
            &credits,
            name,
            egui::pos2(area.left(), area.center().y),
            area.right(),
            font.clone(),
            if active { accent } else { muted },
        );
        if active {
            credits.painter().hline(
                area.x_range(),
                area.bottom() - 1.,
                Stroke::new(1_f32, accent),
            );
        }
        if link.clicked() {
            tools.action = Some(RowAction::Artist(
                track.artist_ids.get(i).cloned().unwrap_or_default(),
                name.clone(),
            ));
        }
        controls.push(link.id);
        link.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(name);
        shown += 1;
    }
    if let Some(version) = version.filter(|_| credits.available_width() > 18.) {
        if shown > 0 {
            credits.label(RichText::new("·").size(12.).color(muted));
        }
        line(
            &credits,
            version,
            egui::pos2(credits.cursor().left(), meta_y),
            meta.right(),
            font,
            muted,
        );
    }
    ui.data_mut(|d| d.insert_temp(focus_list, controls));
    if cmd.is_none() && tools.action.is_none() && response.clicked() {
        cmd = Some(PlayerCommand::Select { index });
    }
    cmd
}

#[cfg(test)]
#[path = "../../../tests/native/queue_origin.rs"]
mod tests;
