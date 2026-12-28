//! Which parts of a clip are decoded, one by one. Whisper hears at most 30 s at a time, makes
//! up words for a window of silence ("Thank you."), loses a word cut in two.
//!
//! Frames: 32 ms steps of speech detector.

use std::ops::Range;

use crate::SAMPLE_RATE;

/// Samples per detector frame (Silero at 16 kHz).
pub(crate) const FRAME: usize = 512;
/// Whisper's window: 30 s in samples; in whole frames.
const WINDOW: usize = 30 * SAMPLE_RATE as usize;
const WINDOW_FRAMES: usize = WINDOW / FRAME;

/// Silero's speech probability, some 32 ms over this = speech. Measured (FLEURS English
/// plus generated noise, Opus): noise at most 0.19, speech from 1.2 s at least 0.38.
const SPEECH_ABOVE: f32 = 0.3;
/// Once clip has speech: frames over this are never left out. Speech 30 dB down stays over it
/// here and there; noise, 0.5 s past speech, under (docs/BUILDING.md, "Voice to text").
const MAYBE_ABOVE: f32 = 0.1;
/// Shortest word: 0.2 s. Less past whisper's last phrase: that phrase's end.
const WORD: usize = 6;
/// Quiet this long = pause between words, not inside one: 0.3 s.
const PAUSE: usize = 10;
/// Kept around speech, for soft words beside it: 1 s. At most half of pause.
const MARGIN: usize = 32;
/// Pause before window's last 15 s: not cut at. Early cut = short window, whisper weak on those.
const LATE: usize = 469;
/// Nobody pauses: cut at quietest frame in window's last 5 s.
const SEARCH: usize = 156;

/// Samples `start..end`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Window {
    pub start: usize,
    pub end: usize,
}

/// What to decode.
#[derive(Debug, Default)]
pub(crate) struct Plan {
    /// In order, none over 30 s; empty = no speech.
    pub windows: Vec<Window>,
    /// Index of window with most speech: language is told there.
    pub clearest: usize,
    /// Probability per frame, second hearing in.
    pub speech: Vec<f32>,
}

/// Plan for clip with probability `speech` per frame. Clip of one window: whole. Longer: from
/// speech to speech, each ends at the last pause that fits. `listen`: detector afresh on these
/// frames alone.
pub(crate) fn plan(
    mut speech: Vec<f32>,
    samples: usize,
    listen: impl FnMut(Range<usize>) -> Vec<f32>,
) -> Plan {
    if !speech.iter().any(|&p| p > SPEECH_ABOVE) {
        return Plan::default();
    }
    listen_again(&mut speech, listen);
    if samples <= WINDOW {
        let whole = Window {
            start: 0,
            end: samples,
        };
        return Plan {
            windows: vec![whole],
            clearest: 0,
            speech,
        };
    }
    let windows = windows(&speech, samples);
    let mut clearest = (0, 0);
    for (index, window) in windows.iter().enumerate() {
        let heard = speech
            .iter()
            .take(window.end.div_ceil(FRAME))
            .skip(window.start / FRAME)
            .filter(|&&p| p > SPEECH_ABOVE)
            .count();
        if heard > clearest.1 {
            clearest = (index, heard);
        }
    }
    Plan {
        windows,
        clearest: clearest.0,
        speech,
    }
}

/// A word's worth of speech in `frames`: what whisper left of a window, worth decoding.
pub(crate) fn says_something(speech: &[f32], frames: Range<usize>) -> bool {
    let left = speech.iter().take(frames.end).skip(frames.start);
    left.filter(|&&p| p > SPEECH_ABOVE).count() >= WORD
}

/// Detector remembers: after loud speech it misses quieter speech it hears alone. So each gap
/// that would be left out is heard alone first; speech in it: its own probabilities count.
fn listen_again(speech: &mut [f32], mut listen: impl FnMut(Range<usize>) -> Vec<f32>) {
    let mut from = 0;
    while from < speech.len() {
        let quiet = speech
            .iter()
            .skip(from)
            .take_while(|&&p| p <= MAYBE_ABOVE)
            .count();
        let to = from.saturating_add(quiet);
        if quiet > MARGIN {
            let alone = listen(from..to);
            if alone.iter().any(|&p| p > SPEECH_ABOVE) {
                for (p, heard) in speech.iter_mut().skip(from).zip(alone).take(quiet) {
                    *p = p.max(heard);
                }
            }
        }
        from = to.saturating_add(1);
    }
}

fn windows(speech: &[f32], samples: usize) -> Vec<Window> {
    let next_speech = |from: usize| {
        let after = speech.iter().skip(from).position(|&p| p > MAYBE_ABOVE)?;
        Some(from.saturating_add(after))
    };
    let past_last = speech
        .iter()
        .rposition(|&p| p > MAYBE_ABOVE)
        .map_or(0, |last| last.saturating_add(1));
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(first) = next_speech(from) {
        let start = first.saturating_sub(MARGIN).max(from);
        let limit = start.saturating_add(WINDOW_FRAMES);
        let end = if past_last <= limit {
            past_last.saturating_add(MARGIN).min(limit)
        } else if let Some(pause) = last_pause(speech, first, limit) {
            let resumes = next_speech(pause).unwrap_or(limit);
            pause
                .saturating_add(MARGIN)
                .min(pause.saturating_add(resumes) / 2)
                .min(limit)
        } else {
            quietest(speech, limit.saturating_sub(SEARCH), limit)
        };
        found.push(Window {
            start: start.saturating_mul(FRAME),
            end: end.saturating_mul(FRAME).min(samples),
        });
        from = end;
    }
    found
}

/// First quiet frame of last pause in `from..to`, cut short by `to` or not; none if over
/// before the last [`LATE`] frames.
fn last_pause(speech: &[f32], from: usize, to: usize) -> Option<usize> {
    let late = to.saturating_sub(LATE);
    let mut quiet = 0_usize;
    let mut pause = None;
    for (frame, &p) in speech.iter().enumerate().take(to).skip(from) {
        if p > MAYBE_ABOVE {
            quiet = 0;
            continue;
        }
        quiet = quiet.saturating_add(1);
        if quiet >= PAUSE && frame >= late {
            pause = Some(frame.saturating_add(1).saturating_sub(quiet));
        }
    }
    pause
}

/// Least likely speech in `from..to`; last of equals.
fn quietest(speech: &[f32], from: usize, to: usize) -> usize {
    speech
        .iter()
        .enumerate()
        .take(to)
        .skip(from)
        .min_by(|(at, p), (other, q)| p.total_cmp(q).then(other.cmp(at)))
        .map_or(to, |(at, _)| at)
}

#[cfg(test)]
mod tests {
    use super::{Window, FRAME, WINDOW, WINDOW_FRAMES};

    /// Frames in `seconds`, whole ones.
    fn frames(seconds: f32) -> usize {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let frames = (seconds * 31.25).round() as usize;
        frames
    }

    /// `(seconds, probability)` in a row, one after the other.
    fn clip(parts: &[(f32, f32)]) -> Vec<f32> {
        parts
            .iter()
            .flat_map(|&(seconds, p)| vec![p; frames(seconds)])
            .collect()
    }

    /// Second hearing tells nothing new.
    fn windows(speech: &[f32], samples: usize) -> Vec<Window> {
        super::plan(speech.to_vec(), samples, |gap| vec![0.0; gap.len()]).windows
    }

    /// Windows in seconds, to 0.1.
    fn plan(speech: &[f32]) -> Vec<(f32, f32)> {
        #[allow(clippy::cast_precision_loss)]
        let seconds = |samples: usize| (samples as f32 / 1600.0).round() / 10.0;
        windows(speech, speech.len() * FRAME)
            .iter()
            .map(|window| (seconds(window.start), seconds(window.end)))
            .collect()
    }

    #[test]
    fn a_clip_without_speech_has_no_window() {
        // Loudest noise measured 0.19; cut-off itself: none.
        for p in [0.0, 0.19, 0.3, f32::NAN] {
            assert!(plan(&clip(&[(5.0, p)])).is_empty(), "{p}");
            assert!(plan(&clip(&[(50.0, p)])).is_empty(), "{p}");
        }
        assert_eq!(windows(&[], 0), Vec::<Window>::new());
        // One frame of quietest speech measured is enough.
        let mut speech = clip(&[(5.0, 0.0)]);
        speech[70] = 0.38;
        assert_eq!(plan(&speech), [(0.0, 5.0)]);
    }

    #[test]
    fn a_clip_of_one_window_is_decoded_whole() {
        assert_eq!(
            plan(&clip(&[(10.0, 0.0), (2.0, 0.9), (17.0, 0.0)])),
            [(0.0, 29.0)]
        );
        // Not in whole frames: to last sample.
        let speech = vec![0.9; WINDOW.div_ceil(FRAME)];
        assert_eq!(
            windows(&speech, WINDOW),
            [Window {
                start: 0,
                end: WINDOW
            }]
        );
    }

    #[test]
    fn silence_is_left_out() {
        // #595: 20 s of speech, then silence.
        assert_eq!(plan(&clip(&[(20.0, 0.9), (25.0, 0.0)])), [(0.0, 21.0)]);
        // 28 s, let go at 32 s: one window, not two.
        assert_eq!(plan(&clip(&[(28.0, 0.9), (4.0, 0.0)])), [(0.0, 29.0)]);
        // Last word just before 30 s: no window for silence after it.
        assert_eq!(plan(&clip(&[(29.5, 0.9), (15.5, 0.0)])), [(0.0, 30.0)]);
        // Before speech too.
        assert_eq!(
            plan(&clip(&[(35.0, 0.0), (5.0, 0.9), (0.5, 0.0)])),
            [(34.0, 40.5)]
        );
        // Between: a second of it kept either side.
        assert_eq!(
            plan(&clip(&[(10.0, 0.9), (40.0, 0.0), (10.0, 0.9)])),
            [(0.0, 11.0), (49.0, 60.0)]
        );
    }

    #[test]
    fn what_may_be_speech_is_decoded() {
        // Quiet word, far from any other.
        assert_eq!(
            plan(&clip(&[
                (20.0, 0.9),
                (25.0, 0.05),
                (0.5, 0.15),
                (9.5, 0.05)
            ])),
            [(0.0, 21.0), (44.0, 46.5)]
        );
    }

    #[test]
    fn a_window_ends_at_the_last_pause_that_fits() {
        // Pauses at 12, 24.5 and 37 s.
        let pause = (0.5, 0.0);
        let speech = clip(&[
            (12.0, 0.9),
            pause,
            (12.0, 0.9),
            pause,
            (12.0, 0.9),
            pause,
            (8.0, 0.9),
        ]);
        assert_eq!(plan(&speech), [(0.0, 24.8), (24.8, 45.5)]);
        // 0.2 s: inside a word, no pause.
        let speech = clip(&[(20.0, 0.9), pause, (7.0, 0.9), (0.2, 0.0), (17.3, 0.9)]);
        assert_eq!(plan(&speech), [(0.0, 20.3), (20.3, 45.0)]);
        // Pause goes on past 30 s.
        let speech = clip(&[(29.5, 0.9), (10.0, 0.0), (5.0, 0.9)]);
        assert_eq!(plan(&speech), [(0.0, 30.0), (38.5, 44.5)]);
    }

    #[test]
    fn without_a_pause_the_quietest_moment_of_the_last_seconds_ends_a_window() {
        let speech = clip(&[(20.0, 0.9), (0.1, 0.4), (7.9, 0.9), (0.1, 0.6), (31.9, 0.9)]);
        assert_eq!(plan(&speech), [(0.0, 28.1), (28.1, 58.0), (58.0, 60.0)]);
        // All alike: as late as can be.
        assert_eq!(plan(&clip(&[(45.0, 0.9)])), [(0.0, 30.0), (30.0, 45.0)]);
    }

    #[test]
    fn a_short_greeting_makes_no_window_of_its_own() {
        // Its pause is over long before 30 s: cut late, at a quiet moment.
        let speech = clip(&[(0.8, 0.9), (0.8, 0.0), (26.4, 0.9), (0.1, 0.5), (13.0, 0.9)]);
        assert_eq!(plan(&speech), [(0.0, 28.1), (28.1, 41.1)]);
        // Long silence after it: that is left out.
        let speech = clip(&[(0.8, 0.9), (40.0, 0.0), (10.0, 0.9)]);
        assert_eq!(plan(&speech), [(0.0, 1.8), (39.8, 50.8)]);
    }

    #[test]
    fn language_is_told_where_most_speech_is() {
        let clearest = |speech: Vec<f32>| {
            let samples = speech.len() * FRAME;
            super::plan(speech, samples, |_| Vec::new()).clearest
        };
        assert_eq!(clearest(clip(&[(0.8, 0.9), (40.0, 0.0), (10.0, 0.9)])), 1);
        assert_eq!(clearest(clip(&[(10.0, 0.9), (40.0, 0.0), (0.8, 0.9)])), 0);
        // Longer, but hardly speech.
        assert_eq!(clearest(clip(&[(20.0, 0.2), (40.0, 0.0), (5.0, 0.9)])), 1);
        assert_eq!(clearest(clip(&[(10.0, 0.9)])), 0);
    }

    #[test]
    fn a_clip_of_one_window_is_heard_a_second_time_too() {
        let speech = clip(&[(5.0, 0.9), (5.0, 0.0)]);
        let samples = speech.len() * FRAME;
        let plan = super::plan(speech, samples, |gap| vec![0.8; gap.len()]);
        assert!(super::says_something(
            &plan.speech,
            frames(6.0)..frames(9.0)
        ));
    }

    #[test]
    fn what_whisper_left_is_worth_decoding_only_with_a_word_in_it() {
        let speech = clip(&[(10.0, 0.9), (4.0, 0.19), (0.2, 0.9), (0.8, 0.0)]);
        let left = |from: f32, to: f32| super::says_something(&speech, frames(from)..frames(to));
        assert!(left(9.0, 14.0));
        assert!(left(11.0, 15.0), "a short word after a pause");
        assert!(!left(10.0, 14.0), "noise");
        // Whisper's phrase ends a little early.
        assert!(!left(9.9, 14.0));
        assert!(!left(14.1, 15.0));
        assert!(!left(15.0, 16.0) && !left(12.0, 11.0), "past the end");
    }

    #[test]
    fn speech_the_detector_hears_only_afresh_is_decoded() {
        let speech = clip(&[(20.0, 0.9), (30.0, 0.0), (0.4, 0.9), (0.9, 0.0), (0.4, 0.9)]);
        let samples = speech.len() * FRAME;
        let mut asked = Vec::new();
        let mut hear = |p: f32| {
            let plan = super::plan(speech.clone(), samples, |gap| {
                asked.push(gap.clone());
                gap.map(|frame| {
                    let quiet_words = (frames(30.0)..frames(40.0)).contains(&frame);
                    if quiet_words {
                        p
                    } else {
                        0.0
                    }
                })
                .collect()
            });
            plan.windows
                .iter()
                .map(|window| (window.start / FRAME, window.end / FRAME))
                .collect::<Vec<_>>()
        };
        let second = frames(1.0) + 1;
        let end = speech.len();
        assert_eq!(
            hear(0.9),
            [(0, frames(20.0) + second), (frames(30.0) - second, end)]
        );
        // Noise, heard alone: 0.19 at most.
        assert_eq!(
            hear(0.19),
            [(0, frames(20.0) + second), (frames(50.0) - second, end)]
        );
        // Once per gap; 0.9 s: kept anyway.
        let gap = frames(20.0)..frames(20.0) + frames(30.0);
        assert_eq!(asked, [gap.clone(), gap]);
    }

    /// Any clip: every frame that may be speech in one window, once, in order; none too long
    /// for whisper, no more of them than twice the least.
    #[test]
    fn no_speech_is_lost_or_decoded_twice() {
        let mut seed = 7_u32;
        let mut roll = |below: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as usize % below
        };
        for round in 0..2000 {
            let longest = [3, 40, 400, 2000][round % 4];
            let mut speech = Vec::new();
            while speech.len() < 940 + round {
                let p = [0.0, 0.05, 0.15, 0.4, 0.95][roll(5)];
                speech.extend(vec![p; 1 + roll(longest)]);
            }
            let samples = speech.len() * FRAME - roll(FRAME);
            let found = windows(&speech, samples);
            let mut heard = vec![0; speech.len()];
            let mut end = 0;
            for window in &found {
                assert!(window.start >= end, "{round}: {found:?}");
                assert!(window.end > window.start, "{round}: {found:?}");
                assert!(window.end <= samples, "{round}: {found:?}");
                assert!(window.end - window.start <= WINDOW, "{round}: {found:?}");
                end = window.end;
                for times in &mut heard[window.start / FRAME..window.end.div_ceil(FRAME)] {
                    *times += 1;
                }
            }
            if !found.is_empty() {
                for (frame, &p) in speech.iter().enumerate() {
                    let wanted = usize::from(p > 0.1);
                    assert!(heard[frame] >= wanted, "{round}: {frame} lost, {found:?}");
                    assert!(heard[frame] <= 1, "{round}: {frame} twice, {found:?}");
                }
            }
            let least = speech.len().div_ceil(WINDOW_FRAMES);
            assert!(found.len() <= 2 * least, "{round}: {found:?}");
        }
    }
}
