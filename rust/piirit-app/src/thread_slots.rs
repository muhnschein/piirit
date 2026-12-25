//! Android's libc, under phone's graphics libraries, writes to its 8 words from thread pointer on
//! (bionic's `tls_defines.h`). glibc starts binary's thread-locals at the third.

/// Words 3 to 8, first in binary's thread-locals: nobody's data there. Not a gap by alignment:
/// glibc fills one with thread-locals of libstdc++, Qt. Checked: `scripts/check-thread-slots.sh`.
#[repr(align(16))]
struct Filler([u8; 48]);

thread_local!(static FILLER: Filler = const {
    Filler(*b"Android's words, see piirit-app/src/thread_slots")
});

/// Unused = never compiled in.
pub fn keep_filled() {
    FILLER.with(|filler| {
        std::hint::black_box(&filler.0);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_six_words_in_every_thread() {
        let bytes = || {
            keep_filled();
            FILLER.with(|filler| filler.0.len())
        };
        assert_eq!(bytes(), 6 * 8);
        assert_eq!(std::thread::spawn(bytes).join().unwrap(), 6 * 8);
    }
}
