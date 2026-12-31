use tauri::image::Image;

pub fn unread(icon: &Image<'_>, has_unread: bool) -> Image<'static> {
    let (w, h) = (icon.width(), icon.height());
    let mut rgba = icon.rgba().to_vec();
    if has_unread {
        // Four units across on a 16-unit tray icon, with a thin light rim.
        let scale = w.min(h) as f32 / 16.0;
        for (i, pixel) in rgba.chunks_exact_mut(4).enumerate() {
            let dx = (i as u32 % w) as f32 + 0.5 - (w as f32 - 3.0 * scale);
            let dy = (i as u32 / w) as f32 + 0.5 - 3.0 * scale;
            let distance = dx.hypot(dy);
            let coverage = (2.4 * scale + 0.5 - distance).clamp(0.0, 1.0);
            if coverage == 0.0 {
                continue;
            }
            let red = (2.0 * scale + 0.5 - distance).clamp(0.0, 1.0);
            let base = (1.0 - coverage) * pixel[3] as f32 / 255.0;
            let alpha = base + coverage;
            for (channel, color) in pixel.iter_mut().zip([255.0, 59.0, 48.0]) {
                let dot = color * red + 255.0 * (coverage - red);
                *channel = ((dot + *channel as f32 * base) / alpha).round() as u8;
            }
            pixel[3] = (alpha * 255.0).round() as u8;
        }
    }
    Image::new_owned(rgba, w, h)
}
