use super::*;
use tokio::{runtime::Builder, sync::oneshot};

#[tokio::test]
async fn decodes_playlist_cover_with_common_incorrect_or_missing_content_type() {
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
        .encode_image(&image::GrayImage::from_pixel(160, 80, image::Luma([72])))
        .unwrap();
    let mut bmp = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(160, 80)
        .write_to(&mut bmp, image::ImageFormat::Bmp)
        .unwrap();
    let session = crate::ui::http_fixture::session_with_response(move |method, url| {
        assert_eq!(method, "GET");
        let mime = match url.path() {
            "/api/v1/media/netease" => "image/jpg",
            "/api/v1/media/mislabeled" => "image/png",
            "/api/v1/media/vendor" => "image/x-cover",
            "/api/v1/media/binary" => "application/octet-stream",
            "/api/v1/media/text" => "text/html",
            "/api/v1/media/missing" => "",
            "/api/v1/media/vendor-bmp" => {
                return ("200 OK", "image/x-cover", bmp.get_ref().clone());
            }
            path => panic!("Unexpected cover request: {path}"),
        };
        ("200 OK", mime, jpeg.clone())
    })
    .await;
    for id in [
        "netease",
        "mislabeled",
        "vendor",
        "binary",
        "text",
        "missing",
        "vendor-bmp",
    ] {
        let image = read_thumbnail(session.clone(), id.into())
            .await
            .unwrap_or_else(|error| panic!("{id}: {error}"));
        assert_eq!(image.size, [160, 80], "{id}");
    }
}

#[tokio::test]
async fn checks_the_file_signature_only_for_unrecognized_cover_types() {
    let html = b"<html>Image unavailable</html>";
    let session = crate::ui::http_fixture::session_with_response(move |_, url| {
        let (mime, bytes): (&str, &[u8]) = match url.path() {
            "/api/v1/media/common" => ("Image/JPEG; charset=binary", html),
            "/api/v1/media/common-bmp" => ("image/bmp", html),
            "/api/v1/media/vendor" => ("image/x-cover", html),
            "/api/v1/media/text" => ("text/html", html),
            "/api/v1/media/unsupported" => ("image/tiff", b"II*\0\x08\0\0\0"),
            path => panic!("Unexpected cover request: {path}"),
        };
        ("200 OK", mime, bytes.to_vec())
    })
    .await;
    assert_eq!(session.cover_bytes("common").await.unwrap(), html);
    assert_eq!(session.cover_bytes("common-bmp").await.unwrap(), html);
    assert!(read_thumbnail(session.clone(), "common".into())
        .await
        .is_err());
    for id in ["vendor", "text", "unsupported"] {
        assert_eq!(
            session.cover_bytes(id).await.unwrap_err(),
            "Unsupported cover image format.",
            "{id}"
        );
    }
}

#[test]
fn limits_requests_and_keeps_ready_and_failed_results() {
    let ctx = egui::Context::default();
    let runtime = Builder::new_current_thread().build().unwrap();
    let mut cache = Artwork::default();
    let mut replies = Vec::new();
    for id in ["cover", "missing", "third", "fourth"] {
        let (send, recv) = oneshot::channel();
        replies.push(send);
        cache.touch(id, || {
            Task::spawn(runtime.handle(), &ctx, async { recv.await.unwrap() })
        });
    }
    cache.touch("cover", || panic!("duplicate request"));
    let touched = cache.counter;
    cache.touch("fifth", || panic!("parallel limit exceeded"));
    assert_eq!(cache.pending.len(), MAX_PENDING);

    replies
        .remove(0)
        .send(Ok(ColorImage::new([1, 1], egui::Color32::WHITE)))
        .unwrap();
    replies.remove(0).send(Err("Missing image".into())).unwrap();
    runtime.block_on(tokio::task::yield_now());
    cache.poll(&ctx);
    assert_eq!(cache.pending.len(), 2);
    assert_eq!(cache.items["cover"].0, touched);
    assert!(cache.items["cover"].1.is_some());
    assert!(cache.items["missing"].1.is_none());
    cache.touch("cover", || panic!("ready image requested again"));
    cache.touch("missing", || panic!("failed image requested again"));
    cache.retry_failed();
    assert!(!cache.items.contains_key("missing"));
    cache.touch("cover", || panic!("refresh discarded a ready texture"));
    cache.touch("third", || panic!("refresh duplicated a pending request"));
    cache.touch("fifth", || {
        Task::spawn(runtime.handle(), &ctx, std::future::pending())
    });
    assert_eq!(cache.pending.len(), 3);
    replies.remove(0).send(Err("Late failure".into())).unwrap();
    runtime.block_on(tokio::task::yield_now());
    cache.poll(&ctx);
    assert!(!cache.items.contains_key("third"));
}

#[test]
fn evicts_the_least_recently_used_completed_item_and_preserves_pending_work() {
    let ctx = egui::Context::default();
    let runtime = Builder::new_current_thread().build().unwrap();
    let mut cache = Artwork::default();
    let pending_task = || Task::spawn(runtime.handle(), &ctx, std::future::pending());
    cache.touch("old pending", pending_task);
    for i in 1..MAX_ENTRIES {
        cache.counter += 1;
        cache.items.insert(i.to_string(), (cache.counter, None));
    }
    cache.touch("1", || panic!("cached failure was forgotten"));
    cache.touch("new", pending_task);
    assert!(cache.items.contains_key("1"));
    assert!(!cache.items.contains_key("2"));
    cache.touch("old pending", || panic!("pending request was evicted"));
    cache.touch("2", pending_task);
    assert_eq!(cache.pending.len(), 3);
    assert_eq!(cache.items.len() + cache.pending.len(), MAX_ENTRIES);
}
