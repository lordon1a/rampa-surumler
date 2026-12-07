//! Çakışmasız mod yükleyici:
//! 1) bin\vise_core.dll varsa yükleyip vise_core_bootstrap(bin_dir) çağırır (VISE).
//! 2) RAMPA_MODS_DIR veya <paket>\mods\ içindeki DLL'leri (önce ViceHook.dll, sonra diğerleri:
//!    protagonist-swap.dll vb.) LoadLibraryExW ile yükler.
//! Böylece Türkçe Yama (winmm.dll) + Kerosene + Protagonist Swap + VISE + Klavye Simgeleri
//! aynı anda çakışmadan çalışır.

use std::ffi::c_void;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetProcAddress, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};

use crate::log;

pub fn module_dir(module: usize) -> Option<PathBuf> {
    let mut buf = vec![0u16; 512];
    loop {
        let len = unsafe { GetModuleFileNameW(module as HMODULE, buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if len == 0 {
            return None;
        }
        if len < buf.len() {
            buf.truncate(len);
            let s = String::from_utf16_lossy(&buf);
            return PathBuf::from(s).parent().map(Path::to_path_buf);
        }
        if buf.len() >= 32768 {
            return None;
        }
        buf.resize(buf.len() * 2, 0);
    }
}

fn to_wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain(Some(0)).collect()
}

fn load_vise_if_present(bin_dir: &Path) {
    let core = bin_dir.join("vise_core.dll");
    if !core.is_file() {
        return;
    }
    let wcore = to_wide(&core);
    let h = unsafe {
        LoadLibraryExW(
            wcore.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    };
    if h.is_null() {
        log::line(&format!(
            "mod yükleme hatası (VISE): {} ({})",
            core.display(),
            std::io::Error::last_os_error()
        ));
        return;
    }
    type ViseBootstrap = unsafe extern "C" fn(*const u16) -> i32;
    let sym = unsafe { GetProcAddress(h, b"vise_core_bootstrap\0".as_ptr()) };
    if let Some(f) = sym {
        let bootstrap: ViseBootstrap = unsafe { std::mem::transmute(f) };
        let wdir = to_wide(bin_dir);
        let rc = unsafe { bootstrap(wdir.as_ptr()) };
        log::line(&format!(
            "mod yüklendi: VISE (vise_core.dll, bootstrap={rc})"
        ));
    } else {
        log::line("mod yüklendi: vise_core.dll (vise_core_bootstrap yok)");
    }
}

fn collect_mods_dirs(bin_dir: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(env_dir) = std::env::var_os("RAMPA_MODS_DIR") {
        let p = PathBuf::from(env_dir);
        if p.is_dir() {
            dirs.push(p);
        }
    }
    if let Some(parent) = bin_dir.parent() {
        let p = parent.join("mods");
        if p.is_dir() && !dirs.iter().any(|d| d == &p) {
            dirs.push(p);
        }
    }
    let sub = bin_dir.join("mods");
    if sub.is_dir() && !dirs.iter().any(|d| d == &sub) {
        dirs.push(sub);
    }
    dirs
}

fn is_reserved_dll(name_lc: &str) -> bool {
    matches!(
        name_lc,
        "xinput1_4.dll" | "winmm.dll" | "dxgi.dll" | "vise_core.dll"
    )
}

fn load_mods_dir(dir: &Path) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut dlls: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("dll"))
        })
        .collect();
    // ViceHook.dll önce yüklensin ki .asi modlarını (Kerosene vb.) başlatsın, sonra diğer DLL'ler.
    dlls.sort_by(|a, b| {
        let a_vh = a
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("vicehook.dll"));
        let b_vh = b
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("vicehook.dll"));
        b_vh.cmp(&a_vh).then_with(|| a.cmp(b))
    });

    for path in dlls {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if is_reserved_dll(&name.to_ascii_lowercase()) {
            continue;
        }
        let w = to_wide(&path);
        let h: *mut c_void = unsafe {
            LoadLibraryExW(
                w.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
            )
        };
        if h.is_null() {
            log::line(&format!(
                "mod yüklenemedi: {} ({})",
                path.display(),
                std::io::Error::last_os_error()
            ));
        } else {
            log::line(&format!("mod yüklendi: {}", path.display()));
        }
    }
}

pub fn load_all(self_module: usize) {
    let Some(bin_dir) = module_dir(self_module) else {
        return;
    };
    let _ = std::panic::catch_unwind(|| load_vise_if_present(&bin_dir));
    for dir in collect_mods_dirs(&bin_dir) {
        let _ = std::panic::catch_unwind(|| load_mods_dir(&dir));
    }
}
