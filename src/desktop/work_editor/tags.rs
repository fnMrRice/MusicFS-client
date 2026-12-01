use crate::{i18n::tr, ui::style};
use eframe::egui;

fn separator(ch: char) -> bool {
    matches!(ch, ',' | '，' | '\n' | '\r')
}

pub(super) fn format(tags: &[String]) -> String {
    tags.iter()
        .map(|tag| {
            if tag.contains(separator) || tag.starts_with('"') {
                format!("\"{}\"", tag.replace('"', "\"\""))
            } else {
                tag.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

// 已有标签本身可能含逗号。用双引号包住这样的名字，编辑其他字段时能原样保存。
fn quoted_field(text: &str) -> Option<(String, &str)> {
    let mut rest = text.trim_start_matches([' ', '\t']).strip_prefix('"')?;
    let mut tag = String::new();
    while let Some((part, tail)) = rest.split_once('"') {
        tag.push_str(part);
        if let Some(next) = tail.strip_prefix('"') {
            tag.push('"');
            rest = next;
        } else {
            let tail = tail.trim_start_matches([' ', '\t']);
            return if tail.is_empty() {
                Some((tag, tail))
            } else {
                Some((tag, tail.strip_prefix(separator)?))
            };
        }
    }
    None
}

pub(super) fn values(mut text: &str) -> impl Iterator<Item = String> + '_ {
    std::iter::from_fn(move || {
        if text.is_empty() {
            return None;
        }
        if let Some((tag, tail)) = quoted_field(text) {
            text = tail;
            return Some(tag.trim().to_owned());
        }
        let (tag, tail) = text.split_once(separator).unwrap_or((text, ""));
        text = tail;
        Some(tag.trim().to_owned())
    })
    .filter(|tag| !tag.is_empty())
}

pub(super) fn show(ui: &mut egui::Ui, text: &mut String, recent: &[String]) {
    let label = ui.label(tr("标签"));
    ui.add(
        egui::TextEdit::multiline(text)
            .hint_text(tr("用逗号分隔标签"))
            .margin(egui::Margin::symmetric(10, 8))
            .desired_rows(1)
            .desired_width(f32::INFINITY),
    )
    .labelled_by(label.id);
    if recent.is_empty() {
        return;
    }
    let mut entered: Vec<_> = values(text).collect();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().button_padding = egui::vec2(9., 3.);
        ui.spacing_mut().interact_size.y = 24.;
        ui.weak(tr("最近使用的标签"));
        for tag in recent {
            let chip = egui::Button::new(tag.as_str()).corner_radius(12).truncate();
            if style::add_button(ui, !entered.contains(tag), chip).clicked() {
                entered.push(tag.clone());
                *text = format(&entered);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_retains_existing_tags_containing_commas_and_quotes() {
        let tags = ["Rock, Pop", "長編，短編", "\"Live\"", "12\" Single", "OST"].map(String::from);
        assert_eq!(values(&format(&tags)).collect::<Vec<_>>(), tags);
    }
}
