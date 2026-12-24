//! What drawing a peer's picture costs. Alone in its file: the peak read is the whole process's.

#![allow(clippy::expect_used)]

use piirit_shim::render_picture;

mod common;

const LEFT: (u8, u8, u8) = (200, 40, 40);

/// Most memory this process had at once, in MB.
fn most_memory() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").expect("read own status");
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .expect("the peak is listed");
    line.trim_end_matches("kB")
        .trim()
        .parse::<u64>()
        .expect("a number")
        / 1024
}

/// A profile picture's shape is its sender's choice: scaling it whole to cover the circle, then
/// cutting, made 230 MB of this one.
#[test]
fn a_very_narrow_picture_costs_no_more_than_its_circle() {
    let dir = std::env::temp_dir().join(format!("piirit-picture-memory-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a temporary directory");
    let file = dir.join("narrow.bmp");
    std::fs::write(&file, common::bmp(1, 4000, |_, _| LEFT)).expect("write the test picture");
    let office = common::a_zip(
        &dir,
        "Thumbnails/thumbnail.png",
        &common::bmp(1, 4000, |_, _| LEFT),
    );
    let before = most_memory();

    for (recipe, file) in [("face", &file), ("photo", &file), ("page", &office)] {
        let id = format!("{recipe}?file={}", file.display());
        let (pixels, width, height) = render_picture(&id, 120, 120).expect("a picture");
        assert_eq!((width, height), (120, 120), "{recipe} is not at its size");
        assert_eq!(
            pixels[60 * width + 60].to_be_bytes(),
            [255, LEFT.0, LEFT.1, LEFT.2],
            "{recipe} is not drawn from its picture"
        );
        let corner = if recipe == "face" { 0 } else { 255 };
        assert_eq!(pixels[0].to_be_bytes()[0], corner, "{recipe}'s corner");
    }
    let grown = most_memory() - before;
    assert!(grown < 50, "a narrow picture took {grown} MB");
}
