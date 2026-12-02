use super::{field_name, CdAlbumInput, CdScraper, Search};
use crate::{
    i18n::tr,
    icons,
    ui::style::{self, ComboBoxMotion},
};
use eframe::egui::{self, ComboBox, Frame, Margin, RichText, Ui};

pub(super) fn header(ui: &mut Ui, existing: bool, album: &str) -> egui::Rect {
    Frame::new()
        .inner_margin(Margin::symmetric(22, 16))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.;
                let (rect, _) =
                    ui.allocate_exact_size(egui::Vec2::splat(38.), egui::Sense::hover());
                ui.painter().rect_filled(rect, 10, style::accent_soft(ui));
                icons::paint(ui, "search", rect.shrink(9.), style::accent(ui));
                ui.vertical(|ui| {
                    let title = if existing {
                        tr("搜索在线资料")
                    } else {
                        tr("搜索专辑信息")
                    };
                    ui.heading(RichText::new(title).font(style::bold(ui, 20.)));
                    if !album.trim().is_empty() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(album)
                                    .size(13.)
                                    .color(style::muted(ui.visuals().dark_mode)),
                            )
                            .truncate(),
                        )
                        .on_hover_text(album);
                    }
                });
            });
        })
        .response
        .rect
}

impl Search {
    pub(super) fn form(&mut self, ui: &mut Ui, source: &CdScraper, data: &CdAlbumInput) -> bool {
        let sources = self.sources.value.as_deref().unwrap_or_default();
        let mut next = None;
        let mut changed = false;
        if ui.available_width() >= 390. {
            ui.columns(2, |cols| {
                next = source_picker(&mut cols[0], sources, source);
                changed = field_picker(&mut cols[1], source, &mut self.field);
            });
        } else {
            next = source_picker(ui, sources, source);
            ui.add_space(4.);
            changed = field_picker(ui, source, &mut self.field);
        }
        let source = if let Some(next) = next.as_ref() {
            self.set_source(next, data);
            ui.ctx().request_repaint();
            next
        } else {
            source
        };

        let mut submit = false;
        let mut edit = |ui: &mut Ui, label, value: &mut String, limit, hint| {
            ui.add_space(6.);
            let label = ui.label(label);
            let response = ui
                .add(
                    egui::TextEdit::singleline(value)
                        .id_salt(label.id)
                        .desired_width(f32::INFINITY)
                        .margin(Margin::symmetric(10, 8))
                        .char_limit(limit)
                        .hint_text(hint),
                )
                .labelled_by(label.id);
            changed |= response.changed();
            submit |= response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        };
        if source.requires_disc_toc {
            edit(
                ui,
                tr("光盘目录（TOC）"),
                &mut self.toc,
                1024,
                "0:14920:32845",
            );
            ui.weak(tr("按顺序用冒号分隔各轨起始扇区和结束扇区的下一扇区。"));
        } else if !source.requires_external_id {
            edit(ui, tr("标题或关键词"), &mut self.title, 256, "");
        }
        let gd3 = source.external_id_namespace.as_deref() == Some("gd3");
        if !source.requires_disc_toc || gd3 || source.requires_external_id {
            let label = if source.requires_external_id {
                tr("来源编号")
            } else if gd3 {
                tr("GD3 发行编号（可选）")
            } else {
                tr("来源编号（可选）")
            };
            edit(ui, label, &mut self.external, 256, "");
        }
        if gd3 {
            ui.weak(tr("读取完整发行资料可能扣除 GD3 账号的查询额度。"));
        }
        if !source.available {
            ui.weak(tr("此来源当前不可用，请检查服务端配置。"));
        }
        if changed {
            self.results = Default::default();
            self.pictures.clear();
        }
        submit
    }
}

fn source_picker(ui: &mut Ui, sources: &[CdScraper], selected: &CdScraper) -> Option<CdScraper> {
    let label = ui.label(tr("资料来源"));
    let mut next = None;
    ComboBox::from_id_salt("metadata-source")
        .width(ui.available_width())
        .selected_text(&selected.name)
        .truncate()
        .show_animated(ui, |ui| {
            for source in sources {
                let current = selected.plugin_id == source.plugin_id;
                if style::selectable(ui, current, &source.name).clicked() && !current {
                    next = Some(source.clone());
                }
            }
        })
        .response
        .labelled_by(label.id);
    next
}

fn field_picker(ui: &mut Ui, source: &CdScraper, selected: &mut String) -> bool {
    let label = ui.label(tr("查找内容"));
    let mut changed = false;
    ComboBox::from_id_salt("metadata-field")
        .width(ui.available_width())
        .selected_text(field_name(selected))
        .truncate()
        .show_animated(ui, |ui| {
            for field in &source.fields {
                changed |= style::selectable_value(ui, selected, field.clone(), field_name(field))
                    .changed();
            }
        })
        .response
        .labelled_by(label.id);
    changed
}
