//! glibc malloc, shared by all in process: Qt, tokio, whisper.cpp, Gecko (no allocator of its own).
//! By default a freed big block raises two limits: size from which blocks are mapped (to 32 MiB),
//! free memory each thread's arena may keep (to 64 MiB). Arenas then keep what calls, speech, web
//! pages freed, until exit (#493). First limit set by hand: both stay put.

/// Blocks from here on are mapped, so go back when freed. Below: arenas.
#[cfg(target_env = "gnu")]
const MAPPED_FROM: std::ffi::c_int = 1024 * 1024;

/// First in `main`: arenas keep what they took before.
#[allow(unsafe_code)]
pub fn pin_thresholds() {
    #[cfg(target_env = "gnu")]
    // SAFETY: plain ints; glibc takes its own lock.
    unsafe {
        ffi::mallopt(ffi::M_MMAP_THRESHOLD, MAPPED_FROM);
    }
}

#[cfg(target_env = "gnu")]
mod ffi {
    use std::ffi::c_int;

    /// `malloc.h`. Setting it also stops trim threshold (128 KiB) from moving.
    pub const M_MMAP_THRESHOLD: c_int = -3;

    extern "C" {
        pub fn mallopt(param: c_int, value: c_int) -> c_int;
    }
}

#[cfg(all(test, target_env = "gnu"))]
mod tests {
    use super::*;

    const MIB: usize = 1024 * 1024;

    /// `struct mallinfo`, over all arenas.
    #[repr(C)]
    struct MallInfo {
        /// Bytes arenas hold, in use or not.
        arena: i32,
        ordblks: i32,
        smblks: i32,
        hblks: i32,
        /// Bytes in mapped blocks.
        hblkhd: i32,
        rest: [i32; 5],
    }

    #[allow(unsafe_code)]
    fn malloc_state() -> MallInfo {
        extern "C" {
            fn mallinfo() -> MallInfo;
        }
        // SAFETY: no preconditions; struct as in malloc.h (ten ints).
        unsafe { mallinfo() }
    }

    fn block(bytes: usize) -> Vec<u8> {
        std::hint::black_box(vec![1; bytes])
    }

    fn mib(bytes: i32) -> usize {
        usize::try_from(bytes).unwrap_or(0) / MIB
    }

    /// What raises glibc's own limits: a big mapped block, freed.
    fn free_a_big_block() {
        drop(block(24 * MIB));
    }

    #[test]
    fn a_thread_gives_back_what_it_freed() {
        pin_thresholds();
        free_a_big_block();
        std::thread::spawn(|| {
            let before = mib(malloc_state().arena);
            let blocks: Vec<_> = (0..96).map(|_| block(MIB / 4)).collect();
            let held = mib(malloc_state().arena);
            assert!(held >= before + 20, "blocks did not come from an arena");
            drop(blocks);
            let kept = mib(malloc_state().arena).saturating_sub(before);
            assert!(kept <= 2, "the thread's arena kept {kept} MiB of 24 freed");
        })
        .join()
        .expect("the thread");
    }

    #[test]
    fn main_starts_with_it() {
        let main = include_str!("main.rs");
        let (_, body) = main.split_once("\nfn main() {").expect("fn main");
        assert!(body
            .trim_start()
            .starts_with("allocator::pin_thresholds();"));
    }

    #[test]
    fn big_blocks_stay_mapped_after_one_was_freed() {
        pin_thresholds();
        free_a_big_block();
        let before = mib(malloc_state().hblkhd);
        let big = block(8 * MIB);
        let mapped = mib(malloc_state().hblkhd);
        drop(big);
        assert!(
            mapped >= before + 8,
            "8 MiB came from an arena, not a mapping of their own"
        );
    }
}
