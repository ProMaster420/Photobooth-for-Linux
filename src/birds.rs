//! Dizzy: seven birds circling above the head, animated from the frames in assets/birds.
use crate::{face::Face, hearts::{heads, surface}};
use gst::prelude::*;
use gtk::cairo;
use std::f64::consts::TAU;

macro_rules! frames {
    ($size:literal) => { [
        &include_bytes!(concat!("../assets/birds/bird", $size, "0.png"))[..],
        &include_bytes!(concat!("../assets/birds/bird", $size, "1.png"))[..],
        &include_bytes!(concat!("../assets/birds/bird", $size, "2.png"))[..],
        &include_bytes!(concat!("../assets/birds/bird", $size, "3.png"))[..],
    ] };
}
type Frames = Vec<(cairo::ImageSurface, f64)>;
thread_local! {
    /// Large (near), medium (sides), small (far).
    static BIRDS: [Frames; 3] = [frames!("Large"), frames!("Medium"), frames!("Small")]
        .map(|set| set.into_iter().filter_map(surface).collect());
}

fn draw(c: &cairo::Context, birds: &[Frames; 3], time: f64, head: [f64; 4], roll: f64) {
    let [left, top, w, h] = head;
    let mut ring: Vec<(f64, usize)> = (0..7).map(|k| (time * 1.6 + k as f64 * TAU / 7.0, k)).collect();
    ring.sort_by(|a, b| a.0.sin().total_cmp(&b.0.sin())); // far birds first
    for (angle, k) in ring {
        let depth = angle.sin();
        let size = if depth > 0.45 { 0 } else if depth > -0.45 { 1 } else { 2 };
        let flap = [0, 1, 2, 3, 2, 1][((time * 14.0) as usize + k * 2) % 6];
        let Some((sprite, visible)) = birds[size].get(flap) else { continue };
        let scale = w * (0.27 + 0.07 * depth) / visible;
        let bob = (time * 5.0 + k as f64).sin() * 0.015 * h;
        let _ = c.save();
        c.translate(left + w / 2.0, top + h / 2.0);
        c.rotate(roll);
        c.translate(angle.cos() * 0.85 * w, -0.72 * h + depth * 0.16 * h + bob);
        // the pictures face left, which is the way the near side travels
        c.scale(if depth < 0.0 { -scale } else { scale }, scale);
        if c.set_source_surface(sprite, -f64::from(sprite.width()) / 2.0, -f64::from(sprite.height()) / 2.0).is_ok() {
            c.source().set_filter(cairo::Filter::Good);
            let _ = c.paint();
        }
        let _ = c.restore();
    }
}

/// `face` returns None while another effect is selected.
pub fn attach(overlay: &gst::Element, face: impl Fn() -> Option<Face> + Send + Sync + 'static) {
    overlay.connect("draw", false, move |args| {
        let c = args[1].get::<cairo::Context>().ok()?;
        let time = args[2].get::<u64>().ok()? as f64 / 1e9;
        let face = face()?;
        let (_, _, width, height) = c.clip_extents().ok()?;
        BIRDS.with(|birds| {
            for (_, head, roll) in heads(&face, width, height) {
                draw(&c, birds, time, head, roll);
            }
        });
        None
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    /// All twelve frames load; optionally writes a sample ring over a stand-in head.
    #[test]
    fn frames_and_sample() {
        BIRDS.with(|birds| {
            assert!(birds.iter().all(|set| set.len() == 4));
            let Some(path) = std::env::var_os("PHOTOBOOTH_BIRDS_PNG") else { return };
            let mut frame = cairo::ImageSurface::create(cairo::Format::ARgb32, 640, 420).unwrap();
            let c = cairo::Context::new(&frame).unwrap();
            c.set_source_rgb(0.75, 0.75, 0.75); c.paint().unwrap();
            let head = [220.0, 190.0, 200.0, 230.0];
            c.set_source_rgb(0.55, 0.45, 0.4); c.rectangle(head[0], head[1], head[2], head[3]); c.fill().unwrap();
            draw(&c, birds, 1.0, head, 0.0);
            drop(c);
            let mut ppm = b"P6 640 420 255 ".to_vec();
            ppm.extend(frame.data().unwrap().chunks(4).flat_map(|p| [p[2], p[1], p[0]]));
            std::fs::write(path, ppm).unwrap();
        });
    }
}
