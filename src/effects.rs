//! Effect registry. An effect's position in NAMES is its `effect` number in shaders/effects.frag.
pub const PAGES: [[&str; 9]; 3] = [
    ["Space Alien", "Nose Twirl", "Chipmunk", "Lovestruck", "Normal", "Dizzy", "Blockhead", "Bug Out", "Frog"],
    ["Sepia", "Black & White", "Plastic Camera", "Comic Book", "Normal", "Color Pencil", "Glow", "Thermal Camera", "X-Ray"],
    ["Bulge", "Dent", "Twirl", "Squeeze", "Normal", "Mirror", "Light Tunnel", "Fish Eye", "Stretch"],
];
pub const NAMES: [&str; 25] = ["Normal",
    "Sepia", "Black & White", "Thermal Camera", "X-Ray", "Comic Book", "Color Pencil", "Glow", "Plastic Camera",
    "Bulge", "Dent", "Twirl", "Squeeze", "Mirror", "Light Tunnel", "Fish Eye", "Stretch",
    "Lovestruck", "Dizzy", "Frog", "Chipmunk", "Nose Twirl", "Bug Out", "Blockhead", "Space Alien"];
pub const FIRST_FACE: i32 = 17;
pub const GRID_OPEN_MS: u64 = 380;
pub const GRID_CLOSE_MS: u64 = 350;
pub const PAGE_SLIDE_MS: u64 = 500;
pub const SHADER: &str = include_str!("../shaders/effects.frag");

pub fn id(name: &str) -> Option<i32> { NAMES.iter().position(|n| *n == name).map(|i| i as i32) }
pub fn adjustable(id: i32) -> bool { id >= 9 && id != 13 && id < FIRST_FACE }
/// Which browser page shows an effect (Normal is on every page).
pub fn page(id: i32) -> usize { PAGES.iter().position(|p| p.contains(&NAMES[id as usize])).unwrap_or(0) }
pub fn uniforms(effect: i32, amount: f64, face: &crate::face::Face, offset: (f64, f64)) -> gst::Structure {
    let mut s = gst::Structure::builder("uniforms").field("effect", effect).field("amount", amount as f32)
        .field("ox", (0.5 + offset.0) as f32).field("oy", (0.5 + offset.1) as f32).build();
    // Must match MAX_PEOPLE in the shader.
    s.set("count", face.len().min(32) as f32);
    for (i, person) in face.iter().take(32).enumerate() {
        for (k, value) in person[1..].iter().enumerate() {
            s.set(format!("people[{}]", i * 13 + k).as_str(), *value);
        }
    }
    s
}
