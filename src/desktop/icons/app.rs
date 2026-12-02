use crate::ui::style;
use eframe::egui::{Color32, Context, IconData, Id};
use image::{imageops, GrayAlphaImage};
use std::sync::{Arc, OnceLock};

pub fn viewport_icon(ctx: &Context) -> Arc<IconData> {
    let accent = style::resolved_accent(ctx);
    let id = Id::new("musicfs-viewport-icon");
    ctx.data_mut(|data| {
        if let Some((color, icon)) = data.get_temp::<(Color32, Arc<IconData>)>(id) {
            if color == accent {
                return icon;
            }
        }
        let icon = Arc::new(app_icon(accent, 128));
        data.insert_temp(id, (accent, icon.clone()));
        icon
    })
}

pub fn app_icon(accent: Color32, size: u32) -> IconData {
    // 蒙版由 musicfs.svg 导出：灰度表示唱片文件夹的覆盖率，Alpha 保留底板圆角。
    static MASK: OnceLock<GrayAlphaImage> = OnceLock::new();
    let mask = MASK.get_or_init(|| {
        image::load_from_memory(include_bytes!("../../app/icons/musicfs-mask.png"))
            .expect("Invalid MusicFS icon mask")
            .into_luma_alpha8()
    });
    let mask = imageops::resize(mask, size, size, imageops::FilterType::Lanczos3);
    let ink = style::on_accent(accent);
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for pixel in mask.pixels() {
        let [coverage, alpha] = pixel.0;
        let color = accent.lerp_to_gamma(ink, f32::from(coverage) / 255.);
        rgba.extend_from_slice(&[color.r(), color.g(), color.b(), alpha]);
    }
    IconData {
        rgba,
        width: size,
        height: size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewports_share_the_icon_until_the_accent_changes() {
        let ctx = Context::default();
        style::apply(&ctx, "dark", "miku");
        let first = viewport_icon(&ctx);
        assert!(Arc::ptr_eq(&first, &viewport_icon(&ctx)));
        style::apply(&ctx, "dark", "tianyi");
        let second = viewport_icon(&ctx);
        assert!(!Arc::ptr_eq(&first, &second));
        assert!(second
            .rgba
            .chunks_exact(4)
            .any(|p| p == [102, 204, 255, 255]));
        assert!(Arc::ptr_eq(&second, &viewport_icon(&ctx)));
    }

    #[test]
    fn themed_icons_keep_their_shape_and_paint_the_selected_accent() {
        for size in [16, 32, 128] {
            let blue = app_icon(Color32::BLUE, size);
            let cyan = app_icon(Color32::from_rgb(57, 197, 187), size);
            assert_eq!(blue.rgba.len(), (size * size * 4) as usize);
            assert_eq!(blue.rgba[3], 0);
            assert!(blue.rgba.chunks_exact(4).any(|p| p == [0, 0, 255, 255]));
            assert!(cyan.rgba.chunks_exact(4).any(|p| p == [57, 197, 187, 255]));
            assert!(blue
                .rgba
                .chunks_exact(4)
                .zip(cyan.rgba.chunks_exact(4))
                .all(|(a, b)| a[3] == b[3]));
        }
    }
}
