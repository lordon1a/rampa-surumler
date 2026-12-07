//! System32\xinput1_4.dll için tam proxy yönlendirmesi.
//! DllMain içinde yükleme yapılmaz; ilk çağrıda lazy-load edilir ve fonksiyon işaretçileri
//! atomik önbellekte tutulur.

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

const ERROR_DEVICE_NOT_CONNECTED: u32 = 1167;
const NOT_FOUND: usize = 1;

static REAL_XINPUT: OnceLock<usize> = OnceLock::new();

fn real_module() -> HMODULE {
    let addr = *REAL_XINPUT.get_or_init(|| {
        let mut buf = [0u16; 260];
        let len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
        let mut path: Vec<u16> = if len > 0 && len < buf.len() {
            buf[..len].to_vec()
        } else {
            "C:\\Windows\\System32".encode_utf16().collect()
        };
        if !path.ends_with(&[b'\\' as u16]) {
            path.push(b'\\' as u16);
        }
        path.extend("xinput1_4.dll".encode_utf16());
        path.push(0);
        let h = unsafe { LoadLibraryW(path.as_ptr()) };
        h as usize
    });
    addr as HMODULE
}

fn resolve_name(slot: &AtomicUsize, name: &'static [u8]) -> Option<usize> {
    match slot.load(Ordering::Acquire) {
        0 => {
            let module = real_module();
            let resolved = if module.is_null() {
                NOT_FOUND
            } else {
                unsafe { GetProcAddress(module, name.as_ptr()) }
                    .map_or(NOT_FOUND, |f| f as usize)
            };
            slot.store(resolved, Ordering::Release);
            (resolved != NOT_FOUND).then_some(resolved)
        }
        NOT_FOUND => None,
        addr => Some(addr),
    }
}

fn resolve_ordinal(slot: &AtomicUsize, ordinal: u16) -> Option<usize> {
    match slot.load(Ordering::Acquire) {
        0 => {
            let module = real_module();
            let resolved = if module.is_null() {
                NOT_FOUND
            } else {
                unsafe { GetProcAddress(module, ordinal as usize as *const u8) }
                    .map_or(NOT_FOUND, |f| f as usize)
            };
            slot.store(resolved, Ordering::Release);
            (resolved != NOT_FOUND).then_some(resolved)
        }
        NOT_FOUND => None,
        addr => Some(addr),
    }
}

static P_GET_STATE: AtomicUsize = AtomicUsize::new(0);
static P_SET_STATE: AtomicUsize = AtomicUsize::new(0);
static P_GET_CAPABILITIES: AtomicUsize = AtomicUsize::new(0);
static P_ENABLE: AtomicUsize = AtomicUsize::new(0);
static P_GET_BATTERY: AtomicUsize = AtomicUsize::new(0);
static P_GET_KEYSTROKE: AtomicUsize = AtomicUsize::new(0);
static P_GET_AUDIO_IDS: AtomicUsize = AtomicUsize::new(0);
static P_ORD_100: AtomicUsize = AtomicUsize::new(0);
static P_ORD_101: AtomicUsize = AtomicUsize::new(0);
static P_ORD_102: AtomicUsize = AtomicUsize::new(0);
static P_ORD_103: AtomicUsize = AtomicUsize::new(0);
static P_ORD_104: AtomicUsize = AtomicUsize::new(0);
static P_ORD_108: AtomicUsize = AtomicUsize::new(0);
static P_ORD_109: AtomicUsize = AtomicUsize::new(0);

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetState(user_index: u32, state: *mut c_void) -> u32 {
    let Some(addr) = resolve_name(&P_GET_STATE, b"XInputGetState\0") else {
        return ERROR_DEVICE_NOT_CONNECTED;
    };
    let f: unsafe extern "system" fn(u32, *mut c_void) -> u32 = unsafe { std::mem::transmute(addr) };
    unsafe { f(user_index, state) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputSetState(user_index: u32, vibration: *mut c_void) -> u32 {
    let Some(addr) = resolve_name(&P_SET_STATE, b"XInputSetState\0") else {
        return ERROR_DEVICE_NOT_CONNECTED;
    };
    let f: unsafe extern "system" fn(u32, *mut c_void) -> u32 = unsafe { std::mem::transmute(addr) };
    unsafe { f(user_index, vibration) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetCapabilities(
    user_index: u32,
    flags: u32,
    capabilities: *mut c_void,
) -> u32 {
    let Some(addr) = resolve_name(&P_GET_CAPABILITIES, b"XInputGetCapabilities\0") else {
        return ERROR_DEVICE_NOT_CONNECTED;
    };
    let f: unsafe extern "system" fn(u32, u32, *mut c_void) -> u32 =
        unsafe { std::mem::transmute(addr) };
    unsafe { f(user_index, flags, capabilities) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputEnable(enable: i32) {
    if let Some(addr) = resolve_name(&P_ENABLE, b"XInputEnable\0") {
        let f: unsafe extern "system" fn(i32) = unsafe { std::mem::transmute(addr) };
        unsafe { f(enable) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetBatteryInformation(
    user_index: u32,
    dev_type: u8,
    battery_info: *mut c_void,
) -> u32 {
    let Some(addr) = resolve_name(&P_GET_BATTERY, b"XInputGetBatteryInformation\0") else {
        return ERROR_DEVICE_NOT_CONNECTED;
    };
    let f: unsafe extern "system" fn(u32, u8, *mut c_void) -> u32 =
        unsafe { std::mem::transmute(addr) };
    unsafe { f(user_index, dev_type, battery_info) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetKeystroke(
    user_index: u32,
    reserved: u32,
    keystroke: *mut c_void,
) -> u32 {
    let Some(addr) = resolve_name(&P_GET_KEYSTROKE, b"XInputGetKeystroke\0") else {
        return ERROR_DEVICE_NOT_CONNECTED;
    };
    let f: unsafe extern "system" fn(u32, u32, *mut c_void) -> u32 =
        unsafe { std::mem::transmute(addr) };
    unsafe { f(user_index, reserved, keystroke) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetAudioDeviceIds(
    user_index: u32,
    render_id: *mut u16,
    render_count: *mut u32,
    capture_id: *mut u16,
    capture_count: *mut u32,
) -> u32 {
    let Some(addr) = resolve_name(&P_GET_AUDIO_IDS, b"XInputGetAudioDeviceIds\0") else {
        return ERROR_DEVICE_NOT_CONNECTED;
    };
    let f: unsafe extern "system" fn(u32, *mut u16, *mut u32, *mut u16, *mut u32) -> u32 =
        unsafe { std::mem::transmute(addr) };
    unsafe { f(user_index, render_id, render_count, capture_id, capture_count) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputOrd100(user_index: u32, state: *mut c_void) -> u32 {
    let Some(addr) = resolve_ordinal(&P_ORD_100, 100) else {
        return ERROR_DEVICE_NOT_CONNECTED;
    };
    let f: unsafe extern "system" fn(u32, *mut c_void) -> u32 = unsafe { std::mem::transmute(addr) };
    unsafe { f(user_index, state) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputOrd101(user_index: u32, flags: u32, unkn: *mut c_void) -> u32 {
    let Some(addr) = resolve_ordinal(&P_ORD_101, 101) else {
        return ERROR_DEVICE_NOT_CONNECTED;
    };
    let f: unsafe extern "system" fn(u32, u32, *mut c_void) -> u32 =
        unsafe { std::mem::transmute(addr) };
    unsafe { f(user_index, flags, unkn) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputOrd102(user_index: u32) -> u32 {
    let Some(addr) = resolve_ordinal(&P_ORD_102, 102) else {
        return ERROR_DEVICE_NOT_CONNECTED;
    };
    let f: unsafe extern "system" fn(u32) -> u32 = unsafe { std::mem::transmute(addr) };
    unsafe { f(user_index) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputOrd103(user_index: u32) -> u32 {
    let Some(addr) = resolve_ordinal(&P_ORD_103, 103) else {
        return ERROR_DEVICE_NOT_CONNECTED;
    };
    let f: unsafe extern "system" fn(u32) -> u32 = unsafe { std::mem::transmute(addr) };
    unsafe { f(user_index) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputOrd104(user_index: u32, info: *mut c_void) -> u32 {
    let Some(addr) = resolve_ordinal(&P_ORD_104, 104) else {
        return ERROR_DEVICE_NOT_CONNECTED;
    };
    let f: unsafe extern "system" fn(u32, *mut c_void) -> u32 = unsafe { std::mem::transmute(addr) };
    unsafe { f(user_index, info) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputOrd108(
    a: u32,
    b: u32,
    c: u32,
    d: *mut c_void,
) -> u32 {
    let Some(addr) = resolve_ordinal(&P_ORD_108, 108) else {
        return ERROR_DEVICE_NOT_CONNECTED;
    };
    let f: unsafe extern "system" fn(u32, u32, u32, *mut c_void) -> u32 =
        unsafe { std::mem::transmute(addr) };
    unsafe { f(a, b, c, d) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputOrd109(
    a: u32,
    b: u32,
    c: u32,
    d: *mut c_void,
) -> u32 {
    let Some(addr) = resolve_ordinal(&P_ORD_109, 109) else {
        return ERROR_DEVICE_NOT_CONNECTED;
    };
    let f: unsafe extern "system" fn(u32, u32, u32, *mut c_void) -> u32 =
        unsafe { std::mem::transmute(addr) };
    unsafe { f(a, b, c, d) }
}
