mod about;
mod aspect;
mod birds;
mod frost;
mod booth;
mod debug;
mod settings;
mod camera;
mod media;
mod theme;
mod ui;
mod effects;
mod face;
mod hearts;
mod session;
use gtk::{cairo, gdk, glib, prelude::*};
use std::{cell::{Cell, RefCell}, rc::Rc, time::Duration};

fn button(class: &str) -> gtk::Button {
    let b = gtk::Button::new();
    b.add_css_class(class);
    b.set_valign(gtk::Align::Center);
    b
}
fn icon(w: i32, h: i32, draw: impl Fn(&cairo::Context) + 'static) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::builder().content_width(w).content_height(h)
        .halign(gtk::Align::Center).valign(gtk::Align::Center).build();
    a.set_draw_func(move |a, c, _, _| { let k = a.color(); c.set_source_rgb(k.red().into(), k.green().into(), k.blue().into()); draw(c); let _ = c.fill(); });
    a
}
fn camera_icon(c: &cairo::Context) {
    c.set_fill_rule(cairo::FillRule::EvenOdd);
    c.rectangle(2.0, 3.0, 18.0, 12.0);
    c.rectangle(7.0, 1.0, 8.0, 2.0);
    c.new_sub_path();
    c.arc(11.0, 9.0, 3.5, 0.0, std::f64::consts::TAU);
}

fn select_effect_page(pages: &gtk::Stack, page: &Rc<RefCell<i32>>, dots: &[gtk::Button], target: i32) {
    let next = target.rem_euclid(crate::effects::PAGES.len() as i32);
    *page.borrow_mut() = next;
    pages.set_visible_child_name(&next.to_string());
    for (i, dot) in dots.iter().enumerate() {
        if i as i32 == next { dot.add_css_class("on") } else { dot.remove_css_class("on") }
    }
}

fn bezier_value(t: f64, p1: f64, p2: f64) -> f64 {
    let u = 1.0 - t;
    3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t
}
fn cubic_bezier(x: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..12 {
        let mid = (lo + hi) * 0.5;
        if bezier_value(mid, x1, x2) < x { lo = mid; } else { hi = mid; }
    }
    bezier_value((lo + hi) * 0.5, y1, y2).clamp(0.0, 1.0)
}

#[allow(clippy::too_many_arguments)] // every argument is a widget or setting of the one animation
fn run_grid_zoom(
    stage: &gtk::Overlay, fixed: &gtk::Fixed, zoom: &gtk::Picture, preview: &gtk::Picture,
    reveal: &gtk::Revealer, tiles: &[(String, gtk::Button)], target: &gtk::Button,
    opening: bool, source: &gdk::Paintable, epoch: &Rc<Cell<u64>>,
) {
    let Some(target_bounds) = target.compute_bounds(stage) else {
        if opening { for (_, tile) in tiles { tile.set_opacity(1.0); } }
        else { preview.set_opacity(1.0); reveal.set_reveal_child(false); reveal.set_visible(false); }
        stage.remove_css_class("effects-transitioning");
        return;
    };
    let Some(full_bounds) = preview.compute_bounds(stage) else {
        if opening { for (_, tile) in tiles { tile.set_opacity(1.0); } }
        else { preview.set_opacity(1.0); reveal.set_reveal_child(false); reveal.set_visible(false); }
        stage.remove_css_class("effects-transitioning");
        return;
    };
    let rect = |r: gtk::graphene::Rect| (r.x() as f64, r.y() as f64, r.width() as f64, r.height() as f64);
    let full = rect(full_bounds);
    let cell = rect(target_bounds);
    let (from, to) = if opening { (full, cell) } else { (cell, full) };
    let generation = epoch.get().wrapping_add(1);
    epoch.set(generation);
    let duration = if opening { crate::effects::GRID_OPEN_MS } else { crate::effects::GRID_CLOSE_MS };
    let start_time = Cell::new(0i64);
    zoom.set_paintable(Some(source));
    zoom.set_content_fit(gtk::ContentFit::Cover);
    zoom.set_can_target(false);
    zoom.set_opacity(1.0);
    preview.set_opacity(0.0);
    if zoom.parent().is_none() { fixed.put(zoom, from.0, from.1); } else { fixed.move_(zoom, from.0, from.1); }
    zoom.set_size_request(from.2.max(1.0).round() as i32, from.3.max(1.0).round() as i32);
    fixed.set_visible(true);
    stage.add_css_class("effects-transitioning");
    for (_, tile) in tiles { tile.set_opacity(if opening { 0.0 } else { 1.0 }); }
    let fixed = fixed.clone();
    let zoom = zoom.clone();
    let preview = preview.clone();
    let reveal = reveal.clone();
    // Keep the receiver borrowed for add_tick_callback and move a separate
    // widget clone into the callback for its completion cleanup.
    let stage_for_tick = stage.clone();
    let tiles = tiles.to_vec();
    let epoch = epoch.clone();
    stage.add_tick_callback(move |_, clock| {
        if epoch.get() != generation { return glib::ControlFlow::Break; }
        let now = clock.frame_time();
        if start_time.get() == 0 { start_time.set(now); }
        let raw = ((now - start_time.get()) as f64 / (duration as f64 * 1000.0)).clamp(0.0, 1.0);
        let eased = if opening {
            cubic_bezier(raw, 0.22, 1.0, 0.36, 1.0)
        } else {
            cubic_bezier(raw, 0.42, 0.0, 0.58, 1.0)
        };
        let mix = |a: f64, b: f64| a + (b - a) * eased;
        let x = mix(from.0, to.0); let y = mix(from.1, to.1);
        let w = mix(from.2, to.2).max(1.0); let h = mix(from.3, to.3).max(1.0);
        fixed.move_(&zoom, x, y);
        zoom.set_size_request(w.round() as i32, h.round() as i32);
        for (name, tile) in &tiles {
            let _ = name;
            tile.set_opacity(if opening { eased } else { 1.0 - eased });
        }
        if raw >= 1.0 {
            fixed.remove(&zoom);
            fixed.set_visible(false);
            for (_, tile) in &tiles { tile.set_opacity(1.0); }
            if opening {
                // The full live preview remains hidden behind the 3x3 grid until the picker closes.
            } else {
                preview.set_opacity(1.0);
                reveal.set_reveal_child(false);
                reveal.set_visible(false);
            }
            stage_for_tick.remove_css_class("effects-transitioning");
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
}

fn build(app: &gtk::Application) {
    let win = gtk::ApplicationWindow::builder().application(app).title("Photo Booth")
        .default_width(aspect::preview_size(aspect::saved()).0).default_height(aspect::preview_size(aspect::saved()).1 + 86).build();
    win.add_css_class("booth");
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);

    // Title bar with traffic lights
    let bar = gtk::CenterBox::new();
    bar.add_css_class("booth-bar");
    let lights = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    for (i, class) in ["close", "minimize", "zoom"].iter().enumerate() {
        let b = button("light");
        b.add_css_class(class);
        let w = win.clone();
        b.connect_clicked(move |_| match i {
            0 => w.close(),
            1 => w.minimize(),
            _ => if w.is_fullscreen() { w.unfullscreen() } else { w.fullscreen() },
        });
        lights.append(&b);
    }
    bar.set_start_widget(Some(&lights));
    bar.set_center_widget(Some(&gtk::Label::new(Some("Photo Booth"))));
    let cams = gtk::DropDown::from_strings(&[]);
    let mirror = gtk::CheckButton::with_label("Mirror preview");
    mirror.set_active(settings::get("mirror").as_deref() != Some("off"));
    mirror.connect_toggled(|b| settings::set("mirror", if b.is_active() { "on" } else { "off" }));
    let menu = gtk::Box::new(gtk::Orientation::Vertical, 8);
    menu.append(&cams);
    let res = gtk::DropDown::from_strings(&[]);
    let fps = gtk::DropDown::from_strings(&[]);
    let rescan = gtk::Button::with_label("Rescan cameras");
    let shape = gtk::DropDown::from_strings(&aspect::LABELS);
    shape.set_selected(aspect::saved() as u32);
    menu.append(&gtk::Label::builder().label("Aspect ratio").xalign(0.0).build());
    menu.append(&shape);
    for w in [res.upcast_ref::<gtk::Widget>(), fps.upcast_ref(), mirror.upcast_ref(), rescan.upcast_ref()] { menu.append(w); }
    theme::attach(&win, &menu);
    let (format, codec) = booth::record_menu(&menu);
    let pop = gtk::Popover::builder().child(&menu).build();
    let camera_menu = gtk::MenuButton::builder().label("Camera").popover(&pop).build();
    bar.set_end_widget(Some(&camera_menu));
    let handle = gtk::WindowHandle::new();
    handle.set_child(Some(&bar));
    win.set_titlebar(Some(&handle)); // keeps native resize borders, shadow and title-bar gestures
    root.set_size_request(560, 440);
    let keys = gtk::EventControllerKey::new();
    let w = win.clone();
    keys.connect_key_pressed(move |_, key, _, _| match key {
        gdk::Key::F11 => { w.set_fullscreened(!w.is_fullscreen()); glib::Propagation::Stop }
        gdk::Key::Escape if w.is_fullscreen() => { w.unfullscreen(); glib::Propagation::Stop }
        _ => glib::Propagation::Proceed,
    });
    win.add_controller(keys);

    // Preview and effects browser
    let preview = gtk::Picture::new();
    preview.set_content_fit(gtk::ContentFit::Cover);
    let message = gtk::Label::builder().wrap(true).css_classes(["message"]).build();
    let stage = gtk::Overlay::builder().child(&preview).vexpand(true).css_classes(["stage"]).build();
    stage.add_overlay(&message);
    let amount = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.1, 1.0, 0.05);
    amount.set_value(0.7);
    amount.set_width_request(260);
    amount.set_halign(gtk::Align::Center);
    amount.set_valign(gtk::Align::End);
    amount.set_visible(false);
    amount.add_css_class("intensity");
    amount.set_tooltip_text(Some("Effect intensity"));
    stage.add_overlay(&amount);
    debug::attach(&menu, &stage);
    about::attach(&menu, &win, &pop);
    let pages = gtk::Stack::builder().transition_type(gtk::StackTransitionType::SlideLeftRight).transition_duration(crate::effects::PAGE_SLIDE_MS as u32).vexpand(true).build();
    let mut thumbs = Vec::new();
    let mut tiles: Vec<(&str, gtk::Button)> = Vec::new();
    let mut animation_tiles: Vec<(String, usize, gtk::Button)> = Vec::new();
    for (p, names) in effects::PAGES.iter().enumerate() {
        let grid = gtk::Grid::builder().row_homogeneous(true).column_homogeneous(true)
            .row_spacing(2).column_spacing(2).build();
        for (i, name) in names.iter().enumerate() {
            let pic = gtk::Picture::new();
            pic.set_content_fit(gtk::ContentFit::Cover);
            pic.set_vexpand(true);
            pic.set_hexpand(true);
            let cell = gtk::Overlay::builder().child(&pic).build();
            cell.add_overlay(&gtk::Label::builder().label(*name).valign(gtk::Align::End)
                .halign(gtk::Align::Center).css_classes(["effect-name"]).build());
            let tile = gtk::Button::builder().child(&cell).css_classes(["tile"]).build();
            if *name == "Normal" { tile.add_css_class("selected"); }
            grid.attach(&tile, i as i32 % 3, i as i32 / 3, 1, 1);
            thumbs.push((*name, pic));
            if effects::id(name).is_none() {
                tile.add_css_class("pending");
                tile.set_tooltip_text(Some("Set up face tracking to enable (see README)"));
            }
            animation_tiles.push((name.to_string(), p, tile.clone()));
            tiles.push((name, tile));
        }
        pages.add_named(&grid, Some(&p.to_string()));
    }
    let browser = gtk::Box::new(gtk::Orientation::Vertical, 4);
    browser.add_css_class("browser");
    browser.append(&pages);
    let nav = gtk::Box::builder().spacing(16).halign(gtk::Align::Center).build();
    let page = Rc::new(RefCell::new(0i32));
    let dots: Vec<gtk::Button> = effects::PAGES.iter().map(|_| gtk::Button::builder().css_classes(["dot"])
        .valign(gtk::Align::Center).focusable(false).build()).collect();
    dots[0].add_css_class("on");
    let navigate: Rc<dyn Fn(i32)> = {
        let (pages, page, marks) = (pages.clone(), page.clone(), dots.clone());
        Rc::new(move |step| {
            let next = *page.borrow() + step;
            select_effect_page(&pages, &page, &marks, next);
        })
    };
    for (text, step) in [("◀", -1), ("▶", 1)] {
        let b = button("arrow");
        b.set_label(text);
        let nav_to = navigate.clone();
        b.connect_clicked(move |_| nav_to(step));
        nav.append(&b);
        if step < 0 { for (i, dot) in dots.iter().enumerate() {
            let page_to = i as i32;
            let (pages, page, marks) = (pages.clone(), page.clone(), dots.clone());
            dot.connect_clicked(move |_| select_effect_page(&pages, &page, &marks, page_to));
            nav.append(dot);
        } }
    }
    let swipe = gtk::GestureSwipe::new();
    let nav_swipe = navigate.clone();
    swipe.connect_swipe(move |_, vx, _| if vx.abs() > 250.0 { nav_swipe(if vx < 0.0 { 1 } else { -1 }); });
    pages.add_controller(swipe);
    let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::HORIZONTAL);
    let nav_scroll = navigate.clone();
    let scroll_locked = Rc::new(Cell::new(false));
    scroll.connect_scroll({
        let scroll_locked = scroll_locked.clone();
        move |_, dx, _| {
            if scroll_locked.get() { return glib::Propagation::Stop; }
            if dx.abs() >= 0.5 {
                scroll_locked.set(true);
                nav_scroll(if dx > 0.0 { 1 } else { -1 });
                let locked = scroll_locked.clone();
                glib::timeout_add_local_once(Duration::from_millis(crate::effects::PAGE_SLIDE_MS), move || locked.set(false));
                glib::Propagation::Stop
            } else { glib::Propagation::Proceed }
        }
    });
    pages.add_controller(scroll);
    let reveal = gtk::Revealer::builder().child(&browser).visible(false)
        .transition_type(gtk::RevealerTransitionType::None).transition_duration(0).build();
    stage.add_overlay(&reveal);
    let zoom_layer = gtk::Fixed::new();
    zoom_layer.set_halign(gtk::Align::Fill); zoom_layer.set_valign(gtk::Align::Fill);
    zoom_layer.set_hexpand(true); zoom_layer.set_vexpand(true); zoom_layer.set_can_target(false);
    zoom_layer.set_visible(false);
    let zoom_picture = gtk::Picture::new();
    zoom_picture.set_can_target(false);
    stage.add_overlay(&zoom_layer);
    root.append(&stage);

    // Filmstrip (filled in Phase 2)
    let strip = frost::frosted(gtk::Orientation::Horizontal, 0.0, true);
    strip.set_height_request(66);
    strip.set_valign(gtk::Align::End);
    strip.add_css_class("filmstrip");
    strip.set_visible(false);

    // Toolbar
    let tools = gtk::CenterBox::new();
    tools.add_css_class("booth-tools");
    let modes = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    modes.set_valign(gtk::Align::Center);
    let mut first: Option<gtk::ToggleButton> = None;
    let mut video = None;
    let saved_mode = settings::get("mode").and_then(|m| m.parse().ok()).filter(|m| *m < 3).unwrap_or(1usize);
    let mode = Rc::new(std::cell::Cell::new(saved_mode));
    let art = [
        icon(22, 16, |c| for (x, y) in [(3.0, 1.0), (12.0, 1.0), (3.0, 9.0), (12.0, 9.0)] { c.rectangle(x, y, 7.0, 6.0) }),
        icon(22, 16, |c| c.rectangle(3.0, 1.0, 16.0, 14.0)),
        ui::glyph(ui::VIDEO_SMALL),
    ];
    for (i, child) in art.into_iter().enumerate() {
        let b = gtk::ToggleButton::builder().child(&child).css_classes(["mode"])
            .tooltip_text(["4-up photo", "Photo", "Video"][i]).build();
        match &first { Some(f) => b.set_group(Some(f)), None => first = Some(b.clone()) }
        if i == saved_mode { b.set_active(true); }
        let m = mode.clone();
        b.connect_toggled(move |b| if b.is_active() { m.set(i); settings::set("mode", i) });
        modes.append(&b);
        if i == 2 { video = Some(b); }
    }
    let shutter = button("shutter");
    shutter.set_halign(gtk::Align::Center);
    let art = if saved_mode == 2 { ui::MOVIE } else { ui::SHUTTER };
    shutter.set_child(Some(&ui::picture(art)));
    let fx = gtk::ToggleButton::builder().label("Effects").valign(gtk::Align::Center).css_classes(["effects"]).build();
    if let Some(v) = video {
        let shutter = shutter.clone();
        v.connect_toggled(move |b| shutter.set_child(Some(&ui::picture(if b.is_active() { ui::MOVIE } else { ui::SHUTTER }))));
    }
    let center = gtk::Stack::new();
    center.add_named(&shutter, Some("shutter"));
    center.add_named(&nav, Some("pages"));
    let c = center.clone();
    fx.connect_toggled(move |b| {
        c.set_visible_child_name(if b.is_active() { "pages" } else { "shutter" });
    });
    tools.set_start_widget(Some(&modes));
    tools.set_center_widget(Some(&center));
    tools.set_end_widget(Some(&fx));
    root.append(&tools);

    let selected_effect = Rc::new(RefCell::new(String::from("Normal")));
    for (name, tile) in tiles.clone() {
        let (all, fx, selected) = (tiles.clone(), fx.clone(), selected_effect.clone());
        tile.connect_clicked(move |_| {
            if effects::id(name).is_none() { return; }
            *selected.borrow_mut() = name.to_string();
            for (n, t) in &all {
                if *n == name { t.add_css_class("selected") } else { t.remove_css_class("selected") }
            }
            fx.set_active(false);
        });
    }

    // Animate the actual live paintable between the viewfinder and the selected 3x3 cell.
    let zoom_epoch = Rc::new(Cell::new(0u64));
    {
        let (stage, fixed, zoom, preview, reveal) = (stage.clone(), zoom_layer.clone(), zoom_picture.clone(), preview.clone(), reveal.clone());
        let tile_widgets: Vec<(String, gtk::Button)> = tiles.iter().map(|(n, b)| (n.to_string(), b.clone())).collect();
        let animation_tiles = animation_tiles.clone();
        let thumb_widgets: Vec<(String, gtk::Picture)> = thumbs.iter().map(|(n, p)| (n.to_string(), p.clone())).collect();
        let selected = selected_effect.clone();
        let page_state = page.clone();
        let epoch = zoom_epoch.clone();
        fx.connect_toggled(move |b| {
            let name = selected.borrow().clone();
            let current_page = (*page_state.borrow()).max(0) as usize;
            let target_name = if animation_tiles.iter().any(|(n, p, _)| n == &name && *p == current_page) { name.clone() } else { String::from("Normal") };
            let Some((_, _, target)) = animation_tiles.iter().find(|(n, p, _)| n == &target_name && *p == current_page) else { return };
            if b.is_active() {
                reveal.set_visible(true);
                reveal.set_reveal_child(true);
                preview.set_opacity(0.0);
                stage.add_css_class("effects-transitioning");
                for (_, tile) in &tile_widgets { tile.set_opacity(0.0); }
                let (stage, fixed, zoom, preview, reveal, target) = (stage.clone(), fixed.clone(), zoom.clone(), preview.clone(), reveal.clone(), target.clone());
                let tile_widgets = tile_widgets.clone();
                let epoch = epoch.clone();
                let source = preview.paintable();
                let generation = epoch.get().wrapping_add(1);
                epoch.set(generation);
                glib::timeout_add_local_once(Duration::from_millis(16), move || {
                    if epoch.get() != generation { return; }
                    if let Some(source) = source {
                        run_grid_zoom(&stage, &fixed, &zoom, &preview, &reveal, &tile_widgets, &target,
                            true, &source, &epoch);
                    } else {
                        preview.set_opacity(1.0);
                        for (_, tile) in &tile_widgets { tile.set_opacity(1.0); }
                        stage.remove_css_class("effects-transitioning");
                    }
                });
            } else {
                let source = if target_name == name {
                    thumb_widgets.iter().find(|(n, _)| *n == name).and_then(|(_, p)| p.paintable()).or_else(|| preview.paintable())
                } else { preview.paintable() };
                if let Some(source) = source {
                    run_grid_zoom(&stage, &fixed, &zoom, &preview, &reveal, &tile_widgets, target,
                        false, &source, &epoch);
                } else {
                    preview.set_opacity(1.0);
                    reveal.set_reveal_child(false); reveal.set_visible(false);
                }
            }
        });
    }

    let stage_fx = fx.clone();
    let grab = session::attach(&win, session::Widgets { shutter: shutter.clone(), preview, thumbs, message, cams, res, fps, mirror, rescan, effects: fx, tiles: tiles.clone(), pages, amount, aspect: shape });
    booth::attach(booth::Widgets { win: win.clone(), stage, strip, shutter, modes, effects: stage_fx, mode, grab, tools, center, format, codec, camera_menu });
    win.set_child(Some(&root));
    win.present();
}

fn main() -> glib::ExitCode {
    camera::prefer_gles();
    gst::init().expect("GStreamer failed to start");
    let app = gtk::Application::builder().application_id(about::APP_ID).build();
    app.connect_startup(|_| {
        gtk::Window::set_default_icon_name(about::APP_ID);
        let css = gtk::CssProvider::new();
        css.load_from_string(&format!("{}\n{}", include_str!("style.css"), ui::pill_css()));
        let display = gdk::Display::default().expect("no display");
        // Above ~/.config/gtk-4.0/gtk.css: a desktop theme must not restyle the camera controls.
        gtk::style_context_add_provider_for_display(&display, &css, gtk::STYLE_PROVIDER_PRIORITY_USER + 1);
        if let Some(s) = gtk::Settings::default() { s.set_gtk_application_prefer_dark_theme(true); }
    });
    // Launching the app again brings its window forward instead of opening a second one.
    app.connect_activate(|app| match app.active_window().or_else(|| app.windows().into_iter().next()) {
        Some(window) => window.present(),
        None => build(app),
    });
    app.run()
}
