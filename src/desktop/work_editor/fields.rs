use crate::{
    i18n::tr,
    icons,
    ui::style::{self, ComboBoxMotion},
};
use eframe::egui;
use musicfs_server_adapter::{
    cd_album::{CdAlbumInput, CdInspection, Credit, CueRange, NamedValue, WorkExternalId},
    WorkType,
};
use std::collections::HashSet;

pub(super) fn apply_inspection(input: &mut CdAlbumInput, found: &CdInspection) {
    if input.discs.is_empty() && !found.discs.is_empty() {
        input.discs.clone_from(&found.discs);
    }
    if !found.title.is_empty() {
        input.title.clone_from(&found.title);
    }
    if !found.description.is_empty() {
        input.description.clone_from(&found.description);
    }
    if !found.credits.is_empty() {
        input.credits.clone_from(&found.credits);
    }
    if found.cover_image.is_some() {
        input.cover_image.clone_from(&found.cover_image);
        input.cover_url = None;
    }
    input.disc_toc.clone_from(&found.disc_toc);
}

pub(super) fn clear_inspection(input: &mut CdAlbumInput, last: CdInspection) {
    if input.discs == last.discs {
        input.discs.clear();
    } else {
        // 新目录中同名的文件也可能属于其他录音。保留人工编辑的曲目，重新选择来源。
        for track in input.discs.iter_mut().flat_map(|disc| &mut disc.tracks) {
            track.source.clear();
            track.cue = None;
        }
    }
    if input.title == last.title {
        input.title.clear();
    }
    if input.description == last.description {
        input.description.clear();
    }
    if input.credits.len() == last.credits.len()
        && input
            .credits
            .iter()
            .zip(&last.credits)
            .all(|(a, b)| a.role == b.role && a.name == b.name)
    {
        input.credits.clear();
    }
    if input.cover_image == last.cover_image {
        input.cover_image = None;
    }
    if input.disc_toc == last.disc_toc {
        input.disc_toc = None;
    }
}

fn validate_ranges(input: &CdAlbumInput) -> Result<(), String> {
    let mut ranges = Vec::new();
    for track in input.discs.iter().flat_map(|disc| &disc.tracks) {
        if track.source.trim().is_empty() {
            if track.cue.is_some() {
                return Err(tr("请为 CUE 曲目关联音频。").into());
            }
            continue;
        }
        // 未指定区间的曲目占用整个文件。按路径和起点排序，保留编辑器中的曲序。
        let range = track.cue.unwrap_or(CueRange {
            start_frames: 0,
            end_frames: None,
        });
        if !range.is_valid() {
            return Err(tr("CUE 区间应在 24 小时内，终点须晚于起点。").into());
        }
        ranges.push((track.source.as_str(), range));
    }
    ranges.sort_unstable_by_key(|(path, range)| (*path, range.start_frames));
    for pair in ranges.windows(2) {
        let (source, prev) = pair[0];
        let (next_source, next) = pair[1];
        if source == next_source && prev.end_frames.is_none_or(|end| end > next.start_frames) {
            return Err(tr("同一音频的曲目区间重叠，请检查关联音频。").into());
        }
    }
    Ok(())
}

pub(super) fn normalized(data: &CdAlbumInput, tags: &str) -> Result<CdAlbumInput, String> {
    let mut input = data.clone();
    input.tags.clear();
    for tag in super::tags::values(tags) {
        let too_long = tag.chars().count() > 64;
        if !input.tags.contains(&tag) {
            input.tags.push(tag);
        }
        if input.tags.len() > 64 || too_long {
            return Err(tr("最多填写 64 个标签，每个标签不超过 64 个字符。").into());
        }
    }
    if input.discs.len() > 1 {
        input.disc_toc = None;
    }
    if input.discs.len() > 99 {
        return Err(tr("每张专辑最多 99 张碟。").into());
    }
    let mut discs = HashSet::new();
    for disc in &mut input.discs {
        if disc.number > 999 || !discs.insert(disc.number) {
            return Err(tr("碟号请填写 0 至 999，每张碟使用不同的编号。").into());
        }
        let mut numbers = HashSet::new();
        for t in &mut disc.tracks {
            if !(1..=999).contains(&t.number) || !numbers.insert(t.number) {
                return Err(tr("曲号请填写 1 至 999，同一张碟内的曲号应唯一。").into());
            }
            t.title = t.title.trim().to_owned();
            t.composer = t.composer.trim().to_owned();
            if t.title.is_empty() {
                return Err(tr("请填写曲名。").into());
            }
            if t.title.chars().count() > 256 || t.composer.chars().count() > 256 {
                return Err(tr("曲名和作曲各限 256 个字符。").into());
            }
        }
    }
    validate_ranges(&input)?;
    if serde_json::to_vec(&input.discs).map_or(true, |bytes| bytes.len() > 6 * 1024 * 1024) {
        return Err(tr("分碟资料超过 6 MiB，请缩小封面图片。").into());
    }
    input.title = input.title.trim().into();
    for credit in &mut input.credits {
        credit.name = credit.name.trim().into();
    }
    for external in &mut input.external_ids {
        external.value = external.value.trim().into();
    }
    if input.title.is_empty()
        || input.title.chars().count() > 256
        || input.description.chars().count() > 16384
        || input
            .credits
            .iter()
            .any(|c| c.name.is_empty() || c.name.chars().count() > 256)
        || input
            .external_ids
            .iter()
            .any(|v| v.value.is_empty() || v.value.chars().count() > 256)
    {
        return Err(tr("请完整填写标题、署名和编号。").into());
    }
    Ok(input)
}

fn list_heading(
    ui: &mut egui::Ui,
    title: &str,
    add_label: &str,
    can_add: bool,
) -> (egui::Id, bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.;
        let label = ui.label(title);
        let add = ui.add_enabled(can_add, |ui: &mut egui::Ui| {
            icons::button(ui, "plus", add_label, 28., 16.)
        });
        (label.id, add.clicked())
    })
    .inner
}

fn named_value(
    ui: &mut egui::Ui,
    choices: &[NamedValue],
    key: &mut String,
    value: &mut String,
    label: egui::Id,
    remove_label: &str,
) -> bool {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        let remove = icons::button(ui, "close", remove_label, 28., 14.);
        let selected = choices
            .iter()
            .find(|v| v.id == *key)
            .map_or(key.as_str(), |v| v.name.as_str());
        egui::ComboBox::from_id_salt("value-type")
            .width((ui.available_width() * 0.32).clamp(52., 152.))
            .truncate()
            .selected_text(tr(selected))
            .show_animated(ui, |ui| {
                for choice in choices {
                    style::selectable_value(ui, key, choice.id.clone(), tr(&choice.name));
                }
            })
            .response
            .labelled_by(label);
        ui.add(
            egui::TextEdit::singleline(value)
                .desired_width(f32::INFINITY)
                .margin(egui::Margin::symmetric(9, 7))
                .char_limit(256),
        )
        .labelled_by(label);
        remove.clicked()
    })
    .inner
}

pub(super) fn metadata(
    ui: &mut egui::Ui,
    data: &mut CdAlbumInput,
    kind: &WorkType,
    tags: &mut String,
    recent_tags: &[String],
) {
    let (credits_label, add) = list_heading(
        ui,
        tr("作品署名"),
        tr("添加署名"),
        !kind.credit_roles.is_empty() && data.credits.len() < 128,
    );
    if add {
        data.credits.push(Credit {
            role: kind.credit_roles[0].id.clone(),
            name: String::new(),
        });
    }
    let mut remove = None;
    for (i, credit) in data.credits.iter_mut().enumerate() {
        if ui
            .push_id(("credit", i), |ui| {
                named_value(
                    ui,
                    &kind.credit_roles,
                    &mut credit.role,
                    &mut credit.name,
                    credits_label,
                    tr("移除署名"),
                )
            })
            .inner
        {
            remove = Some(i);
        }
    }
    if let Some(i) = remove {
        data.credits.remove(i);
    }
    let (external_label, add) = list_heading(
        ui,
        tr("外部编号"),
        tr("添加编号"),
        !kind.external_id_namespaces.is_empty() && data.external_ids.len() < 32,
    );
    if add {
        data.external_ids.push(WorkExternalId {
            namespace: kind.external_id_namespaces[0].id.clone(),
            value: String::new(),
        });
    }
    let mut remove = None;
    for (i, external) in data.external_ids.iter_mut().enumerate() {
        if ui
            .push_id(("external", i), |ui| {
                named_value(
                    ui,
                    &kind.external_id_namespaces,
                    &mut external.namespace,
                    &mut external.value,
                    external_label,
                    tr("移除编号"),
                )
            })
            .inner
        {
            remove = Some(i);
        }
    }
    if let Some(i) = remove {
        data.external_ids.remove(i);
    }
    super::tags::show(ui, tags, recent_tags);
}
