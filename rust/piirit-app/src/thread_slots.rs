//! Android's libc, under phone's graphics libraries, keeps its 8 words from thread pointer on
//! (bionic's `tls_defines.h`). glibc starts binary's thread-locals at the third.

/// First in binary's thread-locals: nobody's data on those words. Not a gap by alignment: glibc
/// fills one with thread-locals of libstdc++, Qt. Checked: `scripts/check-thread-slots.sh`.
#[repr(C, align(16))]
struct Filler {
    /// Words 3 to 8. Zero: libraries read them too, take anything else for an address.
    words: [u64; 6],
    /// What the check looks for. Not zero, else linker sorts filler behind what is not.
    mark: [u8; 16],
}

thread_local!(static FILLER: Filler = const {
    Filler { words: [0; 6], mark: *b"piirit-tls-start" }
});

/// Unused = never compiled in.
pub fn keep_filled() {
    FILLER.with(|filler| {
        std::hint::black_box((&filler.words, &filler.mark));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_zero_in_every_thread() {
        let words = || {
            keep_filled();
            FILLER.with(|filler| filler.words)
        };
        assert_eq!(words(), [0; 6]);
        assert_eq!(std::thread::spawn(words).join().unwrap(), [0; 6]);
    }
}
