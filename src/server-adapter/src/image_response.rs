use crate::{limited, Result};
use image::ImageFormat;
use mime::Mime;
use reqwest::{header, Response};

pub(crate) async fn read_image(response: Response, limit: usize, kind: &str) -> Result<Vec<u8>> {
    let declared = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|header| header.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(str::trim)
        .filter(|value| value.len() <= 127)
        .and_then(|value| value.parse::<Mime>().ok());
    let mime = declared.as_ref().map_or("unknown", Mime::essence_str);
    let bytes = limited(response, limit).await?;

    // 常见图片直接交给通用解码器，包括网易云使用的非标准 JPEG 标签。
    if mime == "image/jpg" || ImageFormat::from_mime_type(mime).is_some_and(|f| f.reading_enabled())
    {
        return Ok(bytes);
    }

    match image::guess_format(&bytes) {
        Ok(format) if format.reading_enabled() => return Ok(bytes),
        Ok(format) => log::warn!(target: "musicfs::images",
            "Rejected {kind} image (MIME {mime}): unsupported {format:?} format."),
        Err(_) => log::warn!(target: "musicfs::images",
            "Rejected {kind} image (MIME {mime}): unrecognized file signature."),
    }
    Err(format!("Unsupported {kind} image format."))
}
