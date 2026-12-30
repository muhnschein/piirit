//! Stickers and web pictures (WebP) come out as another decoder (libwebp) draws them.

#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

use piirit_video::{webp, webp_size};

/// 5 by 3, no loss: red, right two columns half see-through blue.
const LOSSLESS: &[u8] =
    b"RIFF\x22\x00\x00\x00WEBPVP8L\x15\x00\x00\x00/\x04\x80\x00\x10\x0f0(\x83\xfc\x8a\xff\xff\
    \x01\x06\x0fz\x10\xd1\xff\x00\x00";

/// 16 by 16, as photos are.
const LOSSY: &[u8] =
    b"RIFFZ\x00\x00\x00WEBPVP8 N\x00\x00\x00\xb0\x02\x00\x9d\x01*\x10\x00\x10\x00\x01@&%\xb0\
    \x02t\xb7\x00f\x00d\x80~\x80\x02\xdd\xac\xbc,\x00\xfe\xf2\xa4>\xba\xb6n\xc2\xff\xca\x8c\
    \xff\xf0@\xff\xbc\x99N\xfc\x7f\x0fW\xfc\x10?\xef&S\xbf\x1f\xff\xbcM\x7f\xf5\x8dP\x9d\xff\
    \xb8Z\x7f\xc1\x95@\xc0\x00";

/// 16 by 16, as stickers are: left half red, right half see-through.
const CUT_OUT: &[u8] =
    b"RIFFj\x00\x00\x00WEBPVP8X\x0a\x00\x00\x00\x10\x00\x00\x00\x0f\x00\x00\x0f\x00\x00ALPH\
    \x12\x00\x00\x00\x01\x0f0\xff\x11\x11B,\x98\xcc_\xba;\x83\x88\xfeG.VP8 2\x00\x00\x00\x90\
    \x01\x00\x9d\x01*\x10\x00\x10\x00\x01@&%\xa0\x02t\xba\x00\x03\x98\x00\xfe\xf5j\xff\xfdC[\
    \xff\x90c\xffl\x9f\xd8/\xf5C\xff\xdd\x93\xc6/\xfbd\xe90\x00\x00";

/// Two pictures, red then blue.
const ANIMATED: &[u8] =
    b"RIFF\xc4\x00\x00\x00WEBPVP8X\x0a\x00\x00\x00\x02\x00\x00\x00\x0f\x00\x00\x0f\x00\x00ANIM\
    \x06\x00\x00\x00\x00\x00\x00\x00\x00\x00ANMFJ\x00\x00\x00\x00\x00\x00\x00\x00\x00\x0f\
    \x00\x00\x0f\x00\x00d\x00\x00\x02VP8 2\x00\x00\x000\x01\x00\x9d\x01*\x10\x00\x10\x00\x01\
    @&%\xa0\x00\x03p\x00\xfe\xf2\xeb\x7f\xff\xf9\xb0?\xf6\xf3\xff\x04z\x01\xff\xff\xd2\xe0\
    \xff\xfe\x97\x07\xff\xf4\xb8?\xf4\xa4\x00\x00\x00ANMFF\x00\x00\x00\x00\x00\x00\x00\x00\
    \x00\x0f\x00\x00\x0f\x00\x00d\x00\x00\x00VP8 .\x00\x00\x004\x01\x00\x9d\x01*\x10\x00\x10\
    \x00\x00\x00&%\xa0\x00\x03p\x00\xfe\xfbU\xe3\xff\xffK\x83\xff\xfa\x5c\x1f\xff\xd2\xe0\
    \xff\xd2\xe0\xff\xfa\xd5\xe5W\xac\xab\xa0\x00";
/// Column and colour in the photo's middle line, by libwebp.
const PHOTO: [(usize, u32); 2] = [(0, 0xffcc_281b), (15, 0xff00_00ff)];

/// `data` drawn, one spare pixel a line.
fn drawn(data: &[u8]) -> Option<(Vec<u32>, usize)> {
    let (width, height) = webp_size(data)?;
    let stride = width + 1;
    let mut pixels = vec![0x1234_5678_u32; (stride * height) as usize];
    webp(data, &mut pixels, width, height, stride).then_some((pixels, stride as usize))
}

/// Every channel within what two decoders' rounding may differ.
fn near(found: u32, wanted: u32) -> bool {
    found
        .to_be_bytes()
        .iter()
        .zip(wanted.to_be_bytes())
        .all(|(found, wanted)| found.abs_diff(wanted) <= 4)
}

#[test]
fn a_picture_without_loss_keeps_every_pixel_and_its_alpha() {
    assert_eq!(webp_size(LOSSLESS), Some((5, 3)));
    let (pixels, stride) = drawn(LOSSLESS).unwrap();
    let line = [
        0xffc8_2814,
        0xffc8_2814,
        0xffc8_2814,
        0x8000_00ff,
        0x8000_00ff,
    ];
    for y in 0..3 {
        assert_eq!(pixels[y * stride..][..5], line);
    }
}

#[test]
fn a_photo_and_a_sticker_have_their_colours_and_see_through_parts() {
    assert_eq!(webp_size(LOSSY), Some((16, 16)));
    let (pixels, stride) = drawn(LOSSY).unwrap();
    for (x, wanted) in PHOTO {
        assert!(
            near(pixels[8 * stride + x], wanted),
            "{x}: {:08x}",
            pixels[8 * stride + x]
        );
    }

    assert_eq!(webp_size(CUT_OUT), Some((16, 16)));
    let (pixels, stride) = drawn(CUT_OUT).unwrap();
    assert!(
        near(pixels[8 * stride + 2], 0xffc8_2814),
        "{:08x}",
        pixels[8 * stride + 2]
    );
    assert_eq!(
        pixels[8 * stride + 12] >> 24,
        0,
        "right half not see-through"
    );
}

#[test]
fn what_cannot_be_drawn_is_refused() {
    // Moving ones: decoder has no still picture to give.
    assert_eq!(drawn(ANIMATED), None);
    assert_eq!(drawn(&LOSSY[..LOSSY.len() / 4]), None);
    assert_eq!(webp_size(&LOSSY[..29]), None);
    assert_eq!(
        webp_size(b"RIFF\0\0\0\0WAVEfmt \0\0\0\0\0\0\0\0\0\0\0\0\0\0"),
        None
    );

    let mut pixels = [0_u32; 16 * 16];
    // Not picture's size, or not room for it.
    assert!(!webp(LOSSY, &mut pixels, 8, 8, 8));
    assert!(!webp(LOSSY, &mut pixels, 16, 16, 17));
    assert!(!webp(LOSSY, &mut pixels, 16, 16, 15));
    assert!(webp(LOSSY, &mut pixels, 16, 16, 16));
}

/// Directory of EXIF entries that each point back at it: read to its end, N entries cost N³ steps.
fn endless_exif(entries: u16) -> Vec<u8> {
    let mut exif = b"II*\0\x08\0\0\0".to_vec();
    exif.extend(entries.to_le_bytes());
    for _ in 0..entries {
        // Tag "Exif IFD", one LONG: offset 8, the directory itself.
        exif.extend(0x8769_u16.to_le_bytes());
        exif.extend(4_u16.to_le_bytes());
        exif.extend(1_u32.to_le_bytes());
        exif.extend(8_u32.to_le_bytes());
    }
    exif.extend([0; 4]);
    exif
}

fn chunk(name: [u8; 4], bytes: &[u8]) -> Vec<u8> {
    let size = u32::try_from(bytes.len()).unwrap().to_le_bytes();
    [name.as_slice(), &size, bytes].concat()
}

#[test]
fn a_file_made_to_keep_the_decoder_busy_does_not() {
    let exif = endless_exif(5000);
    let hidden = chunk(*b"EXIF", &exif);
    // Plain, and inside a `VP8X` longer than FFmpeg reads.
    let head = CUT_OUT[20..30].to_vec();
    let long = [head.clone(), hidden.clone()].concat();
    let bodies = [
        [chunk(*b"VP8X", &head), hidden, CUT_OUT[30..].to_vec()].concat(),
        [chunk(*b"VP8X", &long), CUT_OUT[30..].to_vec()].concat(),
    ];
    let (done, waits) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for body in bodies {
            let size = u32::try_from(body.len() + 4).unwrap().to_le_bytes();
            let file = [b"RIFF", size.as_slice(), b"WEBP", &body].concat();
            assert_eq!(webp_size(&file), Some((16, 16)));
            done.send(drawn(&file).is_some()).unwrap();
        }
    });
    // Hours without the fix; milliseconds with it.
    let limit = std::time::Duration::from_secs(20);
    assert_eq!(waits.recv_timeout(limit), Ok(true), "plain EXIF");
    assert!(waits.recv_timeout(limit).is_ok(), "hidden EXIF");
}
