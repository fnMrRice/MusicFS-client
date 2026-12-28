use super::style;
use crate::i18n::{login_error, tr};
use crate::model::{credentials, DesktopState, Preferences};
use eframe::egui::{self, Align, Layout, RichText, Ui, Vec2};

mod field;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub struct Login {
    endpoint: String,
    token: String,
    remember_password: bool,
    stay_signed_in: bool,
    use_saved: bool,
    form_height: f32,
}

impl Login {
    pub fn new(prefs: &Preferences) -> Self {
        let saved = prefs.saved_login.is_some();
        Self {
            endpoint: if prefs.endpoint.is_empty() {
                "http://127.0.0.1:8080".into()
            } else {
                prefs.endpoint.clone()
            },
            remember_password: saved,
            stay_signed_in: saved && !prefs.password_only,
            use_saved: saved,
            ..Default::default()
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, state: &mut DesktopState) -> bool {
        let mut quit_requested = false;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(style::background(ctx.style().visuals.dark_mode)))
            .show(ctx, |ui| {
                let r = ui.max_rect();
                let artwork = if r.width() >= 680.0 {
                    r.width() * 0.48
                } else {
                    0.0
                };
                if artwork > 0.0 {
                    style::vinyl(
                        ui,
                        egui::Rect::from_min_size(r.min, Vec2::new(artwork, r.height())),
                    );
                }
                let content = if crate::system::has_custom_titlebar(ctx) {
                    super::shell::caption::login_title_bar(ui)
                } else {
                    r
                };
                let right = content.with_min_x(r.left() + artwork);
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(right)
                        .layout(Layout::top_down(Align::Center)),
                    |ui| {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let inset = ((right.height() - self.form_height) * 0.5).max(20.);
                                ui.add_space(if self.form_height > 0. { inset } else { 20. });
                                let width = (ui.available_width() - 48.).clamp(1., 380.);
                                let form = ui.allocate_ui_with_layout(
                                    Vec2::new(width, 0.),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        quit_requested = self.form(ui, state);
                                    },
                                );
                                ui.add_space(20.);
                                let height = form.response.rect.height();
                                if (height - self.form_height).abs() > 0.5 {
                                    self.form_height = height;
                                    ctx.request_discard("Center login form");
                                }
                            });
                    },
                );
            });
        quit_requested
    }

    fn form(&mut self, ui: &mut Ui, state: &mut DesktopState) -> bool {
        let dark = ui.visuals().dark_mode;
        style::note(ui);
        ui.add_space(18.);
        let address = field::Field::Endpoint.show(ui, &mut self.endpoint, !state.busy);
        if state
            .error
            .as_deref()
            .is_some_and(credentials::requires_new_token)
        {
            self.use_saved = false;
        }
        let has_saved_token = state.prefs.saved_login.is_some();
        ui.add_space(6.);
        // 表单只绘制掩码，提交时才从系统凭据库读取令牌。
        let password = field::Field::Token {
            saved: self.use_saved && has_saved_token,
        }
        .show(ui, &mut self.token, !state.busy);
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        if !state.busy && address.lost_focus() && enter {
            password.request_focus();
        }
        if password.changed()
            || (password.has_focus()
                && ui.input(|i| {
                    i.key_pressed(egui::Key::Backspace) || i.key_pressed(egui::Key::Delete)
                }))
        {
            self.use_saved = false;
        }
        if let Some(error) = &state.error {
            let ink = if dark {
                egui::Color32::from_rgb(248, 159, 166)
            } else {
                egui::Color32::from_rgb(151, 49, 64)
            };
            egui::Frame::NONE
                .fill(style::background(dark).lerp_to_gamma(ink, 0.09))
                .corner_radius(7)
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(RichText::new(login_error(error)).size(13.).color(ink));
                });
        }
        ui.add_enabled_ui(!state.busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                style::checkbox_style(ui);
                if style::checkbox(ui, &mut self.remember_password, tr("记住令牌")).changed()
                    && !self.remember_password
                {
                    self.stay_signed_in = false;
                    self.use_saved = false;
                    state.forget();
                }
                if style::checkbox(ui, &mut self.stay_signed_in, tr("保持登录")).changed() {
                    self.remember_password |= self.stay_signed_in;
                    if !self.stay_signed_in {
                        state.stop_auto_login();
                    }
                }
            });
        });
        let saved = self.use_saved && has_saved_token;
        let enabled = !state.busy
            && !self.endpoint.trim().is_empty()
            && (saved || !self.token.trim().is_empty());
        let label = tr(if state.busy {
            "正在连接…"
        } else {
            "登录"
        });
        let submit = ui.vertical_centered(|ui| {
            style::primary_sized(ui, label, enabled, Vec2::new(ui.available_width(), 44.))
        });
        if submit.inner.clicked() || (enabled && password.lost_focus() && enter) {
            let endpoint = self.endpoint.trim().to_owned();
            if saved {
                state.connect_saved(endpoint, self.stay_signed_in, ui.ctx());
            } else {
                egui::text_edit::TextEditState::default().store(ui.ctx(), password.id);
                state.connect(
                    endpoint,
                    std::mem::take(&mut self.token),
                    self.remember_password,
                    self.stay_signed_in,
                    ui.ctx(),
                );
            }
        }
        ui.add_space(8.);
        ui.horizontal_wrapped(|ui| {
            if let Some(language) = super::settings::language_menu(ui, &state.prefs.language) {
                state.prefs.language = language;
                state.save_preferences();
                ui.ctx().request_repaint();
            }
            #[cfg(windows)]
            {
                style::button(ui, tr("退出 MusicFS")).clicked()
            }
            #[cfg(not(windows))]
            {
                false
            }
        })
        .inner
    }
}
