//! Picture as app image provider makes it (`src/pictures.rs`), via same C++ as QML.
//!
//! Shader work moved here: avatar circle, grey, tint, cover fade, intro ink, call blur.
//! Reason: on Sailfish Qt 5.6 a `ShaderEffect` can be drawn with another's program
//! (`qml_avatar_shaders.rs`). This keeps those looks as they were.
//!
//! Made opaque: transparent corner means provider cut it.

#![allow(
    clippy::expect_used,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::path::{Path, PathBuf};

use piirit_shim::render_picture;

mod common;

/// Test picture colours: left half, right half.
const LEFT: (u8, u8, u8) = (200, 40, 40);
const RIGHT: (u8, u8, u8) = (40, 160, 60);

/// Output as `(a, r, g, b)` rows, plus width and height.
type Made = (Vec<(u8, u8, u8, u8)>, usize, usize);

/// Own dir per test: parallel tests share no picture.
fn a_dir(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("piirit-pictures-{}-{test}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a temporary directory");
    dir
}

/// Wide opaque picture.
fn a_picture(dir: &Path) -> PathBuf {
    a_picture_of(dir, 40, 30)
}

fn a_picture_of(dir: &Path, width: usize, height: usize) -> PathBuf {
    let bytes = common::bmp(
        width,
        height,
        |x, _| if x < width / 2 { LEFT } else { RIGHT },
    );
    let path = dir.join("picture.bmp");
    std::fs::write(&path, bytes).expect("write the test picture");
    path
}

/// Provider output for `recipe` from `file`.
fn made(recipe: &str, file: &Path, size: i32) -> Made {
    made_from(&format!("{recipe}?file={}", file.display()), size)
}

fn made_from(id: &str, size: i32) -> Made {
    let (pixels, width, height) =
        render_picture(id, size, size).unwrap_or_else(|| panic!("nothing made for {id}"));
    let pixels = pixels
        .into_iter()
        .map(|argb| {
            let [a, r, g, b] = argb.to_be_bytes();
            (a, r, g, b)
        })
        .collect();
    (pixels, width, height)
}

fn at(pixels: &[(u8, u8, u8, u8)], width: usize, x: usize, y: usize) -> (u8, u8, u8, u8) {
    pixels[y * width + x]
}

#[test]
fn a_face_is_the_middle_of_its_picture_cut_to_a_circle_at_its_size() {
    let file = a_picture(&a_dir("circle"));
    let (pixels, width, height) = made("face", &file, 24);

    assert_eq!((width, height), (24, 24), "a face is not made at its size");
    for (x, y) in [(0, 0), (23, 0), (0, 23), (23, 23), (2, 2)] {
        assert_eq!(
            at(&pixels, width, x, y).0,
            0,
            "the face's corner ({x}, {y}) is drawn: it is square, not a circle"
        );
    }
    for (x, y) in [(12, 12), (12, 1), (1, 12), (12, 22), (22, 12)] {
        assert_eq!(
            at(&pixels, width, x, y).0,
            255,
            "the face is not whole at ({x}, {y}), inside its circle"
        );
    }
    // Middle of picture, long side cropped: circle's left is picture's left half.
    let (_, r, g, b) = at(&pixels, width, 3, 12);
    assert_eq!((r, g, b), LEFT, "the face's left is not the picture's");
    let (_, r, g, b) = at(&pixels, width, 20, 12);
    assert_eq!((r, g, b), RIGHT, "the face's right is not the picture's");
}

/// Picture much larger than face (gallery photo for group): read no larger than face
/// needs, cut same way: its middle, at face size.
#[test]
fn a_face_from_a_large_picture_is_still_its_middle_at_its_size() {
    let file = a_picture_of(&a_dir("large"), 400, 300);
    let (pixels, width, height) = made("face", &file, 24);

    assert_eq!((width, height), (24, 24), "a face is not made at its size");
    assert_eq!(at(&pixels, width, 0, 0).0, 0, "the face is not a circle");
    let (_, r, g, b) = at(&pixels, width, 3, 12);
    assert_eq!((r, g, b), LEFT, "the face's left is not the picture's");
    let (_, r, g, b) = at(&pixels, width, 20, 12);
    assert_eq!((r, g, b), RIGHT, "the face's right is not the picture's");
}

#[test]
fn a_face_drawn_without_its_colours_is_grey_and_a_lit_one_goes_through_the_tint() {
    let file = a_picture(&a_dir("colours"));

    let (grey, width, _) = made_from(&format!("face?file={}&grey=1", file.display()), 24);
    for x in [3, 20] {
        let (_, r, g, b) = at(&grey, width, x, 12);
        assert!(
            r == g && g == b,
            "a face drawn without its colours still has them: ({r}, {g}, {b})"
        );
    }

    // Three quarters from grey toward stub highlight: blue above red like highlight; no
    // channel at picture's own.
    let (lit, width, _) = made_from(
        &format!("face?file={}&tint=%2380c0ff&strength=0.75", file.display()),
        24,
    );
    let (_, r, g, b) = at(&lit, width, 3, 12);
    assert!(
        b > g && g > r,
        "a lit face is not drawn through the highlight: ({r}, {g}, {b})"
    );
    assert_ne!((r, g, b), LEFT, "a lit face is drawn in its own colours");
}

#[test]
fn a_fading_face_is_whole_above_the_fade_and_gone_at_its_foot() {
    let file = a_picture(&a_dir("fade"));
    let (pixels, width, _) = made_from(&format!("face?file={}&from=0.5&to=1", file.display()), 24);

    assert_eq!(
        at(&pixels, width, 12, 4).0,
        255,
        "the face fades above the band"
    );
    let middle = at(&pixels, width, 12, 17).0;
    assert!(
        middle > 0 && middle < 255,
        "the face does not fade inside the band: {middle}"
    );
    assert!(
        at(&pixels, width, 12, 23).0 <= 2,
        "the face's foot is still drawn where the fade has ended"
    );
}

#[test]
fn a_picture_that_is_not_there_is_nothing_rather_than_a_crash() {
    assert!(
        render_picture("face?file=/no/such/picture.png", 24, 24).is_none(),
        "a face was made of a file that is not there"
    );
    assert!(
        render_picture("teapot?file=/no/such/picture.png", 24, 24).is_none(),
        "a picture was made of a kind there is none of"
    );
}

/// Core stores a profile picture without looking: only plain pictures are drawn, of a size a
/// phone can hold. Own art (emoji, icons) stays SVG.
#[test]
fn a_picture_from_someone_else_is_a_plain_one_of_a_sane_size_or_none() {
    let dir = a_dir("theirs");
    let drawing = b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 36 36\">\
                    <rect fill=\"#ffcc4d\" width=\"36\" height=\"36\"/></svg>";
    // As core stores bytes it does not know: no ending.
    let vector = dir.join("vector");
    std::fs::write(&vector, drawing).expect("write the drawing");
    let office = common::a_zip(&dir, "Thumbnails/thumbnail.png", drawing);

    // One bit a pixel, 3 MB on disk as a hole.
    let huge = dir.join("huge.bmp");
    let mut header = common::bmp(4800, 0, |_, _| LEFT);
    header[22..26].copy_from_slice(&4800_u32.to_le_bytes());
    header[28] = 1;
    header[10..14].copy_from_slice(&62_u32.to_le_bytes());
    header.extend([0, 0, 0, 0, 255, 255, 255, 0]);
    std::fs::write(&huge, header).expect("write the large picture");
    std::fs::OpenOptions::new()
        .write(true)
        .open(&huge)
        .and_then(|file| file.set_len(62 + 600 * 4800))
        .expect("make it as long as it says");

    for (recipe, file) in [
        ("face", &vector),
        ("blur", &vector),
        ("photo", &vector),
        ("page", &office),
        ("face", &huge),
        ("blur", &huge),
        ("photo", &huge),
    ] {
        let id = format!("{recipe}?file={}", file.display());
        assert!(
            render_picture(&id, 24, 24).is_none(),
            "{recipe} was drawn from {}",
            file.display()
        );
    }
    // Reader's own photo, picked for a new group, may be larger.
    let picked = format!("face?file={}&own=1", huge.display());
    assert!(
        render_picture(&picked, 24, 24).is_some(),
        "a large photo of one's own is not drawn"
    );
    // The drawing itself is fine: as app's own, it is drawn.
    let own = format!("emoji?file={}", vector.display());
    assert!(
        render_picture(&own, 24, 24).is_some(),
        "the drawing is broken, so the above says nothing"
    );
}

#[test]
fn a_call_backdrop_is_small_and_soft() {
    // Larger than size backdrop is blurred at: softness read is blur's, not scaling's.
    let file = a_picture_of(&a_dir("blur"), 400, 300);
    let (pixels, width, height) = made("blur", &file, -1);

    assert!(
        width <= 64 && height <= 64 && width > 0,
        "the backdrop is blurred at {width} by {height}, not small"
    );
    // Few px either side of halves' meeting: each side has some of other.
    let middle = width / 2;
    let (_, left, _, _) = at(&pixels, width, middle - 3, height / 2);
    let (_, right, _, _) = at(&pixels, width, middle + 3, height / 2);
    assert!(
        left < LEFT.0 && right > RIGHT.0,
        "the backdrop's halves meet hard, so it is not blurred: {left}, {right}"
    );
}

#[test]
fn an_introduction_drawing_is_inked_where_it_is_drawn_and_clear_elsewhere() {
    let art = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../qml/art/intro-lock.png")
        .canonicalize()
        .expect("the committed art is there");
    let (pixels, _, _) = made_from(
        &format!(
            "ink?file={}&ink=%23ff0000&lit=%230000ff&inkStrength=1&litStrength=1",
            art.display()
        ),
        96,
    );

    let drawn: Vec<_> = pixels.iter().filter(|pixel| pixel.0 > 200).collect();
    assert!(!drawn.is_empty(), "nothing of the drawing is inked");
    assert!(
        pixels.iter().any(|pixel| pixel.0 == 0),
        "the drawing has no clear ground: it is a square of ink"
    );
    assert!(
        drawn
            .iter()
            .all(|&&(_, r, g, b)| g == 0 && (r > 0 || b > 0)),
        "the drawing is inked in a colour it was not given"
    );
}

#[test]
fn an_emoji_drawn_above_its_natural_size_stays_sharp() {
    // As shipped Twemoji: 36 px viewBox. Left half filled: edge on x = 18.
    let file = a_dir("sharp").join("half.svg");
    std::fs::write(
        &file,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 36 36\">\
         <rect fill=\"#ffcc4d\" width=\"18\" height=\"36\"/></svg>",
    )
    .expect("write the test picture");
    let (pixels, width, height) = made("emoji", &file, 144);

    assert_eq!(
        (width, height),
        (144, 144),
        "an emoji is not made at its size"
    );
    let soft = (0..width)
        .filter(|&x| (1..255).contains(&at(&pixels, width, x, 72).0))
        .count();
    assert!(
        soft <= 2,
        "an emoji drawn at 4x was blown up from its 36 px picture, edge {soft} px soft"
    );
}

/// Line drawing in SVG that says it is small (24 px) still drawn sharp at 96 px, not blown up:
/// settings icons were blurred so on the phone.
#[test]
fn a_vector_drawing_inked_above_its_stated_size_stays_sharp() {
    let file = a_dir("ink-sharp").join("half.svg");
    std::fs::write(
        &file,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\">\
         <rect width=\"24\" height=\"24\" fill=\"#000000\"/>\
         <rect fill=\"#ff0000\" width=\"12\" height=\"24\"/></svg>",
    )
    .expect("write the test picture");
    let (pixels, width, height) = made_from(
        &format!(
            "ink?file={}&ink=%23ffffff&lit=%23ffffff&inkStrength=1&litStrength=1",
            file.display()
        ),
        96,
    );

    assert_eq!(
        (width, height),
        (96, 96),
        "the drawing is not made at its size"
    );
    let soft = (0..width)
        .filter(|&x| (1..255).contains(&at(&pixels, width, x, 48).0))
        .count();
    assert!(
        soft <= 2,
        "a drawing inked at 4x was blown up from its 24 px size, edge {soft} px soft"
    );
}

/// Own icons (`SettingsPage`, message menu): line drawings inked like theme icons, at the size drawn.
#[test]
fn an_own_icon_is_inked_at_its_size_with_soft_edges_on_clear_ground() {
    for name in [
        "settings/flask",
        "settings/quick-actions",
        "menu/bookmark",
        "menu/bookmark-on",
        "menu/pin",
        "menu/pin-on",
    ] {
        let art = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../../qml/art/{name}.svg"))
            .canonicalize()
            .expect("the committed icon is there");
        let (pixels, width, height) = made_from(
            &format!(
                "ink?file={}&ink=%23336699&lit=%23336699&inkStrength=1&litStrength=1",
                art.display()
            ),
            96,
        );

        assert_eq!((width, height), (96, 96), "{name} is not made at its size");
        assert_eq!(
            at(&pixels, width, 0, 0).0,
            0,
            "{name} has no clear ground: it is a square of ink"
        );
        let lines: Vec<_> = pixels.iter().filter(|pixel| pixel.0 > 200).collect();
        assert!(!lines.is_empty(), "nothing of {name} is inked");
        assert!(
            lines
                .iter()
                .all(|&&(_, r, g, b)| (r, g, b) == (0x33, 0x66, 0x99)),
            "{name} is inked in a colour it was not given"
        );
        // Drawn on black, red share is coverage: lines fade at their edges, not cut hard.
        assert!(
            pixels.iter().any(|pixel| (40..200).contains(&pixel.0)),
            "{name}'s lines have hard edges"
        );
    }
}

/// Video call icon: empty camera, lens at 0.6 of body, as `icon-m-call`'s two tones.
#[test]
fn the_video_call_icon_is_an_outline_in_the_call_icons_two_tones() {
    let art = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../qml/art/video-call.svg")
        .canonicalize()
        .expect("the committed icon is there");
    // Two pixels per unit of its 64 grid.
    let (pixels, width, height) = made_from(
        &format!(
            "ink?file={}&ink=%23336699&lit=%23336699&inkStrength=1&litStrength=1",
            art.display()
        ),
        128,
    );
    assert_eq!((width, height), (128, 128), "not made at its size");
    for (name, x, y, strength) in [
        ("ground", 1, 1, 0),
        ("body's left edge", 9, 32, 255),
        ("body's top edge", 23, 19, 255),
        ("body's right edge", 37, 24, 255),
        ("inside of the body", 23, 32, 0),
        ("lens's right edge", 55, 32, 153),
        ("inside of the lens", 47, 32, 0),
    ] {
        assert_eq!(at(&pixels, width, x * 2, y * 2).0, strength, "{name}");
    }
}

/// About page's app icon: outline at full strength, bubble paler, dots clear, all one colour.
#[test]
fn the_app_icon_is_an_outline_round_a_paler_bubble_with_clear_dots() {
    let art = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../qml/art/piirit.svg")
        .canonicalize()
        .expect("the committed icon is there");
    // Four pixels per unit of its 80 grid.
    let (pixels, width, height) = made_from(
        &format!(
            "ink?file={}&ink=%23336699&lit=%2300ff00&inkStrength=1&litStrength=1",
            art.display()
        ),
        320,
    );
    assert_eq!((width, height), (320, 320), "not made at its size");

    let alpha = |x: usize, y: usize| at(&pixels, width, x * 4, y * 4).0;
    for (name, x, y) in [
        ("ground outside", 2, 2),
        ("gap between outline and bubble", 40, 15),
        ("left dot", 29, 39),
        ("middle dot", 40, 39),
        ("right dot", 51, 39),
    ] {
        assert_eq!(alpha(x, y), 0, "{name} is not clear");
    }
    for (name, x, y) in [
        ("top", 40, 11),
        ("right", 69, 40),
        ("left", 11, 55),
        ("foot", 25, 69),
    ] {
        assert!(
            alpha(x, y) > 250,
            "{name} of the outline is not inked whole"
        );
    }
    for (name, x, y) in [("bubble", 40, 28), ("its tail", 20, 62)] {
        assert_eq!(alpha(x, y), 153, "{name} is not inked at 60 %");
    }
    assert!(
        pixels
            .iter()
            .filter(|pixel| pixel.0 > 100)
            .all(|&(_, r, g, b)| (r, g, b) == (0x33, 0x66, 0x99)),
        "the icon is inked in a colour it was not given"
    );
    // Across outline's right side: line fades at its edges only if drawn on black.
    assert!(
        (270..282).any(|x| (40..200).contains(&at(&pixels, width, x, 160).0)),
        "the outline has hard edges"
    );
}

/// Tall page, top red, rest green: tile must show the top.
fn a_page() -> Vec<u8> {
    common::bmp(20, 60, |_, y| if y < 30 { LEFT } else { RIGHT })
}

#[test]
fn an_office_file_is_drawn_as_the_top_of_the_page_stored_in_it() {
    let dir = a_dir("page");
    let file = common::a_zip(&dir, "Thumbnails/thumbnail.png", &a_page());
    let (pixels, width, height) = made("page", &file, 40);

    assert_eq!((width, height), (40, 40), "a page is not made at its size");
    for (x, y) in [(0, 0), (39, 0), (20, 20), (0, 39), (39, 39)] {
        assert_eq!(
            at(&pixels, width, x, y),
            (255, LEFT.0, LEFT.1, LEFT.2),
            "the tile at ({x}, {y}) is not the page's top, whole and uncut"
        );
    }
    // As `file:` URL with encoded name, as QML asks.
    let (pixels, width, _) = made_from(
        &format!(
            "page?file=file%3A%2F%2F{}",
            file.display().to_string().replace('/', "%2F")
        ),
        40,
    );
    assert_eq!(
        at(&pixels, width, 20, 20).1,
        LEFT.0,
        "a file URL is not read"
    );
}

#[test]
fn an_office_file_without_a_stored_page_or_a_plain_picture_is_no_page() {
    let dir = a_dir("no-page");
    let file = common::a_zip(&dir, "content.xml", &a_page());
    assert!(
        render_picture(&format!("page?file={}", file.display()), 40, 40).is_none(),
        "a page was drawn from an office file that stores none"
    );
    let undrawable = common::a_zip(&dir, "Thumbnails/thumbnail.png", b"not a picture");
    assert!(
        render_picture(&format!("page?file={}", undrawable.display()), 40, 40).is_none(),
        "a page was drawn from bytes that are no picture"
    );
    // Picture itself is no office file: `page` reads inside zips only.
    let picture = a_picture(&dir);
    assert!(
        render_picture(&format!("page?file={}", picture.display()), 40, 40).is_none(),
        "a plain picture was drawn as an office file's page"
    );
}

#[test]
fn a_waveform_is_drawn_without_a_file() {
    let wave = "wave?bars=0Oo&colour=%23ff0000&bar=4&step=7";
    let (pixels, width, height) = render_picture(wave, 18, 40).expect("a waveform");
    assert_eq!((width, height), (18, 40));
    assert_eq!(pixels.get(20 * 18 + 15), Some(&0xffff_0000));
    assert_eq!(pixels.get(20 * 18 + 12), Some(&0), "a gap is not clear");
    assert!(render_picture("wave?bars=0Oo", 18, 40).is_none());
    // Item without a size, or none a phone has.
    for (width, height) in [(0, 40), (18, 0), (5000, 40), (18, 2000)] {
        assert!(render_picture(wave, width, height).is_none());
    }
}
