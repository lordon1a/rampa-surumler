//! Oyunun GFx movie_address işaretçisini yakalayıp simge filmini KeyCaps olarak yeniden çizer.
//! Her FFI girişi catch_unwind ile sarılıdır; hata halinde orijinal sonuç korunur.

use std::ffi::{CString, c_char, c_void};
use std::mem::offset_of;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use larp_formats::gfx;

use crate::log;
use crate::pe::MappedImage;
use crate::prompts::{self, Refusal};

const TEXT_BUFFER_BYTES: usize = 512;
const LARGEST_MOVIE_BYTES: usize = 256 << 10;
const MOST_DRAWN: usize = 8;
const MOST_STORED: usize = 64;
const STRING_FLAG_MASK: usize = 3;
const STRING_TEXT_OFFSET_BYTES: usize = 12;

#[repr(transparent)]
#[derive(Clone, Copy, Debug)]
struct UiString(usize);

#[repr(C)]
struct Location {
    kind: u32,
    name: UiString,
}

const _: () = assert!(offset_of!(Location, kind) == 0 && offset_of!(Location, name) == 8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Request {
    HandedOver,
    LoadedByAMovie,
}

impl TryFrom<u32> for Request {
    type Error = u32;

    fn try_from(kind: u32) -> Result<Self, u32> {
        match kind {
            0 => Ok(Self::HandedOver),
            3 => Ok(Self::LoadedByAMovie),
            other => Err(other),
        }
    }
}

type BuildAddress = unsafe extern "system" fn(*mut c_void, *mut UiString, *const Location);
type AssignString = unsafe extern "system" fn(*mut UiString, *const c_char);

struct Title {
    build_address: BuildAddress,
    assign_string: AssignString,
}

static TITLE: OnceLock<Title> = OnceLock::new();
static SERVED: AtomicBool = AtomicBool::new(false);
static PANIC_LOGGED: AtomicBool = AtomicBool::new(false);
static WARNED: AtomicU8 = AtomicU8::new(0);

#[derive(Clone, Copy, Debug)]
enum Warning {
    Unreadable = 0,
    NothingDrawn = 1,
    TooManyMovies = 2,
}

fn warn_once(w: Warning) {
    let bit = 1 << (w as u8);
    if WARNED.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
        log::line(&format!("uyarı: simge filmi yeniden çizilemedi ({w:?})"));
    }
}

struct Drawn {
    original: Box<[u8]>,
    redrawn: &'static [u8],
}

struct Stored {
    tag: String,
    address: usize,
    len: usize,
    redrawn: &'static [u8],
}

struct Kept {
    drawn: Vec<Drawn>,
    refused: Vec<Box<[u8]>>,
    stored: Vec<Stored>,
}

static KEPT: Mutex<Kept> = Mutex::new(Kept {
    drawn: Vec::new(),
    refused: Vec::new(),
    stored: Vec::new(),
});

fn kept() -> MutexGuard<'static, Kept> {
    KEPT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Slot'u doğrular, orijinal işaretçiyi saklar ve tek 8 bayt atomik yazımla kancayı kurar.
pub unsafe fn install(
    image: &MappedImage,
    movie_address_builder_rva: u32,
    string_assign_rva: u32,
) -> Result<(usize, usize), String> {
    let assign_string = image.code_address(string_assign_rva)?;
    let build_address = image.read_pointer_safe(movie_address_builder_rva)?;
    let hook_fn: BuildAddress = movie_address;
    let hook_addr = hook_fn as usize;

    if build_address == hook_addr {
        return Err("kanca zaten kurulu".into());
    }

    let builder_offset = build_address
        .checked_sub(image.base())
        .and_then(|o| u32::try_from(o).ok())
        .ok_or_else(|| format!("slot işaretçisi görüntü dışında ({build_address:#x})"))?;
    image
        .code_address(builder_offset)
        .map_err(|_| format!("slot işaretçisi kod bölümünde değil ({build_address:#x})"))?;

    let title = unsafe {
        Title {
            build_address: std::mem::transmute::<usize, BuildAddress>(build_address),
            assign_string: std::mem::transmute::<usize, AssignString>(assign_string),
        }
    };
    TITLE
        .set(title)
        .map_err(|_| "kanca daha önce kuruldu".to_string())?;

    unsafe { image.swap_pointer_atomic(movie_address_builder_rva, build_address, hook_addr) }?;
    Ok((build_address, assign_string))
}

#[derive(Debug, PartialEq, Eq)]
struct InMemory<'a> {
    address: usize,
    len: usize,
    tag: &'a str,
}

impl<'a> InMemory<'a> {
    fn parse(text: &'a str) -> Option<Self> {
        let (fields, tag) = text.strip_prefix("memory:$")?.split_once(':')?;
        let mut fields = fields.split(',');
        let address = usize::from_str_radix(fields.next()?, 16).ok()?;
        let len: usize = fields.next()?.parse().ok()?;
        (address != 0 && (gfx::HEADER_BYTES..=LARGEST_MOVIE_BYTES).contains(&len)).then_some(Self {
            address,
            len,
            tag,
        })
    }
}

fn address_text(movie: &[u8], name: &str) -> Option<CString> {
    CString::new(format!(
        "memory:${:016X},{},0:darner:{name}",
        movie.as_ptr().addr(),
        movie.len()
    ))
    .ok()
}

struct UiText {
    bytes: [u8; TEXT_BUFFER_BYTES],
    len: usize,
}

impl UiText {
    fn as_str(&self) -> &str {
        self.bytes
            .get(..self.len)
            .and_then(|text| std::str::from_utf8(text).ok())
            .unwrap_or_default()
    }

    unsafe fn read(string: UiString) -> Option<Self> {
        let block = string.0 & !STRING_FLAG_MASK;
        if block == 0 {
            return None;
        }
        let from = block.checked_add(STRING_TEXT_OFFSET_BYTES)? as *const u8;
        let mut text = Self {
            bytes: [0; TEXT_BUFFER_BYTES],
            len: 0,
        };
        for at in 0..TEXT_BUFFER_BYTES {
            let byte = unsafe { from.add(at).read() };
            if byte == 0 {
                text.len = at;
                let valid = std::str::from_utf8(text.bytes.get(..at)?).is_ok();
                return (valid && at > 0).then_some(text);
            }
            *text.bytes.get_mut(at)? = byte;
        }
        None
    }
}

unsafe fn copy_of(memory: &InMemory) -> Option<Box<[u8]>> {
    let from = memory.address as *const u8;
    let header = unsafe { from.cast::<[u8; gfx::HEADER_BYTES]>().read_unaligned() };
    if !gfx::names_movie(&header, memory.len) {
        return None;
    }
    let mut copy = Vec::with_capacity(memory.len);
    unsafe {
        from.copy_to_nonoverlapping(copy.as_mut_ptr(), memory.len);
        copy.set_len(memory.len);
    }
    Some(copy.into_boxed_slice())
}

fn redrawn(original: Box<[u8]>) -> Option<&'static [u8]> {
    let drawn_before = |kept: &Kept| {
        kept.drawn
            .iter()
            .find(|drawn| drawn.original == original)
            .map(|drawn| drawn.redrawn)
    };
    {
        let kept = kept();
        if let Some(redrawn) = drawn_before(&kept) {
            return Some(redrawn);
        }
        if kept.refused.contains(&original) {
            return None;
        }
        if kept.drawn.len() >= MOST_DRAWN {
            drop(kept);
            warn_once(Warning::TooManyMovies);
            return None;
        }
    }
    let warning = match prompts::redraw_key_caps(&original) {
        Ok(drawn) => {
            let drawn = drawn.into_boxed_slice();
            let mut kept = kept();
            if let Some(redrawn) = drawn_before(&kept) {
                return Some(redrawn);
            }
            let redrawn: &'static [u8] = Box::leak(drawn);
            kept.drawn.push(Drawn { original, redrawn });
            drop(kept);
            log::line(&format!("simge çizildi: {} bayt (KeyCaps)", redrawn.len()));
            return Some(redrawn);
        }
        Err(Refusal::NotIconMovie) => return None,
        Err(Refusal::Unreadable) => Warning::Unreadable,
        Err(Refusal::NothingDrawn) => Warning::NothingDrawn,
    };
    let mut kept = kept();
    if kept.refused.len() < MOST_DRAWN && !kept.refused.contains(&original) {
        kept.refused.push(original);
    }
    drop(kept);
    warn_once(warning);
    None
}

unsafe fn keep(memory: &InMemory) {
    let redrawn = unsafe { copy_of(memory) }.and_then(redrawn);
    let mut kept = kept();
    kept.stored.retain(|stored| stored.tag != memory.tag);
    let Some(redrawn) = redrawn else {
        return;
    };
    if kept.stored.len() >= MOST_STORED {
        kept.stored.remove(0);
    }
    kept.stored.push(Stored {
        tag: memory.tag.to_owned(),
        address: memory.address,
        len: memory.len,
        redrawn,
    });
}

fn served(memory: &InMemory) -> Option<&'static [u8]> {
    kept()
        .stored
        .iter()
        .find(|stored| {
            stored.tag == memory.tag && stored.address == memory.address && stored.len == memory.len
        })
        .map(|stored| stored.redrawn)
}

fn serve(title: &Title, out: *mut UiString, name: UiString, memory: &InMemory) {
    let Some(movie) = served(memory) else {
        return;
    };
    let Some(text) =
        unsafe { UiText::read(name) }.and_then(|name| address_text(movie, name.as_str()))
    else {
        return;
    };
    unsafe { (title.assign_string)(out, text.as_ptr()) };
    if !SERVED.swap(true, Ordering::Relaxed) {
        log::line("simge oyuna verildi: klavye tuşları etkin");
    }
}

extern "system" fn movie_address(this: *mut c_void, out: *mut UiString, location: *const Location) {
    let Some(title) = TITLE.get() else {
        return;
    };
    unsafe { (title.build_address)(this, out, location) };
    if out.is_null() || location.is_null() {
        return;
    }
    let res = std::panic::catch_unwind(AssertUnwindSafe(|| {
        let (Location { kind, name }, answer) =
            unsafe { (location.read_unaligned(), out.read_unaligned()) };
        let Ok(request) = Request::try_from(kind) else {
            return;
        };
        let Some(answer) = (unsafe { UiText::read(answer) }) else {
            return;
        };
        let Some(memory) = InMemory::parse(answer.as_str()) else {
            return;
        };
        match request {
            Request::HandedOver => unsafe { keep(&memory) },
            Request::LoadedByAMovie => serve(title, out, name, &memory),
        }
    }));
    if res.is_err() && !PANIC_LOGGED.swap(true, Ordering::Relaxed) {
        log::line("hata: movie_address içinde panic yakalandı, orijinal sonuç korundu");
    }
}
