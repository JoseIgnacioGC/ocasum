use crate::config::{DaemonStatus, app_data_dir};
use crate::win32::to_wide;
use std::hash::BuildHasher as _;
use std::ptr::null_mut;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering, fence};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_ALL_ACCESS, FILE_MAP_READ, MapViewOfFile, OpenFileMappingW,
    PAGE_READWRITE, UnmapViewOfFile,
};

const SHM_MAGIC: u32 = 0x4F43_534D;
const SHM_VERSION: u32 = 1;
const SHM_PAGE_BYTES: usize = 4096;
const SHM_HEADER_BYTES: usize = 64;
const SHM_PAYLOAD_CAP: usize = SHM_PAGE_BYTES - SHM_HEADER_BYTES;

#[repr(C, align(64))]
struct ShmStatusPage {
    magic: u32,
    version: u32,
    seq: AtomicU64,
    payload_len: u32,
    _reserved: [u32; 11],
    payload: [u8; SHM_PAYLOAD_CAP],
}

static_assertions::const_assert_eq!(std::mem::size_of::<ShmStatusPage>(), SHM_PAGE_BYTES);
static_assertions::const_assert_eq!(std::mem::align_of::<ShmStatusPage>(), 64);

struct ShmMapping {
    handle: HANDLE,
    ptr: *mut ShmStatusPage,
    writable: bool,
}

unsafe impl Send for ShmMapping {}
unsafe impl Sync for ShmMapping {}

impl Drop for ShmMapping {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: ptr was returned by MapViewOfFile for this mapping.
            unsafe {
                UnmapViewOfFile(windows_sys::Win32::System::Memory::MEMORY_MAPPED_VIEW_ADDRESS {
                    Value: self.ptr as *mut std::ffi::c_void,
                });
            }
        }
        if !self.handle.is_null() && self.handle != INVALID_HANDLE_VALUE {
            // SAFETY: handle was returned by CreateFileMappingW / OpenFileMappingW.
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

fn shm_name() -> String {
    let custom = std::env::var_os("OCASUM_DATA_DIR").filter(|s| !s.is_empty());
    if let Some(_c) = custom {
        let hash = foldhash::fast::FixedState::default()
            .hash_one(app_data_dir().to_string_lossy().to_ascii_lowercase());
        format!("Local\\OcasumStatusShm-{:08x}", hash as u32)
    } else {
        String::from("Local\\OcasumStatusShm")
    }
}

fn writer_mapping() -> Option<&'static ShmMapping> {
    static WRITER: OnceLock<Option<ShmMapping>> = OnceLock::new();
    WRITER
        .get_or_init(|| {
            let wide = to_wide(&shm_name());
            // SAFETY: wide is NUL-terminated UTF-16 and creates a pagefile-backed 4 KB mapping.
            let handle = unsafe {
                CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    null_mut(),
                    PAGE_READWRITE,
                    0,
                    SHM_PAGE_BYTES as u32,
                    wide.as_ptr(),
                )
            };
            if handle.is_null() || handle == INVALID_HANDLE_VALUE {
                return None;
            }
            // SAFETY: handle is valid with FILE_MAP_ALL_ACCESS and size SHM_PAGE_BYTES.
            let view = unsafe { MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, SHM_PAGE_BYTES) };
            let ptr = view.Value as *mut ShmStatusPage;
            if ptr.is_null() {
                // SAFETY: balances CreateFileMappingW on MapViewOfFile failure.
                unsafe {
                    CloseHandle(handle);
                }
                return None;
            }
            // SAFETY: writer initializes header magic/version if newly created.
            unsafe {
                if (*ptr).magic != SHM_MAGIC || (*ptr).version != SHM_VERSION {
                    (*ptr).magic = SHM_MAGIC;
                    (*ptr).version = SHM_VERSION;
                    (*ptr).payload_len = 0;
                    (*ptr).seq.store(0, Ordering::Release);
                }
            }
            Some(ShmMapping {
                handle,
                ptr,
                writable: true,
            })
        })
        .as_ref()
}

fn open_reader_mapping() -> Option<ShmMapping> {
    let wide = to_wide(&shm_name());
    // SAFETY: wide is NUL-terminated UTF-16.
    let handle = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, wide.as_ptr()) };
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return None;
    }
    // SAFETY: handle is valid with read access and size SHM_PAGE_BYTES.
    let view = unsafe { MapViewOfFile(handle, FILE_MAP_READ, 0, 0, SHM_PAGE_BYTES) };
    let ptr = view.Value as *mut ShmStatusPage;
    if ptr.is_null() {
        // SAFETY: balances OpenFileMappingW on failure.
        unsafe {
            CloseHandle(handle);
        }
        return None;
    }
    Some(ShmMapping {
        handle,
        ptr,
        writable: false,
    })
}

pub fn publish_status_shm(status: &DaemonStatus) -> bool {
    let Some(map) = writer_mapping() else {
        return false;
    };
    if !map.writable {
        return false;
    }
    let mut stack_buf = [0u8; SHM_PAYLOAD_CAP];
    let Ok(encoded) = postcard::to_slice(status, &mut stack_buf) else {
        return false;
    };
    let len = encoded.len();
    // SAFETY: map.ptr points to a valid 4 KB page owned by the process; seqlock prevents torn reads.
    unsafe {
        let page = &mut *map.ptr;
        let cur_seq = page.seq.load(Ordering::Relaxed);
        let odd = cur_seq.wrapping_add(1) | 1;
        page.seq.store(odd, Ordering::Release);
        fence(Ordering::Release);
        page.magic = SHM_MAGIC;
        page.version = SHM_VERSION;
        page.payload_len = len as u32;
        std::ptr::copy_nonoverlapping(encoded.as_ptr(), page.payload.as_mut_ptr(), len);
        page.seq.store(odd.wrapping_add(1), Ordering::Release);
    }
    true
}

fn read_seq_from(map: &ShmMapping) -> Option<u64> {
    // SAFETY: map.ptr points to a valid mapped SHM_PAGE_BYTES page.
    let page = unsafe { &*map.ptr };
    if page.magic != SHM_MAGIC || page.version != SHM_VERSION {
        return None;
    }
    let seq = page.seq.load(Ordering::Acquire);
    if seq == 0 || (seq & 1) != 0 {
        return None;
    }
    Some(seq)
}

pub fn read_status_shm_seq() -> Option<u64> {
    let map = open_reader_mapping()?;
    read_seq_from(&map)
}

pub fn read_status_shm() -> Option<(u64, DaemonStatus)> {
    let map = open_reader_mapping()?;
    let mut local_buf = [0u8; SHM_PAYLOAD_CAP];
    for _ in 0..8 {
        // SAFETY: map.ptr points to a valid mapped SHM_PAGE_BYTES page; torn reads are rejected by seqlock.
        let (seq1, len) = unsafe {
            let page = &*map.ptr;
            if page.magic != SHM_MAGIC || page.version != SHM_VERSION {
                return None;
            }
            let s1 = page.seq.load(Ordering::Acquire);
            if s1 == 0 || (s1 & 1) != 0 {
                std::hint::spin_loop();
                continue;
            }
            let n = page.payload_len as usize;
            if n == 0 || n > SHM_PAYLOAD_CAP {
                return None;
            }
            std::ptr::copy_nonoverlapping(page.payload.as_ptr(), local_buf.as_mut_ptr(), n);
            fence(Ordering::Acquire);
            let s2 = page.seq.load(Ordering::Acquire);
            if s1 != s2 {
                std::hint::spin_loop();
                continue;
            }
            (s1, n)
        };
        let status: DaemonStatus = postcard::from_bytes(&local_buf[..len]).ok()?;
        let _ = seq1;
        return Some((seq1, status));
    }
    None
}
