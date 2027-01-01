//! Stills, 4-up composition and video recording.
use gst::prelude::{Cast, ElementExt, ElementExtManual, GstBinExt, ObjectExt};
use gtk::{gdk_pixbuf::{Colorspace, InterpType, Pixbuf}, glib};
use std::path::{Path, PathBuf};
use crate::camera::Error;

pub fn folder() -> PathBuf {
    std::env::var_os("PHOTOBOOTH_DIR").map(PathBuf::from).unwrap_or_else(|| {
        glib::user_special_dir(glib::UserDirectory::Pictures)
            .unwrap_or_else(|| glib::home_dir().join("Pictures")).join("Photo Booth")
    })
}
/// A new, unused file name.
pub fn name(kind: &str, ext: &str) -> Result<PathBuf, Error> {
    std::fs::create_dir_all(folder().join(".thumbs"))?;
    let time = glib::DateTime::now_local()?.format("%Y-%m-%d at %H.%M.%S")?;
    let mut path = folder().join(format!("{kind} on {time}.{ext}"));
    for n in 2.. {
        if !path.exists() { break; }
        path = folder().join(format!("{kind} on {time} {n}.{ext}"));
    }
    Ok(path)
}
/// The thumbnail of a video; its duration is beside it with the extension "txt".
pub fn thumb(video: &Path) -> PathBuf { thumb_in(&folder().join(".thumbs"), video) }
// The whole file name is kept: names hold dots (14.05.33), so replacing an "extension" cuts off the seconds.
fn thumb_in(thumbs: &Path, video: &Path) -> PathBuf {
    let mut name = video.file_name().unwrap_or_default().to_os_string();
    name.push(".jpg");
    thumbs.join(name)
}

/// Up to 0.2.0 the seconds were cut off, so videos from the same minute shared one thumbnail
/// and duration. Each shared file was last written by the newest of them: hand it to that one.
pub fn adopt_old_thumbs(videos_oldest_first: &[PathBuf]) { adopt_in(&folder().join(".thumbs"), videos_oldest_first) }
fn adopt_in(thumbs: &Path, videos_oldest_first: &[PathBuf]) {
    for video in videos_oldest_first.iter().rev() {
        let old = thumbs.join(video.file_stem().unwrap_or_default()).with_extension("jpg");
        for kind in ["jpg", "txt"] {
            let (from, to) = (old.with_extension(kind), thumb_in(thumbs, video).with_extension(kind));
            if from.exists() && !to.exists() { let _ = std::fs::rename(from, to); }
        }
    }
}

/// Copies a picture or video to where the person chose. Saving a file over itself, also through
/// a linked folder, does nothing: copying would first empty the file it is about to read.
pub fn export(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    if let (Ok(a), Ok(b)) = (std::fs::metadata(from), std::fs::metadata(to)) {
        if (a.dev(), a.ino()) == (b.dev(), b.ino()) { return Ok(()); }
    }
    std::fs::copy(from, to).map(drop)
}
pub fn frame(sample: &gst::Sample) -> Option<Pixbuf> {
    let s = sample.caps()?.structure(0)?;
    let (w, h) = (s.get::<i32>("width").ok()?, s.get::<i32>("height").ok()?);
    let map = sample.buffer()?.map_readable().ok()?;
    let mut pixels = map.as_slice().to_vec();
    if s.get::<&str>("format").ok()?.starts_with("BGR") {
        pixels.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
    }
    let bytes = glib::Bytes::from_owned(pixels);
    Some(Pixbuf::from_bytes(&bytes, Colorspace::Rgb, true, 8, w, h, w * 4))
}
/// Encodes with GStreamer's jpegenc, so colour does not depend on the desktop's image libraries.
pub fn save(sample: &gst::Sample, path: &Path) -> Result<(), Error> {
    let p = gst::parse::launch("appsrc name=src format=time ! videoconvert ! video/x-raw,format=RGB ! jpegenc quality=93 ! filesink name=out")?
        .downcast::<gst::Pipeline>().map_err(|_| "not a pipeline")?;
    let src = p.by_name("src").ok_or("no source")?;
    p.by_name("out").ok_or("no sink")?.set_property("location", path.to_str().ok_or("bad path")?);
    p.set_state(gst::State::Playing)?;
    let _: gst::FlowReturn = src.emit_by_name("push-sample", &[sample]);
    let _: gst::FlowReturn = src.emit_by_name("end-of-stream", &[]);
    finish(&p)
}
fn finish(p: &gst::Pipeline) -> Result<(), Error> {
    let done = p.bus().and_then(|b| b.timed_pop_filtered(gst::ClockTime::from_seconds(8), &[gst::MessageType::Eos, gst::MessageType::Error]));
    p.set_state(gst::State::Null)?;
    match done.as_ref().map(|m| m.type_()) { Some(gst::MessageType::Eos) => Ok(()), _ => Err("Could not finish writing the file".into()) }
}
pub fn sample(image: &Pixbuf) -> gst::Sample {
    let caps = gst::Caps::builder("video/x-raw").field("format", "RGBA").field("width", image.width())
        .field("height", image.height()).field("framerate", gst::Fraction::new(0, 1)).build();
    let buffer = gst::Buffer::from_slice(image.read_pixel_bytes());
    gst::Sample::builder().caps(&caps).buffer(&buffer).build()
}
pub fn four_up(shots: &[Pixbuf]) -> Option<Pixbuf> {
    if shots.len() != 4 { return None; }
    let (w, h) = (shots.first()?.width(), shots.first()?.height());
    if shots.iter().any(|shot| shot.width() != w || shot.height() != h) { return None; }

    // Keep the original slim 4 px centre gutter, with no thick outer frame.
    let (cw, ch) = (w / 2 - 2, h / 2 - 2);
    if cw <= 0 || ch <= 0 { return None; }

    let out = Pixbuf::new(Colorspace::Rgb, true, 8, w, h)?;
    out.fill(0xffffffff);
    for (index, shot) in shots.iter().enumerate() {
        let small = shot.scale_simple(cw, ch, InterpType::Bilinear)?;
        let x = (index as i32 % 2) * (w - cw);
        let y = (index as i32 / 2) * (h - ch);
        small.copy_area(0, 0, cw, ch, &out, x, y);
    }
    Some(out)
}

/// Plays a short, locally generated shutter click without blocking the GTK main loop.
/// The sound is synthesized here so the app does not depend on a bundled third-party sample.
pub fn shutter_sound() {
    std::thread::spawn(|| {
        let description = "appsrc name=src is-live=true do-timestamp=true format=time block=true caps=audio/x-raw,format=S16LE,rate=44100,channels=1,layout=interleaved ! audioconvert ! audioresample ! autoaudiosink";
        let Ok(element) = gst::parse::launch(description) else { return };
        let Ok(pipeline) = element.downcast::<gst::Pipeline>() else { return };
        let Some(src) = pipeline.by_name("src") else { return };

        let rate = 44_100.0_f64;
        let samples = 3_528_usize; // 80 ms
        let mut pcm = Vec::with_capacity(samples * 2);
        for i in 0..samples {
            let t = i as f64 / rate;
            let click = (std::f64::consts::TAU * 2_150.0 * t).sin() * (-t * 62.0).exp();
            let body = (std::f64::consts::TAU * 720.0 * t).sin() * (-t * 105.0).exp() * 0.28;
            let value = ((click * 0.62 + body) * 12_000.0).clamp(-32_000.0, 32_000.0) as i16;
            pcm.extend_from_slice(&value.to_le_bytes());
        }
        let buffer = gst::Buffer::from_mut_slice(pcm);
        if pipeline.set_state(gst::State::Playing).is_err() { return; }
        let _: gst::FlowReturn = src.emit_by_name("push-buffer", &[&buffer]);
        let _: gst::FlowReturn = src.emit_by_name("end-of-stream", &[]);
        if let Some(bus) = pipeline.bus() {
            let _ = bus.timed_pop_filtered(
                gst::ClockTime::from_mseconds(900),
                &[gst::MessageType::Eos, gst::MessageType::Error],
            );
        }
        let _ = pipeline.set_state(gst::State::Null);
    });
}

pub const FORMATS: [&str; 3] = ["mp4", "mov", "webm"];
fn has(element: &str) -> bool { gst::ElementFactory::find(element).is_some() }
fn encoders(codec: &str) -> &'static [&'static str] {
    if codec == "h265" { &["vah265enc", "nvh265enc", "x265enc"] } else { &["vah264enc", "nvh264enc", "x264enc", "openh264enc"] }
}
/// H.264 / H.265, limited to what has an encoder installed.
pub fn codecs() -> Vec<&'static str> {
    ["h264", "h265"].into_iter().filter(|c| encoders(c).iter().any(|e| has(e))).collect()
}
fn video_chain(encoder: &str, codec: &str) -> String {
    let (raw, options) = match encoder {
        "x264enc" => ("I420", "tune=zerolatency speed-preset=veryfast bitrate=4000"),
        "x265enc" => ("I420", "tune=zerolatency speed-preset=ultrafast bitrate=3000"),
        "openh264enc" => ("I420", "bitrate=4000000"),
        _ => ("NV12", ""),
    };
    format!("video/x-raw,format={raw} ! {encoder} {options} ! {codec}parse")
}

fn mic_source() -> &'static str {
    if std::env::var_os("PHOTOBOOTH_TEST_MIC").is_some() { "audiotestsrc is-live=true" } else { "autoaudiosrc" }
}
/// A microphone that fails after starting would leave the file unfinishable, so try it first.
fn mic_works() -> bool {
    let Ok(e) = gst::parse::launch(&format!("{} ! fakesink name=s async=false enable-last-sample=true", mic_source())) else { return false };
    let Ok(p) = e.downcast::<gst::Pipeline>() else { return false };
    let ok = p.set_state(gst::State::Playing).is_ok()
        && p.bus().is_some_and(|b| b.timed_pop_filtered(gst::ClockTime::from_mseconds(700), &[gst::MessageType::Error]).is_none())
        && p.by_name("s").and_then(|s| s.property::<Option<gst::Sample>>("last-sample")).is_some();
    let _ = p.set_state(gst::State::Null);
    ok
}

/// A separate pipeline fed by the camera's intervideosink, so the preview never restarts.
pub struct Recorder { pipeline: gst::Pipeline, pub path: PathBuf }
impl Recorder {
    /// Tries hardware encoders first, and records silently if there is no usable microphone.
    pub fn start(path: PathBuf, format: &str, codec: &str, audio: bool) -> Result<Self, Error> {
        let webm = format == "webm";
        let chains: Vec<String> = if webm {
            vec!["video/x-raw,format=I420 ! vp8enc deadline=1 cpu-used=8 target-bitrate=4000000".into()]
        } else {
            encoders(codec).iter().filter(|e| has(e)).map(|e| video_chain(e, codec)).collect()
        };
        let mux = match format { "webm" => "webmmux", "mov" => "qtmux", _ => "mp4mux" };
        let sound = if webm { has("opusenc").then_some("opusenc") } else {
            ["fdkaacenc", "avenc_aac", "voaacenc"].into_iter().find(|e| has(e)) };
        let sound = sound.filter(|_| audio && mic_works());
        for video in &chains {
            for sound in [sound, None] {
                let mut desc = format!("intervideosrc channel=rec ! videoconvert ! videoscale ! video/x-raw,width=(int)[2,8192,2],height=(int)[2,8192,2] ! queue ! {video} ! queue ! {mux} name=mux ! filesink name=out");
                if let Some(a) = sound { desc += &format!(" {} ! queue ! audioconvert ! audioresample ! {a} ! queue ! mux.", mic_source()); }
                let Ok(e) = gst::parse::launch(&desc) else { continue };
                let Ok(pipeline) = e.downcast::<gst::Pipeline>() else { continue };
                pipeline.by_name("out").ok_or("no sink")?.set_property("location", path.to_str().ok_or("bad path")?);
                if pipeline.set_state(gst::State::Playing).is_ok() && pipeline.state(gst::ClockTime::from_seconds(3)).0.is_ok() {
                    return Ok(Self { pipeline, path });
                }
                let _ = pipeline.set_state(gst::State::Null);
                let _ = std::fs::remove_file(&path);
            }
        }
        Err(format!("No working {} encoder for {format}", if webm { "VP8" } else { codec }).into())
    }
    pub fn stop(self) -> Result<PathBuf, Error> {
        self.pipeline.send_event(gst::event::Eos::new());
        match finish(&self.pipeline) {
            Ok(()) => Ok(self.path),
            Err(e) => Err(format!("{e}.{}", set_aside(&self.path)).into()),
        }
    }
    /// What went wrong, if the running recording has reported an error such as a full disk.
    pub fn error(&self) -> Option<String> {
        let message = self.pipeline.bus()?.pop_filtered(&[gst::MessageType::Error])?;
        let gst::MessageView::Error(e) = message.view() else { return None };
        let error = e.error();
        Some(if error.matches(gst::ResourceError::NoSpaceLeft) { "the disk is full".into() } else { error.message().trim_end_matches('.').into() })
    }
    /// Shuts down a recording that failed and returns what to tell the person about its file.
    pub fn abandon(self) -> String {
        let _ = self.pipeline.set_state(gst::State::Null);
        set_aside(&self.path)
    }
}

/// An unfinished video does not play, so it leaves the filmstrip. It is renamed, not deleted:
/// part of it may be recoverable.
fn set_aside(video: &Path) -> String {
    for kind in ["jpg", "txt"] { let _ = std::fs::remove_file(thumb(video).with_extension(kind)); }
    if std::fs::metadata(video).is_ok_and(|m| m.len() == 0) {
        let _ = std::fs::remove_file(video);
        return String::new();
    }
    let mut kept = video.as_os_str().to_os_string();
    kept.push(".unfinished");
    if std::fs::rename(video, kept).is_err() { return String::new(); }
    " The partial file was kept, with “.unfinished” added to its name.".into()
}

#[cfg(test)]
mod file_tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("photobooth-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn videos_from_the_same_minute_have_their_own_thumbnails() {
        let thumbs = Path::new("/t");
        let names = ["Movie on 2026-01-01 at 14.05.10.mp4", "Movie on 2026-01-01 at 14.05.33.mp4", "Movie on 2026-01-01 at 14.05.33.webm"];
        let found: std::collections::HashSet<_> = names.iter().map(|n| thumb_in(thumbs, Path::new(n))).collect();
        assert_eq!(found.len(), 3);
        assert_eq!(thumb_in(thumbs, Path::new(names[0])).with_extension("txt"), Path::new("/t/Movie on 2026-01-01 at 14.05.10.mp4.txt"));
    }

    #[test]
    fn a_shared_old_thumbnail_goes_to_the_newest_video() {
        let dir = scratch("adopt");
        let videos = [PathBuf::from("Movie on 2026-01-01 at 14.05.10.mp4"), PathBuf::from("Movie on 2026-01-01 at 14.05.33.mp4")];
        std::fs::write(dir.join("Movie on 2026-01-01 at 14.05.jpg"), "picture").unwrap();
        std::fs::write(dir.join("Movie on 2026-01-01 at 14.05.txt"), "7").unwrap();
        adopt_in(&dir, &videos);
        assert_eq!(std::fs::read_to_string(thumb_in(&dir, &videos[1])).unwrap(), "picture");
        assert_eq!(std::fs::read_to_string(thumb_in(&dir, &videos[1]).with_extension("txt")).unwrap(), "7");
        assert!(!thumb_in(&dir, &videos[0]).exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn exporting_a_file_onto_itself_keeps_it() {
        let dir = scratch("export");
        std::fs::create_dir(dir.join("real")).unwrap();
        std::os::unix::fs::symlink(dir.join("real"), dir.join("link")).unwrap();
        let from = dir.join("real/a.jpg");
        std::fs::write(&from, "photo").unwrap();
        std::fs::hard_link(&from, dir.join("hard.jpg")).unwrap();
        for to in [dir.join("link/a.jpg"), dir.join("hard.jpg"), from.clone()] {
            export(&from, &to).unwrap();
            assert_eq!(std::fs::read_to_string(&from).unwrap(), "photo");
        }
        export(&from, &dir.join("copy.jpg")).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("copy.jpg")).unwrap(), "photo");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_full_disk_is_reported_and_the_partial_file_set_aside() {
        gst::init().unwrap();
        let dir = scratch("full");
        let path = dir.join("Movie.mp4");
        std::fs::write(&path, "partial").unwrap();
        // /dev/full refuses every write; `path` stands for the file the recording would have made
        let pipeline = gst::parse::launch("videotestsrc ! jpegenc ! filesink location=/dev/full buffer-mode=unbuffered")
            .unwrap().downcast::<gst::Pipeline>().unwrap();
        pipeline.set_state(gst::State::Playing).unwrap();
        let recorder = Recorder { pipeline, path: path.clone() };
        let why = (0..500).find_map(|_| { std::thread::sleep(std::time::Duration::from_millis(10)); recorder.error() });
        assert_eq!(why.as_deref(), Some("the disk is full"));
        assert!(recorder.abandon().contains(".unfinished"));
        assert!(!path.exists() && dir.join("Movie.mp4.unfinished").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod still_tests {
    use super::*;

    #[test]
    fn four_up_has_four_cells_and_original_slim_gutter() {
        let colors = [0xff0000ff, 0x00ff00ff, 0x0000ffff, 0xffff00ff];
        let shots: Vec<_> = colors.iter().map(|color| {
            let image = Pixbuf::new(Colorspace::Rgb, true, 8, 100, 100).unwrap();
            image.fill(*color);
            image
        }).collect();
        let out = four_up(&shots).unwrap();
        let bytes = out.read_pixel_bytes();
        let pixel = |x: usize, y: usize| -> [u8; 4] {
            let at = (y * out.rowstride() as usize) + x * 4;
            let data = bytes.as_ref();
            [data[at], data[at + 1], data[at + 2], data[at + 3]]
        };
        assert_eq!(pixel(0, 0), [255, 0, 0, 255]); // no outer frame
        assert_eq!(pixel(50, 50), [255, 255, 255, 255]); // slim central gutter
        assert_eq!(pixel(25, 25), [255, 0, 0, 255]);
        assert_eq!(pixel(75, 25), [0, 255, 0, 255]);
        assert_eq!(pixel(25, 75), [0, 0, 255, 255]);
        assert_eq!(pixel(75, 75), [255, 255, 0, 255]);
    }

    #[test]
    fn four_up_rejects_incomplete_or_mismatched_bursts() {
        let a = Pixbuf::new(Colorspace::Rgb, true, 8, 32, 24).unwrap();
        let b = Pixbuf::new(Colorspace::Rgb, true, 8, 16, 12).unwrap();
        assert!(four_up(&[a.clone(), a.clone(), a.clone()]).is_none());
        assert!(four_up(&[a.clone(), a.clone(), a.clone(), b]).is_none());
    }
}
