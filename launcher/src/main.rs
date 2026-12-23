//! What an exported desktop game starts as. The exporter appends the compressed
//! engine and then the project's files to this program:
//!
//! ```text
//! launcher | engine | its length: u64 | WRAPPER_MAGIC
//!          | project | its length: u64 | PROJECT_MAGIC
//! ```
//!
//! The engine is unpacked once into the user's cache folder, and started with
//! NEOLOVE_LAUNCHER_PATH telling it where to find the project.
#![no_std]
#![no_main]
#![cfg_attr(windows, windows_subsystem = "windows")]

extern crate alloc;

use alloc::vec::Vec;
use core::alloc::{GlobalAlloc, Layout};
use lzma_rust2::filter::bcj::BcjReader;
use lzma_rust2::{LzmaReader, Read};

#[cfg_attr(unix, path = "unix.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod system;

const WRAPPER_MAGIC: &[u8; 16] = b"NEOLOVE_WRAPPED2";
const PROJECT_MAGIC: &[u8; 16] = b"NEOLOVE_EMBED_V1";
const TRAILER: u64 = 24;

type Result<T> = core::result::Result<T, &'static str>;

struct Allocator;

// C's allocator aligns to 16 bytes, which is more than anything here needs.
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.align() > 16 {
            return core::ptr::null_mut();
        }
        unsafe { libc::malloc(layout.size()).cast() }
    }

    unsafe fn dealloc(&self, memory: *mut u8, _: Layout) {
        unsafe { libc::free(memory.cast()) }
    }

    unsafe fn realloc(&self, memory: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if layout.align() > 16 {
            return core::ptr::null_mut();
        }
        unsafe { libc::realloc(memory.cast(), size).cast() }
    }
}

#[global_allocator]
static ALLOCATOR: Allocator = Allocator;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    system::report("the game's files are damaged");
    unsafe { libc::abort() }
}

/// Reads the block that ends at `end`, and returns it with where it starts.
fn trailer(file: &system::File, end: u64, magic: &[u8; 16]) -> Result<(u64, u64)> {
    const DAMAGED: &str = "the game's files are damaged or incomplete";
    let start = end.checked_sub(TRAILER).ok_or(DAMAGED)?;
    let mut bytes = [0; TRAILER as usize];
    file.read_at(start, &mut bytes)?;
    let (length, found) = bytes.split_at(8);
    let length = u64::from_le_bytes(length.try_into().map_err(|_| DAMAGED)?);
    if found != magic {
        return Err(DAMAGED);
    }
    Ok((start.checked_sub(length).ok_or(DAMAGED)?, length))
}

fn compressed_engine(file: &system::File) -> Result<Vec<u8>> {
    let (project, _) = trailer(file, file.length()?, PROJECT_MAGIC)?;
    let (engine, length) = trailer(file, project, WRAPPER_MAGIC)?;
    let mut compressed = Vec::new();
    compressed
        .try_reserve_exact(length as usize)
        .map_err(|_| "there is not enough memory")?;
    compressed.resize(length as usize, 0);
    file.read_at(engine, &mut compressed)?;
    Ok(compressed)
}

/// The engine's file name in the cache, which changes with its contents.
fn cache_name(compressed: &[u8]) -> [u8; 32] {
    let mut hash = 1469598103934665603u64;
    for byte in compressed {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(1099511628211);
    }
    let mut name = *b"neolove_runtime_0000000000000000";
    for (index, digit) in name[16..].iter_mut().enumerate() {
        *digit = b"0123456789abcdef"[(hash >> (60 - index * 4)) as usize & 15];
    }
    name
}

/// Decompresses the engine, a piece at a time, into `write`.
fn unpack(compressed: &[u8], mut write: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
    const DAMAGED: &str = "the game's engine is damaged";
    // The size of the original is part of the header.
    let size = compressed
        .get(5..13)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(DAMAGED)?;
    let mut left = u64::from_le_bytes(size);
    let decoder = LzmaReader::new_mem_limit(compressed, u32::MAX, None).map_err(|_| DAMAGED)?;
    // The exporter stores jump targets as absolute addresses, because those
    // repeat and so compress better. This turns them back.
    #[cfg(not(target_arch = "aarch64"))]
    let mut decoder = BcjReader::new_x86(decoder, 0);
    #[cfg(target_arch = "aarch64")]
    let mut decoder = BcjReader::new_arm64(decoder, 0);
    let mut buffer = alloc::vec![0; 1 << 16];
    while left > 0 {
        let read = decoder.read(&mut buffer).map_err(|_| DAMAGED)?;
        if read == 0 || read as u64 > left {
            return Err(DAMAGED);
        }
        write(&buffer[..read])?;
        left -= read as u64;
    }
    Ok(())
}

fn run() -> Result<i32> {
    let launcher = system::launcher_path()?;
    let file = system::File::open(&launcher)?;
    let compressed = compressed_engine(&file)?;
    drop(file);
    let engine = system::cached(&cache_name(&compressed), |write| unpack(&compressed, write))?;
    drop(compressed);
    system::start(&engine, &launcher)
}

fn main() -> i32 {
    run().unwrap_or_else(|error| {
        system::report(error);
        1
    })
}
