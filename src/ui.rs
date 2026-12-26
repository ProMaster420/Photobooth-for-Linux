//! Toolbar, badge and countdown artwork from assets/ui, compiled into the binary.
//! Sprites are @2x, so they are drawn at half their pixel size and never stretched.
use gtk::{cairo, gdk, gdk::prelude::GdkCairoContextExt, gdk_pixbuf::Pixbuf, glib, prelude::*};

macro_rules! art {
    ($($name:ident = $file:literal;)*) => {
        $(pub const $name: &[u8] = include_bytes!(concat!("../assets/ui/", $file));)*
    };
}
art! {
    SHUTTER = "shutter.png";
    MOVIE = "record.png";
    STOP = "stop.png";
    VIDEO_SMALL = "video-glyph.png";
    SHARE = "share.png";
    CLOSE = "close.png";
    FOUR_3 = "badge-left-3.png";
    FOUR_2 = "badge-left-2.png";
    FOUR_1 = "badge-left-1.png";
    CAM = "badge-photo.png";
    CAM_DIM = "badge-photo-dim.png";
    VIDEO_DIM = "badge-video-dim.png";
    PILL_LEFT = "pill-left.png";
    PILL_FILL = "pill-fill.png";
    PILL_RIGHT = "pill-right.png";
}

/// Points per sprite pixel.
const SCALE: f64 = 0.5;

fn pixbuf(png: &'static [u8]) -> Option<Pixbuf> { Pixbuf::from_read(std::io::Cursor::new(png)).ok() }

fn surface(png: &'static [u8]) -> Option<cairo::ImageSurface> {
    let image = pixbuf(png)?;
    let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, image.width(), image.height()).ok()?;
    let c = cairo::Context::new(&surface).ok()?;
    c.set_source_pixbuf(&image, 0.0, 0.0);
    c.paint().ok()?;
    drop(c);
    Some(surface)
}

/// Draws a sprite centred in the area; with `ink`, only its shape is used and filled with that colour.
fn paint(c: &cairo::Context, sprite: &cairo::ImageSurface, width: i32, height: i32, ink: Option<gdk::RGBA>) {
    let (w, h) = (f64::from(sprite.width()) * SCALE, f64::from(sprite.height()) * SCALE);
    let _ = c.save();
    c.translate(((f64::from(width) - w) / 2.0).floor(), ((f64::from(height) - h) / 2.0).floor());
    c.scale(SCALE, SCALE);
    match ink {
        Some(k) => {
            c.set_source_rgba(k.red().into(), k.green().into(), k.blue().into(), k.alpha().into());
            let _ = c.mask_surface(sprite, 0.0, 0.0);
        }
        None => if c.set_source_surface(sprite, 0.0, 0.0).is_ok() { let _ = c.paint(); },
    }
    let _ = c.restore();
}

fn area(width: i32, height: i32) -> gtk::DrawingArea {
    gtk::DrawingArea::builder().content_width(width).content_height(height)
        .halign(gtk::Align::Center).valign(gtk::Align::Center).can_target(false).build()
}

fn sprite(png: &'static [u8], themed: bool) -> gtk::DrawingArea {
    let Some(sprite) = surface(png) else { return area(0, 0) };
    let widget = area((f64::from(sprite.width()) * SCALE).ceil() as i32, (f64::from(sprite.height()) * SCALE).ceil() as i32);
    widget.set_draw_func(move |a, c, width, height| paint(c, &sprite, width, height, themed.then(|| a.color())));
    widget
}

/// A full-colour sprite.
pub fn picture(png: &'static [u8]) -> gtk::DrawingArea { sprite(png, false) }

/// A single-colour glyph, painted in the widget's CSS `color` so it follows the theme.
pub fn glyph(png: &'static [u8]) -> gtk::DrawingArea { sprite(png, true) }

/// The record button while recording: a white stop square on a plain red disc.
/// (The archive has no blank red base, so the disc matches the red of the other two buttons.)
pub fn stop_button() -> gtk::DrawingArea {
    let Some(size) = pixbuf(MOVIE).map(|p| (f64::from(p.width()) * SCALE) as i32) else { return area(0, 0) };
    let widget = area(size, size);
    let stop = surface(STOP);
    widget.set_draw_func(move |_, c, width, height| {
        c.set_source_rgb(1.0, 59.0 / 255.0, 48.0 / 255.0);
        c.arc(f64::from(width) / 2.0, f64::from(height) / 2.0, f64::from(size) / 2.0, 0.0, std::f64::consts::TAU);
        let _ = c.fill();
        if let Some(stop) = &stop { paint(c, stop, width, height, Some(gdk::RGBA::WHITE)); }
    });
    widget
}

/// The camera badge in the red bar after a 4-Up has taken this many shots:
/// dim before the first, a pie filling over the next three, then the full camera.
pub fn burst_badge(taken: usize) -> &'static [u8] { [CAM_DIM, FOUR_1, FOUR_2, FOUR_3, CAM][taken.min(4)] }

/// A countdown badge. Its image has a wide clear margin, so the widget only takes
/// the room the 42pt circle needs and the toolbar keeps its height.
pub fn badge(png: &'static [u8]) -> gtk::DrawingArea {
    let widget = area(44, 44);
    if let Some(sprite) = surface(png) { widget.set_draw_func(move |_, c, width, height| paint(c, &sprite, width, height, None)); }
    widget
}

/// The pill art with every colour value scaled and shifted; shape and transparency stay.
fn shaded(png: &'static [u8], (gain, offset): (f64, f64)) -> Option<Vec<u8>> {
    let image = pixbuf(png)?;
    let (width, height, stride, channels) = (image.width(), image.height(), image.rowstride() as usize, image.n_channels() as usize);
    let mut data = image.read_pixel_bytes().to_vec();
    for row in data.chunks_mut(stride) {
        for pixel in row.chunks_exact_mut(channels).take(width as usize) {
            for value in &mut pixel[..3] { *value = (f64::from(*value) * gain + offset).clamp(0.0, 255.0).round() as u8; }
        }
    }
    let out = Pixbuf::from_bytes(&glib::Bytes::from_owned(data), image.colorspace(), image.has_alpha(), 8, width, height, stride as i32);
    out.save_to_bufferv("png", &[]).ok()
}

/// The art runs from 255 down to 214 with a 141 edge. Dark turns that into 110, 88 and 48.
const DARK: (f64, f64) = (0.545, -29.0);
const DARK_PRESSED: (f64, f64) = (0.35, -19.0);
const LIGHT: (f64, f64) = (1.0, 0.0);
const LIGHT_PRESSED: (f64, f64) = (0.78, 0.0);

/// The background layers of the glossy pills, as data URLs: dark by default, light in
/// light appearance, each with a pressed shade. Their geometry is in style.css.
pub fn pill_css() -> String {
    let layers = |theme: &str, state: &str, shade: (f64, f64)| {
        let [left, fill, right] = [PILL_LEFT, PILL_FILL, PILL_RIGHT].map(|png| {
            let data = shaded(png, shade).map_or_else(|| glib::base64_encode(png), |d| glib::base64_encode(&d));
            format!("url(\"data:image/png;base64,{data}\")")
        });
        format!("{theme}button.mode{state} {{ background-image: {fill}; }}
            {theme}button.mode:first-child{state} {{ background-image: {left}, {fill}; }}
            {theme}button.mode:last-child{state} {{ background-image: {fill}, {right}; }}
            {theme}button.effects{state} {{ background-image: {left}, {fill}, {right}; }}\n")
    };
    layers("", "", DARK) + &layers("", ":checked", DARK_PRESSED)
        + &layers("window.light ", "", LIGHT) + &layers("window.light ", ":checked", LIGHT_PRESSED)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(png: &'static [u8]) -> (i32, i32) {
        let p = pixbuf(png).expect("sprite does not decode");
        (p.width(), p.height())
    }

    #[test]
    fn sprites_load_at_their_high_resolution_size() {
        for (png, expected) in [(SHUTTER, (102, 102)), (MOVIE, (102, 102)), (STOP, (46, 46)), (VIDEO_SMALL, (28, 20)),
            (SHARE, (22, 30)), (CLOSE, (42, 44)), (PILL_LEFT, (4, 27)), (PILL_FILL, (1, 27)), (PILL_RIGHT, (4, 27))] {
            assert_eq!(size(png), expected);
        }
        for png in [FOUR_3, FOUR_2, FOUR_1, CAM, CAM_DIM, VIDEO_DIM] { assert_eq!(size(png), (122, 122)); }
    }

    #[test]
    fn four_up_badge_fills_with_each_shot() {
        assert_eq!([0, 1, 2, 3, 4].map(burst_badge), [CAM_DIM, FOUR_1, FOUR_2, FOUR_3, CAM]);
    }

    #[test]
    fn dark_pills_are_darker_with_the_same_shape() {
        for png in [PILL_LEFT, PILL_FILL, PILL_RIGHT] {
            let light = pixbuf(png).unwrap();
            let dark = Pixbuf::from_read(std::io::Cursor::new(shaded(png, DARK).unwrap())).unwrap();
            assert_eq!((dark.width(), dark.height(), dark.has_alpha()), (light.width(), light.height(), light.has_alpha()));
            let (a, b) = (light.read_pixel_bytes(), dark.read_pixel_bytes());
            let middle = 13 * light.rowstride() as usize + (light.width() as usize - 1) / 2 * light.n_channels() as usize;
            let other = 13 * dark.rowstride() as usize + (dark.width() as usize - 1) / 2 * dark.n_channels() as usize;
            assert!(b[other] < 130 && b[other] < a[middle]);
        }
    }
}
