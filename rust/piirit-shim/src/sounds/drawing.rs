//! Waveform as one picture, `image://piirit/wave?bars=..&colour=..&bar=..&step=..`: an item per
//! bar made scrolling stutter on slow phones.

use crate::pictures::{pack, percent_decode, to_f64, Colour};

/// What `Waveform.qml` asks for.
struct Wave {
    /// 0..1 per kept bar; empty: flat line.
    levels: Vec<f64>,
    colour: Colour,
    alpha: f64,
    /// Bar's width, bar plus gap; pixels.
    bar: usize,
    step: usize,
}

impl Wave {
    fn parse(query: &str) -> Option<Self> {
        let get = |name: &str| {
            query
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .find(|(key, _)| *key == name)
                .and_then(|(_, value)| percent_decode(value))
        };
        let colour = get("colour")?;
        let wave = Self {
            levels: get("bars")?.bytes().map(level).collect::<Option<_>>()?,
            colour: Colour::parse(&colour)?,
            alpha: Colour::alpha(&colour)?,
            bar: get("bar")?.parse().ok()?,
            step: get("step")?.parse().ok()?,
        };
        (wave.bar > 0 && wave.step >= wave.bar).then_some(wave)
    }

    /// Loudest of the kept bars that drawn bar `index` of `count` stands for.
    fn loudest(&self, index: usize, count: usize) -> f64 {
        let kept = self.levels.len();
        let at = |index: usize| {
            index
                .saturating_mul(kept)
                .checked_div(count)
                .unwrap_or_default()
        };
        let from = at(index);
        let to = at(index.saturating_add(1)).max(from.saturating_add(1));
        self.levels
            .iter()
            .take(to)
            .skip(from)
            .copied()
            .fold(0.0, f64::max)
    }
}

/// `'0'` to `'o'` as `shape` writes them.
fn level(byte: u8) -> Option<f64> {
    let level = byte.checked_sub(b'0')?;
    (level <= super::shape::LOUDEST).then(|| f64::from(level) / f64::from(super::shape::LOUDEST))
}

/// Draws `query`'s waveform on clear `pixels`: straight ARGB32, `stride` per line. False: not
/// a waveform.
pub(crate) fn draw(query: &str, pixels: &mut [u32], width: usize, stride: usize) -> bool {
    let Some(wave) = Wave::parse(query) else {
        return false;
    };
    let (Some(height), Some(room)) = (
        pixels.len().checked_div(stride),
        width.checked_sub(wave.bar),
    ) else {
        return false;
    };
    let count = room
        .checked_div(wave.step)
        .unwrap_or_default()
        .saturating_add(1);
    let round = to_f64(wave.bar) / 2.0;
    let Colour { red, green, blue } = wave.colour;
    let ink = |covered: f64| pack([wave.alpha * covered, red, green, blue]);
    let solid = ink(1.0);
    // Half of each bar, less its round end.
    let straight: Vec<f64> = (0..count)
        .map(|index| {
            let half = (wave.loudest(index, count) * to_f64(height) / 2.0).round();
            (half - round).max(0.0)
        })
        .collect();
    for (y, line) in pixels.chunks_mut(stride).enumerate() {
        let from_middle = (to_f64(y) + 0.5 - to_f64(height) / 2.0).abs();
        for (bar, straight) in line
            .get_mut(..width)
            .unwrap_or_default()
            .chunks_mut(wave.step)
            .zip(&straight)
        {
            let down = from_middle - straight;
            if down > round {
                continue;
            }
            for (x, pixel) in bar.iter_mut().take(wave.bar).enumerate() {
                *pixel = if down > 0.0 {
                    let across = to_f64(x) + 0.5 - round;
                    ink((round - across.hypot(down) + 0.5).clamp(0.0, 1.0))
                } else {
                    solid
                };
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects)]

    use super::*;

    /// Height of each bar drawn, `width` by 40 pixels, bars 4 wide, 3 apart.
    fn heights(bars: &str, width: usize) -> Vec<usize> {
        let mut pixels = vec![0; width * 40];
        let query = format!("bars={bars}&colour=%23ff0000&bar=4&step=7");
        assert!(draw(&query, &mut pixels, width, width));
        let column = |x: usize| {
            (0..40)
                .filter(|y| pixels.get(y * width + x) > Some(&0x7fff_ffff))
                .count()
        };
        // Gaps are clear.
        assert!((0..width).filter(|x| x % 7 > 3).all(|x| column(x) == 0));
        (0..width)
            .filter(|x| x % 7 == 1)
            .filter(|x| x + 2 < width)
            .map(column)
            .collect()
    }

    #[test]
    fn a_bar_is_as_tall_as_its_sound_is_loud() {
        // `O` is 31 of 63.
        assert_eq!(heights("0Oo", 18), [4, 20, 40]);
        assert_eq!(heights("", 18), [4, 4, 4], "nothing known is not a line");
        // Last one that fits whole.
        assert_eq!(heights("o", 17), [40, 40]);
    }

    #[test]
    fn both_ends_are_sharp_at_any_loudness() {
        for level in '0'..='o' {
            let mut pixels = vec![0; 4 * 40];
            let query = format!("bars={level}&colour=%23ff0000&bar=4&step=4");
            assert!(draw(&query, &mut pixels, 4, 4));
            // Middle columns: solid but for the two tips.
            let faint = (0..40)
                .filter(|y| ![Some(&0), Some(&0xffff_0000)].contains(&pixels.get(y * 4 + 1)))
                .count();
            assert_eq!(faint, 2, "{level}");
        }
    }

    #[test]
    fn a_bar_stands_for_the_loudest_of_its_part() {
        assert_eq!(heights("00o0000o0000", 18), [40, 40, 4]);
        // Fewer kept than drawn: each shown, none skipped.
        assert_eq!(heights("0o", 32), [4, 4, 4, 40, 40]);
    }

    #[test]
    fn ends_are_round_and_colour_is_the_one_asked_for() {
        let mut pixels = vec![0; 4 * 12];
        assert!(draw(
            "bars=o&colour=%2366804020&bar=4&step=6",
            &mut pixels,
            4,
            4
        ));
        assert_eq!(pixels.get(5 * 4 + 1), Some(&0x6680_4020));
        let corner = pixels.first().map(|pixel| pixel >> 24);
        assert!(corner < Some(0x40), "square corner: {corner:?}");
    }

    #[test]
    fn what_is_no_waveform_draws_nothing() {
        for query in [
            "",
            "colour=%23ff0000&bar=4&step=7",
            "bars=0Oo&bar=4&step=7",
            "bars=0Oo&colour=red&bar=4&step=7",
            "bars=0 o&colour=%23ff0000&bar=4&step=7",
            "bars=0po&colour=%23ff0000&bar=4&step=7",
            "bars=0Oo&colour=%23ff0000&bar=0&step=7",
            "bars=0Oo&colour=%23ff0000&bar=4&step=3",
        ] {
            assert!(!draw(query, &mut [0; 400], 20, 20), "{query}");
        }
        // Narrower than a bar.
        assert!(!draw(
            "bars=o&colour=%23ff0000&bar=4&step=7",
            &mut [0; 40],
            2,
            2
        ));
    }
}
