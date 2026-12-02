use crate::{i18n::tr, ui::style};
use eframe::egui;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Default, Deserialize, Serialize)]
struct Directory {
    id: String,
    path: String,
}

pub(super) fn value(raw: &str) -> Option<Value> {
    let rows: Vec<Directory> = serde_json::from_str(raw).ok()?;
    if rows
        .iter()
        .any(|r| r.id.trim().is_empty() || r.path.trim().is_empty())
    {
        return None;
    }
    serde_json::to_value(rows).ok()
}

pub(super) fn show(ui: &mut egui::Ui, title: egui::RichText, draft: &mut String, read_only: bool) {
    let Ok(mut rows) = serde_json::from_str::<Vec<Directory>>(draft) else {
        ui.label(title);
        ui.colored_label(ui.visuals().error_fg_color, tr("目录列表格式无效"));
        return;
    };
    let add = ui
        .horizontal(|ui| {
            ui.add(egui::Label::new(title).wrap());
            !read_only && style::button(ui, tr("添加目录")).clicked()
        })
        .inner;
    if add {
        rows.push(Directory::default());
    }
    if rows.is_empty() {
        ui.weak(tr("暂无已添加目录"));
    }
    let mut changed = add;
    let mut removed = None;
    for (index, row) in rows.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            ui.horizontal_top(|ui| {
                if !read_only && style::button(ui, tr("移除")).clicked() {
                    removed = Some(index);
                }
                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        let label = ui.label(tr("目录标识"));
                        let response =
                            ui.add(egui::TextEdit::singleline(&mut row.id).desired_width(110.));
                        changed |= response.changed();
                        response.labelled_by(label.id);
                    });
                    let label = ui.label(tr("服务端绝对路径"));
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut row.path).desired_width(f32::INFINITY),
                    );
                    changed |= response.changed();
                    response.labelled_by(label.id);
                });
            });
        });
    }
    if let Some(index) = removed {
        rows.remove(index);
        changed = true;
    }
    if changed {
        *draft = serde_json::json!(rows).to_string();
    }
}
