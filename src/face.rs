//! Runs tracker.py beside the app and hands each result to the effect shaders.
use gst::prelude::ObjectExt;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{atomic::{AtomicBool, Ordering}, Arc};

/// One person: id, left eye, right eye, nose, mouth, centre, half width, half height, roll.
pub type Person = [f32; 14];
/// Everyone in view.
pub type Face = Vec<Person>;

fn data() -> PathBuf {
    std::env::var_os("PHOTOBOOTH_DATA").map(PathBuf::from)
        .unwrap_or_else(|| gtk::glib::user_data_dir().join("photobooth"))
}
pub fn available() -> bool { data().join("venv/bin/python").exists() && data().join("face_landmarker.task").exists() }

pub fn parse(line: &str) -> Option<Face> {
    let values: Vec<f32> = line.split_whitespace().map(|v| v.parse().ok()).collect::<Option<_>>()?;
    let (count, people) = values.split_first()?;
    (people.len() == *count as usize * 14).then(|| people.chunks_exact(14).filter_map(|p| p.try_into().ok()).collect())
}
fn spawn(gpu: bool, height: i32) -> std::io::Result<Child> {
    Command::new(data().join("venv/bin/python")).args(["-I", "-c", include_str!("../tracker.py")]) // -I: ignore the launch folder
        .arg(data().join("face_landmarker.task")).arg(if gpu { "gpu" } else { "cpu" }).arg(height.to_string()).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()
}

pub struct Tracker { stop: Arc<AtomicBool> }
impl Drop for Tracker { fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); } }

pub struct Stats { pub fps: u32, pub millis: f32, pub device: &'static str, pub face: Face, pub error: bool }
pub static STATS: std::sync::Mutex<Stats> = std::sync::Mutex::new(Stats { fps: 0, millis: 0.0, device: "not running", face: Vec::new(), error: false });
/// Cleared if the GPU delegate ever takes the tracker down.
pub static TRY_GPU: AtomicBool = AtomicBool::new(true);
pub static ENABLED: AtomicBool = AtomicBool::new(true);
/// Set when the tracker cannot be kept running; the interface then withdraws the face effects.
pub static FAILED: AtomicBool = AtomicBool::new(false);

/// Tracks only while `wanted` is set, so other effects cost no extra CPU.
pub fn start(sink: gst::Element, wanted: Arc<AtomicBool>, on_face: impl Fn(Face) + Send + 'static) -> Option<Tracker> {
    if cfg!(test) || !available() || FAILED.load(Ordering::Relaxed) { return None; } // tests place their own faces
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    std::thread::spawn(move || {
        let mut child: Option<(Child, BufReader<std::process::ChildStdout>)> = None;
        let mut seen = None;
        let (mut count, mut since, mut failures, mut used_gpu) = (0, std::time::Instant::now(), 0, false);
        while !stopped.load(Ordering::Relaxed) {
            let on = wanted.load(Ordering::Relaxed) && ENABLED.load(Ordering::Relaxed);
            if !ENABLED.load(Ordering::Relaxed) { on_face(Face::default()); std::thread::sleep(std::time::Duration::from_millis(100)); }
            let sample = if on { sink.property::<Option<gst::Sample>>("last-sample") } else { None };
            let buffer = sample.as_ref().and_then(|s| s.buffer());
            let Some(buffer) = buffer.filter(|b| b.pts() != seen) else {
                std::thread::sleep(std::time::Duration::from_millis(8));
                continue;
            };
            seen = buffer.pts();
            if child.is_none() {
                used_gpu = TRY_GPU.load(Ordering::Relaxed);
                let height = sample.as_ref().and_then(|s| s.caps()?.structure(0)?.get::<i32>("height").ok()).unwrap_or(240);
                let Ok(mut c) = spawn(used_gpu, height) else { FAILED.store(true, Ordering::Relaxed); break };
                let Some(out) = c.stdout.take() else { FAILED.store(true, Ordering::Relaxed); break };
                child = Some((c, BufReader::new(out)));
            }
            let Some((c, out)) = child.as_mut() else { break };
            let Ok(map) = buffer.map_readable() else { continue };
            let start = std::time::Instant::now();
            let mut line = String::new();
            let sent = c.stdin.as_mut().is_some_and(|i| i.write_all(&map).and_then(|_| i.flush()).is_ok());
            let reply = (sent && matches!(out.read_line(&mut line), Ok(n) if n > 0)).then(|| line.rsplit_once(' ')).flatten();
            let Some((values, device)) = reply else {
                // Restart once or twice; a crash while using the GPU falls back to the CPU.
                if let Some((mut c, _)) = child.take() { let _ = c.kill(); let _ = c.wait(); }
                if used_gpu { TRY_GPU.store(false, Ordering::Relaxed); }
                failures += 1;
                if failures < 3 { continue; }
                eprintln!("Face tracker keeps stopping; run install.sh or setup-face-tracking.sh again.");
                FAILED.store(true, Ordering::Relaxed);
                if let Ok(mut s) = STATS.lock() { s.error = true; s.device = "stopped"; }
                on_face(Face::default());
                break;
            };
            let Some(face) = parse(values) else { continue };
            count += 1;
            if let Ok(mut s) = STATS.lock() {
                (s.millis, s.face, s.error) = (start.elapsed().as_secs_f32() * 1000.0, face.clone(), false);
                s.device = if device.trim() == "gpu" { "GPU" } else { "CPU" };
                if since.elapsed().as_secs() >= 1 { (s.fps, count, since) = (count, 0, std::time::Instant::now()); }
            }
            on_face(face);
        }
        if let Some((mut c, _)) = child { let _ = c.kill(); let _ = c.wait(); }
    });
    Some(Tracker { stop })
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Runs the real model on a photo when one is supplied; only reads landmarks, never edits it.
    #[test]
    fn tracks_a_real_face() {
        let Some(frame) = std::env::var_os("PHOTOBOOTH_FACE_RGB") else { return };
        let frame = std::fs::read(frame).unwrap();
        let mut c = spawn(false, 240).unwrap();
        let mut out = BufReader::new(c.stdout.take().unwrap());
        let mut line = String::new();
        c.stdin.as_mut().unwrap().write_all(&frame).unwrap();
        out.read_line(&mut line).unwrap();
        let people = parse(line.rsplit_once(' ').unwrap().0).unwrap();
        println!("people found: {}", people.len());
        let expected = std::env::var("PHOTOBOOTH_FACES").ok().and_then(|n| n.parse().ok()).unwrap_or(1);
        assert!(people.len() >= expected);
        assert!(people.iter().all(|f| f[2] < f[8] && f[6] < f[8]), "eyes above nose and mouth");
        let _ = c.kill();
        let _ = c.wait();
    }
}
