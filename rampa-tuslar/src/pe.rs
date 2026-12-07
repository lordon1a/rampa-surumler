//! Diskteki PE başlığı + BLAKE3 doğrulaması ve VirtualQuery ile eşlenmiş görüntüyü bulma.

use std::ffi::c_void;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE,
    PAGE_EXECUTE_WRITECOPY, PAGE_GUARD, PAGE_NOACCESS, PAGE_READONLY, PAGE_READWRITE,
    PAGE_WRITECOPY, VirtualProtect, VirtualQuery,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const IMAGE_SCN_MEM_EXECUTE: u32 = 0x2000_0000;
const PE32_PLUS_MAGIC: u16 = 0x20B;
const AMD64_MACHINE: u16 = 0x8664;

#[derive(Clone, Debug)]
pub struct Section {
    pub rva: u32,
    pub virtual_size: u32,
    pub executable: bool,
}

#[derive(Clone, Debug)]
pub struct DiskImageInfo {
    pub blake3_hex: String,
    pub time_date_stamp: u32,
    pub size_of_image: u32,
    pub sections: Vec<Section>,
}

/// Diskteki exe'yi akışla okuyarak hem BLAKE3 özetini hem PE başlık/bölüm bilgisini çıkarır.
pub fn inspect_disk_exe(path: &Path) -> Result<DiskImageInfo, String> {
    let file = File::open(path).map_err(|e| format!("exe açılamadı: {e}"))?;
    let mut reader = BufReader::with_capacity(1024 * 1024, file);
    let mut hasher = blake3::Hasher::new();
    let mut header = Vec::with_capacity(64 * 1024);
    let mut buf = vec![0u8; 256 * 1024];

    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("exe okunamadı: {e}"))?;
        if n == 0 {
            break;
        }
        if header.len() < 64 * 1024 {
            let take = (64 * 1024 - header.len()).min(n);
            header.extend_from_slice(&buf[..take]);
        }
        hasher.update(&buf[..n]);
    }

    let (time_date_stamp, size_of_image, sections) =
        parse_pe_headers(&header).ok_or_else(|| "geçersiz PE32+ başlığı".to_string())?;
    let blake3_hex = hasher.finalize().to_hex().to_string();

    Ok(DiskImageInfo {
        blake3_hex,
        time_date_stamp,
        size_of_image,
        sections,
    })
}

fn read_u16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*b.get(at..at + 2)?.first_chunk()?))
}

fn read_u32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*b.get(at..at + 4)?.first_chunk()?))
}

/// PE32+ başlığından (TimeDateStamp, SizeOfImage, Sections) çıkarır.
pub fn parse_pe_headers(bytes: &[u8]) -> Option<(u32, u32, Vec<Section>)> {
    if bytes.get(0..2) != Some(b"MZ") {
        return None;
    }
    let e_lfanew = read_u32(bytes, 0x3C)? as usize;
    if bytes.get(e_lfanew..e_lfanew + 4) != Some(b"PE\0\0") {
        return None;
    }
    let coff = e_lfanew + 4;
    let num_sections = usize::from(read_u16(bytes, coff + 2)?);
    let time_date_stamp = read_u32(bytes, coff + 4)?;
    let opt_size = usize::from(read_u16(bytes, coff + 16)?);
    let opt = coff + 20;
    if opt_size < 0x40 || read_u16(bytes, opt)? != PE32_PLUS_MAGIC {
        return None;
    }
    let size_of_image = read_u32(bytes, opt + 56)?;

    let sec_table = opt + opt_size;
    let mut sections = Vec::with_capacity(num_sections);
    for i in 0..num_sections {
        let off = sec_table + i * 40;
        if off + 40 > bytes.len() {
            break;
        }
        let virtual_size = read_u32(bytes, off + 8)?;
        let rva = read_u32(bytes, off + 12)?;
        let raw_size = read_u32(bytes, off + 16)?;
        let characteristics = read_u32(bytes, off + 36)?;
        let span = virtual_size.max(raw_size);
        sections.push(Section {
            rva,
            virtual_size: span,
            executable: characteristics & IMAGE_SCN_MEM_EXECUTE != 0,
        });
    }
    Some((time_date_stamp, size_of_image, sections))
}

/// Eşlenmiş başlık bloğundan (Machine, TimeDateStamp, SizeOfImage) okur.
fn parse_header_identity(bytes: &[u8]) -> Option<(u16, u32, u32)> {
    if bytes.get(0..2) != Some(b"MZ") {
        return None;
    }
    let e_lfanew = read_u32(bytes, 0x3C)? as usize;
    if bytes.get(e_lfanew..e_lfanew + 4) != Some(b"PE\0\0") {
        return None;
    }
    let coff = e_lfanew + 4;
    let machine = read_u16(bytes, coff)?;
    let time_date_stamp = read_u32(bytes, coff + 4)?;
    let opt_size = usize::from(read_u16(bytes, coff + 16)?);
    let opt = coff + 20;
    if opt_size < 0x40 || read_u16(bytes, opt)? != PE32_PLUS_MAGIC {
        return None;
    }
    let size_of_image = read_u32(bytes, opt + 56)?;
    Some((machine, time_date_stamp, size_of_image))
}

fn is_readable_protect(protect: u32) -> bool {
    if protect == 0 || (protect & (PAGE_GUARD | PAGE_NOACCESS)) != 0 {
        return false;
    }
    let base = protect & 0xFF;
    matches!(
        base,
        PAGE_READONLY
            | PAGE_READWRITE
            | PAGE_WRITECOPY
            | PAGE_EXECUTE_READ
            | PAGE_EXECUTE_READWRITE
            | PAGE_EXECUTE_WRITECOPY
    )
}

fn read_bytes_safe(addr: usize, buf: &mut [u8]) -> bool {
    let mut read = 0usize;
    let ok = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            addr as *const c_void,
            buf.as_mut_ptr().cast(),
            buf.len(),
            &raw mut read,
        )
    };
    ok != 0 && read == buf.len()
}

/// Süreç sanal belleğini VirtualQuery ile tarayıp eşlenmiş oyun görüntüsünü bulur.
/// Yalnız AllocationBase değil büyük rezervasyon içi eşlemeleri (Darner/VIctory) de tarar;
/// `sig_rva` + `sig_bytes` ile disk kopyalarını gerçek eşlenmiş görüntüden ayırır.
pub fn find_mapped_image(
    expected_ts: u32,
    expected_size: u32,
    sig_rva: u32,
    sig_bytes: &[u8],
    exclude_bases: &[usize],
) -> Option<(usize, Vec<Section>)> {
    let process = unsafe { GetCurrentProcess() };
    let mut addr: usize = 0x10000;
    const MAX_USER_ADDR: usize = 0x0000_7FFF_FFFF_0000;
    let mut header_buf = [0u8; 4096];
    let mut sig_buf = vec![0u8; sig_bytes.len()];

    while addr < MAX_USER_ADDR {
        let mut mbi = MEMORY_BASIC_INFORMATION::default();
        let got = unsafe {
            VirtualQuery(
                addr as *const c_void,
                &raw mut mbi,
                std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if got == 0 || mbi.RegionSize == 0 {
            break;
        }
        let base = mbi.BaseAddress as usize;
        let next = match base.checked_add(mbi.RegionSize) {
            Some(n) if n > addr => n,
            _ => break,
        };
        addr = next;

        if mbi.State != MEM_COMMIT
            || mbi.RegionSize < 0x400
            || !is_readable_protect(mbi.Protect)
            || exclude_bases.contains(&base)
        {
            continue;
        }

        let to_read = mbi.RegionSize.min(header_buf.len());
        let mut read = 0usize;
        let ok = unsafe {
            ReadProcessMemory(
                process,
                base as *const c_void,
                header_buf.as_mut_ptr().cast(),
                to_read,
                &raw mut read,
            )
        };
        if ok == 0 || read < 0x200 {
            continue;
        }
        let Some((machine, ts, size)) = parse_header_identity(&header_buf[..read]) else {
            continue;
        };
        if machine != AMD64_MACHINE || ts != expected_ts || size != expected_size {
            continue;
        }
        let Some(sig_addr) = base.checked_add(sig_rva as usize) else {
            continue;
        };
        if !read_bytes_safe(sig_addr, &mut sig_buf) || sig_buf.as_slice() != sig_bytes {
            continue;
        }
        let Some((_, _, sections)) = parse_pe_headers(&header_buf[..read]) else {
            continue;
        };
        return Some((base, sections));
    }
    None
}

/// larp-loader::LoadedImage yerine kendi hafif eşlenmiş görüntü sarmalayıcımız.
pub struct MappedImage {
    base: usize,
    size_of_image: u32,
    sections: Vec<Section>,
}

impl MappedImage {
    pub fn from_parts(base: usize, size_of_image: u32, sections: Vec<Section>) -> Self {
        Self {
            base,
            size_of_image,
            sections,
        }
    }

    pub fn base(&self) -> usize {
        self.base
    }

    fn in_code(&self, rva: u32, len: u32) -> Option<bool> {
        let end = rva.checked_add(len)?;
        self.sections
            .iter()
            .find(|s| {
                let s_end = s.rva.checked_add(s.virtual_size);
                rva >= s.rva && s_end.is_some_and(|e| end <= e)
            })
            .map(|s| s.executable)
    }

    pub fn code_address(&self, rva: u32) -> Result<usize, String> {
        if rva >= self.size_of_image {
            return Err(format!("rva {rva:#x} görüntü dışında"));
        }
        if self.in_code(rva, 1) != Some(true) {
            return Err(format!("rva {rva:#x} kod bölümünde değil"));
        }
        Ok(self.base + rva as usize)
    }

    fn pointer_slot_addr(&self, rva: u32) -> Result<usize, String> {
        if !rva
            .checked_add(8)
            .is_some_and(|end| end <= self.size_of_image)
        {
            return Err(format!("slot {rva:#x} görüntü dışında"));
        }
        if !rva.is_multiple_of(8) {
            return Err(format!("slot {rva:#x} 8 bayt hizalı değil"));
        }
        if self.in_code(rva, 8) != Some(false) {
            return Err(format!("slot {rva:#x} veri bölümünde değil"));
        }
        Ok(self.base + rva as usize)
    }

    /// Slot değerini ReadProcessMemory ile güvenle okur.
    pub fn read_pointer_safe(&self, rva: u32) -> Result<usize, String> {
        let addr = self.pointer_slot_addr(rva)?;
        let mut val = 0usize;
        let mut read = 0usize;
        let ok = unsafe {
            ReadProcessMemory(
                GetCurrentProcess(),
                addr as *const c_void,
                (&raw mut val).cast(),
                std::mem::size_of::<usize>(),
                &raw mut read,
            )
        };
        if ok == 0 || read != std::mem::size_of::<usize>() {
            return Err(format!("slot {rva:#x} okunamadı"));
        }
        Ok(val)
    }

    /// Slot değerini VirtualProtect + tek 8 bayt atomik compare_exchange ile değiştirir.
    pub unsafe fn swap_pointer_atomic(
        &self,
        rva: u32,
        expected: usize,
        replacement: usize,
    ) -> Result<(), String> {
        let addr = self.pointer_slot_addr(rva)?;
        let mut old = 0u32;
        if unsafe { VirtualProtect(addr as *const c_void, 8, PAGE_READWRITE, &raw mut old) } == 0 {
            return Err(format!(
                "VirtualProtect({rva:#x}) başarısız: {}",
                std::io::Error::last_os_error()
            ));
        }
        let slot = unsafe { AtomicUsize::from_ptr(addr as *mut usize) };
        let res = slot.compare_exchange(expected, replacement, Ordering::AcqRel, Ordering::Acquire);
        let mut ignored = 0u32;
        unsafe { VirtualProtect(addr as *const c_void, 8, old, &raw mut ignored) };
        match res {
            Ok(_) => Ok(()),
            Err(actual) => Err(format!(
                "slot {rva:#x} beklenmedik biçimde değişti (beklenen {expected:#x}, bulunan {actual:#x})"
            )),
        }
    }
}
