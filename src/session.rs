//! Connects camera state to the widgets.
use crate::camera::{self, Camera, Info, Mode};
use gtk::{glib, prelude::*};
use std::{cell::{Cell, RefCell}, rc::Rc, time::Duration};

pub struct Widgets {
    pub shutter: gtk::Button,
    pub preview: gtk::Picture, pub thumbs: Vec<(&'static str, gtk::Picture)>, pub message: gtk::Label,
    pub cams: gtk::DropDown, pub res: gtk::DropDown, pub fps: gtk::DropDown,
    pub mirror: gtk::CheckButton, pub rescan: gtk::Button, pub effects: gtk::ToggleButton,
    pub tiles: Vec<(&'static str, gtk::Button)>, pub pages: gtk::Stack, pub amount: gtk::Scale, pub aspect: gtk::DropDown,
}
#[derive(Default)]
struct State { camera: Camera, list: Vec<Info>, active: Option<String>, preferred: Option<String> }
struct Session {
    w: Widgets, s: RefCell<State>, updating: Cell<bool>,
    active_page: Cell<usize>, preview_epoch: Cell<u64>,
}

fn fill(d: &gtk::DropDown, items: &[String], selected: usize) {
    let refs: Vec<&str> = items.iter().map(String::as_str).collect();
    d.set_model(Some(&gtk::StringList::new(&refs)));
    d.set_selected(selected as u32);
}
fn sizes(m: &[Mode]) -> Vec<(i32, i32)> {
    let mut v: Vec<_> = m.iter().map(|m| (m.w, m.h)).collect();
    v.dedup();
    v
}

impl Session {
    fn info(&self) -> Option<Info> { self.s.borrow().list.get(self.w.cams.selected() as usize).cloned() }
    fn rates(&self, info: &Info) -> Vec<Mode> {
        let size = sizes(&info.modes).get(self.w.res.selected() as usize).copied();
        info.modes.iter().filter(|m| Some((m.w, m.h)) == size).cloned().collect()
    }
    fn fill_modes(&self, info: &Info, size_changed: bool) {
        self.updating.set(true);
        if !size_changed {
            let s = sizes(&info.modes);
            let def = camera::default_mode(&info.modes).and_then(|d| s.iter().position(|x| *x == (d.w, d.h)));
            fill(&self.w.res, &s.iter().map(|(w, h)| format!("{w} × {h}")).collect::<Vec<_>>(), def.unwrap_or(0));
        }
        let rates = self.rates(info);
        let def = rates.iter().position(|m| m.fps.0 <= 30 * m.fps.1).unwrap_or(0);
        fill(&self.w.fps, &rates.iter().map(|m| format!("{:.0} fps", m.fps.0 as f64 / m.fps.1 as f64)).collect::<Vec<_>>(), def);
        self.updating.set(false);
    }
    fn page(&self) -> Option<usize> {
        self.w.effects.is_active().then(|| self.w.pages.visible_child_name().and_then(|n| n.parse().ok()).unwrap_or(0))
    }
    fn show(&self, text: &str) {
        self.w.message.remove_css_class("notice");
        self.w.message.set_text(text);
        self.w.message.set_visible(!text.is_empty());
    }
    /// Without a working camera there is nothing to capture.
    fn blank(&self) {
        self.w.shutter.set_sensitive(false);
        self.w.preview.set_paintable(None::<&gtk::gdk::Paintable>);
        for (_, p) in &self.w.thumbs { p.set_paintable(None::<&gtk::gdk::Paintable>); }
    }
    fn restart(self: &Rc<Self>) {
        let Some(info) = self.info() else { return };
        let mode = self.rates(&info).get(self.w.fps.selected() as usize).cloned();
        let weak = Rc::downgrade(self);
        let result = self.s.borrow_mut().camera.start(&info, mode.as_ref(), move |e| {
            let weak = weak.clone();
            // Deferred: the pipeline must not be torn down inside its own bus callback.
            glib::idle_add_local_once(move || if let Some(me) = weak.upgrade() {
                { let mut s = me.s.borrow_mut(); s.camera.stop(); s.active = None; }
                me.blank();
                me.show(&format!("Camera error: {e}"));
            });
        });
        match result {
            Ok(streams) => {
                self.show("");
                self.w.shutter.set_sensitive(true);
                self.w.preview.set_paintable(Some(&streams.main));
                for (name, pic) in &self.w.thumbs {
                    let own = streams.effects.iter().find(|e| e.0 == *name);
                    let p = own.or(streams.effects.iter().find(|e| e.0 == "Normal"));
                    pic.set_paintable(p.map(|e| &e.1));
                }
                let mut s = self.s.borrow_mut();
                s.active = Some(info.name);
                s.camera.set_mirror(self.w.mirror.is_active());
                s.camera.set_previews(self.page());
            }
            Err(e) => {
                self.s.borrow_mut().active = None;
                self.blank();
                self.show(&e.to_string());
            }
        }
    }
    /// Stops offering face effects once the tracker has given up, and says so.
    fn face_tracking_failed(self: &Rc<Self>) {
        let first = crate::effects::FIRST_FACE;
        for (name, tile) in &self.w.tiles {
            let Some(id) = crate::effects::id(name) else { continue };
            if id >= first {
                tile.add_css_class("pending");
                tile.set_tooltip_text(Some("Face tracking stopped working"));
                tile.set_sensitive(false);
                tile.remove_css_class("selected");
            }
        }
        {
            let mut s = self.s.borrow_mut();
            if s.camera.effect >= first {
                s.camera.effect = 0;
                s.camera.apply();
                for (_, tile) in self.w.tiles.iter().filter(|t| t.0 == "Normal") { tile.add_css_class("selected"); }
            }
        }
        let text = "Face tracking stopped working. Run install.sh again, then restart the app.";
        self.show(text);
        self.w.message.add_css_class("notice"); // readable over the live picture
        self.w.message.set_halign(gtk::Align::Center); // only as big as its text
        self.w.message.set_valign(gtk::Align::Center);
        let weak = Rc::downgrade(self);
        let mut seen = 0;
        glib::timeout_add_local(Duration::from_secs(1), move || {
            let Some(me) = weak.upgrade() else { return glib::ControlFlow::Break };
            if me.w.message.text() != text { return glib::ControlFlow::Break; } // something else to say now
            if !me.w.effects.is_active() { seen += 1; } // the effects grid hides the message
            if seen < 8 { return glib::ControlFlow::Continue; }
            me.show("");
            glib::ControlFlow::Break
        });
    }
    fn rescan(self: &Rc<Self>) {
        let (names, pick, active) = {
            let mut s = self.s.borrow_mut();
            s.list = s.camera.list();
            let names: Vec<String> = s.list.iter().map(|i| i.name.clone()).collect();
            let pick = camera::choose(&names, s.active.as_deref(), s.preferred.as_deref());
            (names, pick, s.active.clone())
        };
        self.updating.set(true);
        fill(&self.w.cams, &names, pick.unwrap_or(0));
        self.updating.set(false);
        match pick {
            None => {
                { let mut s = self.s.borrow_mut(); s.camera.stop(); s.active = None; }
                self.blank();
                self.show("No camera connected");
            }
            // Same camera still running: leave the pipeline alone.
            Some(i) if active.as_ref() == Some(&names[i]) => {}
            Some(_) => if let Some(info) = self.info() { self.fill_modes(&info, false); self.restart(); }
        }
    }
}

pub fn attach(win: &gtk::ApplicationWindow, w: Widgets) -> Box<dyn Fn() -> Option<gst::Sample>> {
    let (camera, error) = Camera::new();
    let initial_page = w.pages.visible_child_name().and_then(|n| n.parse().ok()).unwrap_or(0);
    let me = Rc::new(Session { w, s: RefCell::new(State { camera, ..Default::default() }), updating: Cell::new(false),
        active_page: Cell::new(initial_page), preview_epoch: Cell::new(0) });
    let m = me.clone();
    me.w.cams.connect_selected_notify(move |_| if !m.updating.get() {
        if let Some(info) = m.info() {
            m.s.borrow_mut().preferred = Some(info.name.clone());
            m.fill_modes(&info, false);
            m.restart();
        }
    });
    for (drop, size_changed) in [(&me.w.res, true), (&me.w.fps, false)] {
        let m = me.clone();
        drop.connect_selected_notify(move |_| if !m.updating.get() {
            if size_changed { if let Some(i) = m.info() { m.fill_modes(&i, true); } }
            m.restart();
        });
    }
    let m = me.clone();
    me.w.mirror.connect_toggled(move |b| m.s.borrow().camera.set_mirror(b.is_active()));
    let m = me.clone();
    me.w.effects.connect_toggled(move |b| {
        let epoch = m.preview_epoch.get().wrapping_add(1);
        m.preview_epoch.set(epoch);
        if b.is_active() {
            let page = m.page().unwrap_or(0);
            m.active_page.set(page);
            m.s.borrow_mut().camera.set_previews(Some(page));
        } else {
            // Keep the selected tile's GStreamer branch alive until its reverse zoom finishes.
            let weak = Rc::downgrade(&m);
            glib::timeout_add_local_once(Duration::from_millis(crate::effects::GRID_CLOSE_MS + 35), move || {
                if let Some(me) = weak.upgrade() {
                    if me.preview_epoch.get() == epoch && !me.w.effects.is_active() {
                        me.s.borrow_mut().camera.set_previews(None);
                    }
                }
            });
        }
    });
    let m = me.clone();
    me.w.pages.connect_visible_child_name_notify(move |_| {
        let Some(to) = m.page() else { return };
        let from = m.active_page.replace(to);
        if from == to { return; }
        m.s.borrow_mut().camera.set_preview_transition(from, to);
        let epoch = m.preview_epoch.get().wrapping_add(1);
        m.preview_epoch.set(epoch);
        let weak = Rc::downgrade(&m);
        glib::timeout_add_local_once(Duration::from_millis(crate::effects::PAGE_SLIDE_MS + 35), move || {
            if let Some(me) = weak.upgrade() {
                if me.preview_epoch.get() == epoch && me.w.effects.is_active() && me.page() == Some(to) {
                    me.s.borrow_mut().camera.set_previews(Some(to));
                }
            }
        });
    });
    me.s.borrow_mut().camera.amount = me.w.amount.value();
    let m = me.clone();
    me.w.amount.connect_value_changed(move |v| { let mut s = m.s.borrow_mut(); s.camera.amount = v.value(); s.camera.apply(); });
    for (name, tile) in &me.w.tiles {
        let Some(id) = crate::effects::id(name) else { continue };
        if !camera::gl_works() && id > 0 {
            tile.add_css_class("pending");
            tile.set_tooltip_text(Some("Effects need working OpenGL"));
        }
        if id >= crate::effects::FIRST_FACE && !crate::face::available() {
            tile.add_css_class("pending");
            tile.set_tooltip_text(Some("Set up face tracking (see README), then restart"));
            tile.set_sensitive(false);
        }
        let m = me.clone();
        tile.connect_clicked(move |_| {
            m.w.amount.set_visible(crate::effects::adjustable(id) && camera::gl_works());
            let mut s = m.s.borrow_mut();
            s.camera.effect = id;
            s.camera.offset = (0.0, 0.0); // a dragged distortion starts centred again
            s.camera.apply();
        });
    }
    let m = me.clone();
    glib::timeout_add_local(Duration::from_millis(500), move || {
        if !crate::face::FAILED.load(std::sync::atomic::Ordering::Relaxed) { return glib::ControlFlow::Continue; }
        m.face_tracking_failed();
        glib::ControlFlow::Break
    });
    let m = me.clone();
    me.w.rescan.connect_clicked(move |_| { m.s.borrow_mut().active = None; m.rescan(); });
    // Drag on the preview to move a distortion.
    let drag = gtk::GestureDrag::new();
    let m = me.clone();
    let place = Rc::new(move |x: f64, y: f64| {
        let mut s = m.s.borrow_mut();
        let (left, top, width, height) = crate::debug::cover(m.w.preview.width().into(), m.w.preview.height().into(), s.camera.ratio());
        if !crate::effects::adjustable(s.camera.effect) && crate::effects::NAMES[s.camera.effect as usize] != "Mirror" { return; }
        s.camera.offset = (((x - left) / width).clamp(0.0, 1.0) - 0.5, ((y - top) / height).clamp(0.0, 1.0) - 0.5);
        s.camera.apply();
    });
    let p = place.clone();
    drag.connect_drag_begin(move |_, x, y| p(x, y));
    drag.connect_drag_update(move |g, dx, dy| if let Some((x, y)) = g.start_point() { place(x + dx, y + dy) });
    me.w.preview.add_controller(drag);
    me.s.borrow_mut().camera.aspect = crate::aspect::RATIOS[crate::aspect::saved()];
    let m = me.clone();
    let window = win.clone();
    me.w.aspect.connect_selected_notify(move |d| {
        let index = (d.selected() as usize).min(crate::aspect::RATIOS.len() - 1);
        crate::settings::set("aspect", crate::aspect::LABELS[index]);
        m.s.borrow_mut().camera.aspect = crate::aspect::RATIOS[index];
        // Resize the window so the preview takes the new shape.
        if !window.is_maximized() && !window.is_fullscreen() {
            let (width, height) = crate::aspect::preview_size(index);
            let frame = (window.height() - m.w.preview.height()).max(0); // title bar and toolbar
            window.set_default_size(width, height + frame);
        }
        m.restart();
    });
    me.rescan();
    if let Some(e) = error { me.show(&e); }
    let m = me.clone();
    let watch = RefCell::new(me.s.borrow().camera.watch(move || m.rescan()));
    let source = me.clone();
    win.connect_close_request(move |_| {
        watch.borrow_mut().take();
        me.s.borrow_mut().camera.stop();
        glib::Propagation::Proceed
    });
    // Capture from the full-resolution main branch, after the active GLSL effect and
    // the face-overlay Cairo stages, rather than from a small effects-grid thumbnail.
    Box::new(move || source.s.borrow().camera.capture_sample())
}
