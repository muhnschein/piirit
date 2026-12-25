//! Where the built binary's thread-locals start: `src/thread_slots.rs`.

#[test]
fn nothing_of_ours_lies_on_androids_words() {
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scripts/check-thread-slots.sh"
    );
    let output = std::process::Command::new(script)
        .arg(env!("CARGO_BIN_EXE_harbour-piirit"))
        .output()
        .expect("check-thread-slots.sh");
    assert!(output.status.success(), "{output:?}");
}
