use crate::{
    i18n::tr,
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
pub(super) struct Preview {
    preview: Option<Task<egui::ColorImage>>,
    key: Option<String>,
    texture: Option<egui::TextureHandle>,
    error: Option<String>,
}

impl Preview {
    pub fn show(&mut self, ui: &mut egui::Ui, svc: Services<'_>, source: Option<&str>) {
        if self.key.as_deref() != source {
            self.key = source.map(str::to_owned);
            self.texture = None;
            self.error = None;
            self.preview = self.key.clone().map(|source| {
                let server = svc.server.clone();
                Task::spawn(svc.runtime, ui.ctx(), async move {
                    let bytes = if let Some(payload) = source.strip_prefix(JPEG_HEADER) {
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
    pub fn show(&mut self, ui: &mut egui::Ui, svc: Services<'_>, data: &mut CdAlbumInput) {
        if let Some(result) = self.picking.as_mut().and_then(Task::poll) {
            self.picking = None;
            match result {
                Ok(Some(value)) => {
                    data.cover_image = Some(value);
                    data.cover_url = None;
                }
                Ok(None) => {}
                Err(err) => self.error = Some(err),
            }
        }
        ui.label(tr("专辑封面"));
        self.image.show(
            ui,
            svc,
            data.cover_image.as_deref().or(data.cover_url.as_deref()),
        );
        let has_source = data.cover_image.is_some() || data.cover_url.is_some();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!self.busy(), egui::Button::new(tr("选择封面图片")))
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
            if has_source && style::button(ui, tr("移除封面")).clicked() {
                self.picking = None;
                data.cover_url = None;
                data.cover_image = None;
            }
            if self.busy() {
                ui.spinner();
            }
        });
        ui.weak(tr("也可将封面图片拖入此窗口。"));
        if !self.busy() {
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
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
    }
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
