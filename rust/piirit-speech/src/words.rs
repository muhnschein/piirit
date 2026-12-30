//! When each word of a phrase is said. Whisper times phrases; words are spread over what is
//! voiced of one, by their length. Measured: docs/BUILDING.md, "Voice to text".

use crate::SAMPLE_RATE;

/// Samples per step of loudness: 20 ms.
const STEP: usize = SAMPLE_RATE as usize / 50;
/// Samples per ms.
const MS: usize = SAMPLE_RATE as usize / 1000;
/// Silent under this share of phrase's loudest step.
const VOICED: f32 = 0.06;

/// Where a word starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Word {
    /// In text, in UTF-16 units: Qt's strings count so.
    pub at: u32,
    /// In clip, in ms.
    pub ms: u32,
}

/// Words of `phrase`, said in `sound`, clip's samples from `start` on.
pub(crate) fn spread(phrase: &str, start: usize, sound: &[f32]) -> Vec<Word> {
    let steps = voiced(sound);
    let spoken = steps.iter().filter(|&&voiced| voiced).count();
    let words = split(phrase);
    let letters = words
        .iter()
        .fold(0_usize, |sum, word| sum.saturating_add(word.letters));
    let mut before = 0_usize;
    let mut found = Vec::with_capacity(words.len());
    for word in words {
        // Voiced steps gone by when word starts.
        let gone = before
            .saturating_mul(spoken)
            .checked_div(letters)
            .unwrap_or(0);
        let step = steps
            .iter()
            .enumerate()
            .filter(|&(_, &voiced)| voiced)
            .nth(gone)
            .map_or(0, |(step, _)| step);
        let sample = step.saturating_mul(STEP).saturating_add(start);
        found.push(Word {
            at: word.at,
            ms: u32::try_from(sample / MS).unwrap_or(u32::MAX),
        });
        before = before.saturating_add(word.letters);
    }
    found
}

/// Which steps are loud enough for speech.
fn voiced(sound: &[f32]) -> Vec<bool> {
    let loud: Vec<f32> = sound
        .chunks(STEP)
        .map(|step| step.iter().map(|sample| sample * sample).sum())
        .collect();
    let peak = loud.iter().copied().fold(0.0, f32::max);
    // Squares.
    loud.iter()
        .map(|&step| step > peak * VOICED * VOICED)
        .collect()
}

/// Word before it has a time.
struct Unit {
    at: u32,
    /// With the gap after it.
    letters: usize,
}

/// Words by spaces; Chinese, Japanese have none: by character.
fn split(phrase: &str) -> Vec<Unit> {
    let mut words: Vec<Unit> = Vec::new();
    let mut at = 0_u32;
    let mut inside = false;
    for c in phrase.chars() {
        let alone = alone(c);
        if !c.is_whitespace() && (alone || !inside) {
            words.push(Unit { at, letters: 1 });
        }
        if let Some(word) = words.last_mut() {
            word.letters = word.letters.saturating_add(usize::from(!c.is_whitespace()));
        }
        inside = !c.is_whitespace() && !(alone);
        at = at.saturating_add(units(c));
    }
    words
}

/// Mean log probability of text made up from music, a crowd: -0.5 and less; of words really
/// said: -0.3 and more, unless mumbled or in loud noise (BUILDING.md).
const SURE: f32 = -0.4;

/// Whether whisper believes in words it writes after it wanted to end message. After music,
/// voices in background it makes some up.
pub(crate) fn sure(probability: f32) -> bool {
    probability >= SURE
}

/// Whether `text` is end of what was `said`, or no words: whisper repeats itself too.
pub(crate) fn again(text: &str, said: &str) -> bool {
    let plain = |text: &str| -> String {
        text.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    plain(said).ends_with(&plain(text))
}

/// Chinese or Japanese character.
pub(crate) fn alone(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{20000}'..='\u{3ffff}')
}

fn units(c: char) -> u32 {
    u32::try_from(c.len_utf16()).unwrap_or(1)
}

fn length(text: &str) -> u32 {
    text.chars().map(units).fold(0, u32::saturating_add)
}

/// `more`: words of phrase that follows `text`. Times never go back: readers search them.
pub(crate) fn append(words: &mut Vec<Word>, text: &str, more: Vec<Word>) {
    let before = length(text);
    let last = words.last().map_or(0, |word| word.ms);
    words.extend(more.into_iter().map(|word| Word {
        at: word.at.saturating_add(before),
        ms: word.ms.max(last),
    }));
}

/// `words` of `text` once text is trimmed.
pub(crate) fn trimmed(mut words: Vec<Word>, text: &str) -> Vec<Word> {
    let cut = length(text).saturating_sub(length(text.trim_start()));
    for word in &mut words {
        word.at = word.at.saturating_sub(cut);
    }
    words
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects)]

    use super::{again, append, spread, sure, trimmed, Word, STEP};

    /// `(seconds, loud)` in a row.
    fn sound(parts: &[(f32, bool)]) -> Vec<f32> {
        parts
            .iter()
            .flat_map(|&(seconds, loud)| {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let steps = (seconds * 50.0).round() as usize;
                vec![if loud { 0.3 } else { 0.001 }; steps * STEP]
            })
            .collect()
    }

    fn starts(phrase: &str, start: usize, sound: &[f32]) -> Vec<(u32, u32)> {
        spread(phrase, start, sound)
            .iter()
            .map(|word| (word.at, word.ms))
            .collect()
    }

    #[test]
    fn words_share_the_voiced_part_by_length() {
        // 1 s silent, 1 s of speech, 1 s silent, 1 s of speech.
        let clip = sound(&[(1.0, false), (1.0, true), (1.0, false), (1.0, true)]);
        assert_eq!(
            starts(" aaaa bbbb cccc dddd", 0, &clip),
            [(1, 1000), (6, 1500), (11, 3000), (16, 3500)]
        );
        // Longer word, more time; from phrase's start on.
        assert_eq!(
            starts("aaaaaaa b", 32_000, &sound(&[(1.0, true)])),
            [(0, 2000), (8, 2800)]
        );
    }

    #[test]
    fn words_of_a_silent_or_missing_sound_start_with_the_phrase() {
        assert_eq!(starts("a b", 16_000, &[]), [(0, 1000), (2, 1000)]);
        let silent = vec![0.0; 16_000];
        assert_eq!(starts("a b", 16_000, &silent), [(0, 1000), (2, 1000)]);
        assert_eq!(
            starts("  ", 0, &sound(&[(1.0, true)])),
            Vec::<(u32, u32)>::new()
        );
    }

    #[test]
    fn places_count_as_qt_does() {
        // Emoji: two units.
        let at = |phrase| {
            spread(phrase, 0, &[])
                .iter()
                .map(|word| word.at)
                .collect::<Vec<_>>()
        };
        assert_eq!(at("\u{1f600} é b"), [0, 3, 5]);
        // No spaces: each character is a word. Marks and Latin inside stay whole.
        assert_eq!(at("你好，abc 吗"), [0, 1, 2, 7]);
        assert_eq!(at("abc你"), [0, 3]);
    }

    #[test]
    fn a_phrase_never_starts_before_the_one_ahead_of_it() {
        let mut words = vec![Word { at: 0, ms: 900 }];
        append(
            &mut words,
            "so ",
            vec![Word { at: 0, ms: 700 }, Word { at: 3, ms: 1100 }],
        );
        assert_eq!(
            words[1..],
            [Word { at: 3, ms: 900 }, Word { at: 6, ms: 1100 }]
        );
    }

    #[test]
    fn phrases_add_up_to_the_trimmed_text() {
        let word = |at, ms| Word { at, ms };
        let mut words = Vec::new();
        append(&mut words, "", vec![word(1, 0), word(5, 300)]);
        append(&mut words, " \u{1f600} so", vec![word(1, 900)]);
        assert_eq!(words, [word(1, 0), word(5, 300), word(7, 900)]);
        assert_eq!(
            trimmed(words, " \u{1f600} so on "),
            [word(0, 0), word(4, 300), word(6, 900)]
        );
    }

    #[test]
    fn made_up_and_repeated_text_is_told() {
        assert!(sure(-0.24) && !sure(-0.48) && !sure(f32::NAN));
        let said = " Good morning. How are you? Es ist Januar.";
        assert!(again(" how are you? Es ist Januar!", said));
        assert!(again(" ...", said), "no word in it");
        assert!(!again(" Ja.", said), "in another word");
        assert!(!again(" Good morning.", said));
        assert!(!again(" I am fine.", said));
    }
}
