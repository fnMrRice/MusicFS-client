use crate::{
    i18n::tr,
    icons,
    task::Task,
    ui::{style, Services},
};
use base64::{engine::general_purpose::STANDARD, Engine};
use eframe::egui;
use image::{codecs::jpeg::JpegEncoder, DynamicImage, GenericImageView, ImageReader};
use musicfs_server_adapter::cd_album::CdAlbumInput;
use std::{
    fs::File,
    io::{Cursor, Read},
    path::PathBuf,
};

const MAX_FILE: u64 = 32 * 1024 * 1024;
const JPEG_HEADER: &str = "data:image/jpeg;base64,";

#[derive(Default)]
pub(super) struct Cover {
    picking: Option<Task<Option<String>>>,
    image: Preview,
    error: Option<String>,
}

#[derive(Default)]
pub(crate) struct Preview {
    preview: Option<Task<egui::ColorImage>>,
    key: Option<String>,
    texture: Option<egui::TextureHandle>,
    error: Option<String>,
}

impl Preview {
    fn update(&mut self, ui: &egui::Ui, svc: Services<'_>, source: Option<&str>) {
        if self.key.as_deref() != source {
            self.key = source.map(str::to_owned);
            self.texture = None;
            self.error = None;
            self.preview = self.key.clone().map(|source| {
                let server = svc.server.clone();
                Task::spawn(svc.runtime, ui.ctx(), async move {
                    let bytes = if let Some(payload) = source
                        .strip_prefix(JPEG_HEADER)
                        .or_else(|| source.strip_prefix("data:image/png;base64,"))
                    {
                        STANDARD
                            .decode(payload)
                            .map_err(|_| "Invalid cover data.")?
                    } else {
                        server.work_cover_bytes(&source).await?
                    };
                    tokio::task::spawn_blocking(move || {
                        let thumb = decode(bytes)?.thumbnail(160, 160).to_rgba8();
                        Ok(egui::ColorImage::from_rgba_unmultiplied(
                            [thumb.width() as usize, thumb.height() as usize],
                            thumb.as_raw(),
                        ))
                    })
                    .await
                    .map_err(|_| "Cover preview interrupted.")?
                })
            });
        }
        if let Some(result) = self.preview.as_mut().and_then(Task::poll) {
            self.preview = None;
            match result {
                Ok(image) => {
                    self.texture = Some(ui.ctx().load_texture(
                        "draft-cover",
                        image,
                        egui::TextureOptions::LINEAR,
                    ))
                }
                Err(error) => self.error = Some(error),
            }
        }
    }

    pub(crate) fn paint(
        &mut self,
        ui: &egui::Ui,
        rect: egui::Rect,
        svc: Services<'_>,
        source: &str,
    ) -> bool {
        self.update(ui, svc, Some(source));
        if let Some(texture) = &self.texture {
            let size = texture.size_vec2();
            let fit = size * (rect.width() / size.x).min(rect.height() / size.y);
            egui::Image::new(texture)
                .corner_radius(7)
                .paint_at(ui, egui::Rect::from_center_size(rect.center(), fit));
            return true;
        }
        false
    }
    pub fn show(&mut self, ui: &mut egui::Ui, svc: Services<'_>, source: Option<&str>) {
        self.update(ui, svc, source);
        if let Some(texture) = &self.texture {
            ui.add(egui::Image::new(texture).max_size(egui::Vec2::splat(110.)));
        }
        if self.preview.is_some() {
            ui.spinner();
        }
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
    }
}

impl Cover {
    pub fn busy(&self) -> bool {
        self.picking.is_some()
    }

    fn tile(&self, ui: &mut egui::Ui) -> egui::Response {
        let width = ui.available_width();
        // 窄窗采用单列表单，此时缩小封面以留出更多可见字段。
        let side = if width > 180. { 108. } else { width.min(144.) };
        let (rect, response) =
            ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::click());
        let label = tr("选择封面图片");
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
        });
        let dark = ui.visuals().dark_mode;
        let accent = style::accent(ui);
        let dragging = ui.input(|i| !i.raw.hovered_files.is_empty());
        let motion = style::interaction_with_hover(ui, &response, dragging);
        let fill = style::accent_soft(ui);
        let edge = motion.color(fill.lerp_to_gamma(accent, 0.3), accent, accent);
        ui.painter().rect_filled(
            rect,
            9,
            motion.color(fill, fill.lerp_to_gamma(accent, 0.07), fill),
        );

        if let Some(texture) = &self.image.texture {
            let size = texture.size_vec2();
            let fitted = size * (side / size.max_elem());
            egui::Image::new(texture)
                .corner_radius(8)
                .paint_at(ui, egui::Rect::from_center_size(rect.center(), fitted));
            let badge = rect.right_bottom() - egui::Vec2::splat(17.);
            ui.painter().circle_filled(badge, 11., style::surface(dark));
            icons::paint(
                ui,
                "plus",
                egui::Rect::from_center_size(badge, egui::Vec2::splat(13.)),
                accent,
            );
        } else if self.image.preview.is_none() && !self.busy() {
            paint_placeholder(ui, rect, label);
        }
        if self.busy() || self.image.preview.is_some() {
            egui::Spinner::new().color(accent).paint_at(
                ui,
                egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(24.)),
            );
        }
        ui.painter().rect_stroke(
            rect,
            9,
            egui::Stroke::new(
                if response.has_focus() || dragging {
                    2_f32
                } else {
                    1_f32
                },
                edge,
            ),
            egui::StrokeKind::Inside,
        );
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{label}\n{}", tr("也可将封面图片拖入此窗口。")))
    }

    pub fn show(&mut self, ui: &mut egui::Ui, svc: Services<'_>, data: &mut CdAlbumInput) {
        self.field(
            ui,
            svc,
            &mut data.cover_image,
            &mut data.cover_url,
            tr("专辑封面"),
            true,
        )
    }
    pub(super) fn field(
        &mut self,
        ui: &mut egui::Ui,
        svc: Services<'_>,
        image: &mut Option<String>,
        url: &mut Option<String>,
        label: &str,
        drop_files: bool,
    ) {
        if let Some(result) = self.picking.as_mut().and_then(Task::poll) {
            self.picking = None;
            match result {
                Ok(Some(value)) => {
                    *image = Some(value);
                    *url = None;
                }
                Ok(None) => {}
                Err(err) => self.error = Some(err),
            }
        }
        if !label.is_empty() {
            ui.label(label);
        }
        self.image
            .update(ui, svc, image.as_deref().or(url.as_deref()));
        let has_source = image.is_some() || url.is_some();
        if ui
            .add_enabled(!self.busy(), |ui: &mut egui::Ui| self.tile(ui))
            .clicked()
        {
            self.error = None;
            self.picking = Some(Task::spawn(svc.runtime, ui.ctx(), async {
                tokio::task::spawn_blocking(|| {
                    crate::ui::pick_cover_file()?.map(read_file).transpose()
                })
                .await
                .map_err(|_| "Cover selection interrupted.")?
            }));
        }
        if has_source && style::small_button(ui, tr("移除封面")).clicked() {
            self.picking = None;
            *url = None;
            *image = None;
        }
        if drop_files && !self.busy() {
            let dropped = ui.input(|i| {
                i.raw
                    .dropped_files
                    .first()
                    .and_then(|file| file.path.clone())
            });
            if let Some(path) = dropped {
                self.error = None;
                self.picking = Some(Task::spawn(svc.runtime, ui.ctx(), async move {
                    tokio::task::spawn_blocking(move || read_file(path).map(Some))
                        .await
                        .map_err(|_| "Cover loading interrupted.")?
                }));
            }
        }
        if let Some(error) = self.error.as_ref().or(self.image.error.as_ref()) {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
    }
}

fn paint_placeholder(ui: &egui::Ui, rect: egui::Rect, label: &str) {
    let color = style::text(ui.visuals().dark_mode);
    let mut job = egui::text::LayoutJob::simple(
        label.to_owned(),
        egui::TextStyle::Button.resolve(ui.style()),
        color,
        (rect.width() - 12.).max(1.),
    );
    job.append(
        &format!("\n{}", tr("或拖入图片")),
        0.,
        egui::TextFormat::simple(
            egui::FontId::proportional(12.),
            style::muted(ui.visuals().dark_mode),
        ),
    );
    job.halign = egui::Align::Center;
    let caption = ui.fonts(|f| f.layout_job(job));
    let glyph = rect.width() * 0.34;
    let top = rect.center().y - (glyph + 9. + caption.size().y) * 0.5;
    icons::paint(
        ui,
        "disc",
        egui::Rect::from_center_size(
            egui::pos2(rect.center().x, top + glyph * 0.5),
            egui::Vec2::splat(glyph),
        ),
        style::accent(ui),
    );
    ui.painter_at(rect).galley(
        egui::pos2(rect.center().x, top + glyph + 9.),
        caption,
        color,
    );
}

fn decode(bytes: Vec<u8>) -> Result<DynamicImage, String> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|err| err.to_string())?;
    if !matches!(
        reader.format(),
        Some(image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP)
    ) {
        return Err(tr("请选择 JPG、PNG 或 WebP 图片。").into());
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().map_err(|err| err.to_string())
}

fn read_file(path: PathBuf) -> Result<String, String> {
    let file = File::open(path).map_err(|err| err.to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| err.to_string())?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(tr("封面图片不能超过 32 MiB。").into());
    }
    let mut image = decode(bytes)?;
    if image.width().max(image.height()) > 1024 {
        image = image.thumbnail(1024, 1024);
    }
    let mut rgb = image::RgbImage::new(image.width(), image.height());
    for (x, y, pixel) in image.pixels() {
        let a = u16::from(pixel.0[3]);
        let channel = |v: u8| ((u16::from(v) * a + 255 * (255 - a)) / 255) as u8;
        rgb.put_pixel(
            x,
            y,
            image::Rgb([
                channel(pixel.0[0]),
                channel(pixel.0[1]),
                channel(pixel.0[2]),
            ]),
        );
    }
    for quality in [88, 72, 55] {
        let mut out = Vec::new();
        JpegEncoder::new_with_quality(&mut out, quality)
            .encode_image(&rgb)
            .map_err(|err| err.to_string())?;
        if out.len() <= 512 * 1024 {
            return Ok(format!("{JPEG_HEADER}{}", STANDARD.encode(out)));
        }
    }
    Err(tr("封面过大，请选择较小的图片。").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_png_becomes_a_bounded_jpeg_with_opaque_background() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("cover.png");
        let png = image::RgbaImage::from_pixel(2048, 600, image::Rgba([18, 42, 80, 0]));
        png.save(&file).unwrap();
        let data = read_file(file).unwrap();
        let payload = STANDARD
            .decode(data.strip_prefix(JPEG_HEADER).unwrap())
            .unwrap();
        assert!(payload.len() <= 512 * 1024);
        let decoded = decode(payload).unwrap();
        assert_eq!(decoded.dimensions(), (1024, 300));
        assert_eq!(decoded.get_pixel(0, 0).0, [255, 255, 255, 255]);
    }
}
