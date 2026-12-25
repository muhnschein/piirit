//! Android's libc, under phone's graphics libraries, owns 8 words from thread pointer on (bionic's
//! `tls_defines.h`). glibc starts binary's thread-locals at the third: `chat.rs`'s list of open
//! chats sat there, was overwritten on Jolla Phone, app aborted at every chat ("already borrowed").

/// Words 3 to 8, first in binary's thread-locals: nobody's data there. Not a gap by alignment:
/// glibc fills one with thread-locals of libstdc++, Qt. Checked: `scripts/check-thread-slots.sh`.
#[repr(align(16))]
struct Filler([u8; 48]);

thread_local!(static FILLER: Filler = const {
    Filler(*b"Android's words, see piirit-app/src/thread_slots")
});

/// Uses it, else linker drops it.
pub fn keep_filled() {
    FILLER.with(|filler| {
        std::hint::black_box(&filler.0);
    });
}
