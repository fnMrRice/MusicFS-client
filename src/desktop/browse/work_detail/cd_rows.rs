use super::{
    cd::{self, Album, Recording, Version},
    queue_track, style, tr, ActiveRecording, BrowseAction, PackageAudio, Work, WorkType,
};
use eframe::egui::{self, Ui};

pub(super) fn credits(ui: &mut Ui, work: &Work, kind: &WorkType) {
    let mut groups: Vec<(&str, Vec<&str>)> = Vec::new();
    for c in &work.credits {
        let index = groups
            .iter()
            .position(|(role, _)| *role == c.role)
            .unwrap_or_else(|| {
                groups.push((&c.role, vec![]));
                groups.len() - 1
            });
        if !groups[index].1.contains(&c.name.as_str()) {
            groups[index].1.push(&c.name);
        }
    }
    for (role, names) in groups {
        ui.horizontal_wrapped(|ui| {
            ui.weak(tr(kind.role_label(role)));
            ui.label(names.join("  /  "));
        });
    }
}

pub(super) fn description(ui: &mut Ui, work: &Work) {
    let width = ui.available_width();
    let credit_width = (width * 0.28).clamp(75., 260.);
    let title_width = (width - credit_width - 46.).max(40.);
    for line in work.description.lines() {
        if let Some((n, text)) = cd::numbered(line) {
            let (name, title) = text
                .split_once(" - ")
                .filter(|(name, _)| work.credits.iter().any(|c| c.name == *name))
                .unwrap_or(("", text));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                label(ui, 30., &format!("{n:02}"), true);
                label(ui, title_width, title, false);
                label(ui, credit_width, name, true);
            });
        } else if cd::disc_number(line).is_some() {
            ui.add_space(5.);
            ui.strong(line);
        } else if !line.is_empty() {
            ui.label(line);
        }
    }
}

fn version<'a>(track: &'a Recording, pack: &PackageAudio, prefer: &str) -> Option<&'a Version> {
    // 同等条件下沿用登记的来源，其后才按编码顺序选择。
    track.versions.iter().min_by_key(|v| {
        (
            pack.audio[v.index].source_track_id.is_none(),
            !prefer.is_empty() && v.format != prefer,
        )
    })
}

fn queue_recording(track: &Recording, pack: &PackageAudio, prefer: &str) -> Option<super::Track> {
    let v = version(track, pack, prefer)?;
    let mut item = queue_track(&pack.audio[v.index])?;
    item.title.clone_from(&track.title);
    item.cue = track.cue;
    item.duration_ms = track.duration_ms(item.duration_ms);
    if !v.format.is_empty() {
        item.version_name = Some(v.format.clone());
    }
    Some(item)
}

fn label(ui: &mut Ui, width: f32, text: &str, muted: bool) {
    let color = if muted {
        style::muted(ui.visuals().dark_mode)
    } else {
        style::text(ui.visuals().dark_mode)
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 24.), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text));
    paint_text(ui, rect, text, color, egui::TextStyle::Body);
    response.on_hover_text(text);
}

fn paint_text(ui: &Ui, rect: egui::Rect, text: &str, color: egui::Color32, style: egui::TextStyle) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let galley = egui::WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        rect.width(),
        style,
    );
    ui.painter_at(rect).galley(
        egui::pos2(rect.left(), rect.center().y - galley.size().y / 2.),
        galley,
        color,
    );
}

pub(super) fn show(
    ui: &mut Ui,
    pack: &PackageAudio,
    album: &mut Album,
    current: Option<ActiveRecording<'_>>,
) -> Option<BrowseAction> {
    let mut action = None;
    ui.horizontal_wrapped(|ui| {
        let mut selected = album.current;
        for &disc in album
            .discs
            .range(1..)
            .chain(album.discs.get_key_value(&0))
            .map(|(n, _)| n)
        {
            if album.discs.len() > 1 || disc > 0 {
                let name = if disc == 0 {
                    tr("未编号").to_owned()
                } else {
                    format!("Disc {disc}")
                };
                ui.selectable_value(&mut selected, disc, name);
            }
        }
        if selected != album.current {
            album.select(selected);
            ui.ctx().request_repaint();
        }
        let Some(tracks) = album.discs.get(&album.current) else {
            return;
        };
        ui.weak(tr("{0} 条音轨").replace("{0}", &tracks.len().to_string()));
        if album.formats.len() > 1 {
            egui::ComboBox::from_id_salt("cd-format")
                .selected_text(if album.preferred.is_empty() {
                    tr("默认")
                } else {
                    &album.preferred
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut album.preferred, String::new(), tr("默认"));
                    for f in &album.formats {
                        ui.selectable_value(&mut album.preferred, f.clone(), f);
                    }
                })
                .response
                .on_hover_text(tr("优先格式"));
        }
        let playable = tracks.iter().any(|t| {
            t.versions
                .iter()
                .any(|v| pack.audio[v.index].source_track_id.is_some())
        });
        if style::add_button(ui, playable, egui::Button::new(tr("播放此碟"))).clicked() {
            action = Some(BrowseAction::PlayAll(
                tracks
                    .iter()
                    .filter_map(|t| queue_recording(t, pack, &album.preferred))
                    .collect(),
            ));
        }
    });
    let tracks = album.discs.get(&album.current)?;
    if tracks.is_empty() {
        ui.weak(tr("此碟暂无曲目。"));
        return None;
    }
    let width = ui.available_width();
    let wide = width >= 470.;
    let composer_width = if wide {
        (width * 0.23).clamp(100., 280.)
    } else {
        0.
    };
    let title_width = (width - composer_width - 180.).max(40.);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        label(ui, 30., "#", true);
        label(ui, title_width, tr("曲名"), true);
        if wide {
            label(ui, composer_width, tr("作者"), true);
        }
        label(ui, 52., tr("格式"), true);
        label(ui, 44., tr("时长"), true);
    });
    ui.separator();
    for (i, track) in tracks.iter().enumerate() {
        let v = version(track, pack, &album.preferred);
        let node = v.map(|v| &pack.audio[v.index]);
        let number = track
            .number
            .map_or_else(|| format!("{:02}", i + 1), |n| format!("{n:02}"));
        let response = ui
            .push_id((album.current, i, node.map(|n| &n.id)), |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    label(ui, 30., &number, true);
                    let stacked = !wide && !track.composer.is_empty();
                    let title = &track.title;
                    let size = egui::vec2(title_width, if stacked { 42. } else { 32. });
                    let source = node.and_then(|n| n.source_track_id.as_ref());
                    let can_play = source.is_some();
                    let (rect, play) = ui.allocate_exact_size(
                        size,
                        if can_play {
                            egui::Sense::click()
                        } else {
                            egui::Sense::hover()
                        },
                    );
                    play.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, can_play, title)
                    });
                    let active = current.filter(|item| {
                        source.map(String::as_str) == Some(item.source) && item.cue == track.cue
                    });
                    if let Some(item) = active {
                        ui.painter().rect_filled(
                            rect.expand2(egui::vec2(3., 0.)),
                            4,
                            style::accent_soft(ui),
                        );
                        ui.ctx().accesskit_node_builder(play.id, |node| {
                            node.set_description(tr(item.state));
                        });
                    }
                    let ink = if !can_play {
                        style::muted(ui.visuals().dark_mode)
                    } else if active.is_some() || play.hovered() || play.has_focus() {
                        style::accent(ui)
                    } else {
                        ui.visuals().text_color()
                    };
                    if stacked {
                        let top = egui::Rect::from_min_max(
                            rect.min,
                            egui::pos2(rect.right(), rect.center().y),
                        );
                        let bottom = egui::Rect::from_min_max(
                            egui::pos2(rect.left(), rect.center().y),
                            rect.max,
                        );
                        paint_text(ui, top, title, ink, egui::TextStyle::Body);
                        paint_text(
                            ui,
                            bottom,
                            &track.composer,
                            style::muted(ui.visuals().dark_mode),
                            egui::TextStyle::Small,
                        );
                    } else {
                        paint_text(ui, rect, title, ink, egui::TextStyle::Body);
                    }
                    let play = play.on_hover_text(title);
                    if can_play && play.clicked() {
                        action =
                            queue_recording(track, pack, &album.preferred).map(BrowseAction::Play);
                    }
                    if wide {
                        label(ui, composer_width, &track.composer, true);
                    }
                    let Some(v) = v else {
                        label(ui, 124., tr("未关联音频"), true);
                        return;
                    };
                    if !can_play {
                        label(ui, 124., tr("不可播放"), true);
                        return;
                    }
                    label(ui, 52., &v.format, true);
                    let duration = track
                        .duration_ms(node.and_then(|n| n.duration_ms))
                        .map(|n| format!("{}:{:02}", n / 60000, n / 1000 % 60))
                        .unwrap_or_else(|| "—".into());
                    label(ui, 44., &duration, true);
                    if let Some(source) = source {
                        let more = crate::icons::button(ui, "more", tr("更多操作"), 26., 16.);
                        let menu = more.id.with("audio-menu");
                        if more.clicked() {
                            ui.memory_mut(|m| m.toggle_popup(menu));
                        }
                        if egui::popup_below_widget(
                            ui,
                            menu,
                            &more,
                            egui::PopupCloseBehavior::CloseOnClick,
                            |ui| style::button(ui, tr("忽略此来源")).clicked(),
                        ) == Some(true)
                        {
                            action = Some(BrowseAction::IgnoreSource(source.clone()));
                        }
                    }
                })
                .response
            })
            .inner;
        ui.painter().hline(
            response.rect.x_range(),
            response.rect.bottom(),
            ui.visuals().widgets.noninteractive.bg_stroke,
        );
    }
    action
}

#[cfg(test)]
#[path = "cd_detail_tests.rs"]
mod detail_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browse::work_detail::AudioNode;
    pub(super) fn node(directory: &str, format: &str, id: &str) -> AudioNode {
        AudioNode {
            id: id.into(),
            filename: format!("01. A-B - Title.{format}"),
            directory: directory.into(),
            title: "Title".into(),
            group: directory.into(),
            order: 1,
            composers: vec!["A-B".into()],
            artists: vec![],
            source_track_id: Some(id.into()),
            duration_ms: Some(10000),
            cover_object_id: None,
            album: None,
        }
    }
    #[test]
    fn editions_share_one_row_within_the_same_disc_and_play_the_selected_source() {
        let mut pack = PackageAudio {
            id: "album".into(),
            name: "Album".into(),
            kind: "cd_dump".into(),
            audio: vec![
                node("FLAC/Album DISC1", "flac", "lossless"),
                node("Disk 01/MP3", "mp3", "portable"),
                node("CD 02", "wav", "second"),
                node("Bonus/Disc2", "wav", "extra"),
            ],
        };
        let description = "Disc 1\n01. A - B - Title\n\nDisc 2\n01. A-B - Title\n01. A-B - Title";
        let album = Album::new(&pack, description);
        assert!(album.matches_description);
        assert_eq!(album.discs[&1].len(), 1);
        assert_eq!(album.discs[&2].len(), 2);
        let rec = &album.discs[&1][0];
        assert_eq!(
            pack.audio[version(rec, &pack, "MP3").unwrap().index].id,
            "portable"
        );
        assert_eq!(
            pack.audio[version(rec, &pack, "WAV").unwrap().index].id,
            "lossless"
        );
        pack.audio[0].source_track_id = None;
        assert_eq!(
            pack.audio[version(rec, &pack, "FLAC").unwrap().index].id,
            "portable"
        );
    }
}
