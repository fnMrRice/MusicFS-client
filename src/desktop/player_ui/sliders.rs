use super::{lyrics::time, PlayerUi};
use crate::{i18n::tr, ui::style};
use eframe::egui::{
    self, pos2, vec2, Align, Color32, Key, Layout, Rect, Response, Stroke, Ui, UiBuilder,
};

const RADIUS: f32 = 6.;

// egui 的手柄半径默认是交互高度的 1/2.5。扩大命中区域时，保持原生定位范围和可见轨道一致。
fn handle(height: f32) -> egui::style::HandleShape {
    egui::style::HandleShape::Rect {
        aspect_ratio: RADIUS * 2.5 / height,
    }
}

fn value_hint(ui: &Ui, slider: &Response, x: f32, value: String) {
    // 仅绘制提示，防止浮层拦截滑块的悬停与拖动。
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        slider.id.with("value"),
    ));
    let dark = ui.visuals().dark_mode;
    let ink = style::text(dark);
    let text = painter.layout_no_wrap(value, egui::FontId::monospace(12.), ink);
    let size = text.size() + vec2(18., 10.);
    let screen = ui.ctx().screen_rect().shrink(4.);
    let mut top = slider.rect.top() - 10. - size.y;
    if top < screen.top() {
        top = slider.rect.bottom() + 10.;
    }
    let left = (x - size.x / 2.).clamp(screen.left(), (screen.right() - size.x).max(screen.left()));
    let bounds = Rect::from_min_size(pos2(left, top), size);
    painter.rect(
        bounds,
        5,
        style::surface(dark),
        Stroke::new(1_f32, style::line(dark)),
        egui::StrokeKind::Inside,
    );
    painter.galley(bounds.min + vec2(9., 5.), text, ink);
}

pub(super) fn volume(ui: &mut Ui, volume: &mut f32, width: f32) -> bool {
    let slider = ui
        .scope(|ui| {
            ui.spacing_mut().slider_width = width;
            ui.spacing_mut().interact_size.y = 28.;
            ui.set_opacity(0.);
            ui.add(
                egui::Slider::new(volume, 0.0..=1.0)
                    .clamping(egui::SliderClamping::Edits)
                    .smart_aim(false)
                    .step_by(0.01)
                    .handle_shape(handle(28.))
                    .show_value(false),
            )
        })
        .inner;
    slider.widget_info(|| egui::WidgetInfo::slider(true, *volume as f64, tr("音量")));
    let bounds = slider.rect.shrink2(vec2(RADIUS, 0.));
    let x = egui::lerp(bounds.x_range(), *volume);
    let y = bounds.center().y;
    let rail = style::muted(ui.visuals().dark_mode).gamma_multiply(0.65);
    let tint = style::accent(ui);
    let motion = style::interaction_with_hover(ui, &slider, slider.dragged());
    ui.painter()
        .hline(bounds.x_range(), y, Stroke::new(4_f32, rail));
    ui.painter()
        .hline(bounds.left()..=x, y, Stroke::new(4_f32, tint));
    ui.painter()
        .circle_filled(pos2(x, y), 5.5 + 1.5 * motion.hover, tint);
    if slider.hovered() || slider.has_focus() || slider.dragged() {
        value_hint(
            ui,
            &slider,
            bounds.center().x,
            format!("{:.0}%", *volume * 100.),
        );
    }
    slider.changed()
}

impl PlayerUi {
    pub(super) fn timeline(&mut self, ui: &mut Ui, bar: Rect) -> Option<u64> {
        let hit = bar.with_max_y(bar.top() + 22.);
        let mut region = ui.new_child(
            UiBuilder::new()
                .max_rect(hit)
                .layout(Layout::left_to_right(Align::Center)),
        );
        // 保留原生键盘与辅助功能，轨道与指示器单独绘制。
        region.set_clip_rect(hit.intersect(ui.clip_rect()));
        region.set_opacity(0.);
        region.spacing_mut().slider_width = hit.width();
        region.spacing_mut().interact_size.y = hit.height();
        let range = self
            .snapshot
            .seek_range_ms
            .filter(|(start, end)| self.snapshot.seekable && end > start);
        if range.is_none() {
            self.seek_draft = None;
        }
        let (start, end) = range.unwrap_or((0, self.snapshot.duration_ms.unwrap_or(0)));
        let mut target = self
            .seek_draft
            .unwrap_or(self.snapshot.position_ms)
            .clamp(start, end);
        let response = region.add_enabled(
            range.is_some(),
            egui::Slider::new(&mut target, start..=end.max(start.saturating_add(1)))
                .clamping(egui::SliderClamping::Edits)
                .step_by(100.)
                .smart_aim(false)
                .handle_shape(handle(hit.height()))
                .show_value(false),
        );
        // 原生滑块先限制范围再取整，非整百毫秒的结尾需要再限制一次。
        target = target.clamp(start, end);
        let jump = (range.is_some() && response.has_focus() && !response.dragged())
            .then(|| keyboard_jump(ui, start, end, target))
            .flatten();
        if let Some(ms) = jump {
            target = ms;
        }
        response.widget_info(|| {
            egui::WidgetInfo::slider(range.is_some(), target as f64, tr("曲目进度"))
        });
        let changed = range.is_some() && (response.changed() || jump.is_some());
        if changed {
            self.seek_draft = Some(target);
        }
        let active =
            range.is_some() && (response.hovered() || response.has_focus() || response.dragged());
        let expand = style::transition(ui, response.id.with("timeline"), active, 0.15);
        let track = hit.x_range().shrink(RADIUS);
        let fraction = (target - start) as f32 / (end - start).max(1) as f32;
        let thumb = pos2(egui::lerp(track, fraction), hit.top() + 8.);
        paint_timeline(ui, hit, thumb, range.is_some(), active, expand);
        if active {
            let (x, ms) = if let Some(p) = response.hover_pos().filter(|_| !response.dragged()) {
                let ratio = egui::remap_clamp(p.x, track, 0.0..=1.0);
                let steps = ((end - start) as f64 * f64::from(ratio) / 100.).round() as u64;
                (
                    p.x,
                    start.saturating_add(steps.saturating_mul(100)).min(end),
                )
            } else {
                (thumb.x, target)
            };
            value_hint(ui, &response, x, time(ms));
        }
        if response.drag_stopped() || (changed && !response.dragged()) {
            self.seek_draft.take().map(|ms| ms.clamp(start, end))
        } else {
            None
        }
    }
}

fn keyboard_jump(ui: &Ui, start: u64, end: u64, target: u64) -> Option<u64> {
    ui.input_mut(|input| {
        let step = ((end - start) / 10).max(100);
        for (key, next) in [
            (Key::Home, start),
            (Key::End, end),
            (Key::PageUp, target.saturating_add(step).min(end)),
            (Key::PageDown, target.saturating_sub(step).max(start)),
        ] {
            if input.consume_key(egui::Modifiers::NONE, key) {
                return Some(next);
            }
        }
        None
    })
}

fn paint_timeline(ui: &Ui, hit: Rect, thumb: egui::Pos2, enabled: bool, active: bool, expand: f32) {
    let painter = ui.painter();
    let dark = ui.visuals().dark_mode;
    let height = egui::lerp(2.67..=6.67, expand);
    let rest = if dark {
        Color32::WHITE
    } else {
        Color32::from_rgb(198, 204, 210)
    };
    painter.hline(hit.x_range(), thumb.y, Stroke::new(height, rest));
    let ink = if enabled {
        style::accent(ui)
    } else {
        style::muted(dark)
    };
    if enabled {
        painter.hline(hit.left()..=thumb.x, thumb.y, Stroke::new(height, ink));
        // Web 默认主题从暖橙过渡到主题色，其他主题保留单色。
        if style::accent_fill(ui) == style::ACCENT {
            let fill = Rect::from_x_y_ranges(
                hit.left()..=thumb.x,
                (thumb.y - height / 2.)..=(thumb.y + height / 2.),
            );
            let mut gradient = egui::Mesh::default();
            gradient.add_colored_rect(fill, Color32::TRANSPARENT);
            for vertex in &mut gradient.vertices {
                if vertex.pos.x == fill.left() {
                    vertex.color = Color32::from_rgb(255, 154, 118);
                }
            }
            painter.add(gradient);
        }
    }
    if active || expand > 0. {
        painter.circle_filled(thumb, egui::lerp(2.5..=RADIUS, expand), ink);
    } else {
        painter.rect_filled(Rect::from_center_size(thumb, vec2(2.67, 6.67)), 0., ink);
    }
}
