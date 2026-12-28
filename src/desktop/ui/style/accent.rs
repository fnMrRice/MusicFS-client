use super::{blend, contrast_ratio, highlight, hovered, ACCENT};
use eframe::egui::{Color32, Context, Id, Ui, ViewportId};
use mundy::{Interest, Preferences, Subscription};

const MIKU: Color32 = Color32::from_rgb(57, 197, 187);
const TIANYI: Color32 = Color32::from_rgb(102, 204, 255);

pub(in crate::ui) fn watch_appearance(ctx: &Context) -> Subscription {
    let ctx = ctx.clone();
    let interest = Interest::AccentColor | Interest::ReducedMotion;
    Preferences::subscribe(interest, move |prefs: Preferences| {
        let color = prefs.accent_color.0.map(|srgba| {
            let [r, g, b, _] = srgba.to_u8_array();
            Color32::from_rgb(r, g, b)
        });
        ctx.data_mut(|d| d.insert_temp(Id::new("musicfs-system-accent"), color));
        super::motion::set_reduced_motion(
            &ctx,
            prefs.reduced_motion == mundy::ReducedMotion::Reduce,
        );
        ctx.request_repaint_of(ViewportId::ROOT);
    })
}

pub(in crate::ui) fn fill_for(ctx: &Context, key: &str) -> Color32 {
    match key {
        "miku" => MIKU,
        "tianyi" => TIANYI,
        _ => ctx
            .data(|d| d.get_temp::<Option<Color32>>(Id::new("musicfs-system-accent")))
            .flatten()
            .unwrap_or(ACCENT),
    }
}

#[derive(Clone, Copy)]
struct Palette {
    fill: Color32,
    dark_ink: Color32,
    light_ink: Color32,
}

fn readable_ink(fill: Color32, dark: bool) -> Color32 {
    let color = match (dark, fill) {
        (false, MIKU) => Color32::from_rgb(0, 105, 96),
        (false, TIANYI) => Color32::from_rgb(7, 94, 138),
        _ => fill,
    };
    // 文字和细线在悬停底色上也需要可读；色块和原生图标保留原色。
    let background = hovered(dark);
    (0..=20)
        .map(|step| blend(color, highlight(dark), step as f32 / 20.))
        .find(|ink| contrast_ratio(*ink, background) >= 4.5)
        .unwrap_or_else(|| highlight(dark))
}

pub(super) fn set_palette(ctx: &Context, fill: Color32) {
    let palette = Palette {
        fill,
        dark_ink: readable_ink(fill, true),
        light_ink: readable_ink(fill, false),
    };
    ctx.data_mut(|d| d.insert_temp(Id::new("musicfs-accent"), palette));
}

fn palette(ctx: &Context) -> Option<Palette> {
    ctx.data(|d| d.get_temp(Id::new("musicfs-accent")))
}

pub fn resolved_accent(ctx: &Context) -> Color32 {
    palette(ctx).map_or(ACCENT, |p| p.fill)
}

pub fn accent_fill(ui: &Ui) -> Color32 {
    resolved_accent(ui.ctx())
}

pub fn accent(ui: &Ui) -> Color32 {
    palette(ui.ctx()).map_or(ACCENT, |p| {
        if ui.visuals().dark_mode {
            p.dark_ink
        } else {
            p.light_ink
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_changes_update_the_swatch_and_leave_fixed_presets_unchanged() {
        let ctx = Context::default();
        assert_eq!(fill_for(&ctx, "system"), ACCENT);
        for color in [
            Color32::WHITE,
            Color32::BLACK,
            Color32::from_rgb(197, 197, 0),
        ] {
            ctx.data_mut(|d| d.insert_temp(Id::new("musicfs-system-accent"), Some(color)));
            assert_eq!(fill_for(&ctx, "system"), color);
            assert_eq!(fill_for(&ctx, "miku"), MIKU);
            assert_eq!(fill_for(&ctx, "tianyi"), TIANYI);
            set_palette(&ctx, color);
            let palette = palette(&ctx).unwrap();
            assert_eq!(resolved_accent(&ctx), color);
            assert!(contrast_ratio(palette.dark_ink, hovered(true)) >= 4.5);
            assert!(contrast_ratio(palette.light_ink, hovered(false)) >= 4.5);
        }
    }
}
