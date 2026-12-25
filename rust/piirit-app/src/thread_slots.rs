//! Android's libc, under phone's graphics libraries, owns 8 words from thread pointer on (bionic's
//! `tls_defines.h`). glibc starts binary's thread-locals at the third: `chat.rs`'s list of open
//! chats sat there, was overwritten on Jolla Phone, app aborted at every chat ("already borrowed").

/// Aligned as bionic wants thread-locals of its own executables: whole block starts past the words.
#[repr(align(64))]
struct Past(u8);

thread_local!(static PAST: Past = const { Past(0) });

/// Uses it, else linker drops it and alignment with it. Checked: tests/thread_slots.rs, spec.
pub fn stay_clear() {
    PAST.with(|past| {
        std::hint::black_box(&past.0);
    });
}
