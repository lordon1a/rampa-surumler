//! %LOCALAPPDATA%\Rampa\tuslar.log için hafif, çökmez günlükleyici.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

static LOG: Mutex<Option<File>> = Mutex::new(None);
static START_MS: OnceLock<u128> = OnceLock::new();

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

pub fn log_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Rampa").join("tuslar.log"))
}

pub fn init() {
    let _ = START_MS.set(now_ms());
    let Some(path) = log_path() else { return };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(file) = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(path)
    {
        if let Ok(mut guard) = LOG.lock() {
            *guard = Some(file);
        }
    }
}

pub fn line(msg: &str) {
    let elapsed = now_ms().saturating_sub(*START_MS.get_or_init(now_ms));
    let secs = elapsed / 1000;
    let ms = elapsed % 1000;
    if let Ok(mut guard) = LOG.lock() {
        if let Some(file) = guard.as_mut() {
            let _ = writeln!(file, "[+{secs:>3}.{ms:03}s] {msg}");
            let _ = file.flush();
        }
    }
}
