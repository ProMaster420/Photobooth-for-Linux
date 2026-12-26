//! Remembered choices, one small file each under ~/.config/photobooth-settings/.
use std::path::PathBuf;
fn file(key: &str) -> PathBuf { gtk::glib::user_config_dir().join("photobooth-settings").join(key) }
pub fn get(key: &str) -> Option<String> { std::fs::read_to_string(file(key)).ok() }
pub fn set(key: &str, value: impl ToString) {
    let path = file(key);
    let result = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(&path, value.to_string()));
    if let Err(e) = result { eprintln!("Could not save setting {key}: {e}"); }
}
