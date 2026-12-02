use super::{CdRootSetup, Editor, Event, Load, Services};
use crate::{i18n::tr, icons, ui::style};
use eframe::egui::{self, Align, Frame, Layout, Margin, RichText, Ui};

const COMMAND_HEIGHT: f32 = 36.;
const FOOTER_PADDING: i8 = 10;
const BODY_PADDING: i8 = 12;

impl CdRootSetup {
    pub(super) fn dialog(&mut self, ctx: &egui::Context, svc: Services<'_>) -> bool {
        let frame = Frame::window(&ctx.style()).inner_margin(0);
        let room = ctx.screen_rect().shrink(12.).size() - frame.total_margin().sum();
        let padding = if room.x < 480. { 14 } else { 20 };
        let modal = egui::Modal::new(egui::Id::new(crate::work_editor::MODAL_ID))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(room.x.clamp(1., 640.));
                ui.push_id("cd-root-setup", |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 0.;
                    let header = self.header(ui, padding);
                    ui.add(egui::Separator::default().spacing(1.));
                    let body_height = (room.y
                        - header.height()
                        - COMMAND_HEIGHT
                        - 2. * f32::from(FOOTER_PADDING + BODY_PADDING)
                        - 2.)
                        .max(1.);
                    let body = Frame::new()
                        .inner_margin(Margin::symmetric(padding, BODY_PADDING))
                        .show(ui, |ui| self.content(ui, svc, body_height))
                        .inner;
                    ui.add(egui::Separator::default().spacing(1.));
                    let radius = ui.visuals().window_corner_radius;
                    let footer = Frame::new()
                        .fill(style::sidebar(ui.visuals().dark_mode))
                        .corner_radius(egui::CornerRadius {
                            nw: 0,
                            ne: 0,
                            ..radius
                        })
                        .inner_margin(Margin::symmetric(padding, FOOTER_PADDING))
                        .show(ui, |ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(ui.available_width(), COMMAND_HEIGHT),
                                Layout::right_to_left(Align::Center),
                                |ui| self.actions(ui, svc),
                            )
                            .inner
                        })
                        .inner;
                    body.or(footer)
                })
                .inner
            });
        let close = modal.should_close() && self.editor.as_ref().is_none_or(Editor::can_edit);
        match modal.inner {
            Some(Event::Close) => true,
            Some(Event::Saved(_)) => {
                if let (Some(instance), Some((id, _, path))) = (
                    self.selected
                        .and_then(|i| self.sources.value.as_ref()?.get(i)),
                    self.editor.as_ref().and_then(|e| e.selected.first()),
                ) {
                    self.confirmed = Some((
                        musicfs_server_adapter::cd_album::CdLocation {
                            provider_instance_id: instance.instance_id.clone(),
                            root_id: id.clone(),
                            path: ".".into(),
                        },
                        path.clone(),
                    ));
                }
                true
            }
            Some(Event::Reload) => {
                self.editor = None;
                self.config = Load::default();
                ctx.request_repaint();
                false
            }
            None => close,
        }
    }

    fn header(&self, ui: &mut Ui, padding: i8) -> egui::Rect {
        Frame::new()
            .inner_margin(Margin::symmetric(padding, 12))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.;
                    let (rect, _) =
                        ui.allocate_exact_size(egui::Vec2::splat(34.), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 9, style::accent_soft(ui));
                    icons::paint(ui, "folder", rect.shrink(7.), style::accent(ui));
                    ui.heading(RichText::new(tr("选择目录")).font(style::bold(ui, 20.)));
                    if self
                        .editor
                        .as_ref()
                        .is_some_and(|editor| editor.cd_draft_enabled == Some(false))
                    {
                        ui.weak(tr("已禁用"));
                    }
                });
            })
            .response
            .rect
    }

    fn content(&mut self, ui: &mut Ui, svc: Services<'_>, height: f32) -> Option<Event> {
        ui.set_width(ui.available_width());
        ui.set_max_height(height);
        ui.spacing_mut().item_spacing = egui::vec2(8., 5.);
        let instance = self
            .selected
            .and_then(|i| self.sources.value.as_ref()?.get(i));
        if let (Some(editor), Some(instance)) = (&mut self.editor, instance) {
            if editor.can_edit() {
                // 树负责自己的滚动，标题、选项和底栏留在外侧。
                return editor.cd_body(ui, svc, &instance.instance_id);
            }
            return egui::ScrollArea::vertical()
                .id_salt("save-status")
                .min_scrolled_height(height)
                .max_height(height)
                .show(ui, |ui| editor.cd_body(ui, svc, &instance.instance_id))
                .inner;
        }
        egui::ScrollArea::vertical()
            .id_salt("instances")
            .min_scrolled_height(height)
            .max_height(height)
            .show(ui, |ui| self.pick_instance(ui, svc));
        None
    }

    fn actions(&mut self, ui: &mut Ui, svc: Services<'_>) -> Option<Event> {
        let instance = self
            .selected
            .and_then(|i| self.sources.value.as_ref()?.get(i));
        if let (Some(editor), Some(instance)) = (&mut self.editor, instance) {
            return editor.cd_actions(ui, svc, &instance.instance_id);
        }
        let cancel = egui::Button::new(tr("取消")).min_size(egui::vec2(70., COMMAND_HEIGHT));
        style::add_button(ui, true, cancel)
            .clicked()
            .then_some(Event::Close)
    }
}
