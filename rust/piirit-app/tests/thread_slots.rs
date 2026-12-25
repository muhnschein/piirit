//! Alignment of the built binary's thread-locals: src/thread_slots.rs.

/// Little-endian number of `bytes` bytes at `at`.
fn number(file: &[u8], at: usize, bytes: usize) -> usize {
    file[at..at + bytes]
        .iter()
        .rev()
        .fold(0, |sum, byte| sum << 8 | usize::from(*byte))
}

#[test]
fn thread_locals_start_past_the_words_android_owns() {
    const PT_TLS: usize = 7;
    let file = std::fs::read(env!("CARGO_BIN_EXE_harbour-piirit")).expect("the binary");
    assert_eq!(file[..5], *b"\x7fELF\x02", "not a 64-bit ELF file");
    // Elf64_Ehdr: e_phoff, e_phentsize, e_phnum. Elf64_Phdr: p_type, p_align.
    let (table, size, count) = (
        number(&file, 32, 8),
        number(&file, 54, 2),
        number(&file, 56, 2),
    );
    let align = (0..count)
        .map(|index| table + index * size)
        .find(|header| number(&file, *header, 4) == PT_TLS)
        .map(|header| number(&file, header + 48, 8));
    assert!(align >= Some(64), "{align:?}");
}
