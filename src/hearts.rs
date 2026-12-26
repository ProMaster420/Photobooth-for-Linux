//! Lovestruck: a particle system drawn onto every camera frame (preview, photos and video share it).
use crate::face::Face;
use gst::prelude::*;
use gtk::{cairo, gdk::prelude::GdkCairoContextExt, gdk_pixbuf::Pixbuf};
use std::{f64::consts::TAU, sync::Mutex};

thread_local! {
    /// Small, medium, large. Painting a pixbuf into ARGB32 premultiplies it, so soft edges stay clean.
    static SPRITES: Vec<(cairo::ImageSurface, f64)> = [
        &include_bytes!("../assets/hearts/smallHeart.png")[..],
        &include_bytes!("../assets/hearts/mediumHeart.png")[..],
        &include_bytes!("../assets/hearts/largeHeart.png")[..],
    ].into_iter().filter_map(surface).collect();
}
/// The sprite and the width of its solid part, ignoring shadow and margin.
pub(crate) fn surface(png: &'static [u8]) -> Option<(cairo::ImageSurface, f64)> {
    let image = Pixbuf::from_read(std::io::Cursor::new(png)).ok()?;
    let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, image.width(), image.height()).ok()?;
    let c = cairo::Context::new(&surface).ok()?;
    c.set_source_pixbuf(&image, 0.0, 0.0);
    c.paint().ok()?;
    drop(c);
    let pixels = image.read_pixel_bytes();
    let solid: Vec<usize> = (0..image.width() as usize)
        .filter(|x| (0..image.height() as usize).any(|y| pixels[y * image.rowstride() as usize + x * 4 + 3] > 200)).collect();
    let visible = solid.last()? - solid.first()? + 1;
    Some((surface, visible as f64))
}

/// Offsets are measured against the head: `across` in face widths from its middle,
/// `up` in face heights above the forehead. So hearts move and resize with the person.
struct Particle {
    person: u32, across: f64, up: f64, drift: f64, rise: f64, age: f64, life: f64,
    phase: f64, freq: f64, sway: f64, tilt: f64, tier: usize, jitter: f64,
}

/// Visible heart width as a share of face width (small, medium, large), measured from the reference.
const SIZE: [f64; 3] = [0.13, 0.25, 0.38];
/// Peak opacity (small, medium, large): slightly see-through, the big ones most.
const OPACITY: [f64; 3] = [0.9, 0.82, 0.74];

/// xorshift64: enough randomness for decoration.
struct Rng(u64);
impl Rng {
    fn range(&mut self, low: f64, high: f64) -> f64 {
        self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17;
        low + (high - low) * (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

struct System { particles: Vec<Particle>, wait: std::collections::HashMap<u32, f64>, rng: Rng, last: Option<f64> }

/// Each person's id, head as [left, forehead, width, height] in pixels, and roll.
pub(crate) fn heads(face: &Face, width: f64, height: f64) -> Vec<(u32, [f64; 4], f64)> {
    face.iter().map(|p| {
        let [cx, cy, half_w, half_h, roll] = [9, 10, 11, 12, 13].map(|i| f64::from(p[i]));
        (p[0] as u32, [cx * width - half_w * height, (cy - half_h) * height, 2.0 * half_w * height, 2.0 * half_h * height], roll)
    }).collect()
}

/// (scale, opacity) at a fraction of the lifetime.
fn envelope(t: f64) -> (f64, f64) {
    if t < 0.12 {
        let ease = 1.0 - (1.0 - t / 0.12).powi(3);
        (0.2 + 0.8 * ease, ease)
    } else if t < 0.65 {
        (1.0, 1.0)
    } else {
        let out = ((t - 0.65) / 0.35).min(1.0);
        (1.0 + 0.08 * out, 1.0 - out * out * (3.0 - 2.0 * out))
    }
}

impl System {
    fn new(seed: u64) -> Self { Self { particles: Vec::new(), wait: Default::default(), rng: Rng(seed | 1), last: None } }

    fn spawn(&mut self, person: u32) {
        let r = &mut self.rng;
        let kind = r.range(0.0, 1.0);
        let tier = if kind < 0.35 { 0 } else if kind < 0.7 { 1 } else { 2 };
        let across = r.range(-0.6, 0.6);
        // bigger hearts start higher, as in the reference
        let (low, high) = [(0.02, 0.15), (0.06, 0.22), (0.16, 0.30)][tier];
        self.particles.push(Particle {
            person, across, tier,
            up: r.range(low, high),
            drift: across.signum() * r.range(0.03, 0.12),
            rise: r.range(0.12, 0.20),
            age: 0.0, life: r.range(1.4, 2.2),
            phase: r.range(0.0, TAU), freq: r.range(2.5, 4.5),
            sway: r.range(0.025, 0.06),
            tilt: r.range(8.0, 15.0).to_radians(),
            jitter: r.range(0.88, 1.12),
        });
    }

    fn step(&mut self, time: f64, face: &Face) {
        let mut dt = self.last.map_or(0.0, |last| time - last);
        self.last = Some(time);
        if !(0.0..0.5).contains(&dt) { self.particles.clear(); dt = 0.0; }
        for p in &mut self.particles {
            p.age += dt;
            let slow = ((p.age / p.life - 0.6) / 0.4).clamp(0.0, 1.0);
            p.up += p.rise * (1.0 - 0.45 * slow) * dt;
            p.across += p.drift * dt;
        }
        // No person, no hearts: theirs vanish as soon as tracking loses them.
        let present: Vec<u32> = face.iter().map(|p| p[0] as u32).collect();
        self.particles.retain(|p| p.age < p.life && present.contains(&p.person));
        self.wait.retain(|id, _| present.contains(id));
        for person in present {
            let wait = self.wait.entry(person).or_insert(0.0);
            *wait -= dt;
            if *wait <= 0.0 {
                *wait = self.rng.range(0.15, 0.22);
                self.spawn(person);
            }
        }
    }

    fn draw(&self, c: &cairo::Context, sprites: &[(cairo::ImageSurface, f64)], face: &Face, width: f64, height: f64) {
        let heads = heads(face, width, height);
        for p in &self.particles {
            let (Some((sprite, visible)), Some([left, top, w, h])) = (sprites.get(p.tier), heads.iter().find(|h| h.0 == p.person).map(|h| h.1)) else { continue };
            let (grow, alpha) = envelope(p.age / p.life);
            let wave = (p.age * p.freq + p.phase).sin();
            let scale = SIZE[p.tier] * w / visible * p.jitter * grow;
            let _ = c.save();
            c.translate(left + w * (0.5 + p.across + wave * p.sway), top - h * p.up);
            c.rotate(wave * p.tilt);
            c.scale(scale, scale);
            if c.set_source_surface(sprite, -f64::from(sprite.width()) / 2.0, -f64::from(sprite.height()) / 2.0).is_ok() {
                c.source().set_filter(cairo::Filter::Good);
                let _ = c.paint_with_alpha(alpha * OPACITY[p.tier]);
            }
            let _ = c.restore();
        }
    }
}

/// `face` returns None while another effect is selected.
pub fn attach(overlay: &gst::Element, face: impl Fn() -> Option<Face> + Send + Sync + 'static) {
    let seed = std::time::UNIX_EPOCH.elapsed().map_or(1, |d| d.as_nanos() as u64);
    let system = Mutex::new(System::new(seed));
    overlay.connect("draw", false, move |args| {
        let c = args[1].get::<cairo::Context>().ok()?;
        let time = args[2].get::<u64>().ok()? as f64 / 1e9;
        let mut system = system.lock().ok()?;
        let Some(face) = face() else { system.particles.clear(); system.last = None; return None };
        let (_, _, width, height) = c.clip_extents().ok()?;
        system.step(time, &face);
        SPRITES.with(|sprites| system.draw(&c, sprites, &face, width, height));
        None
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The head proportions in the reference picture.
    fn face() -> Face {
        let mut p = [0.0; 14];
        (p[9], p[10], p[11], p[12]) = (0.421, 0.527, 0.163, 0.1945);
        vec![p]
    }
    /// Six people each get their own hearts.
    #[test]
    fn everyone_gets_hearts() {
        let crowd: Face = (0..6).map(|i| { let mut p = face()[0]; p[0] = i as f32; p[9] = 0.1 + 0.16 * i as f32; p }).collect();
        let mut s = System::new(3);
        run(&mut s, &crowd, 0, 90);
        for id in 0..6 { assert!(s.particles.iter().any(|p| p.person == id), "person {id}"); }
    }
    fn run(s: &mut System, face: &Face, from: usize, frames: usize) {
        for n in from..from + frames { s.step(n as f64 / 30.0, face); }
    }
    #[test]
    fn only_with_a_person() {
        let mut s = System::new(9);
        run(&mut s, &Face::default(), 0, 90);
        assert!(s.particles.is_empty());
        run(&mut s, &face(), 90, 150);
        assert!((6..16).contains(&s.particles.len()), "{} alive", s.particles.len());
        run(&mut s, &Face::default(), 240, 1);
        assert!(s.particles.is_empty());
    }
    #[test]
    fn sprites_and_sample() {
        SPRITES.with(|sprites| {
            assert_eq!(sprites.len(), 3);
            assert!(sprites.iter().all(|(s, visible)| *visible > 20.0 && *visible <= f64::from(s.width())));
            let Some(path) = std::env::var_os("PHOTOBOOTH_HEARTS_PNG") else { return };
            let (w, h) = (1804, 1774);
            let mut frame = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).unwrap();
            let c = cairo::Context::new(&frame).unwrap();
            c.set_source_rgb(0.18, 0.42, 0.2); c.paint().unwrap();
            let [x, y, fw, fh] = heads(&face(), w.into(), h.into())[0].1;
            c.set_source_rgb(0.75, 0.6, 0.5); c.rectangle(x, y, fw, fh); c.fill().unwrap();
            let mut s = System::new(11);
            run(&mut s, &face(), 0, 150);
            s.draw(&c, sprites, &face(), w.into(), h.into());
            drop(c);
            let mut ppm = format!("P6 {w} {h} 255 ").into_bytes();
            ppm.extend(frame.data().unwrap().chunks(4).flat_map(|p| [p[2], p[1], p[0]]));
            std::fs::write(path, ppm).unwrap();
        });
    }
}
