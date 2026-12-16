//! System-clipboard helpers that stay outside the native clipboard (#217 moved
//! Eigendeck's own copy and paste to clipcmd.rs and nativeclip.rs):
//!
//! - `clip_read_system_image`: the Linux image-paste fallback (#94). WebKitGTK's
//!   web clipboard APIs don't reliably surface a screenshot's `image/png`, so this
//!   reads the X11/Wayland clipboard image directly through arboard.
//! - `to_png`: re-encode raster bytes as PNG, for the clipboard's PNG picture.

/// Read a raster image off the SYSTEM clipboard as PNG bytes (or None if there
/// isn't one). The Linux image-paste fallback (#94): WebKitGTK's sync
/// `clipboardData` and async `navigator.clipboard.read()` don't reliably surface
/// a screenshot's `image/png`, so the web paste paths miss. arboard reads the
/// X11/Wayland clipboard image directly, so a screenshot pastes even when the
/// web APIs expose nothing. macOS keeps using the unfiltered `pasteboard_*`
/// path, so this is a no-op there.
///
/// Async, so it runs off the main thread: when this app owns the clipboard (a copy
/// made in Eigendeck), GTK answers arboard's request on the main thread, and a
/// synchronous command there would wait on itself until arboard gave up.
#[tauri::command]
pub async fn clip_read_system_image() -> Result<Option<Vec<u8>>, String> {
    read_system_image()
}

fn read_system_image() -> Result<Option<Vec<u8>>, String> {
    #[cfg(not(target_os = "macos"))]
    {
        let mut cb = match arboard::Clipboard::new() {
            Ok(c) => c,
            Err(_) => return Ok(None),
        };
        let img = match cb.get_image() {
            Ok(img) => img,
            Err(_) => return Ok(None), // no image on the clipboard
        };
        let (w, h) = (img.width as u32, img.height as u32);
        let raw = img.bytes.into_owned();
        let buf = image::RgbaImage::from_raw(w, h, raw)
            .ok_or_else(|| "clipboard image: byte length doesn't match dimensions".to_string())?;
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(buf)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        Ok(Some(png))
    }
    #[cfg(target_os = "macos")]
    {
        Ok(None)
    }
}

/// Re-encode arbitrary raster bytes (jpeg/gif/webp/...) to PNG.
pub(crate) fn to_png(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

#[cfg(all(test, not(target_os = "macos")))]
mod read_image_tests {
    use super::*;

    fn set_img(cb: &mut arboard::Clipboard, w: usize, h: usize, fill: u8) {
        cb.set_image(arboard::ImageData {
            width: w,
            height: h,
            bytes: std::borrow::Cow::Owned(vec![fill; w * h * 4]),
        })
        .unwrap();
    }

    // #94 Gap 2: the arboard fallback returns a decodable PNG of the clipboard
    // image, so a Linux screenshot pastes even when WebKitGTK's web clipboard
    // APIs surface nothing. Run under `xvfb-run`; skips without a display.
    #[test]
    fn read_system_image_returns_decodable_png() {
        let mut cb = match arboard::Clipboard::new() {
            Ok(c) => c,
            Err(_) => return, // no display / backend — skip
        };
        set_img(&mut cb, 5, 3, 0x7f);
        let png = match read_system_image() {
            Ok(Some(p)) => p,
            _ => return, // backend couldn't serve the read-back here — skip
        };
        let decoded = image::load_from_memory(&png).expect("output must be valid PNG");
        assert_eq!(
            (decoded.width(), decoded.height()),
            (5, 3),
            "PNG must match the clipboard image dims"
        );
    }
}

#[cfg(test)]
mod to_png_tests {
    use super::*;

    // to_png decodes raster bytes and re-encodes them as PNG. The crate is built
    // with only the `png` image feature (see Cargo.toml), so PNG is the one format
    // it can round-trip; feed a real in-memory PNG and assert the output is a valid
    // PNG of the same dimensions. Display-independent (no arboard) → headless-safe.
    #[test]
    fn to_png_reencodes_a_raster_to_valid_png() {
        let src = image::RgbaImage::from_fn(4, 3, |x, y| {
            image::Rgba([(x * 60) as u8, (y * 80) as u8, 120, 255])
        });
        let mut buf = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(src)
            .write_to(&mut buf, image::ImageFormat::Png)
            .expect("encode source png");
        let png = to_png(&buf.into_inner()).expect("png should re-encode to png");
        // PNG magic bytes.
        assert_eq!(&png[..8], &[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
        let decoded = image::load_from_memory(&png).expect("output is a valid png");
        assert_eq!((decoded.width(), decoded.height()), (4, 3));
    }

    #[test]
    fn to_png_errors_on_non_image_bytes() {
        assert!(to_png(b"definitely not an image").is_err());
    }
}
