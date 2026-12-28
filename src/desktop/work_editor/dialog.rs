use super::{search, Dialog, EditorEvent};
use crate::{
    i18n::tr,
    icons,
    ui::{style, Services},
};
use eframe::egui::{self, Align, Frame, Layout, Margin, RichText, Ui};

const PADDING: i8 = 22;
const BUTTON_HEIGHT: f32 = 36.;
const FOOTER_PADDING: i8 = 12;

impl Dialog {
    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        svc: Services<'_>,
        recent_tags: &mut Vec<String>,
    ) -> (bool, Option<EditorEvent>) {
        let frame = Frame::window(&ctx.style()).inner_margin(0);
        let room = ctx.screen_rect().shrink(12.).size() - frame.total_margin().sum();
        let compact = room.y < 530.;
        let mut close = false;
        let mut event = None;
        let modal = egui::Modal::new(egui::Id::new(super::MODAL_ID))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(room.x.clamp(1., 680.));
                ui.spacing_mut().item_spacing.y = 0.;
                let header = self.header(ui);
                ui.add(egui::Separator::default().spacing(1.));
                let editing = self.save.is_none();
                let footer_height = if editing {
                    BUTTON_HEIGHT + 2. * f32::from(FOOTER_PADDING) + 1.
                } else {
                    0.
                };
                let body_height = (room.y - header.height() - footer_height - 1.).clamp(
                    1.,
                    if self.data.discs.is_empty() {
                        520.
                    } else {
                        640.
                    },
                );
                egui::ScrollArea::vertical()
                    .id_salt(("work-editor-body", editing))
                    .auto_shrink([false, true])
                    .min_scrolled_height(body_height)
                    .max_height(body_height)
                    .show(ui, |ui| {
                        Frame::new()
                            .inner_margin(Margin::symmetric(PADDING, if compact { 12 } else { 18 }))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing =
                                    egui::vec2(8., if compact { 4. } else { 6. });
                                if let Some(saving) = &mut self.save {
                                    if let Some(id) = saving.poll(ui.ctx(), svc, recent_tags) {
                                        close = true;
                                        event = Some(self.saved(&id));
                                    } else if saving.rejected {
                                        self.error = saving.error.take();
                                        self.save = None;
                                        ui.ctx().request_repaint();
                                    } else {
                                        let (leave, id) = saving.status(ui, svc);
                                        close = leave;
                                        if let Some(id) = id {
                                            event = Some(self.saved(&id));
                                        } else if leave {
                                            event = Some(EditorEvent::Refresh {
                                                kind: self.kind.id.clone(),
                                            });
                                        }
                                    }
                                } else {
                                    event = self.form(ui, svc, compact, recent_tags);
                                }
                            });
                    });
                if editing {
                    ui.add(egui::Separator::default().spacing(1.));
                    close = self.footer(ui, svc);
                }
            });
        (
            close || (modal.should_close() && self.save.is_none()),
            event,
        )
    }

    fn header(&mut self, ui: &mut Ui) -> egui::Rect {
        Frame::new()
            .inner_margin(Margin::symmetric(PADDING, 14))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.;
                    let (rect, _) =
                        ui.allocate_exact_size(egui::Vec2::splat(36.), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 9, style::accent_soft(ui));
                    let icon = match self.kind.id.as_str() {
                        "cd_album" => "album",
                        "asmr" => "headphones",
                        "radio" => "radio",
                        _ => "music",
                    };
                    icons::paint(ui, icon, rect.shrink(8.), style::accent(ui));
                    ui.heading(RichText::new(self.title()).font(style::bold(ui, 21.)));
                    if self.cd_draft() && self.save.is_none() {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if style::add_button(
                                ui,
                                !self.location.busy()
                                    && !self.cover.busy()
                                    && !self.disc_editor.busy(),
                                egui::Button::new(tr("搜索专辑信息")),
                            )
                            .clicked()
                            {
                                self.search = Some(search::Search::new(&self.data));
                            }
                        });
                    }
                });
            })
            .response
            .rect
    }

    fn footer(&mut self, ui: &mut Ui, svc: Services<'_>) -> bool {
        let radius = ui.visuals().window_corner_radius;
        Frame::new()
            .fill(style::sidebar(ui.visuals().dark_mode))
            .corner_radius(egui::CornerRadius {
                nw: 0,
                ne: 0,
                ..radius
            })
            .inner_margin(Margin::symmetric(PADDING, FOOTER_PADDING))
            .show(ui, |ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), BUTTON_HEIGHT),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        let ready = self.detail.is_none()
                            && !self.location.busy()
                            && !self.cover.busy()
                            && !self.disc_editor.busy();
                        if style::primary(ui, self.submit_label(), ready).clicked() {
                            self.submit(ui, svc);
                        }
                        let cancel =
                            egui::Button::new(tr("取消")).min_size(egui::vec2(72., BUTTON_HEIGHT));
                        let close = style::add_button(ui, true, cancel).clicked();
                        if let Some(error) = &self.error {
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(error).color(ui.visuals().error_fg_color),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(error);
                            });
                        }
                        close
                    },
                )
                .inner
            })
            .inner
    }
}
