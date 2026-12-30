//! Loudness bars and length of a sound file, read by decoding it.

use std::path::Path;

/// Bars kept per sound; drawn ones are picked from these.
pub(crate) const BARS: usize = 100;
/// Highest level. Bar = one character, `'0'` (silent) up.
pub(crate) const LOUDEST: u8 = 63;
/// Loudness needs no more.
const RATE: u32 = 8000;
/// 10 ms.
const FRAME: usize = 80;
const _: () = assert!(FRAME == 80, "`Meter` divides by it");
/// Longer: header's length, no bars. Hour costs a slow phone about half a minute.
const LONGEST_MS: u64 = 3_600_000;
/// Peak below this (-60 dB) = silence, not noise blown up.
const SILENCE: f32 = 0.001;

/// What a bubble draws of a sound.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Shape {
    /// `BARS` characters, or empty: unreadable or too long.
    pub bars: String,
    /// Length; 0 unknown.
    pub ms: u32,
}

/// Decodes `path`; blocks, call from worker.
pub(crate) fn measure(path: &Path) -> Result<Shape, String> {
    let header = piirit_video::probe(path)?.duration_ms;
    if header > LONGEST_MS {
        return Ok(Shape {
            bars: String::new(),
            ms: u32::try_from(header).unwrap_or(0),
        });
    }
    let most = LONGEST_MS.saturating_mul(u64::from(RATE)) / 1000;
    let mut meter = Meter::default();
    piirit_video::sound_parts(path, RATE, most, |part| meter.hear(part))?;
    Ok(if meter.samples >= most {
        Shape::default()
    } else {
        meter.shape()
    })
}

/// Loudness per frame while decoding.
#[derive(Default)]
struct Meter {
    samples: u64,
    /// Mean square per whole frame.
    frames: Vec<f32>,
    /// Frame being filled: sum of squares, samples in it.
    sum: f32,
    filled: usize,
}

impl Meter {
    fn hear(&mut self, part: &[f32]) {
        self.samples = self
            .samples
            .saturating_add(u64::try_from(part.len()).unwrap_or(0));
        for sample in part {
            self.sum += sample * sample;
            self.filled = self.filled.saturating_add(1);
            if self.filled == FRAME {
                self.frames.push(self.sum / 80.0);
                self.sum = 0.0;
                self.filled = 0;
            }
        }
    }

    fn shape(mut self) -> Shape {
        if self.filled > 0 {
            self.frames.push(self.sum / 80.0);
        }
        Shape {
            bars: bars(&self.frames),
            ms: u32::try_from(
                self.samples
                    .saturating_mul(1000)
                    .div_euclid(u64::from(RATE)),
            )
            .unwrap_or(0),
        }
    }
}

/// `frames` (mean square each) as `BARS` levels, loudest at top.
fn bars(frames: &[f32]) -> String {
    let count = frames.len();
    let at = |bar: usize| bar.saturating_mul(count) / BARS;
    let loudness: Vec<f32> = (0..BARS)
        .filter_map(|bar| {
            let from = at(bar);
            // Under a second: fewer frames than bars, so one frame fills several.
            let to = at(bar.saturating_add(1)).max(from.saturating_add(1));
            let part = frames.get(from..to)?;
            // Mean per frame: samples per bar pass `u16` at 14 minutes.
            let frames = u16::try_from(part.len()).ok()?;
            Some((part.iter().sum::<f32>() / f32::from(frames)).sqrt())
        })
        .collect();
    let peak = loudness.iter().copied().fold(0.0_f32, f32::max);
    loudness
        .iter()
        .map(|loud| {
            let share = if peak > SILENCE { loud / peak } else { 0.0 };
            let level = (0..=LOUDEST)
                .rev()
                .find(|level| f32::from(*level) <= share * f32::from(LOUDEST))
                .unwrap_or(0);
            char::from(b'0'.saturating_add(level))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{bars, measure, Meter, Shape, BARS, FRAME, RATE};

    fn heard(samples: &[f32], part: usize) -> Shape {
        let mut meter = Meter::default();
        samples.chunks(part).for_each(|part| meter.hear(part));
        meter.shape()
    }

    #[test]
    fn a_loud_half_stands_over_a_quiet_one() {
        let samples: Vec<f32> = (0..16_000)
            .map(|at| if at < 8000 { 0.1 } else { 0.4 })
            .collect();
        let shape = heard(&samples, 333);
        assert_eq!(shape.ms, 2000);
        assert_eq!(shape.bars.len(), BARS);
        // A quarter as loud: level 15 of 63 = '?'; loudest 63 = 'o'.
        assert_eq!(shape.bars, "?".repeat(50) + &"o".repeat(50));
    }

    #[test]
    fn parts_as_decoded_change_nothing() {
        let samples: Vec<f32> = (0..9_137_u16)
            .map(|at| (f32::from(at) / 40.0).sin() * f32::from(at % 700) / 700.0)
            .collect();
        assert_eq!(heard(&samples, 1), heard(&samples, 4096));
    }

    #[test]
    fn a_short_sound_fills_every_bar() {
        for samples in [1, FRAME, 25 * FRAME, 101 * FRAME + 7] {
            let shape = heard(&vec![0.5; samples], 512);
            assert_eq!(shape.bars.len(), BARS, "{samples} samples");
            assert!(shape.bars.starts_with('o'), "{samples}: {}", shape.bars);
        }
    }

    #[test]
    fn the_longest_sound_fills_every_bar_too() {
        // An hour of frames, loud in its second half.
        let frames: Vec<f32> = (0..360_000_u32)
            .map(|at| if at < 180_000 { 0.0 } else { 1.0 })
            .collect();
        assert_eq!(bars(&frames), "0".repeat(50) + &"o".repeat(50));
    }

    #[test]
    fn silence_is_flat_and_nothing_is_nothing() {
        assert_eq!(heard(&vec![0.000_1; 8000], 100).bars, "0".repeat(BARS));
        assert_eq!(bars(&[]), "");
    }

    #[test]
    fn a_file_is_measured_at_its_own_length() {
        let dir = std::env::temp_dir().join(format!("piirit-shape-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let file = dir.join("tone.m4a");
        piirit_video::synth_tone(&file, 3, 44_100, 2, false).expect("write the tone");
        let shape = measure(&file).expect("measure the tone");
        assert!(shape.ms.abs_diff(3000) < 60, "{} ms", shape.ms);
        assert_eq!(shape.bars.len(), BARS);
        measure(&dir.join("missing.m4a")).expect_err("no file");
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(RATE as usize / FRAME, 100);
    }
}
