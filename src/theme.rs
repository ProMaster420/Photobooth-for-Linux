//! Dark / light appearance, tucked into the Camera menu (Ctrl+L) and remembered.
use gtk::{gdk, glib, prelude::*};

pub fn attach(win: &gtk::ApplicationWindow, menu: &gtk::Box) {
    let file = glib::user_config_dir().join("photobooth-appearance");
    let toggle = gtk::CheckButton::with_label("Light appearance");
    let w = win.clone();
    toggle.connect_toggled(move |t| {
        let light = t.is_active();
        if light { w.add_css_class("light") } else { w.remove_css_class("light") }
        if let Some(s) = gtk::Settings::default() { s.set_gtk_application_prefer_dark_theme(!light); }
        let _ = std::fs::write(&file, if light { "light" } else { "dark" });
    });
    let saved = glib::user_config_dir().join("photobooth-appearance");
    toggle.set_active(std::fs::read_to_string(saved).is_ok_and(|s| s.trim() == "light"));
    menu.append(&toggle);
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(move |_, key, _, mods| {
        if mods.contains(gdk::ModifierType::CONTROL_MASK) && key == gdk::Key::l {
            toggle.set_active(!toggle.is_active());
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    win.add_controller(keys);
}
