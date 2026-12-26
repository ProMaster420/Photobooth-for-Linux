//! Face tracking debug section of the Camera menu: switches, live numbers and a face outline.
use crate::{camera::FRAMES, face, hearts::heads};
use gtk::{glib, prelude::*};
use std::{sync::{atomic::Ordering, OnceLock}, time::Duration};

/// Where a picture of this shape lands inside a widget that it fills: left, top, width, height.
pub fn cover(width: f64, height: f64, (wide, high): (i32, i32)) -> (f64, f64, f64, f64) {
    let unit = (width / f64::from(wide)).max(height / f64::from(high));
    let (w, h) = (f64::from(wide) * unit, f64::from(high) * unit);
    ((width - w) / 2.0, (height - h) / 2.0, w, h)
}

/// Asks GStreamer which OpenGL renderer it gets; "llvmpipe" means no graphics card.
fn renderer() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| { std::thread::spawn(|| {
        let out = std::process::Command::new("gst-launch-1.0").env("GST_DEBUG", "glcontext:5")
            .args(["videotestsrc", "num-buffers=1", "!", "glupload", "!", "fakesink"]).output();
        let log = out.map(|o| String::from_utf8_lossy(&o.stderr).into_owned()).unwrap_or_default();
        let name = log.lines().find_map(|l| l.split_once("GL_RENDERER: ")).map_or("unknown", |p| p.1.trim());
        let _ = NAME.set(name.to_string());
    }); });
    NAME.get().map_or("checking…", String::as_str)
}

pub fn attach(menu: &gtk::Box, stage: &gtk::Overlay) {
    let tracking = gtk::CheckButton::builder().label("Face tracking").active(true).build();
    tracking.connect_toggled(|b| face::ENABLED.store(b.is_active(), Ordering::Relaxed));
    let gpu = gtk::CheckButton::builder().label("Try GPU for tracking (then Rescan)").active(true).build();
    gpu.connect_toggled(|b| face::TRY_GPU.store(b.is_active(), Ordering::Relaxed));
    let points = gtk::CheckButton::with_label("Show face outline");
    let stats = gtk::Label::builder().xalign(0.0).selectable(true).build();
    let body = gtk::Box::new(gtk::Orientation::Vertical, 6);
    for w in [tracking.upcast_ref::<gtk::Widget>(), gpu.upcast_ref(), points.upcast_ref(), stats.upcast_ref()] { body.append(w); }
    let section = gtk::Expander::builder().label("Face tracking debug").child(&body).build();
    menu.append(&section);

    let outline = gtk::DrawingArea::builder().can_target(false).visible(false).build();
    outline.set_draw_func(|_, c, width, height| {
        let Ok(s) = face::STATS.lock() else { return };
        let (x, y, w, h) = cover(width.into(), height.into(), crate::aspect::RATIOS[crate::aspect::saved()]);
        c.translate(x, y);
        c.set_source_rgb(0.2, 1.0, 0.4);
        c.set_line_width(2.0);
        for (_, head, _) in heads(&s.face, w, h) { c.rectangle(head[0], head[1], head[2], head[3]); let _ = c.stroke(); }
        for person in &s.face {
            for point in person[1..9].chunks(2) {
                c.arc(f64::from(point[0]) * w, f64::from(point[1]) * h, 4.0, 0.0, std::f64::consts::TAU);
                let _ = c.fill();
            }
        }
    });
    stage.add_overlay(&outline);
    let o = outline.clone();
    points.connect_toggled(move |b| o.set_visible(b.is_active()));
    glib::timeout_add_local(Duration::from_millis(100), move || { if outline.is_visible() { outline.queue_draw(); } glib::ControlFlow::Continue });
    glib::timeout_add_local(Duration::from_secs(1), move || {
        let frames = FRAMES.swap(0, Ordering::Relaxed);
        if !section.is_expanded() { return glib::ControlFlow::Continue; }
        if let Ok(s) = face::STATS.lock() {
            let people = s.face.len();
            let tracker = if !face::available() { "not installed".into() } else if s.error { "stopped: run setup-face-tracking.sh".into() }
                else { format!("{} on {}, {} fps, {:.0} ms", if people == 1 { "1 face".into() } else { format!("{people} faces") }, s.device, s.fps, s.millis) };
            stats.set_text(&format!("Preview: {frames} fps\nTracker: {tracker}\nGraphics: {}", renderer()));
        }
        glib::ControlFlow::Continue
    });
}
