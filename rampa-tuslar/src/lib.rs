//! Rampa tuş simgesi DLL'i (`xinput1_4.dll` proxy + larp klavye tuş simgesi kancası).
//! Lisans: GPL-3.0-or-later (larp kaynağından türetilmiştir).

mod bindings;
mod hook;
mod log;
mod mods;
mod pe;
mod prompts;
pub mod proxy;
mod worker;

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::Foundation::{CloseHandle, HMODULE};
use windows_sys::Win32::System::LibraryLoader::DisableThreadLibraryCalls;
use windows_sys::Win32::System::Threading::CreateThread;

const DLL_PROCESS_ATTACH: u32 = 1;

/// Rampa'nın bu DLL'in kendisine ait olduğunu tanıması için gömülü imza.
#[used]
#[unsafe(no_mangle)]
pub static RAMPA_TUSLAR_IMZA: [u8; 12] = *b"rampa-tuslar";

static STARTED: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn worker_entry(param: *mut c_void) -> u32 {
    let self_module = param as usize;
    let _ = std::panic::catch_unwind(|| worker::run(self_module));
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(
    hinst: HMODULE,
    reason: u32,
    _reserved: *mut c_void,
) -> i32 {
    if reason == DLL_PROCESS_ATTACH && !STARTED.swap(true, Ordering::AcqRel) {
        unsafe { DisableThreadLibraryCalls(hinst) };
        let thread = unsafe {
            CreateThread(
                std::ptr::null(),
                0,
                Some(worker_entry),
                hinst.cast(),
                0,
                std::ptr::null_mut(),
            )
        };
        if !thread.is_null() {
            unsafe { CloseHandle(thread) };
        }
    }
    1
}
