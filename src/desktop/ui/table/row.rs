use super::{layout::Columns, widgets::*, *};
use crate::icons;
use egui::Rect;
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
    let ink = if playable {
        ui.visuals().text_color()
    } else {
        style::muted(dark)
    };
    let selected = data.matching.selected(t);
    // 展开版本、重新排序后，虚拟滚动的同一个位置可能换成另一首曲目。
    let ui = &mut ui.new_child(egui::UiBuilder::new().id_salt(key(t)).max_rect(rect));
    let row = view::row_background(ui, rect, current || selected);
    let [check, num, title, artist, album, provider, format, duration, buttons] = c.cells(rect);
    let mut check_ui = contents(ui, check_rect(check), "check");
    style::checkbox_style(&mut check_ui);
    data.matching.row(&mut check_ui, t);
    if current {
        indicator::show(ui, num, status, number);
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
    let source = t.source();
    let provider_name = source.map_or("—", |s| data.providers.label(&s.provider_instance_id));
    let name = if t.title.is_empty() {
        source.map_or("—", |s| s.display_name.as_str())
    } else {
        t.title.as_str()
    };
    let play_label = tr("播放 {0}").replace("{0}", name);
    let play = title_control(
        ui,
        title,
        TitleControl::Play {
            enabled: playable,
            current,
        },
        name,
        &play_label,
    );
    if play.clicked() {
        result = Some(RowEvent::Action(Action::Play, false));
    }
    let mut menu_focus = row.has_focus() || play.has_focus();
    if count > 0 {
        let description = if count > 1 {
            tr("{0} 个来源版本").replace("{0}", &count.to_string())
        } else if !playable {
            tr("不可用").to_owned()
        } else if c.artist == 0. && !t.artists.is_empty() {
            t.artists.join(" / ")
        } else if c.provider == 0. && provider_name != tr("未知来源") {
            provider_name.to_owned()
        } else {
            tr("来源").to_owned()
        };
        let open = data.versions.is_open(i);
        let toggle = tr(if open {
            "收起 {0} 的来源版本"
        } else {
            "展开 {0} 的来源版本"
        })
        .replace("{0}", name);
        let versions = title_control(
            ui,
            second,
            TitleControl::Versions { open },
            &description,
            &toggle,
        );
        menu_focus |= versions.has_focus();
        if versions.clicked() {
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
    label(ui, provider_rect, "provider", provider_name, ink, 13.);
    let fmt = source
        .and_then(|s| s.container.as_ref().or(s.codec.as_ref()))
        .map(|s| s.to_uppercase())
        .unwrap_or_else(|| "—".into());
    label(ui, format, "format", &fmt, ink, 11.);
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
    let (more, action) = action_bar(
        ui,
        buttons,
        name,
        playable,
        saved,
        favorite_label,
        favorite_enabled,
    );
    if let Some(action) = action {
        result = Some(RowEvent::Action(action, false));
    }
    let popup = more.id.with("commands");
    let right_click = !artist_context
        && !album_context
        && ui.rect_contains_pointer(rect)
        && ui.input(|i| i.pointer.secondary_clicked());
    let keyboard = (menu_focus || more.has_focus())
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::F10));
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
    if view::activated(&row) && playable {
        result = Some(RowEvent::Action(Action::Play, false));
    }
    result
}

fn action_bar(
    ui: &mut egui::Ui,
    rect: Rect,
    title: &str,
    playable: bool,
    saved: bool,
    favorite_label: &str,
    favorite_enabled: bool,
) -> (egui::Response, Option<Action>) {
    let mut bar = contents(ui, rect, ("actions", rect.width().round() as u32));
    bar.spacing_mut().item_spacing.x = layout::GAP;
    bar.add_space(layout::INSET);
    let mut action = None;
    // 曲名始终可以播放。空间有限时优先保留收藏、下一首和更多菜单。
    for (count, icon, label, enabled, command) in [
        (5, "play", tr("播放"), playable, Action::Play),
        (
            2,
            "heart",
            favorite_label,
            favorite_enabled,
            Action::Favorite,
        ),
        (3, "next", tr("下一首播放"), playable, Action::Next),
        (4, "queue-add", tr("加入队列"), playable, Action::Queue),
    ] {
        if rect.width() + 0.01 < layout::actions_width(count) {
            continue;
        }
        let response = bar
            .add_enabled_ui(enabled, |ui| {
                if matches!(command, Action::Favorite) {
                    favorite_button(ui, saved, label)
                } else {
                    icons::button(ui, icon, label, layout::BUTTON, 18.)
                }
            })
            .inner;
        view::focus_outline(&bar, &response);
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_description(title));
        if response.clicked() {
            action = Some(command);
        }
    }
    let more = icons::button(&mut bar, "more", tr("更多操作"), layout::BUTTON, 18.);
    view::focus_outline(&bar, &more);
    ui.ctx()
        .accesskit_node_builder(more.id, |node| node.set_description(title));
    (more, action)
}
