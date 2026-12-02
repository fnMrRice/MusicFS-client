use crate::{
    i18n::tr,
    icons,
    ui::{
        card_grid,
        data::{Pages, Services},
        navigation::Screen,
        style,
    },
};
use eframe::egui::{self, FontId, Rect, Stroke, StrokeKind};
use musicfs_server_adapter::Playlist;

mod editor;
mod entries;
mod rules;

#[cfg(test)]
#[path = "../../../../tests/native/local_playlist_management.rs"]
mod tests;

use editor::{Editor, Outcome};

#[derive(Default)]
pub(crate) struct LocalPlaylists {
    editor: Option<Editor>,
}

pub(crate) enum LocalAction {
    Open(Screen),
    More,
    Refresh,
}

impl LocalPlaylists {
    pub(crate) fn list(
        &mut self,
        ui: &mut egui::Ui,
        lists: &Pages<Playlist>,
    ) -> Option<LocalAction> {
        let mut action = None;
        ui.horizontal(|ui| {
            if style::primary(ui, tr("新建歌单"), true).clicked() {
                self.editor = Some(Editor::new(None));
            }
            let count = (1 + lists.items.len()).to_string();
            let label = if lists.started
                && !lists.busy()
                && lists.error.is_none()
                && lists.next.is_none()
            {
                tr("{0} 个歌单")
            } else {
                tr("已加载 {0} 个歌单")
            };
            ui.weak(label.replace("{0}", &count));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::button(ui, "refresh", tr("刷新"), 34., 18.).clicked() {
                    action = Some(LocalAction::Refresh);
                }
            });
        });
        ui.add_space(6.);
        egui::ScrollArea::vertical()
            .id_salt("personal-playlists")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if let Some(screen) = cards(ui, &lists.items) {
                    action = Some(LocalAction::Open(screen));
                }
                if let Some(error) = &lists.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                    if style::button(ui, tr("重试")).clicked() {
                        action = Some(if lists.items.is_empty() || lists.next.is_none() {
                            LocalAction::Refresh
                        } else {
                            LocalAction::More
                        });
                    }
                } else if lists.busy() || !lists.started {
                    ui.spinner();
                } else if action.is_none()
                    && lists.can_load_more()
                    && crate::ui::page_end_visible(ui)
                {
                    action = Some(LocalAction::More);
                }
            });
        action
    }

    pub(crate) fn detail(&mut self, ui: &mut egui::Ui, playlist: &Playlist) {
        if style::button(ui, tr("编辑歌单")).clicked() {
            self.editor = Some(Editor::new(Some(playlist.id.clone())));
        }
    }

    pub(crate) fn dialogs(
        &mut self,
        ctx: &egui::Context,
        svc: Services<'_>,
        lists: &Pages<Playlist>,
    ) -> bool {
        let Some(editor) = &mut self.editor else {
            return false;
        };
        match editor.show(ctx, svc, lists) {
            Outcome::Stay => false,
            Outcome::Close => {
                self.editor = None;
                false
            }
            Outcome::Saved => {
                self.editor = None;
                true
            }
        }
    }
}

fn cards(ui: &mut egui::Ui, items: &[Playlist]) -> Option<Screen> {
    let width = ui.available_width();
    let gap = ui.spacing().item_spacing.x;
    let cols = ((width + gap) / (254. + gap)).floor().clamp(1., 4.) as usize;
    let cell = egui::vec2(((width + gap) / cols as f32 - gap).max(1.), 82.);
    let mut chosen = None;
    let count = 1 + items.len();
    card_grid(ui, count, cols, cell, |ui, index, rect, response| {
        let playlist = index.checked_sub(1).map(|i| &items[i]);
        let (name, icon, status) = match playlist {
            None => (Screen::Favorites.label(), "heart", tr("默认歌单")),
            Some(playlist) => {
                let status = if playlist.snapshot_revision == 0 {
                    tr("尚未发布")
                } else if playlist.stale {
                    tr("有待发布的更改")
                } else {
                    tr("已发布")
                };
                (playlist.name.as_str(), "queue", status)
            }
        };
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
        if response.clicked() {
            chosen = Some(match playlist {
                None => Screen::Favorites,
                Some(playlist) => Screen::Playlist(playlist.id.clone()),
            });
        }
        if !ui.is_rect_visible(rect) {
            return;
        }
        let dark = ui.visuals().dark_mode;
        let fill = style::interaction(ui, &response).color(
            style::surface(dark),
            style::hovered(dark),
            style::accent_soft(ui),
        );
        let edge = if response.has_focus() {
            style::accent(ui)
        } else {
            style::line(dark)
        };
        ui.painter()
            .rect(rect, 9, fill, Stroke::new(1_f32, edge), StrokeKind::Inside);
        let inside = rect.shrink(13.);
        let tile = Rect::from_min_size(inside.left_top(), egui::Vec2::splat(inside.height()));
        ui.painter().rect_filled(tile, 9, style::accent_soft(ui));
        icons::paint(
            ui,
            icon,
            tile.shrink(tile.width() * 0.24),
            style::accent(ui),
        );
        let x = tile.right() + 12.;
        let color = style::text(dark);
        let mut title = egui::text::LayoutJob::simple(
            name.to_owned(),
            style::bold(ui, 15.),
            color,
            (inside.right() - x).max(1.),
        );
        title.wrap.max_rows = 1;
        let title = ui.fonts(|f| f.layout_job(title));
        let painter = ui.painter_at(inside);
        painter.galley(egui::pos2(x, inside.top() + 6.), title, color);
        painter.text(
            egui::pos2(x, inside.bottom() - 6.),
            egui::Align2::LEFT_BOTTOM,
            status,
            FontId::proportional(12.),
            style::muted(dark),
        );
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(name);
    });
    chosen
}
