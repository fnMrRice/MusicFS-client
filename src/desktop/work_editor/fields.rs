use crate::{i18n::tr, ui::style};
use eframe::egui;
use musicfs_server_adapter::{
    cd_album::{CdAlbumInput, CdInspection, Credit, NamedValue, WorkExternalId},
    WorkType,
};

pub(super) fn apply_inspection(input: &mut CdAlbumInput, found: &CdInspection) {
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

pub(super) fn normalized(data: &CdAlbumInput, tags: &str) -> Result<CdAlbumInput, String> {
    let mut input = data.clone();
    input.tags.clear();
    for tag in tags.lines().map(str::trim).filter(|tag| !tag.is_empty()) {
        if !input.tags.iter().any(|existing| existing == tag) {
            input.tags.push(tag.into());
        }
        if input.tags.len() > 64 || tag.chars().count() > 64 {
            return Err(tr("最多填写 64 个标签，每个标签不超过 64 个字符。").into());
        }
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

fn named_value(ui: &mut egui::Ui, choices: &[NamedValue], key: &mut String) {
    let selected = choices
        .iter()
        .find(|v| v.id == *key)
        .map_or(key.as_str(), |v| v.name.as_str());
    egui::ComboBox::from_id_salt("value-type")
        .selected_text(tr(selected))
        .show_ui(ui, |ui| {
            for value in choices {
                ui.selectable_value(key, value.id.clone(), tr(&value.name));
            }
        });
}

pub(super) fn metadata(
    ui: &mut egui::Ui,
    data: &mut CdAlbumInput,
    kind: &WorkType,
    tags: &mut String,
) {
    let credits_label = ui.label(tr("作品署名"));
    let mut remove = None;
    for (i, credit) in data.credits.iter_mut().enumerate() {
        ui.push_id(("credit", i), |ui| {
            ui.horizontal_wrapped(|ui| {
                named_value(ui, &kind.credit_roles, &mut credit.role);
                ui.add(egui::TextEdit::singleline(&mut credit.name).char_limit(256))
                    .labelled_by(credits_label.id);
                if style::button(ui, tr("移除")).clicked() {
                    remove = Some(i);
                }
            });
        });
    }
    if let Some(i) = remove {
        data.credits.remove(i);
    }
    if ui
        .add_enabled(
            !kind.credit_roles.is_empty() && data.credits.len() < 128,
            egui::Button::new(tr("添加署名")),
        )
        .clicked()
    {
        data.credits.push(Credit {
            role: kind.credit_roles[0].id.clone(),
            name: String::new(),
        });
    }
    let external_label = ui.label(tr("外部编号"));
    let mut remove = None;
    for (i, external) in data.external_ids.iter_mut().enumerate() {
        ui.push_id(("external", i), |ui| {
            ui.horizontal_wrapped(|ui| {
                named_value(ui, &kind.external_id_namespaces, &mut external.namespace);
                ui.add(egui::TextEdit::singleline(&mut external.value).char_limit(256))
                    .labelled_by(external_label.id);
                if style::button(ui, tr("移除")).clicked() {
                    remove = Some(i);
                }
            });
        });
    }
    if let Some(i) = remove {
        data.external_ids.remove(i);
    }
    if ui
        .add_enabled(
            !kind.external_id_namespaces.is_empty() && data.external_ids.len() < 32,
            egui::Button::new(tr("添加编号")),
        )
        .clicked()
    {
        data.external_ids.push(WorkExternalId {
            namespace: kind.external_id_namespaces[0].id.clone(),
            value: String::new(),
        });
    }
    let tags_label = ui.label(tr("标签（每行一个）"));
    ui.add(
        egui::TextEdit::multiline(tags)
            .desired_rows(2)
            .desired_width(f32::INFINITY),
    )
    .labelled_by(tags_label.id);
}
