//! The About window: logo, name, maker and version, opened from the Camera menu.
use gtk::{gdk, glib, prelude::*};

pub const APP_ID: &str = "io.github.promaster420.Photobooth";
const REPO: &str = "https://github.com/ProMaster420/photobooth-for-linux";

fn text(value: &str, class: &str) -> gtk::Label {
    gtk::Label::builder().label(value).css_classes([class]).build()
}

fn show(parent: &gtk::ApplicationWindow) {
    let win = gtk::Window::builder().title("About Photobooth for Linux").transient_for(parent)
        .modal(true).resizable(false).destroy_with_parent(true).default_width(300).build();
    win.add_css_class("about");
    if parent.has_css_class("light") { win.add_css_class("light"); }

    // only the red button, on the left
    let close = gtk::Button::builder().css_classes(["light", "close"]).valign(gtk::Align::Center).build();
    let bar = gtk::Box::builder().css_classes(["about-bar"]).build();
    bar.append(&close);
    let handle = gtk::WindowHandle::new();
    handle.set_child(Some(&bar));
    win.set_titlebar(Some(&handle));

    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["about-body"]).spacing(6).build();
    let logo = gtk::Image::new();
    logo.set_pixel_size(132);
    if let Ok(t) = gdk::Texture::from_bytes(&glib::Bytes::from_static(include_bytes!("../docs/logo.png"))) {
        logo.set_paintable(Some(&t));
    }
    body.append(&logo);
    body.append(&text("Photobooth for Linux", "about-name"));
    let facts = gtk::Grid::builder().row_spacing(4).column_spacing(10).halign(gtk::Align::Center).margin_top(6).build();
    let version = format!("release v{}", env!("CARGO_PKG_VERSION"));
    for (row, (key, value)) in [("Developer", "ProMaster420/jynxt"), ("Year", "2026"), ("Version", version.as_str())].into_iter().enumerate() {
        let (k, v) = (text(key, "about-key"), text(value, "about-value"));
        k.set_xalign(1.0);
        v.set_xalign(0.0);
        v.set_selectable(true);
        v.set_focusable(false);
        facts.attach(&k, 0, row as i32, 1, 1);
        facts.attach(&v, 1, row as i32, 1, 1);
    }
    body.append(&facts);
    let link = gtk::LinkButton::with_label(REPO, "View on GitHub");
    link.set_halign(gtk::Align::Center);
    link.set_margin_top(10);
    body.append(&link);
    win.set_child(Some(&body));

    let w = win.clone();
    close.connect_clicked(move |_| w.close());
    let keys = gtk::EventControllerKey::new();
    let w = win.clone();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape { w.close(); glib::Propagation::Stop } else { glib::Propagation::Proceed }
    });
    win.add_controller(keys);
    win.present();
}

pub fn attach(menu: &gtk::Box, win: &gtk::ApplicationWindow, popover: &gtk::Popover) {
    let button = gtk::Button::with_label("About Photobooth for Linux");
    let (win, popover) = (win.clone(), popover.clone());
    button.connect_clicked(move |_| { popover.popdown(); show(&win); });
    menu.append(&button);
}
