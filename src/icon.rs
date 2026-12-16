//! The application icon, embedded at compile time.

use std::sync::Arc;

use eframe::egui::IconData;

/// 256x256 RGBA PNG generated from `assets/icon.png`.
const ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");

/// Decode the embedded PNG into the pixel data egui expects for a window icon.
pub fn app_icon() -> Option<Arc<IconData>> {
    let image = image::load_from_memory(ICON_PNG).ok()?.to_rgba8();
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    Some(Arc::new(IconData {
        rgba: image.into_raw(),
        width,
        height,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_icon_is_a_square_rgba_image() {
        let icon = app_icon().expect("embedded icon decodes");
        assert_eq!(icon.width, 256);
        assert_eq!(icon.height, 256);
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
        let (pixels, _) = icon.rgba.as_chunks::<4>();
        assert!(pixels.iter().any(|px| px[3] != 0));
    }
}
