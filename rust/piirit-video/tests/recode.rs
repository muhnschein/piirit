//! Phone video made smaller: same play and length, weighs what plan said.
//!
//! Clips from `piirit_video::synth`, like phone camera output (H.264 with
//! B-frames, AAC, display-matrix turn), not binary fixtures.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};

use piirit_video::{plan, probe, recode, synth, AudioCodec, Outcome, VideoCodec, BALANCED};

/// Test's own directory, removed after.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("piirit-video-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).expect("make the scratch directory");
        Self(dir)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

#[test]
fn a_clip_reads_back_as_it_was_made() {
    let scratch = Scratch::new("probe");
    let clip = scratch.file("clip.mp4");
    synth(&clip, (640, 360), 2, 4_000_000, 90, true).expect("make a clip");

    let probe = probe(&clip).expect("probe the clip");
    assert_eq!(probe.video_codec, VideoCodec::H264);
    assert_eq!((probe.width, probe.height), (640, 360));
    assert_eq!(probe.rotation, 90);
    assert_eq!(probe.audio_codec, AudioCodec::Aac);
    assert!((1900..=2200).contains(&probe.duration_ms), "{probe:?}");
    assert!(probe.video_bit_rate > 1_000_000, "{probe:?}");
}

#[test]
fn a_large_video_comes_out_smaller_and_plays_the_same_way() {
    let scratch = Scratch::new("recode");
    let clip = scratch.file("clip.mp4");
    let out = scratch.file("smaller.mp4");
    synth(&clip, (1280, 720), 3, 8_000_000, 270, true).expect("make a clip");
    let before = probe(&clip).expect("probe the clip");
    let bytes = std::fs::metadata(&clip).expect("measure the clip").len();

    // At relay's limit: balanced quality makes it smaller.
    let target = plan(&before, bytes, BALANCED, bytes).expect("worth recoding");
    // Under quality's own size and rate: scaling exercised too, result well under
    // clip.
    let target = piirit_video::Target {
        width: 640,
        height: 360,
        video_bit_rate: 1_500_000,
        ..target
    };
    let mut seen = Vec::new();
    let outcome = recode(&clip, &out, &target, |fraction| {
        seen.push(fraction);
        true
    })
    .expect("recode");
    assert_eq!(outcome, Outcome::Done);

    let after = probe(&out).expect("probe the result");
    assert_eq!(after.video_codec, VideoCodec::H264);
    assert_eq!((after.width, after.height), (640, 360));
    assert_eq!(after.rotation, 270, "the phone's turn is kept");
    assert_eq!(after.audio_codec, AudioCodec::Aac);
    assert!(
        after.duration_ms.abs_diff(before.duration_ms) < 200,
        "{before:?} -> {after:?}"
    );
    let smaller = std::fs::metadata(&out).expect("measure the result").len();
    assert!(smaller * 3 < bytes, "{bytes} -> {smaller}");
    // Within a quarter of plan.
    let planned = target.predicted_bytes();
    assert!(
        smaller.abs_diff(planned) * 4 < planned,
        "planned {planned}, made {smaller}"
    );

    // Progress only moves forward, ends at 1.0.
    assert!(seen.windows(2).all(|pair| pair[0] <= pair[1]), "{seen:?}");
    assert_eq!(seen.last().copied(), Some(1.0));
}

#[test]
fn a_cancel_stops_it() {
    let scratch = Scratch::new("cancel");
    let clip = scratch.file("clip.mp4");
    let out = scratch.file("smaller.mp4");
    synth(&clip, (640, 360), 3, 4_000_000, 0, false).expect("make a clip");
    let before = probe(&clip).expect("probe the clip");
    let bytes = std::fs::metadata(&clip).expect("measure the clip").len();
    let target = plan(&before, bytes, BALANCED, bytes).expect("worth recoding");

    let mut calls = 0;
    let outcome = recode(&clip, &out, &target, |fraction| {
        calls += 1;
        fraction < 0.3
    })
    .expect("recode");
    assert_eq!(outcome, Outcome::Cancelled);
    assert!(calls > 1, "asked more than once before it stopped");
}

#[test]
fn a_file_that_is_not_a_video_is_an_error_not_a_crash() {
    let scratch = Scratch::new("garbage");
    let junk = scratch.file("junk.mp4");
    std::fs::write(&junk, b"this is not a video at all").expect("write junk");
    probe(&junk).unwrap_err();
    probe(&scratch.file("missing.mp4")).unwrap_err();

    let target = piirit_video::Target {
        width: 640,
        height: 360,
        video_bit_rate: 500_000,
        audio_bit_rate: 0,
        duration_ms: 1000,
        copied_audio_bit_rate: 0,
    };
    let result = recode(&junk, &scratch.file("out.mp4"), &target, |_| true);
    assert!(result.is_err(), "{result:?}");
}

/// Where each box of `kind` starts (its length field).
fn boxes(file: &[u8], kind: [u8; 4]) -> Vec<usize> {
    (4..file.len().saturating_sub(4))
        .filter(|&at| file.get(at..at + 4) == Some(&kind[..]))
        .map(|at| at - 4)
        .collect()
}

fn number(file: &[u8], at: usize) -> usize {
    let bytes = file[at..at + 4].try_into().expect("four bytes");
    usize::try_from(u32::from_be_bytes(bytes)).expect("fits")
}

fn put(file: &mut [u8], at: usize, value: usize) {
    let value = u32::try_from(value).expect("fits");
    file[at..at + 4].copy_from_slice(&value.to_be_bytes());
}

/// `clip` with `count` samples claimed for each track, and its first track `tracks` times.
fn claiming(clip: &Path, count: usize, tracks: usize) -> Vec<u8> {
    let mut file = std::fs::read(clip).expect("read the clip");
    for at in boxes(&file, *b"stsz") {
        put(&mut file, at + 12, 1);
        put(&mut file, at + 16, count);
    }
    for at in boxes(&file, *b"stsc") {
        put(&mut file, at + 20, count);
    }
    let moov = boxes(&file, *b"moov")[0];
    let track = boxes(&file, *b"trak")[0];
    let track = track..track + number(&file, track);
    let copies = file[track.clone()].repeat(tracks - 1);
    let grown = number(&file, moov) + copies.len();
    put(&mut file, moov, grown);
    file.splice(track.end..track.end, copies);
    file
}

/// Header says how many samples there are, and opening believes it whatever the file weighs.
/// Every reader refuses, rather than taking the memory or going on with a file it saw as empty.
#[test]
fn a_file_that_claims_too_many_samples_is_refused_by_every_reader() {
    let scratch = Scratch::new("claims");
    let clip = scratch.file("clip.mp4");
    synth(&clip, (320, 240), 1, 500_000, 0, true).expect("make a clip");
    let claims = scratch.file("claims.mp4");
    std::fs::write(&claims, claiming(&clip, 10_000_000, 1)).expect("write the file");
    let target = piirit_video::Target {
        width: 320,
        height: 240,
        video_bit_rate: 200_000,
        audio_bit_rate: 0,
        duration_ms: 1000,
        copied_audio_bit_rate: 0,
    };

    let refused = [
        probe(&claims).unwrap_err(),
        piirit_video::sound(&claims, 16_000, 16_000).unwrap_err(),
        recode(&claims, &scratch.file("out.mp4"), &target, |_| true).unwrap_err(),
    ];
    assert_eq!(
        refused, ["open: Cannot allocate memory"; 3],
        "opened, then failed on what it read"
    );

    // The next file is read as ever.
    probe(&clip).expect("probe the clip");
    let heard = piirit_video::sound(&clip, 16_000, 160_000).expect("hear the clip");
    assert!(heard.len() > 8_000, "{} samples", heard.len());
}

/// Hours of recording open; the limit is on all tracks together.
#[test]
fn a_track_of_a_million_samples_opens_and_ten_of_them_do_not() {
    let scratch = Scratch::new("tracks");
    let clip = scratch.file("clip.mp4");
    synth(&clip, (320, 240), 1, 500_000, 0, false).expect("make a clip");
    let long = scratch.file("long.mp4");
    std::fs::write(&long, claiming(&clip, 1_000_000, 1)).expect("write the file");
    let many = scratch.file("many.mp4");
    std::fs::write(&many, claiming(&clip, 1_000_000, 10)).expect("write the file");

    let probe_long = probe(&long).expect("a long recording opens");
    assert_eq!((probe_long.width, probe_long.height), (320, 240));
    probe(&many).unwrap_err();
}
