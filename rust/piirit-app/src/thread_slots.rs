//! Android's graphics libraries keep thread-locals where glibc starts ours (thread pointer +16).
//! Own libc's fixed words: +0 to +63 (bionic's `tls_defines.h`). Libraries' own: libhybris counts
//! from +0 up, no limit (`register_soinfo_tls`). Which of them write on Jolla Phone: not known.

/// Zero words where Android's lie. 126 = guess: all that phones' libraries need is not known.
const WORDS: usize = 126;

/// First in binary's thread-locals: nobody's data there. Not a gap by alignment: glibc fills one
/// with thread-locals of libstdc++, Qt. Checked: `scripts/check-thread-slots.sh`.
#[repr(C, align(16))]
struct Filler {
    /// Zero: text here, and Piirit did not start on Jolla Phone. Libraries read them too (guess).
    words: [u64; WORDS],
    /// What the check looks for. Not zero, else linker sorts filler behind what is not.
    mark: [u8; 16],
}

thread_local!(static FILLER: Filler = const {
    Filler { words: [0; WORDS], mark: *b"piirit-tls-start" }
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
        assert_eq!(words(), [0; WORDS]);
        assert_eq!(std::thread::spawn(words).join().unwrap(), [0; WORDS]);
    }
}
