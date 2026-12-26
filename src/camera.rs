use gst::prelude::*;
use gtk::{gdk, glib};
use crate::face::{self, Face, Tracker};
use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex};

/// Frames shown in the preview, for the debug menu.
pub static FRAMES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// What the tracker thread needs to know to update the shaders.
#[derive(Default)]
struct Live { effect: i32, amount: f64, face: Face, offset: (f64, f64) }

pub type Error = Box<dyn std::error::Error>;

#[derive(Clone, PartialEq, Debug)]
pub struct Mode { pub mime: String, pub w: i32, pub h: i32, pub fps: (i32, i32) }

#[derive(Clone)]
pub struct Info { pub name: String, device: Option<gst::Device>, pattern: usize, pub modes: Vec<Mode> }

/// Only modes the device advertises with a fixed size.
pub fn modes(caps: &gst::Caps) -> Vec<Mode> {
    let mut out: Vec<Mode> = Vec::new();
    for mime in ["video/x-raw", "image/jpeg"] {
        for s in caps.iter().filter(|s| s.name() == mime) {
            let (Ok(w), Ok(h)) = (s.get::<i32>("width"), s.get::<i32>("height")) else { continue };
            let rates: Vec<gst::Fraction> = if let Ok(f) = s.get::<gst::Fraction>("framerate") {
                vec![f]
            } else if let Ok(l) = s.get::<gst::List>("framerate") {
                l.as_slice().iter().filter_map(|v| v.get().ok()).collect()
            } else if let Ok(r) = s.get::<gst::FractionRange>("framerate") {
                vec![r.min(), r.max()]
            } else { vec![] };
            for r in rates.into_iter().filter(|r| r.numer() > 0) {
                let fps = (r.numer(), r.denom());
                if !out.iter().any(|m| m.w == w && m.h == h && m.fps == fps) {
                    out.push(Mode { mime: mime.into(), w, h, fps });
                }
            }
        }
    }
    out.sort_by_key(|m| std::cmp::Reverse((m.w * m.h, m.fps.0 / m.fps.1)));
    out
}

pub fn default_mode(m: &[Mode]) -> Option<&Mode> {
    m.iter().find(|m| m.w <= 1280 && m.h <= 720 && m.fps.0 <= 30 * m.fps.1).or(m.last())
}

/// The user's chosen camera wins (so it returns after a reconnect), then the running one.
pub fn choose(names: &[String], active: Option<&str>, preferred: Option<&str>) -> Option<usize> {
    let find = |n: Option<&str>| n.and_then(|n| names.iter().position(|x| x == n));
    find(preferred).or(find(active)).or((!names.is_empty()).then_some(0))
}

struct Active { pipeline: gst::Pipeline, _watch: gst::bus::BusWatchGuard, flip: gst::Element, valve: gst::Element, _tracker: Option<Tracker> }

pub struct Streams { pub main: gdk::Paintable, pub effects: Vec<(&'static str, gdk::Paintable)> }

#[derive(Default)]
pub struct Camera { monitor: Option<gst::DeviceMonitor>, active: Option<Active>, pub effect: i32, pub amount: f64, live: Arc<Mutex<Live>>, pub offset: (f64, f64), pub aspect: (i32, i32), track: Arc<AtomicBool>, page: Option<usize>, transition_page: Option<usize> }

/// Effects need a working OpenGL context; without one the camera still runs, unfiltered.
pub fn gl_works() -> bool {
    static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OK.get_or_init(|| {
        let Ok(e) = gst::parse::launch("videotestsrc num-buffers=1 ! video/x-raw,format=RGBA ! glupload ! glshader ! gldownload ! fakesink") else { return false };
        let Ok(p) = e.downcast::<gst::Pipeline>() else { return false };
        let ok = p.set_state(gst::State::Playing).is_ok() && p.bus().and_then(|b| b.timed_pop_filtered(
            gst::ClockTime::from_seconds(3), &[gst::MessageType::Eos, gst::MessageType::Error]))
            .is_some_and(|m| m.type_() == gst::MessageType::Eos);
        let _ = p.set_state(gst::State::Null);
        ok
    })
}

impl Camera {
    pub fn new() -> (Self, Option<String>) {
        let monitor = gst::DeviceMonitor::new();
        monitor.add_filter(Some("Video/Source"), None);
        match monitor.start() {
            Ok(()) => { let mut c = Self::default(); c.monitor = Some(monitor); (c, None) }
            Err(e) => (Self::default(), Some(format!("Camera detection failed: {e}"))),
        }
    }
    pub fn watch(&self, f: impl Fn() + 'static) -> Option<gst::bus::BusWatchGuard> {
        use gst::MessageView::*;
        self.monitor.as_ref()?.bus().add_watch_local(move |_, m| {
            if matches!(m.view(), DeviceAdded(_) | DeviceRemoved(_) | DeviceChanged(_)) { f(); }
            glib::ControlFlow::Continue
        }).ok()
    }
    pub fn list(&self) -> Vec<Info> {
        // Synthetic cameras for testing without hardware.
        if let Some(n) = std::env::var("PHOTOBOOTH_TEST_CAMERAS").ok().and_then(|v| v.parse::<usize>().ok()) {
            let caps: gst::Caps = "video/x-raw,width=640,height=480,framerate={30/1,15/1};video/x-raw,width=1280,height=720,framerate=30/1".parse().unwrap();
            return (0..n).map(|i| Info { name: format!("Test camera {}", i + 1), device: None, pattern: i * 18, modes: modes(&caps) }).collect();
        }
        let Some(m) = &self.monitor else { return vec![] };
        m.devices().into_iter().map(|d| Info {
            name: d.display_name().into(),
            modes: d.caps().map(|c| modes(&c)).unwrap_or_default(),
            device: Some(d), pattern: 0,
        }).collect()
    }
    pub fn stop(&mut self) {
        if let Some(a) = self.active.take() { let _ = a.pipeline.set_state(gst::State::Null); }
    }
    pub fn set_mirror(&self, on: bool) {
        if let Some(a) = &self.active {
            a.flip.set_property_from_str("method", if on { "horizontal-flip" } else { "none" });
        }
    }
    /// Retains the latest fully processed camera frame for a still capture.
    /// The `grab` sink branches after the selected effect shader and the main
    /// Cairo overlays, so the returned sample includes face effects at capture time.
    pub fn capture_sample(&self) -> Option<gst::Sample> {
        self.active.as_ref()?.pipeline.by_name("grab")?.property("last-sample")
    }

    /// Width to height of the picture; 4:3 unless chosen otherwise.
    pub fn ratio(&self) -> (i32, i32) { if self.aspect.0 > 0 { self.aspect } else { (4, 3) } }
    /// Sends the chosen effect, strength and latest face to the live shader.
    pub fn apply(&self) {
        self.track.store(self.effect >= crate::effects::FIRST_FACE || self.page == Some(0) || self.transition_page == Some(0), Ordering::Relaxed);
        let Ok(mut live) = self.live.lock() else { return };
        (live.effect, live.amount, live.offset) = (self.effect, self.amount, self.offset);
        if let Some(gate) = self.active.as_ref().and_then(|a| a.pipeline.by_name("trackgate")) {
            gate.set_property("drop", !self.track.load(Ordering::Relaxed));
        }
        if !self.track.load(Ordering::Relaxed) { live.face = Face::default(); }
        if let Some(e) = self.active.as_ref().and_then(|a| a.pipeline.by_name("shader")) {
            e.set_property("uniforms", crate::effects::uniforms(live.effect, live.amount, &live.face, live.offset));
        }
    }
    /// Only visible browser pages are rendered; transitions keep both sides live.
    pub fn set_previews(&mut self, page: Option<usize>) {
        self.page = page;
        self.transition_page = None;
        self.apply();
        self.update_preview_valves();
    }
    /// Keep both pages rendering while GtkStack slides the outgoing page away.
    pub fn set_preview_transition(&mut self, from: usize, to: usize) {
        self.page = Some(to);
        self.transition_page = Some(from);
        self.apply();
        self.update_preview_valves();
    }
    fn update_preview_valves(&self) {
        let Some(a) = &self.active else { return };
        let visible = |p: usize| self.page == Some(p) || self.transition_page == Some(p);
        a.valve.set_property("drop", self.page.is_none());
        for i in 1..crate::effects::NAMES.len() {
            if let Some(v) = a.pipeline.by_name(&format!("v{i}")) {
                v.set_property("drop", !visible(crate::effects::page(i as i32)));
            }
        }
    }
    pub fn start(&mut self, info: &Info, mode: Option<&Mode>, on_error: impl Fn(String) + 'static) -> Result<Streams, Error> {
        self.stop();
        if gst::ElementFactory::find("gtk4paintablesink").is_none() {
            return Err("GStreamer GTK4 sink missing (install gst-plugin-gtk4)".into());
        }
        // source → chosen effect → preview, stills and recording; plus a small copy for the browser
        let gl = gl_works();
        // Full-size frames are converted once, after the GPU step; side branches stay small or idle.
        let (main, upload) = if gl {
            ("videoconvert n-threads=4 ! video/x-raw,format=RGBA ! glupload ! glshader name=shader ! gldownload ! queue leaky=downstream max-size-buffers=1 ! videoconvert n-threads=4 ! video/x-raw,format=BGRA ! cairooverlay name=hearts",
             "videoconvert ! video/x-raw,format=RGBA ! glupload")
        } else { ("videoconvert ! video/x-raw,format=BGRA", "identity") };
        let q = "queue leaky=downstream max-size-buffers=1";
        let (wide, high) = self.ratio();
        let track_height = (320.0 * f64::from(high) / f64::from(wide)).round() as i32;
        let mut desc = format!("videoconvert name=in ! videoflip name=flip ! aspectratiocrop aspect-ratio={wide}/{high} ! tee name=t \
            t. ! {q} ! {main} ! tee name=m \
            m. ! {q} ! videoconvert ! gtk4paintablesink name=main sync=false \
            m. ! {q} ! fakesink name=grab async=false enable-last-sample=true \
            m. ! {q} ! intervideosink channel=rec async=false \
            t. ! {q} ! valve name=trackgate drop=true ! videoscale add-borders=false ! video/x-raw,width=320,height={track_height},pixel-aspect-ratio=1/1 ! videoconvert ! video/x-raw,format=RGB ! fakesink name=track async=false enable-last-sample=true \
            t. ! {q} ! valve name=valve drop=true ! videoscale ! video/x-raw,width=320,pixel-aspect-ratio=1/1 ! {upload} ! tee name=p");
        let count = if gl { crate::effects::NAMES.len() } else { 1 };
        for i in 0..count {
            let render = if !gl { "identity".into() }
                else if i == 17 || i == 18 { format!("glshader name=s{i} ! gldownload ! videoconvert ! video/x-raw,format=BGRA ! cairooverlay name={}", if i == 17 { "thumbhearts" } else { "thumbbirds" }) }
                else { format!("glshader name=s{i} ! gldownload") };
            desc += &format!(" p. ! {q} ! valve name=v{i} drop={} ! {render} ! videoconvert ! gtk4paintablesink name=fx{i} async=false sync=false", i > 0);
        }
        let pipeline = gst::parse::launch(&desc)?.downcast::<gst::Pipeline>().map_err(|_| "not a pipeline")?;
        for i in 0..count {
            if let Some(e) = pipeline.by_name(&format!("s{i}")) {
                e.set_property("fragment", crate::effects::SHADER);
                e.set_property("uniforms", crate::effects::uniforms(i as i32, 0.7, &Face::default(), (0.0, 0.0)));
            }
        }
        if let Some(e) = pipeline.by_name("shader") {
            e.set_property("fragment", crate::effects::SHADER);
            e.set_property("uniforms", crate::effects::uniforms(self.effect, self.amount, &Face::default(), self.offset));
        }
        if let Some(overlay) = pipeline.by_name("hearts") {
            let live = self.live.clone();
            crate::hearts::attach(&overlay, move || live.lock().ok().and_then(|l| (l.effect == crate::effects::FIRST_FACE).then(|| l.face.clone())));
        }
        if let Some(overlay) = pipeline.by_name("thumbhearts") {
            let live = self.live.clone();
            crate::hearts::attach(&overlay, move || live.lock().ok().map(|l| l.face.clone()));
        }
        if let Some(overlay) = pipeline.by_name("hearts") {
            let live = self.live.clone();
            crate::birds::attach(&overlay, move || live.lock().ok().and_then(|l| (l.effect == crate::effects::FIRST_FACE + 1).then(|| l.face.clone())));
        }
        if let Some(overlay) = pipeline.by_name("thumbbirds") {
            let live = self.live.clone();
            crate::birds::attach(&overlay, move || live.lock().ok().map(|l| l.face.clone()));
        }
        if let Some(pad) = pipeline.by_name("main").and_then(|s| s.static_pad("sink")) {
            pad.add_probe(gst::PadProbeType::BUFFER, |_, _| { FRAMES.fetch_add(1, Ordering::Relaxed); gst::PadProbeReturn::Ok });
        }
        let get = |n: &str| pipeline.by_name(n).ok_or_else(|| Error::from(format!("missing element {n}")));
        let src = match &info.device {
            Some(d) => d.create_element(None)?,
            None => {
                let s = gst::ElementFactory::make("videotestsrc").property("is-live", true).build()?;
                s.set_property_from_str("pattern", if info.pattern == 0 { "smpte" } else { "ball" });
                s
            }
        };
        let filter = gst::ElementFactory::make("capsfilter").build()?;
        if let Some(m) = mode {
            let caps = gst::Caps::builder(m.mime.as_str()).field("width", m.w).field("height", m.h)
                .field("framerate", gst::Fraction::new(m.fps.0, m.fps.1)).build();
            filter.set_property("caps", &caps);
        }
        let decode = gst::ElementFactory::make("decodebin").build()?;
        pipeline.add_many([&src, &filter, &decode])?;
        gst::Element::link_many([&src, &filter, &decode])?;
        let target = get("in")?.static_pad("sink").ok_or("no pad")?;
        decode.connect_pad_added(move |_, pad| if !target.is_linked() { let _ = pad.link(&target); });
        let paintable = |n: &str| get(n).map(|e| e.property::<gdk::Paintable>("paintable"));
        let streams = Streams {
            main: paintable("main")?,
            effects: (0..count).map(|i| Ok((crate::effects::NAMES[i], paintable(&format!("fx{i}"))?))).collect::<Result<_, Error>>()?,
        };
        let bus = pipeline.bus().ok_or("no bus")?;
        if let Err(e) = pipeline.set_state(gst::State::Playing) {
            let detail = bus.pop_filtered(&[gst::MessageType::Error]).and_then(|m| match m.view() {
                gst::MessageView::Error(e) => Some(e.error().to_string()), _ => None });
            let _ = pipeline.set_state(gst::State::Null);
            return Err(detail.unwrap_or_else(|| e.to_string()).into());
        }
        let watch = bus.add_watch_local(move |_, msg| {
            if let gst::MessageView::Error(e) = msg.view() { on_error(e.error().to_string()); }
            glib::ControlFlow::Continue
        })?;
        let (flip, valve) = (get("flip")?, get("valve")?);
        // Each tracked face goes to the live shader and to the face thumbnails.
        let targets: Vec<(gst::Element, Option<i32>)> = std::iter::once((pipeline.by_name("shader"), None))
            .chain((crate::effects::FIRST_FACE..crate::effects::NAMES.len() as i32).map(|i| (pipeline.by_name(&format!("s{i}")), Some(i))))
            .filter_map(|(e, i)| Some((e?, i))).collect();
        let live = self.live.clone();
        let tracker = face::start(get("track")?, self.track.clone(), move |found| {
            let Ok(mut l) = live.lock() else { return };
            l.face = found;
            for (element, id) in &targets {
                element.set_property("uniforms", crate::effects::uniforms(id.unwrap_or(l.effect), l.amount, &l.face, if id.is_none() { l.offset } else { (0.0, 0.0) }));
            }
        });
        self.active = Some(Active { pipeline, _watch: watch, flip, valve, _tracker: tracker });
        Ok(streams)
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        self.stop();
        if let Some(m) = &self.monitor { m.stop(); }
    }
}

/// The effect shader is written for OpenGL ES 2, so ask GStreamer for that API. Call before gst::init.
pub fn prefer_gles() {
    for (key, value) in [("GST_GL_API", "gles2"), ("GST_GL_PLATFORM", "egl")] {
        if std::env::var_os(key).is_none() { std::env::set_var(key, value); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_survives_reconnect() {
        let n: Vec<String> = vec!["a".into(), "b".into()];
        assert_eq!(choose(&n, Some("a"), Some("b")), Some(1));
        assert_eq!(choose(&n[..1], Some("b"), Some("b")), Some(0));
        assert_eq!(choose(&[], Some("a"), None), None);
    }
    #[test]
    fn pipeline_switches_and_mirrors() {
        std::env::set_var("PHOTOBOOTH_TEST_CAMERAS", "2");
        prefer_gles();
        gst::init().unwrap();
        gtk::init().unwrap();
        let mut c = Camera::default();
        for info in c.list() {
            c.start(&info, default_mode(&info.modes), |e| panic!("{e}")).unwrap();
            let a = c.active.as_ref().unwrap();
            let (result, state, _) = a.pipeline.state(gst::ClockTime::from_seconds(5));
            assert!(result.is_ok());
            assert_eq!(state, gst::State::Playing);
            c.set_mirror(false);
            c.set_mirror(true);
            c.set_previews(Some(0));
        }
        // Every offered shape must reach the captured frame.
        for (wide, high) in crate::aspect::RATIOS {
            c.aspect = (wide, high);
            let info = c.list().remove(0);
            c.start(&info, default_mode(&info.modes), |e| panic!("{e}")).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(900));
            let p = crate::media::frame(&c.capture_sample().unwrap()).unwrap();
            let want = f64::from(wide) / f64::from(high);
            assert!((f64::from(p.width()) / f64::from(p.height()) - want).abs() < 0.01, "{wide}:{high} gave {}x{}", p.width(), p.height());
        }
        for (wide, high) in crate::aspect::RATIOS {
            c.aspect = (wide, high);
            let info = c.list().remove(0);
            // a 4:3 source crops to odd heights for 3:2, the awkward case
            let small = info.modes.iter().find(|m| m.w == 640);
            c.start(&info, small, |e| panic!("{e}")).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(900));
            let path = std::env::temp_dir().join(format!("shape-{wide}-{high}.mp4"));
            let rec = crate::media::Recorder::start(path, "mp4", "h264", false).unwrap();
            std::thread::sleep(std::time::Duration::from_secs(2));
            let movie = rec.stop().unwrap();
            assert!(std::fs::metadata(&movie).unwrap().len() > 2000, "{wide}:{high} video is empty");
            println!("ok video {wide}:{high}");
        }
        c.aspect = (4, 3);
        // Stills and every recording format must come out full size and in colour.
        std::env::set_var("PHOTOBOOTH_DIR", std::env::temp_dir().join("booth-test"));
        let first = c.list().remove(0);
        c.start(&first, default_mode(&first.modes), |e| panic!("{e}")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1000));
        let colourful = |s: &gst::Sample| {
            let p = crate::media::frame(s).unwrap();
            assert_eq!(p.width(), 960);
            let bytes = p.read_pixel_bytes();
            assert!(bytes.chunks(4).any(|x| x[0].abs_diff(x[1]) > 100 || x[1].abs_diff(x[2]) > 100), "grey image");
            p
        };
        let decode = |path: &std::path::Path| {
            let p = gst::parse::launch(&format!("filesrc location=\"{}\" ! decodebin ! videoconvert ! video/x-raw,format=RGBA ! fakesink name=s", path.display())).unwrap()
                .downcast::<gst::Pipeline>().unwrap();
            p.set_state(gst::State::Paused).unwrap();
            assert!(p.state(gst::ClockTime::from_seconds(8)).0.is_ok());
            let s: gst::Sample = p.by_name("s").unwrap().property::<Option<gst::Sample>>("last-sample").unwrap();
            p.set_state(gst::State::Null).unwrap();
            s
        };
        let shot = colourful(&c.capture_sample().unwrap());
        for image in [shot.clone(), crate::media::four_up(&vec![shot; 4]).unwrap()] {
            let path = crate::media::name("Photo", "jpg").unwrap();
            crate::media::save(&crate::media::sample(&image), &path).unwrap();
            let saved = colourful(&decode(&path)).read_pixel_bytes();
            let source = image.read_pixel_bytes();
            let at = (image.width() * 100 + 300) as usize * 4; // inside a solid colour bar
            for i in 0..3 { assert!(saved[at + i].abs_diff(source[at + i]) < 12, "colour shift {} {}", saved[at + i], source[at + i]); }
        }
        for (format, codec) in [("mp4", "h264"), ("mp4", "h265"), ("mov", "h264"), ("mov", "h265"), ("webm", "h264")] {
            let movie = crate::media::name("Movie", format).unwrap();
            let rec = crate::media::Recorder::start(movie, format, codec, true).unwrap();
            std::thread::sleep(std::time::Duration::from_secs(2));
            let movie = rec.stop().unwrap();
            colourful(&decode(&movie));
            println!("ok {format} {codec}");
        }
        // Every effect must reach the captured frame and differ from all the others.
        assert!(gl_works(), "no OpenGL");
        let mut seen: Vec<Vec<u8>> = Vec::new();
        for id in 0..crate::effects::NAMES.len() as i32 {
            c.effect = id;
            if id == crate::effects::FIRST_FACE {
                // A stand-in face in the upper left, to check that effects follow it.
                c.live.lock().unwrap().face = vec![[0.0, 0.25, 0.3, 0.35, 0.3, 0.3, 0.38, 0.3, 0.45, 0.3, 0.36, 0.14, 0.2, 0.0]];
            }
            c.amount = 0.7;
            c.apply();
            std::thread::sleep(std::time::Duration::from_millis(600));
            let now = crate::media::frame(&c.capture_sample().unwrap()).unwrap().read_pixel_bytes().to_vec();
            for (other, old) in seen.iter().enumerate() {
                let changed = now.chunks(4).zip(old.chunks(4)).filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 30)).count();
                assert!(std::env::var_os("PHOTOBOOTH_DUMP").is_some() || changed * 200 > now.len() / 4, "{} looks like {}", crate::effects::NAMES[id as usize], crate::effects::NAMES[other]);
            }
            if id >= crate::effects::FIRST_FACE && std::env::var_os("PHOTOBOOTH_DUMP").is_none() {
                let xs: Vec<usize> = now.chunks(4).zip(seen[0].chunks(4)).enumerate()
                    .filter(|(i, (a, b))| *i < 960 * 500 && (0..3).any(|i| a[i].abs_diff(b[i]) > 60)).map(|(i, _)| i % 960).collect();
                let mean = xs.iter().sum::<usize>() / xs.len().max(1);
                assert!(mean < 480, "effect {id} is not where the face is: {mean}");
            }
            if let Some(dir) = std::env::var_os("PHOTOBOOTH_DUMP") {
                let p = crate::media::frame(&c.capture_sample().unwrap()).unwrap();
                p.savev(std::path::Path::new(&dir).join(format!("e{id:02}.png")), "png", &[]).unwrap();
            }
            if id == 0 || id == crate::effects::FIRST_FACE {
                // Channel order: the test pattern's red and blue bars must stay red and blue.
                let pixel = |x: usize| &now[(100 * 960 + x) * 4..][..3];
                assert!(pixel(850)[0] > 200 && pixel(850)[2] < 60, "red bar is {:?}", pixel(850));
                assert!(pixel(950)[2] > 200 && pixel(950)[0] < 60, "blue bar is {:?}", pixel(950));
            }
            if id == 9 {
                // Moving a distortion moves where the picture changes.
                c.offset = (-0.25, 0.0);
                c.apply();
                std::thread::sleep(std::time::Duration::from_millis(600));
                let moved = crate::media::frame(&c.capture_sample().unwrap()).unwrap().read_pixel_bytes().to_vec();
                let xs: Vec<usize> = moved.chunks(4).zip(seen[0].chunks(4)).enumerate()
                    .filter(|(i, (a, b))| *i < 960 * 500 && (0..3).any(|k| a[k].abs_diff(b[k]) > 60)).map(|(i, _)| i % 960).collect();
                assert!(xs.iter().sum::<usize>() / xs.len().max(1) < 400, "bulge did not move");
                c.offset = (0.0, 0.0);
            }
            seen.push(now);
        }
        println!("ok {} distinct effects", seen.len() - 1);
        // Five people at once: the shader effect must reach every one of them.
        c.effect = 24;
        c.live.lock().unwrap().face = (0..5).map(|i| {
            let x = 0.1 + 0.2 * i as f32;
            [i as f32, x, 0.3, x, 0.3, x, 0.35, x, 0.4, x, 0.35, 0.08, 0.12, 0.0]
        }).collect();
        c.apply();
        std::thread::sleep(std::time::Duration::from_millis(700));
        let crowd = crate::media::frame(&c.capture_sample().unwrap()).unwrap().read_pixel_bytes().to_vec();
        if let Some(dir) = std::env::var_os("PHOTOBOOTH_DUMP") {
            let p = crate::media::frame(&c.capture_sample().unwrap()).unwrap();
            p.savev(std::path::Path::new(&dir).join("crowd.png"), "png", &[]).unwrap();
        }
        for i in 0..5 {
            let x = 96 + 192 * i;
            let at = (252 * 960 + x) * 4;
            assert!((0..3).any(|k| crowd[at + k].abs_diff(seen[0][at + k]) > 40), "person {i} untouched");
        }
        println!("ok five people");
        c.stop();
        assert!(c.active.is_none());
    }
}
