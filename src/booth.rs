//! Capture screens (live, countdown, recording, review), filmstrip and playback.
use crate::{media::{self, Recorder}, ui};
use gst::prelude::{ElementExt, ElementExtManual, ObjectExt};
use gtk::{gdk, gio, glib, prelude::*};
use std::{cell::{Cell, RefCell}, path::{Path, PathBuf}, rc::Rc, time::{Duration, Instant}};

pub struct Widgets {
    pub win: gtk::ApplicationWindow, pub stage: gtk::Overlay, pub strip: gtk::Box,
    pub shutter: gtk::Button, pub modes: gtk::Box, pub effects: gtk::ToggleButton,
    pub mode: Rc<Cell<usize>>, pub grab: Box<dyn Fn() -> Option<gst::Sample>>,
    pub tools: gtk::CenterBox, pub center: gtk::Stack, pub format: gtk::DropDown, pub codec: gtk::DropDown, pub camera_menu: gtk::MenuButton,
}
#[derive(Clone, Copy, PartialEq)]
enum Ui { Live, Busy, Burst, Recording, Saving, Review }
struct Item { path: PathBuf, root: gtk::Overlay, container: gtk::Revealer, remove: gtk::Button }
struct Booth {
    w: Widgets, left: gtk::Stack, right: gtk::Stack, thumbs: gtk::Box, scroll: gtk::ScrolledWindow,
    note: gtk::Label, timer: gtk::Label, digits: [gtk::Label; 3], flash: gtk::Box, picture: gtk::Picture,
    cancel_capture: Cell<bool>, badge: gtk::Box,
    controls: gtk::Box, play: gtk::Button, seek: gtk::Scale, volume: gtk::Scale, now: gtk::Label, total: gtk::Label,
    ui: Cell<Ui>, items: RefCell<Vec<Item>>, viewing: RefCell<Option<PathBuf>>,
    player: RefCell<Option<gst::Element>>, recorder: RefCell<Option<Recorder>>,
    /// A recorder is starting or saving on another thread; `closing` asks to close once it is done.
    working: Cell<bool>, closing: Cell<bool>,
}

/// Recording settings for the Camera menu, remembered between runs.
pub fn record_menu(menu: &gtk::Box) -> (gtk::DropDown, gtk::DropDown) {
    let file = glib::user_config_dir().join("photobooth-video");
    let saved = std::fs::read_to_string(&file).unwrap_or_default();
    let codecs = media::codecs();
    let format = gtk::DropDown::from_strings(&media::FORMATS);
    let codec = gtk::DropDown::from_strings(&codecs);
    let mut words = saved.split_whitespace();
    let (f, c) = (words.next(), words.next());
    format.set_selected(media::FORMATS.iter().position(|x| Some(*x) == f).unwrap_or(0) as u32);
    codec.set_selected(codecs.iter().position(|x| Some(*x) == c).unwrap_or(0) as u32);
    let sync = {
        let (format, codec) = (format.clone(), codec.clone());
        move || {
            let f = media::FORMATS[format.selected() as usize];
            codec.set_sensitive(f != "webm"); // WebM cannot carry H.264/H.265; it records VP8.
            let _ = std::fs::write(&file, format!("{f} {}", codecs.get(codec.selected() as usize).unwrap_or(&"h264")));
        }
    };
    sync();
    let s = sync.clone();
    format.connect_selected_notify(move |_| s());
    codec.connect_selected_notify(move |_| sync());
    for (text, w) in [("Video format", &format), ("Encoder (MP4 / MOV)", &codec)] {
        menu.append(&gtk::Label::builder().label(text).xalign(0.0).build());
        menu.append(w);
    }
    let sound = gtk::CheckButton::builder().label("Record sound").active(crate::settings::get("audio").as_deref() != Some("off")).build();
    sound.connect_toggled(|b| crate::settings::set("audio", if b.is_active() { "on" } else { "off" }));
    menu.append(&sound);
    let shutter = gtk::CheckButton::builder().label("Shutter sound")
        .active(crate::settings::get("shutter_sound").as_deref() != Some("off")).build();
    shutter.connect_toggled(|b| crate::settings::set("shutter_sound", if b.is_active() { "on" } else { "off" }));
    menu.append(&shutter);
    (format, codec)
}

/// How long the lit camera stays in the red bar after the last flash.
const BADGE_HOLD: Duration = Duration::from_millis(600);

async fn wait(ms: u64) { glib::timeout_future(Duration::from_millis(ms)).await }
fn small(file: &Path) -> Option<gtk::gdk_pixbuf::Pixbuf> { gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(file, 176, 132, true).ok() }
/// Decodes on another thread, so a large library does not hold up the interface.
async fn small_in_background(file: PathBuf) -> Option<gdk::Texture> {
    let (pixels, alpha, w, h, stride) = gio::spawn_blocking(move || small(&file)
        .map(|p| (p.read_pixel_bytes(), p.has_alpha(), p.width(), p.height(), p.rowstride()))).await.ok()??;
    let format = if alpha { gdk::MemoryFormat::R8g8b8a8 } else { gdk::MemoryFormat::R8g8b8 };
    Some(gdk::MemoryTexture::new(w, h, format, &pixels, stride as usize).upcast())
}
fn is_video(p: &Path) -> bool { p.extension().is_some_and(|e| media::FORMATS.iter().any(|f| e == *f)) }
fn clock(seconds: u64) -> String { format!("{:02}:{:02}", seconds / 60, seconds % 60) }
fn button(class: &str, child: &impl IsA<gtk::Widget>) -> gtk::Button {
    gtk::Button::builder().child(child).css_classes([class]).valign(gtk::Align::Center).halign(gtk::Align::Center).build()
}

impl Booth {
    fn set(&self, ui: Ui) {
        self.ui.set(ui);
        let (left, center, right) = match ui {
            Ui::Live => ("modes", "shutter", "effects"),
            Ui::Busy => ("none", "count", "none"),
            Ui::Burst => ("cancel", "count", "none"),
            Ui::Recording | Ui::Saving => ("timer", "stop", "none"),
            Ui::Review => ("none", "live", "share"),
        };
        self.left.set_visible_child_name(left);
        self.w.center.set_visible_child_name(center);
        self.w.center.set_sensitive(ui != Ui::Saving);
        self.right.set_visible_child_name(right);
        if matches!(ui, Ui::Busy | Ui::Burst) { self.w.tools.add_css_class("counting") } else { self.w.tools.remove_css_class("counting") }
        // Changing camera settings would restart the stream in the middle of a capture.
        self.w.camera_menu.set_sensitive(matches!(ui, Ui::Live | Ui::Review));
        self.strip_visibility();
    }
    fn strip_visibility(&self) {
        let free = matches!(self.ui.get(), Ui::Live | Ui::Review) && !self.w.effects.is_active() && !self.w.stage.has_css_class("effects-transitioning");
        self.w.strip.set_visible(free && !self.items.borrow().is_empty());
    }
    fn say(&self, text: &str) { self.note.set_text(text); self.note.set_visible(!text.is_empty()); }

    /// The camera badge after the digits in the red bar.
    fn show_badge(&self, art: &'static [u8]) {
        if let Some(old) = self.badge.first_child() { self.badge.remove(&old); }
        self.badge.append(&ui::badge(art));
    }

    async fn countdown(&self, idle: &'static [u8]) {
        self.show_badge(idle);
        self.set(Ui::Busy);
        for now in 0..3 {
            for (i, d) in self.digits.iter().enumerate() {
                if i == now { d.add_css_class("now") } else { d.remove_css_class("now") }
            }
            wait(1000).await;
        }
        for d in &self.digits { d.remove_css_class("now"); }
    }

    /// Waits in short slices so the Cancel button can interrupt the burst promptly.
    async fn wait_capture(&self, duration: Duration) -> bool {
        let deadline = Instant::now() + duration;
        loop {
            if self.cancel_capture.get() { return false; }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() { return true; }
            wait(remaining.as_millis().clamp(1, 30) as u64).await;
        }
    }

    async fn wait_capture_until(&self, deadline: Instant) -> bool {
        loop {
            if self.cancel_capture.get() { return false; }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() { return true; }
            wait(remaining.as_millis().clamp(1, 30) as u64).await;
        }
    }

    fn capture_frame(&self) -> Result<gtk::gdk_pixbuf::Pixbuf, crate::camera::Error> {
        (self.w.grab)().and_then(|sample| media::frame(&sample))
            .ok_or_else(|| "No camera frame to capture".into())
    }

    async fn shutter_flash(&self) -> bool {
        self.flash.set_opacity(1.0);
        self.flash.set_visible(true);
        // A short full-white hold followed by a quick fade gives each shot a distinct flash.
        if !self.wait_capture(Duration::from_millis(55)).await {
            self.flash.set_visible(false);
            self.flash.set_opacity(1.0);
            return false;
        }
        for step in (0..=6).rev() {
            self.flash.set_opacity(step as f64 / 6.0);
            if !self.wait_capture(Duration::from_millis(20)).await {
                self.flash.set_visible(false);
                self.flash.set_opacity(1.0);
                return false;
            }
        }
        self.flash.set_visible(false);
        self.flash.set_opacity(1.0);
        true
    }

    fn play_shutter_sound(&self) {
        if crate::settings::get("shutter_sound").as_deref() != Some("off") {
            media::shutter_sound();
        }
    }

    async fn single_photo(&self) -> Result<Option<gtk::gdk_pixbuf::Pixbuf>, crate::camera::Error> {
        self.countdown(ui::CAM_DIM).await;
        if self.cancel_capture.get() { return Ok(None); }
        let shot = self.capture_frame()?;
        self.show_badge(ui::CAM);
        self.play_shutter_sound();
        if self.shutter_flash().await && self.wait_capture(BADGE_HOLD).await { Ok(Some(shot)) } else { Ok(None) }
    }

    async fn four_up_burst(&self) -> Result<Option<gtk::gdk_pixbuf::Pixbuf>, crate::camera::Error> {
        self.countdown(ui::burst_badge(0)).await; // The only 3–2–1 countdown in a 4-Up capture.
        if self.cancel_capture.get() { return Ok(None); }

        self.set(Ui::Burst);
        let mut shots = Vec::with_capacity(4);
        let mut previous_flash: Option<Instant> = None;

        for index in 0..4 {
            if let Some(last) = previous_flash {
                // Keep flash-to-flash timing at 1.35 seconds, including the flash animation.
                let next = last + Duration::from_millis(1350);
                if !self.wait_capture_until(next).await { return Ok(None); }
            }
            if self.cancel_capture.get() { return Ok(None); }

            // This is the already-processed main-camera branch: selected GLSL effect and
            // face overlays have been composited before the buffer reaches the grab sink.
            let shot = self.capture_frame()?;
            shots.push(shot);

            let flash_at = Instant::now();
            self.show_badge(ui::burst_badge(index + 1));
            self.play_shutter_sound();
            if !self.shutter_flash().await { return Ok(None); }
            previous_flash = Some(flash_at);
        }

        if !self.wait_capture(BADGE_HOLD).await { return Ok(None); }

        // Only a complete four-frame burst reaches compositing or disk. No partial strip
        // can be saved when the capture is cancelled or the camera stops mid-sequence.
        if self.cancel_capture.get() { return Ok(None); }
        media::four_up(&shots).map(Some).ok_or_else(|| "Could not compose the 4-Up photo".into())
    }

    async fn photo(self: Rc<Self>, four: bool) {
        self.say("");
        self.cancel_capture.set(false);
        let captured = if four { self.four_up_burst().await } else { self.single_photo().await };
        self.flash.set_visible(false);
        self.flash.set_opacity(1.0);
        self.set(Ui::Live);

        match captured {
            Ok(Some(image)) => {
                let saved = (|| {
                    let path = media::name(if four { "4-up" } else { "Photo" }, "jpg")?;
                    if let Err(error) = media::save(&media::sample(&image), &path) {
                        let _ = std::fs::remove_file(&path);
                        return Err(error);
                    }
                    Ok::<_, crate::camera::Error>(path)
                })();
                match saved { Ok(path) => { self.add(&path, true); } Err(error) => self.say(&error.to_string()) }
            }
            Ok(None) => {} // Cancelled: discard every frame captured so far.
            Err(error) => self.say(&error.to_string()),
        }
    }
    async fn record(self: Rc<Self>) {
        self.say("");
        self.cancel_capture.set(false);
        self.countdown(ui::VIDEO_DIM).await;
        if self.cancel_capture.get() { return; } // the window was closed
        let format = media::FORMATS[self.w.format.selected() as usize];
        let codec = media::codecs().get(self.w.codec.selected() as usize).copied().unwrap_or("h264");
        let audio = crate::settings::get("audio").as_deref() != Some("off");
        let prepared = (self.w.grab)().ok_or_else(|| "No camera frame to record".into()).and_then(|first| {
            let path = media::name("Movie", format)?;
            let thumb = media::thumb(&path);
            media::save(&first, &thumb)?;
            Ok::<_, crate::camera::Error>((path, thumb))
        });
        // Trying the microphone and encoders can take seconds.
        self.working.set(true);
        let started = match prepared {
            Err(e) => Err(e.to_string()),
            Ok((path, thumb)) => gio::spawn_blocking(move || Recorder::start(path, format, codec, audio).map_err(|e| {
                let _ = std::fs::remove_file(&thumb);
                e.to_string()
            })).await.unwrap_or_else(|_| Err("Could not start recording".into())),
        };
        self.working.set(false);
        match started {
            Ok(r) => {
                *self.recorder.borrow_mut() = Some(r);
                self.set(Ui::Recording);
                if self.closing.get() { return self.stop(); }
                let begin = std::time::Instant::now();
                while self.recorder.borrow().is_some() {
                    let failed = self.recorder.borrow().as_ref().and_then(Recorder::error);
                    if let Some(why) = failed { self.recording_failed(&why); break; }
                    let s = begin.elapsed().as_secs();
                    self.timer.set_text(&format!("{:02}:{}", s / 3600, clock(s % 3600)));
                    wait(200).await;
                }
            }
            Err(e) => {
                self.set(Ui::Live);
                self.say(&e);
                if self.closing.get() { self.w.win.close(); }
            }
        }
    }
    fn recording_failed(&self, why: &str) {
        let Some(r) = self.recorder.take() else { return };
        let kept = r.abandon();
        self.set(Ui::Live);
        self.say(&format!("Recording stopped: {why}.{kept}"));
    }
    fn stop(self: &Rc<Self>) {
        let Some(r) = self.recorder.take() else { return };
        let seconds = self.timer.text().split(':').filter_map(|x| x.parse::<u64>().ok()).fold(0, |a, x| a * 60 + x);
        self.working.set(true);
        self.set(Ui::Saving);
        let me = self.clone();
        glib::spawn_future_local(async move {
            let stopped = gio::spawn_blocking(move || r.stop().map_err(|e| e.to_string())).await
                .unwrap_or_else(|_| Err("Could not finish writing the file".into()));
            me.working.set(false);
            me.set(Ui::Live);
            match stopped {
                Ok(p) => {
                    let _ = std::fs::write(media::thumb(&p).with_extension("txt"), seconds.to_string());
                    me.add(&p, true);
                }
                Err(e) => me.say(&e),
            }
            if me.closing.get() { me.w.win.close(); }
        });
    }

    fn close_media(&self) {
        if let Some(p) = self.player.take() { let _ = p.set_state(gst::State::Null); }
        self.viewing.take();
        self.picture.set_visible(false);
        self.controls.set_visible(false);
        for i in self.items.borrow().iter() { i.root.remove_css_class("selected"); i.remove.set_visible(false); }
    }
    fn live(&self) { self.close_media(); self.set(Ui::Live); }
    fn view(&self, path: &Path) {
        if !matches!(self.ui.get(), Ui::Live | Ui::Review) { return; }
        self.close_media();
        self.say("");
        if is_video(path) {
            let sink = gst::ElementFactory::make("gtk4paintablesink").build();
            let player = gst::ElementFactory::make("playbin").build();
            let (Ok(sink), Ok(player), Ok(uri)) = (sink, player, glib::filename_to_uri(path, None)) else { return self.say("Cannot play this video") };
            self.picture.set_paintable(Some(&sink.property::<gdk::Paintable>("paintable")));
            player.set_property("video-sink", &sink);
            player.set_property("uri", uri.as_str());
            player.set_property("volume", self.volume.value());
            let _ = player.set_state(gst::State::Playing);
            *self.player.borrow_mut() = Some(player);
            self.controls.set_visible(true);
        } else {
            self.picture.set_file(Some(&gio::File::for_path(path)));
        }
        for i in self.items.borrow().iter().filter(|i| i.path == path) {
            i.root.add_css_class("selected");
            i.remove.set_visible(true);
        }
        *self.viewing.borrow_mut() = Some(path.into());
        self.picture.set_visible(true);
        self.set(Ui::Review);
    }
    fn position(&self) -> Option<(u64, u64)> {
        let p = self.player.borrow();
        let p = p.as_ref()?;
        Some((p.query_position::<gst::ClockTime>()?.mseconds(), p.query_duration::<gst::ClockTime>()?.mseconds()))
    }
    fn jump(&self, ms: u64) {
        if let Some(p) = self.player.borrow().as_ref() {
            let _ = p.seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE, gst::ClockTime::from_mseconds(ms));
        }
    }
    fn playing(&self) -> bool { self.player.borrow().as_ref().is_some_and(|p| p.state(gst::ClockTime::ZERO).1 == gst::State::Playing) }
    fn toggle_play(&self) {
        if let Some((pos, len)) = self.position() { if pos + 100 >= len { self.jump(0); } }
        let next = if self.playing() { gst::State::Paused } else { gst::State::Playing };
        if let Some(p) = self.player.borrow().as_ref() { let _ = p.set_state(next); }
    }
    fn tick(&self) {
        let Some((pos, len)) = self.position() else { return };
        if len > 0 && pos + 50 >= len && self.playing() { self.toggle_play_off(); }
        self.seek.set_value(pos as f64 / len.max(1) as f64);
        self.now.set_text(&clock(pos / 1000));
        self.total.set_text(&clock(len / 1000));
        self.play.set_label(if self.playing() { "❚❚" } else { "▶" });
    }
    fn toggle_play_off(&self) { if let Some(p) = self.player.borrow().as_ref() { let _ = p.set_state(gst::State::Paused); } }

    /// Adds a thumbnail to the strip. A new capture (`animate`) shows its picture at once;
    /// for saved files the returned widget is filled in later.
    fn add(self: &Rc<Self>, path: &Path, animate: bool) -> gtk::Picture {
        let shown = if is_video(path) { media::thumb(path) } else { path.into() };
        let pic = gtk::Picture::new();
        pic.set_content_fit(gtk::ContentFit::Cover);
        if let Some(p) = animate.then(|| small(&shown)).flatten() { pic.set_paintable(Some(&gdk::Texture::for_pixbuf(&p))); }
        pic.set_size_request(84, 60);
        let open = button("shot", &pic);
        let root = gtk::Overlay::builder().child(&open).css_classes(["item"]).build();
        if is_video(path) {
            let secs = std::fs::read_to_string(media::thumb(path).with_extension("txt")).ok().and_then(|s| s.parse().ok()).unwrap_or(0);
            root.add_overlay(&gtk::Label::builder().label(format!("■◀  {}", clock(secs))).css_classes(["length"])
                .valign(gtk::Align::End).halign(gtk::Align::Fill).can_target(false).build());
        }
        let remove = gtk::Button::builder().child(&ui::glyph(ui::CLOSE)).css_classes(["remove"]).visible(false)
            .tooltip_text("Delete").halign(gtk::Align::Start).valign(gtk::Align::Start).build();
        root.add_overlay(&remove);
        // The delete badge appears under the pointer, and stays on the item being viewed.
        let hover = gtk::EventControllerMotion::new();
        let badge = remove.clone();
        hover.connect_enter(move |_, _, _| badge.set_visible(true));
        let badge = remove.clone();
        hover.connect_leave(move |h| badge.set_visible(h.widget().is_some_and(|w| w.has_css_class("selected"))));
        root.add_controller(hover);
        let (me, p) = (self.clone(), path.to_path_buf());
        open.connect_clicked(move |_| me.view(&p));
        let (me, p) = (self.clone(), path.to_path_buf());
        remove.connect_clicked(move |_| me.delete(&p));
        let container = gtk::Revealer::builder()
            .transition_type(gtk::RevealerTransitionType::SlideDown)
            .transition_duration(if animate { 260 } else { 0 })
            .reveal_child(!animate)
            .child(&root)
            .build();
        self.thumbs.append(&container);
        self.items.borrow_mut().push(Item { path: path.into(), root: root.clone(), container: container.clone(), remove });
        self.strip_visibility();
        if animate {
            container.set_reveal_child(true);
            // A restrained single landing bounce after the thumbnail drops into the strip.
            let landed = root;
            glib::timeout_add_local_once(Duration::from_millis(270), move || {
                landed.set_margin_top(4);
                let settle = landed.clone();
                glib::timeout_add_local_once(Duration::from_millis(75), move || settle.set_margin_top(0));
            });
        }
        let adj = self.scroll.hadjustment();
        glib::idle_add_local_once(move || adj.set_value(adj.upper()));
        pic
    }
    fn delete(&self, path: &Path) {
        // Deleting some other thumbnail leaves the review on screen.
        if self.viewing.borrow().as_deref() == Some(path) { self.live(); }
        // Trash rather than erase, so a mistake can be undone.
        if let Err(e) = gio::File::for_path(path).trash(gio::Cancellable::NONE) { return self.say(&e.to_string()); }
        if is_video(path) { for x in ["jpg", "txt"] { let _ = std::fs::remove_file(media::thumb(path).with_extension(x)); } }
        self.items.borrow_mut().retain(|i| {
            if i.path == path { self.thumbs.remove(&i.container); }
            i.path != path
        });
        self.strip_visibility();
    }
    fn export(self: &Rc<Self>) {
        let Some(path) = self.viewing.borrow().clone() else { return };
        let dialog = gtk::FileDialog::builder()
            .initial_name(path.file_name().unwrap_or_default().to_string_lossy().as_ref()).build();
        let me = self.clone();
        dialog.save(Some(&self.w.win), gio::Cancellable::NONE, move |result| {
            if let Some(to) = result.ok().and_then(|f| f.path()) {
                if let Err(e) = media::export(&path, &to) { me.say(&e.to_string()); }
            }
        });
    }
}

pub fn attach(w: Widgets) {
    let note = gtk::Label::builder().css_classes(["notice"]).halign(gtk::Align::Center).valign(gtk::Align::Start)
        .margin_top(12).wrap(true).visible(false).can_target(false).build();
    let flash = gtk::Box::builder().css_classes(["flash"]).visible(false).can_target(false).build();
    let picture = gtk::Picture::builder().css_classes(["review"]).content_fit(gtk::ContentFit::Cover).visible(false).build();

    let controls = crate::frost::frosted(gtk::Orientation::Vertical, 14.0, false);
    controls.add_css_class("player");
    controls.set_visible(false);
    controls.set_halign(gtk::Align::Center);
    controls.set_valign(gtk::Align::End);
    controls.set_margin_bottom(84); // clear of the filmstrip
    controls.set_width_request(470);
    let top = gtk::CenterBox::new();
    let volume = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 0.05);
    volume.set_value(1.0);
    volume.set_width_request(100);
    top.set_start_widget(Some(&volume));
    let keys = gtk::Box::new(gtk::Orientation::Horizontal, 18);
    let [back, play, forward] = ["◀◀", "❚❚", "▶▶"].map(|t| gtk::Button::builder().label(t).css_classes(["transport"]).build());
    for b in [&back, &play, &forward] { keys.append(b); }
    top.set_center_widget(Some(&keys));
    let bottom = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let (now, total) = (gtk::Label::new(Some("00:00")), gtk::Label::new(Some("00:00")));
    let seek = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 0.001);
    seek.set_hexpand(true);
    bottom.append(&now); bottom.append(&seek); bottom.append(&total);
    controls.append(&top);
    controls.append(&bottom);

    // Toolbar states
    let timer = gtk::Label::builder().label("00:00:00").css_classes(["timer"]).xalign(0.0).build();
    let digits = ["3", "2", "1"].map(|t| gtk::Label::new(Some(t)));
    let count = gtk::Box::builder().spacing(46).halign(gtk::Align::Center).css_classes(["count"]).build();
    for d in &digits { count.append(d); }
    let badge = gtk::Box::builder().valign(gtk::Align::Center).build();
    count.append(&badge);
    let cancel = gtk::Button::builder().label("Cancel").css_classes(["cancel-capture"]).valign(gtk::Align::Center).build();
    let stop = button("shutter", &ui::stop_button());
    stop.set_tooltip_text(Some("Stop recording"));
    let back_live = button("round", &crate::icon(22, 16, crate::camera_icon));
    let share = button("effects", &ui::glyph(ui::SHARE));
    share.set_halign(gtk::Align::End);
    share.set_tooltip_text(Some("Share or export"));
    w.center.add_named(&count, Some("count"));
    w.center.add_named(&stop, Some("stop"));
    w.center.add_named(&back_live, Some("live"));
    w.tools.set_start_widget(None::<&gtk::Widget>);
    w.tools.set_end_widget(None::<&gtk::Widget>);
    let (left, right) = (gtk::Stack::new(), gtk::Stack::new());
    left.add_named(&w.modes, Some("modes"));
    left.add_named(&timer, Some("timer"));
    left.add_named(&cancel, Some("cancel"));
    left.add_named(&gtk::Box::new(gtk::Orientation::Horizontal, 0), Some("none"));
    right.add_named(&w.effects, Some("effects"));
    right.add_named(&share, Some("share"));
    right.add_named(&gtk::Box::new(gtk::Orientation::Horizontal, 0), Some("none"));
    w.tools.set_start_widget(Some(&left));
    w.tools.set_end_widget(Some(&right));

    let thumbs = gtk::Box::builder().spacing(4).halign(gtk::Align::End).hexpand(true).build();
    let scroll = gtk::ScrolledWindow::builder().child(&thumbs).hexpand(true).vscrollbar_policy(gtk::PolicyType::Never).build();
    w.strip.append(&scroll);
    for child in [picture.upcast_ref::<gtk::Widget>(), w.strip.upcast_ref(), controls.upcast_ref(), note.upcast_ref(), flash.upcast_ref()] {
        w.stage.add_overlay(child);
    }
    let me = Rc::new(Booth { w, left, right, thumbs, scroll, note, timer, digits, flash, picture, cancel_capture: Cell::new(false), badge, controls, play, seek, volume, now, total,
        ui: Cell::new(Ui::Live), items: Default::default(), viewing: Default::default(), player: Default::default(), recorder: Default::default(), working: Cell::new(false), closing: Cell::new(false) });

    let mut saved: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(media::folder()).into_iter().flatten().flatten()
        .filter(|e| is_video(&e.path()) || e.path().extension().is_some_and(|x| x == "jpg"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    saved.sort();
    media::adopt_old_thumbs(&saved.iter().map(|(_, p)| p.clone()).filter(|p| is_video(p)).collect::<Vec<_>>());
    let pending: Vec<_> = saved.iter()
        .map(|(_, p)| (me.add(p, false), if is_video(p) { media::thumb(p) } else { p.clone() })).collect();
    glib::spawn_future_local(async move {
        for (picture, file) in pending.into_iter().rev() { // newest first: those are on screen
            if let Some(texture) = small_in_background(file).await { picture.set_paintable(Some(&texture)); }
        }
    });
    me.set(Ui::Live);

    let m = me.clone();
    me.w.shutter.connect_clicked(move |_| {
        if m.ui.get() != Ui::Live { return; }
        m.set(Ui::Busy); // blocks a second click before the task starts
        match m.w.mode.get() {
            2 => { glib::spawn_future_local(m.clone().record()); }
            n => { glib::spawn_future_local(m.clone().photo(n == 0)); }
        }
    });
    let m = me.clone(); cancel.connect_clicked(move |_| m.cancel_capture.set(true));
    let m = me.clone(); stop.connect_clicked(move |_| m.stop());
    let m = me.clone(); back_live.connect_clicked(move |_| m.live());
    let m = me.clone(); share.connect_clicked(move |_| m.export());
    let m = me.clone(); me.play.connect_clicked(move |_| m.toggle_play());
    let m = me.clone(); back.connect_clicked(move |_| if let Some((p, _)) = m.position() { m.jump(p.saturating_sub(5000)) });
    let m = me.clone(); forward.connect_clicked(move |_| if let Some((p, l)) = m.position() { m.jump((p + 5000).min(l)) });
    let m = me.clone();
    me.seek.connect_change_value(move |_, _, v| {
        if let Some((_, len)) = m.position() { m.jump((v.clamp(0.0, 1.0) * len as f64) as u64); }
        glib::Propagation::Proceed
    });
    let m = me.clone();
    me.volume.connect_value_changed(move |v| if let Some(p) = m.player.borrow().as_ref() { p.set_property("volume", v.value()) });
    let m = me.clone();
    glib::timeout_add_local(Duration::from_millis(200), move || { m.tick(); glib::ControlFlow::Continue });
    let m = me.clone();
    me.w.effects.connect_toggled(move |b| {
        if b.is_active() { m.say(""); m.strip_visibility(); }
        m.left.set_visible(!b.is_active());
        if !b.is_active() {
            let later = m.clone();
            glib::timeout_add_local_once(Duration::from_millis(crate::effects::GRID_CLOSE_MS + 45), move || {
                later.strip_visibility();
            });
        }
    });
    let m = me.clone();
    me.w.win.connect_close_request(move |_| {
        m.cancel_capture.set(true);
        // A video being started or saved keeps the window open until its file is complete.
        if m.working.get() || m.recorder.borrow().is_some() {
            m.closing.set(true);
            m.stop();
            return glib::Propagation::Stop;
        }
        m.close_media();
        glib::Propagation::Proceed
    });
}
