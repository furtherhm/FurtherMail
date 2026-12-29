use tauri::image::Image;

// 3 × 5 glyphs remain legible even at the smallest 16 px tray size.
const GLYPHS: [[u8; 5]; 11] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 2, 2, 2],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
    [0, 2, 7, 2, 0],
];

pub fn unread(icon: &Image<'_>, count: u32) -> Image<'static> {
    let (w, h) = (icon.width(), icon.height());
    let mut rgba = icon.rgba().to_vec();
    if count == 0 {
        return Image::new_owned(rgba, w, h);
    }
    let digits = match count {
        1..=9 => vec![count],
        10..=99 => vec![count / 10, count % 10],
        _ => vec![9, 9, 10],
    };
    // Draw directly at the system DPI on a 16-unit grid, preserving the envelope below.
    let left = (16.0 - (digits.len() * 4 + 5) as f32).max(0.0);
    for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (i as u32 % w) as f32 + 0.5;
        let y = (i as u32 / w) as f32 + 0.5;
        let x = x * 16.0 / w as f32;
        let y = y * 16.0 / h as f32;
        let dx = x - x.clamp(left + 4.5, 11.5);
        let radius = dx.hypot(y - 4.5);
        if radius > 5.0 {
            continue;
        }
        let col = x.floor() as i32 - left as i32 - if digits.len() == 3 { 2 } else { 3 };
        let row = y.floor() as i32 - 2;
        let ink = col >= 0
            && (0..5).contains(&row)
            && col % 4 < 3
            && digits
                .get(col as usize / 4)
                .is_some_and(|&digit| GLYPHS[digit as usize][row as usize] & (4 >> (col % 4)) != 0);
        let color = if ink || radius > 4.5 {
            [255, 255, 255, 255]
        } else {
            [219, 24, 52, 255]
        };
        *pixel = color;
    }
    Image::new_owned(rgba, w, h)
}
