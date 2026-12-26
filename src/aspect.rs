//! Picture shapes offered in the Camera menu, and the preview size that suits each.
pub const LABELS: [&str; 4] = ["4:3", "16:9", "3:2", "1:1"];
pub const RATIOS: [(i32, i32); 4] = [(4, 3), (16, 9), (3, 2), (1, 1)];

pub fn saved() -> usize {
    crate::settings::get("aspect").and_then(|s| LABELS.iter().position(|l| *l == s.trim())).unwrap_or(0)
}
/// Same screen area for every shape, so switching never makes the window huge or tiny.
pub fn preview_size(index: usize) -> (i32, i32) {
    let (w, h) = RATIOS[index.min(RATIOS.len() - 1)];
    let ratio = f64::from(w) / f64::from(h);
    let width = (720.0 * 540.0 * ratio).sqrt();
    (width.round() as i32, (width / ratio).round() as i32)
}
