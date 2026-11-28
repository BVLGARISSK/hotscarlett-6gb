//! Memory `allocate_upload` (`list.rs`) hands out: the title's CPU writes
//! it and its shaders read it at the same address (the structure builder's
//! instance descriptions lie there).
//!
//! The console's GPU addresses have 40 bits, and a translated shader that
//! reads by address has no more (`victory_shader`'s `Lower::memory`): memory
//! from the process heap lies above 2^40 and was read at another address, as
//! zeros. So this memory is taken in blocks of 64 KiB out of arenas in
//! [4 GiB, 2^37), as upstream VIctory 0f637570 and 6d021fe3 place it (there
//! an allocation of its own each). An arena is a title buffer to the host
//! copies ([`crate::shadow`]) and lives as long as the process: the directory
//! of memory by address ([`crate::memory`]) keeps the copy it found at an
//! address for good, so the same addresses must stay the same copy.
//! `VICTORY_UPLOAD_LOW=0`: from the process heap, as before.

use std::sync::{Mutex, OnceLock};

/// What blocks are cut on: a page of the directory of memory by address.
const BLOCK: usize = 64 << 10;
/// An arena's size, if one request does not need more.
const ARENA: usize = 4 << 20;

struct Arena {
    at: usize,
    /// Per block whether it is handed out.
    taken: Vec<bool>,
}

static ARENAS: Mutex<Vec<Arena>> = Mutex::new(Vec::new());

/// Upload memory of one request, zeroed, given back when dropped.
pub(crate) struct Upload(Kind);

enum Kind {
    /// Address, bytes.
    Low(usize, usize),
    Heap(Vec<u8>),
}

fn low() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_UPLOAD_LOW").is_none_or(|v| v != "0"))
}

/// The first place of `n` free blocks side by side.
fn gap(taken: &[bool], n: usize) -> Option<usize> {
    let mut free = 0;
    for (i, &t) in taken.iter().enumerate() {
        free = if t { 0 } else { free + 1 };
        if free == n {
            return Some(i + 1 - n);
        }
    }
    None
}

// ---------------------------------------------------------------------------------------------
// (wip-perf) A pool of address space in [4 GiB, 2^37), reserved early.
//
// On some PCs (an RTX 50 with its driver here) the range is full by the time the first list
// asks for upload memory: every `reserve` failed (os error 8), each failure a kernel search of
// the whole range under the process's address-space lock (in the profile 12.7 % of the title's
// list threads in `allocate_upload` and 11.4 % in `memory_ready`, which retried
// `Memory::new` at every draw), and title memory by address never came on (its draws were
// dropped). So the range is reserved once, at the title's first memory call (before the host
// device is made), top-down (away from the title's own reservations at 4 GiB), and handed out
// from there; a failed search outside it is not made again for a while.
// `VICTORY_UPLOAD_POOL_MB=n` (default 4096; 0: no pool).

const POOL_DEFAULT_MB: usize = 4096;

/// The pool: next free address, end.
static POOL: Mutex<Option<(usize, usize)>> = Mutex::new(None);

/// When the last search outside the pool failed.
static LAST_FAIL: Mutex<Option<std::time::Instant>> = Mutex::new(None);

fn range_requirements() -> windows_sys::Win32::System::Memory::MEM_ADDRESS_REQUIREMENTS {
    windows_sys::Win32::System::Memory::MEM_ADDRESS_REQUIREMENTS {
        LowestStartingAddress: (1usize << 32) as *mut _,
        HighestEndingAddress: ((1usize << 37) - 1) as *mut _,
        Alignment: 0,
    }
}

/// Reserves the pool (once; later calls do nothing).
/// Whether DLSS is asked for (`VICTORY_DLSS`): then NVIDIA's NGX starts CUDA when Streamline is
/// given the device, and CUDA wants a block at the top of [4 GiB, 2^37) for itself (seen at
/// 0x1f00000000 on an RTX 5070 Ti: a pool there first crashed CUDA in nvcuda64, Streamline failed
/// and the scene stayed black). The pool waits for [`reserve_pool_late`] then.
fn pool_waits() -> bool {
    std::env::var("VICTORY_DLSS").is_ok_and(|v| !v.trim().is_empty() && v.trim() != "0")
}

static POOL_LATE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The pool, after Streamline was given the device (with DLSS; without, it is there already).
pub(crate) fn reserve_pool_late() {
    POOL_LATE.store(true, std::sync::atomic::Ordering::Relaxed);
    reserve_pool();
    map_range_once("after Streamline was given the device");
}

pub fn reserve_pool() {
    if pool_waits() && !POOL_LATE.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    use windows_sys::Win32::System::Memory::{
        MEM_EXTENDED_PARAMETER, MEM_RESERVE, MemExtendedParameterAddressRequirements, PAGE_READWRITE, VirtualAlloc2,
    };
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if !low() {
            return;
        }
        map_range_once("at the title's first memory call");
        let mb = std::env::var("VICTORY_UPLOAD_POOL_MB").ok().and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(POOL_DEFAULT_MB);
        if mb == 0 {
            return;
        }
        const MEM_WRITE_WATCH: u32 = 0x20_0000;
        const MEM_TOP_DOWN: u32 = 0x10_0000;
        let mut requirements = range_requirements();
        let mut parameter = MEM_EXTENDED_PARAMETER::default();
        parameter.Anonymous1._bitfield = MemExtendedParameterAddressRequirements as u64;
        parameter.Anonymous2.Pointer = (&raw mut requirements).cast();
        // Smaller pools if the range is short already.
        for mb in [mb, mb / 2, mb / 4, mb / 8].into_iter().filter(|&m| m >= 64) {
            let len = mb << 20;
            // SAFETY: a fresh reservation; the parameter points at `requirements`.
            let at = unsafe {
                VirtualAlloc2(
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    len,
                    MEM_RESERVE | MEM_WRITE_WATCH | MEM_TOP_DOWN,
                    PAGE_READWRITE,
                    &mut parameter,
                    1,
                )
            } as usize;
            if at != 0 {
                tracing::info!(at = format_args!("{at:#x}"), mb, "upload pool: address space in [4 GiB, 2^37) reserved early (VICTORY_UPLOAD_POOL_MB)");
                *POOL.lock().unwrap_or_else(|e| e.into_inner()) = Some((at, at + len));
                return;
            }
        }
        tracing::warn!(error = %std::io::Error::last_os_error(), "upload pool: no room in [4 GiB, 2^37) even at the start");
        dump_range();
    });
}

/// From the pool: `len` bytes committed (zeroed, write-watched), if they fit.
fn from_pool(len: usize) -> Option<usize> {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, PAGE_READWRITE, VirtualAlloc};
    let len = len.div_ceil(BLOCK) * BLOCK;
    let mut pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
    let (next, end) = pool.as_mut()?;
    static FIRST: std::sync::Once = std::sync::Once::new();
    FIRST.call_once(|| tracing::info!(next = format_args!("{:#x}", *next), mb = (*end - *next) >> 20, "upload pool: first use (reserved at the start)"));
    if *next + len > *end {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::warn!("upload pool: used up (VICTORY_UPLOAD_POOL_MB for more)"));
        return None;
    }
    // SAFETY: pages of our own reservation.
    let at = unsafe { VirtualAlloc(*next as *const _, len, MEM_COMMIT, PAGE_READWRITE) } as usize;
    if at == 0 {
        tracing::warn!(error = %std::io::Error::last_os_error(), len, "upload pool: commit failed");
        return None;
    }
    *next += len;
    Some(at)
}

/// The range's map, once, into the log: what holds [4 GiB, 2^37).
fn dump_range() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| map_range("when a search for room failed"));
}

/// (wip-perf) The range's map at a moment of the run, once per moment, with the modules loaded:
/// which step fills [4 GiB, 2^37) on a PC where it is full (`VICTORY_RANGE_MAPS=1`; off by default:
/// the map at a failed search is written regardless).
pub fn map_range_once(moment: &'static str) {
    static DONE: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    if !std::env::var("VICTORY_RANGE_MAPS").is_ok_and(|v| v.trim() == "1") {
        return;
    }
    {
        let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
        if done.contains(&moment) {
            return;
        }
        done.push(moment);
    }
    map_range(moment);
    if moment != "at the title's first memory call" {
        list_modules(moment);
    }
}

fn map_range(moment: &str) {
    use windows_sys::Win32::System::Memory::{MEM_FREE, MEMORY_BASIC_INFORMATION, VirtualQuery};
    let (mut at, end) = (1usize << 32, 1usize << 37);
    let (mut free, mut largest) = (0usize, 0usize);
    let mut by_base: std::collections::HashMap<usize, (usize, u32, u32)> = std::collections::HashMap::new();
    while at < end {
        // SAFETY: plain old data, filled by the query.
        let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: a query of our own process's address space.
        if unsafe { VirtualQuery(at as *const _, &mut info, size_of::<MEMORY_BASIC_INFORMATION>()) } == 0 {
            break;
        }
        let size = info.RegionSize.min(end - at);
        if info.State == MEM_FREE {
            free += size;
            largest = largest.max(size);
        } else {
            let e = by_base.entry(info.AllocationBase as usize).or_insert((0, info.Type, info.AllocationProtect));
            e.0 += size;
        }
        at = info.BaseAddress as usize + info.RegionSize.max(4096);
    }
    let mut held: Vec<_> = by_base.into_iter().collect();
    held.sort_by_key(|(_, (n, ..))| std::cmp::Reverse(*n));
    let total: usize = held.iter().map(|(_, (n, ..))| n).sum();
    // By size: how many allocations of up to 64 KiB, 1 MiB, 64 MiB, 1 GiB, more; and their total.
    let mut sizes = [(0usize, 0usize); 5];
    for (_, (n, ..)) in &held {
        let k = match *n {
            0..=0x1_0000 => 0,
            0..=0x10_0000 => 1,
            0..=0x400_0000 => 2,
            0..=0x4000_0000 => 3,
            _ => 4,
        };
        sizes[k].0 += 1;
        sizes[k].1 += n;
    }
    let top: Vec<String> = held
        .iter()
        .take(24)
        .map(|(b, (n, t, p))| format!("{b:#x} {} MB type {t:#x} protect {p:#x}", n >> 20))
        .collect();
    tracing::warn!(
        "upload range [4 GiB, 2^37) map {moment}: {} MB free (largest gap {} MB), {} MB held in {} allocations \
         (by size: <=64K {} / {} MB, <=1M {} / {} MB, <=64M {} / {} MB, <=1G {} / {} MB, larger {} / {} MB); the biggest: {}",
        free >> 20,
        largest >> 20,
        total >> 20,
        held.len(),
        sizes[0].0,
        sizes[0].1 >> 20,
        sizes[1].0,
        sizes[1].1 >> 20,
        sizes[2].0,
        sizes[2].1 >> 20,
        sizes[3].0,
        sizes[3].1 >> 20,
        sizes[4].0,
        sizes[4].1 >> 20,
        top.join("; ")
    );
}

/// (wip-perf, diagnostics) Loads nvcuda.dll and calls cuInit(0), with the range's map before and after.
pub(crate) fn probe_cuda() {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    map_range_once("before CUDA was started by the probe");
    let name: Vec<u16> = "nvcuda.dll\0".encode_utf16().collect();
    // SAFETY: a system library by name.
    let module = unsafe { LoadLibraryW(name.as_ptr()) };
    if module.is_null() {
        tracing::warn!(error = %std::io::Error::last_os_error(), "CUDA probe: nvcuda.dll did not load");
        return;
    }
    map_range_once("after nvcuda.dll was loaded by the probe");
    // SAFETY: the module just loaded; the name is NUL-ended.
    let Some(init) = (unsafe { GetProcAddress(module, c"cuInit".as_ptr().cast()) }) else {
        tracing::warn!("CUDA probe: no cuInit");
        return;
    };
    // SAFETY: cuInit(unsigned int flags) -> CUresult, as the CUDA driver API has it.
    let init: extern "system" fn(u32) -> i32 = unsafe { std::mem::transmute(init) };
    let result = init(0);
    tracing::warn!(result, "CUDA probe: cuInit(0)");
    map_range_once("after cuInit by the probe");
}

/// The modules loaded in the process, into the log (what else runs in here: drivers, overlays, hooks).
fn list_modules(moment: &str) {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW, TH32CS_SNAPMODULE,
    };
    // SAFETY: a snapshot of our own process.
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, 0) };
    if snap == INVALID_HANDLE_VALUE {
        return;
    }
    let mut names = Vec::new();
    // SAFETY: plain old data; dwSize set as the API asks.
    let mut entry: MODULEENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<MODULEENTRY32W>() as u32;
    // SAFETY: the snapshot handle and an entry of the right size.
    let mut ok = unsafe { Module32FirstW(snap, &mut entry) } != 0;
    while ok {
        let len = entry.szExePath.iter().position(|&c| c == 0).unwrap_or(entry.szExePath.len());
        names.push(format!(
            "{} @{:#x}+{}K",
            String::from_utf16_lossy(&entry.szExePath[..len]),
            entry.modBaseAddr as usize,
            entry.modBaseSize >> 10
        ));
        // SAFETY: as above.
        ok = unsafe { Module32NextW(snap, &mut entry) } != 0;
    }
    // SAFETY: our own snapshot handle.
    unsafe { CloseHandle(snap) };
    tracing::warn!("modules loaded {moment} ({}): {}", names.len(), names.join(" | "));
}

const ROOM_WRITE_WATCH: u32 = 0x20_0000;
const ROOM_TOP_DOWN: u32 = 0x10_0000;

/// (CGBJ main, `VICTORY_KEEP_ROOM=1`, default off) Bytes of [4 GiB, 2^37) [`reserve`] keeps for
/// itself from the moment the host GPU is made ([`keep_room`]), at the top of the range.
///
/// Memory that shaders reach by address (the directory of title memory by address, its pages, the
/// lists' uploads) must lie below 2^37. NVIDIA's NGX (DLSS) reserves some 104 GiB when it starts
/// and took that range in CGBJ's runs: every request was refused and every program that reads by
/// address read nothing. 4 GiB holds the directory, the most pages it hands out (3 GiB) and the
/// lists' uploads; past it a request is a fresh allocation, as before. (Memory by address is in use
/// with the ray-tracing structure builder.)
const ROOM: usize = 4 << 30;

/// The bytes of the kept room handed out, from its start.
static ROOM_USED: std::sync::Mutex<usize> = std::sync::Mutex::new(0);

fn keep_room_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_KEEP_ROOM").is_some_and(|v| v == "1"))
}

/// The kept room's start (0: none, or the switch is off).
fn room() -> usize {
    use windows_sys::Win32::System::Memory::{MEM_RESERVE, PAGE_NOACCESS};
    static AT: OnceLock<usize> = OnceLock::new();
    if !keep_room_on() {
        return 0;
    }
    *AT.get_or_init(|| match allocate(ROOM, MEM_RESERVE | ROOM_WRITE_WATCH | ROOM_TOP_DOWN, PAGE_NOACCESS) {
        Some(at) => {
            tracing::info!(at = format_args!("{at:#x}"), bytes = ROOM, "room kept below 2^37 for memory shaders reach by address (VICTORY_KEEP_ROOM)");
            at
        }
        None => {
            tracing::warn!(bytes = ROOM, error = %std::io::Error::last_os_error(), "no room kept below 2^37 for memory shaders reach by address");
            0
        }
    })
}

/// Keeps [`ROOM`] while the range has it (`VICTORY_KEEP_ROOM=1`): called when the host GPU is
/// made, before the title, NGX and the host fill the range.
pub(crate) fn keep_room() {
    room();
}

/// `len` bytes in [4 GiB, 2^37) with `kind` and `protect`.
fn allocate(len: usize, kind: u32, protect: u32) -> Option<usize> {
    use windows_sys::Win32::System::Memory::{
        MEM_ADDRESS_REQUIREMENTS, MEM_EXTENDED_PARAMETER, MemExtendedParameterAddressRequirements, VirtualAlloc2,
    };
    let mut requirements = MEM_ADDRESS_REQUIREMENTS {
        LowestStartingAddress: (1usize << 32) as *mut _,
        HighestEndingAddress: ((1usize << 37) - 1) as *mut _,
        Alignment: 0,
    };
    let mut parameter = MEM_EXTENDED_PARAMETER::default();
    parameter.Anonymous1._bitfield = MemExtendedParameterAddressRequirements as u64;
    parameter.Anonymous2.Pointer = (&raw mut requirements).cast();
    // SAFETY: a fresh allocation; the parameter points at `requirements`,
    // which outlives the call.
    let at = unsafe { VirtualAlloc2(std::ptr::null_mut(), std::ptr::null(), len, kind, protect, &mut parameter, 1) } as usize;
    (at != 0).then_some(at)
}

/// Fresh zeroed memory in [4 GiB, 2^37) (where the directory of memory by
/// address reaches, `MEMORY_PAGES`), write-watched as the title's own
/// pools are (copies then take only written pages).
pub(crate) fn reserve(len: usize) -> Option<usize> {
    // (OP-lite, `VICTORY_KEEP_ROOM=1`) Its kept room first, while it lasts.
    let room = room();
    if room != 0 {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, PAGE_READWRITE, VirtualAlloc};
        let len = len.max(1).next_multiple_of(64 << 10);
        let mut used = ROOM_USED.lock().unwrap_or_else(|e| e.into_inner());
        if ROOM - *used >= len {
            let at = room + *used;
            // SAFETY: pages of our own reservation that nothing holds yet.
            if !unsafe { VirtualAlloc(at as *const _, len, MEM_COMMIT, PAGE_READWRITE) }.is_null() {
                *used += len;
                return Some(at);
            }
        }
    }
    reserve_pool();
    map_range_once("at the first upload");
    if let Some(at) = from_pool(len) {
        return Some(at);
    }
    // (wip-perf) A failed search is not made again for 5 s.
    if LAST_FAIL.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| t.elapsed().as_secs() < 5) {
        return None;
    }
    let got = reserve_outside(len);
    if got.is_none() {
        *LAST_FAIL.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::time::Instant::now());
        dump_range();
    }
    got
}

fn reserve_outside(len: usize) -> Option<usize> {
    use windows_sys::Win32::System::Memory::{
        MEM_ADDRESS_REQUIREMENTS, MEM_COMMIT, MEM_EXTENDED_PARAMETER, MEM_RESERVE, MemExtendedParameterAddressRequirements,
        PAGE_READWRITE, VirtualAlloc2,
    };
    const MEM_WRITE_WATCH: u32 = 0x20_0000;
    let mut requirements: MEM_ADDRESS_REQUIREMENTS = range_requirements();
    let mut parameter = MEM_EXTENDED_PARAMETER::default();
    parameter.Anonymous1._bitfield = MemExtendedParameterAddressRequirements as u64;
    parameter.Anonymous2.Pointer = (&raw mut requirements).cast();
    // SAFETY: a fresh allocation; the parameter points at `requirements`,
    // which outlives the call.
    let at = unsafe {
        VirtualAlloc2(
            std::ptr::null_mut(),
            std::ptr::null(),
            len,
            MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH,
            PAGE_READWRITE,
            &mut parameter,
            1,
        )
    } as usize;
    (at != 0).then_some(at)
}

impl Upload {
    pub(crate) fn new(len: usize) -> Option<Upload> {
        if !low() {
            return Some(Upload(Kind::Heap(vec![0; len])));
        }
        let n = len.max(1).div_ceil(BLOCK);
        let mut arenas = ARENAS.lock().unwrap_or_else(|e| e.into_inner());
        let found = arenas.iter().enumerate().find_map(|(a, arena)| Some((a, gap(&arena.taken, n)?)));
        let (a, first) = match found {
            Some(place) => place,
            None => {
                let blocks = n.max(ARENA / BLOCK);
                let Some(at) = reserve(blocks * BLOCK) else {
                    // (wip-perf) No room left in [4 GiB, 2^37) (other code in
                    // the process, NVIDIA's DLSS and Streamline among them,
                    // takes address space there too). Null here ends the
                    // title: its structure builder throws "D3D12 XDXR Error:
                    // Failed to allocate upload buffer". Process heap memory
                    // instead: shaders reading it by address see zeros (the
                    // structure builder's instances), but the title goes on.
                    static FALLBACKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                    let k = FALLBACKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                    if k <= 8 || k.is_power_of_two() {
                        tracing::warn!(
                            bytes = blocks * BLOCK,
                            arenas = arenas.len(),
                            error = %std::io::Error::last_os_error(),
                            fallbacks = k,
                            "no room for lists' upload memory below 2^37: process heap memory instead"
                        );
                    }
                    return Some(Upload(Kind::Heap(vec![0; len])));
                };
                crate::shadow::register(at, at as u64, (blocks * BLOCK) as u64);
                tracing::info!(at = format_args!("{at:#x}"), bytes = blocks * BLOCK, "memory for lists' uploads, where shaders reach it by address");
                arenas.push(Arena { at, taken: vec![false; blocks] });
                (arenas.len() - 1, 0)
            }
        };
        let arena = &mut arenas[a];
        arena.taken[first..first + n].fill(true);
        let at = arena.at + first * BLOCK;
        // SAFETY: the blocks are the arena's and nobody else's now.
        unsafe { std::ptr::write_bytes(at as *mut u8, 0, len) };
        Some(Upload(Kind::Low(at, len)))
    }

    pub(crate) fn start(&mut self) -> *mut u8 {
        match &mut self.0 {
            Kind::Low(at, _) => *at as *mut u8,
            Kind::Heap(block) => block.as_mut_ptr(),
        }
    }
}

impl Drop for Upload {
    fn drop(&mut self) {
        let Kind::Low(at, len) = self.0 else { return };
        let mut arenas = ARENAS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(arena) = arenas.iter_mut().find(|a| (a.at..a.at + a.taken.len() * BLOCK).contains(&at)) {
            let first = (at - arena.at) / BLOCK;
            arena.taken[first..first + len.max(1).div_ceil(BLOCK)].fill(false);
        }
    }
}

/// The block handed out that holds `address`: its start and bytes (whole
/// [`BLOCK`]s).
pub(crate) fn block(address: usize) -> Option<(usize, usize)> {
    let arenas = ARENAS.lock().unwrap_or_else(|e| e.into_inner());
    let arena = arenas.iter().find(|a| (a.at..a.at + a.taken.len() * BLOCK).contains(&address))?;
    let first = (address - arena.at) / BLOCK;
    let n = arena.taken[first..].iter().take_while(|t| **t).count();
    (n > 0).then_some((arena.at + first * BLOCK, n * BLOCK))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_lie_below_40_bits_and_are_used_again_zeroed() {
        let mut a = Upload::new(100).unwrap();
        let mut b = Upload::new(BLOCK + 1).unwrap();
        let (pa, pb) = (a.start(), b.start());
        assert!((pa as usize) >= 1 << 32 && (pb as usize) + 2 * BLOCK <= 1 << 40);
        assert!((pa as usize).is_multiple_of(BLOCK) && pa != pb);
        // SAFETY: 100 bytes were handed out.
        unsafe { pa.write_bytes(0xab, 100) };
        drop(a);
        // The lowest free place (another test may have taken it meanwhile;
        // zeroed either way).
        let mut c = Upload::new(100).unwrap();
        // SAFETY: as above.
        assert!(unsafe { std::slice::from_raw_parts(c.start(), 100) }.iter().all(|&x| x == 0));
        // More than an arena.
        let mut d = Upload::new(ARENA + 1).unwrap();
        // SAFETY: the bytes were handed out.
        unsafe { d.start().add(ARENA).write(1) };
        drop(b);
    }

    #[test]
    fn a_gap_is_blocks_side_by_side() {
        assert_eq!(gap(&[true, false, true, false, false, true], 1), Some(1));
        assert_eq!(gap(&[true, false, true, false, false, true], 2), Some(3));
        assert_eq!(gap(&[true, false, true, false, false, true], 3), None);
    }
}
