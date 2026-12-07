//! Arka plan iş parçacığı:
//! 1) Yardımcı alt komutsa hemen çıkar (nv-profile, zip-logs, help vb.).
//! 2) Kurulu modları (VISE, mods\ViceHook.dll, mods\protagonist-swap.dll vb.) yükler.
//! 3) RAMPA_TUSLAR=0 değilse oyun görüntüsünü (disk BLAKE3 veya evrensel PE+kod imzasıyla)
//!    bulur ve klavye tuş simgesi kancasını kurar.

use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

use crate::{bindings, hook, log, mods, pe, prompts};

/// larp-game KNOWN_BUILDS: "Xbox Series master" (1.0.2.1)
const KNOWN_BLAKE3: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const KNOWN_TIMESTAMP: u32 = 0x6AF7_83D4;
const KNOWN_SIZE_OF_IMAGE: u32 = 0x0B06_D000;
const MOVIE_ADDRESS_BUILDER_RVA: u32 = 0x062F_3388;
const STRING_ASSIGN_RVA: u32 = 0x00EB_BA60;
/// `string_assign` (+0xebba60) girişindeki konumdan bağımsız 16 bayt x64 makine kodu.
const STRING_ASSIGN_SIG: [u8; 16] = [
    0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCE, 0x48, 0x85, 0xD2, 0x74, 0x1F, 0x48, 0x89,
];
const TIMEOUT: Duration = Duration::from_secs(90);

fn is_utility_subcommand() -> bool {
    for arg in std::env::args().skip(1) {
        let a = arg.to_ascii_lowercase();
        if matches!(
            a.as_str(),
            "nv-profile"
                | "zip-logs"
                | "shaders"
                | "warm"
                | "translate"
                | "precache"
                | "replay"
                | "help"
                | "--help"
                | "-h"
                | "--version"
                | "-v"
        ) {
            return true;
        }
    }
    false
}

fn find_game_exe_arg() -> Option<PathBuf> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    for w in args.windows(2) {
        if w[0].eq_ignore_ascii_case("run") && !w[1].starts_with('-') {
            let p = PathBuf::from(&w[1]);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    for a in &args {
        if a.to_ascii_lowercase().ends_with("game_scarlett_master.exe") {
            let p = PathBuf::from(a);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn key_prompts_enabled() -> bool {
    match std::env::var("RAMPA_TUSLAR") {
        Ok(v) => !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "off" | "false" | "no" | "hayir"
        ),
        Err(_) => true,
    }
}

pub fn run(self_module: usize) {
    log::init();
    log::line(&format!("rampa-tuslar başladı (pid={})", std::process::id()));

    if is_utility_subcommand() {
        log::line("çıkış: yardımcı alt komut algılandı");
        return;
    }

    // Önce çakışmasız mod yükleyiciyi çalıştır (VISE, Kerosene/ViceHook, Protagonist Swap vb.)
    mods::load_all(self_module);

    if !key_prompts_enabled() {
        log::line("tuş simgesi kancası kapalı (RAMPA_TUSLAR=0); yalnız mod yükleyici çalıştı");
        return;
    }

    // Komut satırında oyun exe'si varsa diskten BLAKE3 doğrula; yoksa (Darner/VIctory/özel port)
    // doğrudan bellekten PE başlığı + string_assign kod imzasıyla doğrula.
    let (expected_ts, expected_size, disk_sections) = if let Some(exe_path) = find_game_exe_arg() {
        log::line(&format!("oyun yolu: {}", exe_path.display()));
        match pe::inspect_disk_exe(&exe_path) {
            Ok(info) => {
                if !info.blake3_hex.eq_ignore_ascii_case(KNOWN_BLAKE3) {
                    log::line(&format!(
                        "çıkış: bilinmeyen build blake3={} (beklenen {}), tuş kancası kurulmadı",
                        info.blake3_hex, KNOWN_BLAKE3
                    ));
                    return;
                }
                log::line(&format!(
                    "build doğrulandı (disk BLAKE3): Xbox Series master (ts={:#x}, size={:#x}, blake3={}…)",
                    info.time_date_stamp,
                    info.size_of_image,
                    &info.blake3_hex[..16]
                ));
                (info.time_date_stamp, info.size_of_image, Some(info.sections))
            }
            Err(e) => {
                log::line(&format!("disk exe okunamadı ({e}), bellek imzasına geçiliyor"));
                (KNOWN_TIMESTAMP, KNOWN_SIZE_OF_IMAGE, None)
            }
        }
    } else {
        log::line("komut satırında oyun exe'si yok (çoklu port modu): bellek PE + kod imzasıyla aranacak");
        (KNOWN_TIMESTAMP, KNOWN_SIZE_OF_IMAGE, None)
    };

    prompts::detect_and_set_printed_letters();
    if let Some(bpath) = bindings::find_bindings_file() {
        if let Some(keys) = bindings::load_file(&bpath) {
            log::line(&format!(
                "tuş bağları yüklendi: {} ({} kontrol)",
                bpath.display(),
                keys.len()
            ));
            prompts::use_bound_keys(keys);
        } else {
            log::line(&format!(
                "tuş dosyası boş/geçersiz ({}), varsayılan tuşlar kullanılacak",
                bpath.display()
            ));
        }
    } else {
        log::line("bindings.ini/controls.ini bulunamadı, larp varsayılan klavye tuşları kullanılacak");
    }

    let main_module = unsafe { GetModuleHandleW(std::ptr::null()) } as usize;
    let exclude = [main_module, self_module];
    let started = Instant::now();

    let (base, mem_sections) = loop {
        if let Some(found) = pe::find_mapped_image(
            expected_ts,
            expected_size,
            STRING_ASSIGN_RVA,
            &STRING_ASSIGN_SIG,
            &exclude,
        ) {
            break found;
        }
        let elapsed = started.elapsed();
        if elapsed >= TIMEOUT {
            log::line("çıkış: eşlenmiş oyun görüntüsü zaman aşımı içinde bulunamadı");
            return;
        }
        let sleep_ms = if elapsed < Duration::from_secs(5) { 10 } else { 50 };
        thread::sleep(Duration::from_millis(sleep_ms));
    };

    log::line(&format!("görüntü bulundu: base={base:#x}"));
    let sections = disk_sections.unwrap_or(mem_sections);
    let mapped = pe::MappedImage::from_parts(base, expected_size, sections);

    // Slot'taki işaretçinin görüntünün kod bölgesini göstermesini bekle (relocation/binding sonrası).
    loop {
        if let Ok(ptr) = mapped.read_pointer_safe(MOVIE_ADDRESS_BUILDER_RVA)
            && let Some(rva) = ptr.checked_sub(base).and_then(|d| u32::try_from(d).ok())
            && mapped.code_address(rva).is_ok()
        {
            break;
        }
        if started.elapsed() >= TIMEOUT {
            log::line("çıkış: movie_address_builder slot'u zaman aşımı içinde kod adresine dönmedi");
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }

    match unsafe { hook::install(&mapped, MOVIE_ADDRESS_BUILDER_RVA, STRING_ASSIGN_RVA) } {
        Ok((orig, assign)) => {
            log::line(&format!(
                "kanca kuruldu: base={base:#x} slot=+{MOVIE_ADDRESS_BUILDER_RVA:#x} orig={orig:#x} assign={assign:#x}"
            ));
        }
        Err(e) => {
            log::line(&format!("çıkış: kanca kurulamadı: {e}"));
        }
    }
}
