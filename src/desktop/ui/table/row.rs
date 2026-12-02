use super::{layout::Columns, widgets::*, *};
use crate::icons;
use egui::{vec2, Rect};
use musicfs_player_core::Status;

#[derive(Clone, Copy)]
pub(super) enum Action {
    Play,
    Next,
    Queue,
    Favorite,
    Add,
    Versions,
}
pub(super) enum RowEvent {
    Action(Action, bool),
    Credit(crate::ui::CreditLink),
    Origin(musicfs_player_core::PlaybackOrigin),
}

pub(super) fn show(
    ui: &mut egui::Ui,
    rect: Rect,
    c: &Columns,
    data: &mut Catalog,
    actions: &Actions,
    svc: Services<'_>,
    i: usize,
    number: usize,
    favorites: bool,
    active: Option<&str>,
    status: Status,
) -> Option<RowEvent> {
    let t = &data.tracks.items[i];
    let playable = t.default_playable();
    let current = active.is_some()
        && (t
            .source()
            .is_some_and(|s| Some(s.source_track_id.as_str()) == active)
            || (t.forced_source_track_id.is_none()
                && t.sources.as_ref().is_some_and(|g| {
                    g.choices()
                        .any(|s| Some(s.source_track_id.as_str()) == active)
                })));
    let dark = ui.visuals().dark_mode;
    let selected = data.matching.selected(t);
    let row = view::row_background(ui, rect, current || selected);
    let [check, num, title, artist, album, provider, format, duration, buttons] = c.cells(rect);
    let mut check_ui = contents(ui, check_rect(check), "check");
    style::checkbox_style(&mut check_ui);
    data.matching.row(&mut check_ui, t);
    if current {
        playback_indicator(ui, num, status, number);
    } else {
        label(
            ui,
            num,
            "number",
            &number.to_string(),
            style::muted(dark),
            12.,
        );
    }
    let mut result = None;
    let (cover, title, second) = view::title_rects(title);
    data.artwork
        .paint(ui, cover, svc, t.cover().or_else(|| t.online_cover()));
    let count = t.sources.as_ref().map_or(0, |g| g.choices().count());
    let name = if t.title.is_empty() {
        t.source().map_or("—", |s| s.display_name.as_str())
    } else {
        t.title.as_str()
    };
    if title_control(
        ui,
        title,
        TitleControl::Play {
            enabled: playable,
            current,
        },
        name,
        &tr("播放 {0}").replace("{0}", name),
    )
    .clicked()
    {
        result = Some(RowEvent::Action(Action::Play, false));
    }
    if count > 0 {
        let description = if count == 1 {
            tr("1 个来源版本").to_owned()
        } else {
            tr("{0} 个来源版本").replace("{0}", &count.to_string())
        };
        let open = data.versions.is_open(i);
        let toggle = tr(if open {
            "收起 {0} 的来源版本"
        } else {
            "展开 {0} 的来源版本"
        })
        .replace("{0}", name);
        if title_control(
            ui,
            second,
            TitleControl::Versions { open },
            &description,
            &toggle,
        )
        .clicked()
        {
            result = Some(RowEvent::Action(Action::Versions, false));
        }
    } else {
        label(
            ui,
            second,
            "missing",
            tr("暂无可用音源"),
            style::muted(dark),
            11.,
        );
    }
    let (artist_link, artist_context) = credit(
        ui,
        artist,
        &t.artist_credits,
        &t.artists,
        CategoryTab::Artist,
    );
    let (album_link, album_context) = credit(
        ui,
        album,
        &t.album_credits,
        t.album.as_slice(),
        CategoryTab::Album,
    );
    if let Some(nav) = artist_link.or(album_link) {
        result = Some(RowEvent::Credit(nav));
    }
    let source = t.source();
    let provider_name = source.map_or("—", |s| data.providers.label(&s.provider_instance_id));
    let origin = entry_origin(t.added_from.as_ref());
    let mut provider_rect = provider;
    if let Some(origin) = &origin {
        if provider.width() > 1. {
            provider_rect.max.y = provider.center().y;
            let mut link_rect = provider;
            link_rect.min.y = provider.center().y;
            if origin_link(ui, link_rect, origin) {
                result = Some(RowEvent::Origin(origin.clone()));
            }
        }
    }
    label(
        ui,
        provider_rect,
        "provider",
        provider_name,
        ui.visuals().text_color(),
        13.,
    );
    let fmt = source
        .and_then(|s| s.container.as_ref().or(s.codec.as_ref()))
        .map(|s| s.to_uppercase())
        .unwrap_or_else(|| "—".into());
    label(ui, format, "format", &fmt, ui.visuals().text_color(), 11.);
    label(
        ui,
        duration,
        "duration",
        &time(source.and_then(|s| s.duration_ms)),
        style::muted(dark),
        13.,
    );
    let fav = actions.favorites.contains(&t.id, favorites);
    let saved = fav == Some(true);
    let favorite_label = tr(if saved {
        "取消收藏"
    } else {
        "加入收藏"
    });
    let favorite_enabled = fav.is_some() && !t.unresolved && !actions.busy();
    let mut bar = contents(ui, buttons.shrink2(vec2(4., 0.)), "actions");
    bar.spacing_mut().item_spacing.x = 1.;
    let control = |ui: &mut egui::Ui, icon: &str, label: &str, enabled: bool| {
        ui.add_enabled_ui(enabled, |ui| icons::button(ui, icon, label, 38., 18.))
            .inner
    };
    if buttons.width() >= 85. {
        let r = bar
            .add_enabled_ui(favorite_enabled, |ui| {
                favorite_button(ui, saved, favorite_label)
            })
            .inner;
        if r.clicked() {
            result = Some(RowEvent::Action(Action::Favorite, false));
        }
    }
    if buttons.width() >= 158. {
        if control(&mut bar, "next", tr("下一首播放"), playable).clicked() {
            result = Some(RowEvent::Action(Action::Next, false));
        }
        if control(&mut bar, "plus", tr("加入歌单"), !t.unresolved).clicked() {
            result = Some(RowEvent::Action(Action::Add, false));
        }
    }
    let more = control(&mut bar, "more", tr("更多操作"), true);
    let popup = more.id.with("commands");
    let right_click = !artist_context
        && !album_context
        && ui.rect_contains_pointer(rect)
        && ui.input(|i| i.pointer.secondary_clicked());
    let keyboard =
        row.has_focus() && ui.input(|i| i.modifiers.shift && i.key_pressed(egui::Key::F10));
    if more.clicked() || right_click || keyboard {
        ui.memory_mut(|m| m.toggle_popup(popup));
    }
    egui::popup_below_widget(
        ui,
        popup,
        &more,
        egui::PopupCloseBehavior::CloseOnClick,
        |ui| {
            ui.set_min_width(145.);
            if let Some(origin) = &origin {
                let text = tr("来自 {0}").replace("{0}", &crate::ui::origin_label(origin));
                if ui
                    .add_enabled_ui(crate::ui::origins::can_open(origin), |ui| {
                        style::button(ui, &text)
                    })
                    .inner
                    .clicked()
                {
                    result = Some(RowEvent::Origin(origin.clone()));
                    ui.close_menu();
                }
            }
            let multi = selected && data.matching.selected_tracks().len() > 1;
            if !multi {
                let album =
                    credit_info_item(ui, CategoryTab::Album, &t.album_credits, t.album.as_slice());
                let artist =
                    credit_info_item(ui, CategoryTab::Artist, &t.artist_credits, &t.artists);
                if let Some(link) = album.or(artist) {
                    result = Some(RowEvent::Credit(link));
                    ui.memory_mut(|m| m.close_popup());
                }
            }
            let group_can_play = playable
                || (multi
                    && data
                        .matching
                        .selected_tracks()
                        .iter()
                        .any(|r| r.default_playable()));
            for (action, label, enabled) in [
                (Action::Play, tr("播放"), group_can_play),
                (Action::Next, tr("下一首播放"), group_can_play),
                (Action::Queue, tr("加入队列"), group_can_play),
                (
                    Action::Favorite,
                    if multi {
                        tr("加入收藏")
                    } else {
                        favorite_label
                    },
                    if multi {
                        actions.can_favorite_many(data.matching.selected_tracks())
                    } else {
                        favorite_enabled
                    },
                ),
                (Action::Add, tr("加入歌单"), !t.unresolved),
                (Action::Versions, tr("来源版本"), count > 0 && !multi),
            ] {
                if style::add_button(ui, enabled, egui::Button::new(label).frame(false)).clicked() {
                    result = Some(RowEvent::Action(action, multi));
                }
            }
        },
    );
    if row.double_clicked() && playable {
        result = Some(RowEvent::Action(Action::Play, false));
    }
    result
}
