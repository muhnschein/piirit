//! Engine plumbing against whisper.cpp's weightless test model (`models/for-tests-*`:
//! real shapes and vocabulary, no weights, so never any text): loads, runs, reports,
//! stops, fails as documented, on a thread of its own. `scripted_model`: small weights that
//! make it say a script.
//!
//! Real model: `PIIRIT_SPEECH_MODEL=<ggml model>` runs `real_*` (skipped
//! unset; CI has no model).

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use piirit_speech::{
    decode, Engine, Error, Options, Outcome, Progress, Word, BUILT_LIBS, SAMPLE_RATE, VAD_MODEL,
};

fn third_party(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../third_party/whisper.cpp")
        .join(path)
}

fn test_model() -> PathBuf {
    third_party("models/for-tests-ggml-tiny.bin")
}

fn libs() -> &'static Path {
    Path::new(BUILT_LIBS)
}

fn jfk() -> Vec<f32> {
    decode(&third_party("samples/jfk.wav"), 60).expect("decode jfk.wav")
}

/// Weightless model decodes every window to its token limit, 6 temperatures: seconds
/// each. Short clip keeps that cheap.
fn one_second() -> Vec<f32> {
    decode(&third_party("samples/jfk.wav"), 1).expect("decode jfk.wav")
}

/// `samples` repeated to `seconds`.
fn longer(samples: &[f32], seconds: usize) -> Vec<f32> {
    samples
        .iter()
        .copied()
        .cycle()
        .take(seconds * SAMPLE_RATE as usize)
        .collect()
}

/// Never set: runs end only by `progress`.
static NO_STOP: AtomicBool = AtomicBool::new(false);

fn keep_going(_: &Progress) -> bool {
    true
}

/// `seconds` of `hz` sine at 1/8, as ffmpeg's `sine` source makes it.
fn tone(hz: f32, seconds: usize) -> Vec<f32> {
    let rate = 16_000.0_f32;
    (0..seconds * SAMPLE_RATE as usize)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let t = i as f32 / rate;
            0.125 * (std::f32::consts::TAU * hz * t).sin()
        })
        .collect()
}

/// Quiet noise, about -55 dBFS: a phone in a pocket.
fn hiss(seconds: usize) -> Vec<f32> {
    let mut seed = 1u32;
    (0..seconds * SAMPLE_RATE as usize)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f32::from(u16::try_from(seed >> 16).unwrap()) / 32_768.0 * 0.003 - 0.003
        })
        .collect()
}

#[test]
fn sound_without_speech_stops_before_any_decoding() {
    let mut engine = Engine::load(libs(), &test_model()).expect("load the test model");
    let sounds = [
        ("silence", vec![0.0; 3 * SAMPLE_RATE as usize]),
        ("hiss", hiss(5)),
        // Regression (device run piirit-pr286-dev1b-1793824092): fixture's beep came out as "I".
        ("440 Hz", tone(440.0, 3)),
        ("1 kHz", tone(1000.0, 5)),
        ("hum", tone(50.0, 5)),
    ];
    for (name, sound) in &sounds {
        for languages in [vec![], vec!["xx".to_owned()]] {
            let mut calls = 0;
            let options = Options {
                languages,
                ..Options::default()
            };
            let outcome = engine.transcribe(sound, &options, &NO_STOP, &mut |_| {
                calls += 1;
                true
            });
            assert_eq!(outcome, Ok(Outcome::NoSpeech), "{name}");
            assert_eq!(calls, 0, "{name}: decoded anyway");
        }
    }
}

#[test]
fn short_speech_gets_past_the_speech_detector() {
    // Regression: whisper's no-speech score called a third of 2 s speech clips silent.
    let mut engine = Engine::load(libs(), &test_model()).expect("load the test model");
    let unknown = Options {
        languages: vec!["xx".into()],
        ..Options::default()
    };
    for seconds in [1, 2] {
        let speech = decode(&third_party("samples/jfk.wav"), seconds).expect("decode jfk.wav");
        let outcome = engine.transcribe(&speech, &unknown, &NO_STOP, &mut |_| false);
        // Language detection ran: reported, or chosen and under way.
        assert!(
            matches!(
                outcome,
                Err(Error::Cancelled) | Ok(Outcome::OtherLanguage { .. })
            ),
            "{seconds} s: {outcome:?}"
        );
    }
}

#[test]
fn a_message_in_another_language_reports_no_progress() {
    // Language check runs whisper_full first, stopped before encoding: no "Transcribing… 0 %".
    let mut engine = Engine::load(libs(), &test_model()).expect("load the test model");
    let options = Options {
        languages: vec!["xx".into()],
        ..Options::default()
    };
    let mut calls = 0;
    let outcome = engine.transcribe(&one_second(), &options, &NO_STOP, &mut |_| {
        calls += 1;
        true
    });
    assert!(
        matches!(outcome, Ok(Outcome::OtherLanguage { .. })),
        "{outcome:?}"
    );
    assert_eq!(calls, 0);
}

#[test]
fn without_the_speech_detector_the_model_does_not_load() {
    let libs_only =
        std::env::temp_dir().join(format!("piirit-speech-novad-{}", std::process::id()));
    std::fs::create_dir_all(&libs_only).unwrap();
    for entry in std::fs::read_dir(libs()).unwrap() {
        let path = entry.unwrap().path();
        if path.file_name().is_some_and(|name| name != VAD_MODEL) {
            std::fs::copy(&path, libs_only.join(path.file_name().unwrap())).unwrap();
        }
    }
    let result = Engine::load(&libs_only, &test_model());
    std::fs::remove_dir_all(&libs_only).unwrap();
    match result {
        Err(Error::Model(why)) => assert!(why.contains("speech detector"), "{why}"),
        other => panic!("no speech detector: {other:?}"),
    }
}

#[test]
fn a_run_reports_progress_to_the_end() {
    let mut engine = Engine::load(libs(), &test_model()).expect("load the test model");
    let mut seen = Vec::new();
    let outcome = engine
        .transcribe(
            &one_second(),
            &Options::default(),
            &NO_STOP,
            &mut |progress| {
                seen.push(progress.permille);
                true
            },
        )
        .expect("transcribe");
    // Weightless model: whisper.cpp keeps no text from it.
    assert_eq!(outcome, Outcome::NoSpeech);
    assert_eq!(seen.first(), Some(&0), "{seen:?}");
    assert_eq!(seen.last(), Some(&1000), "{seen:?}");
    assert!(seen.windows(2).all(|pair| pair[0] <= pair[1]), "{seen:?}");
}

#[test]
fn a_long_clip_is_reported_window_by_window() {
    let mut engine = Engine::load(libs(), &test_model()).expect("load the test model");
    let mut seen = Vec::new();
    let result = engine.transcribe(
        &longer(&jfk(), 45),
        &Options::default(),
        &NO_STOP,
        &mut |progress| {
            seen.push(progress.permille);
            // Second window reached: enough.
            progress.permille == 0
        },
    );
    assert_eq!(result, Err(Error::Cancelled));
    // 45 s without a gap: cut once, in a pause shortly before 30 s.
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[0], 0);
    assert!((600..=666).contains(&seen[1]), "{seen:?}");
}

/// #595: window of silence was decoded once another held speech: "Thank you.".
#[test]
fn silence_after_or_between_speech_is_not_decoded() {
    let mut engine = Engine::load(libs(), &test_model()).expect("load the test model");
    let silence = vec![0.0; 34 * SAMPLE_RATE as usize];
    let mut run = |clip: &[f32]| {
        let mut seen = Vec::new();
        let outcome = engine.transcribe(clip, &Options::default(), &NO_STOP, &mut |progress| {
            seen.push(progress.permille);
            true
        });
        assert_eq!(outcome, Ok(Outcome::NoSpeech), "weightless: no text");
        seen
    };
    assert_eq!(run(&[jfk(), silence.clone()].concat()), [0, 1000]);
    // Progress counts sound decoded: two windows alike.
    let seen = run(&[jfk(), silence, jfk()].concat());
    assert!(
        matches!(seen[..], [0, 450..=550, 1000]),
        "not one window per speech: {seen:?}"
    );
}

/// Detector remembers loud speech and misses quieter speech after it, which it hears alone.
#[test]
fn quiet_speech_after_loud_speech_is_decoded() {
    let mut engine = Engine::load(libs(), &test_model()).expect("load the test model");
    let quiet: Vec<f32> = jfk().iter().map(|sample| sample * 0.0316).collect();
    let room = |seconds| {
        hiss(seconds)
            .iter()
            .map(|sample| sample * 0.5)
            .collect::<Vec<_>>()
    };
    let mut run = |clip: &[Vec<f32>]| {
        let mut seen = Vec::new();
        let options = Options::default();
        let outcome = engine.transcribe(&clip.concat(), &options, &NO_STOP, &mut |progress| {
            seen.push(progress.permille);
            true
        });
        assert_eq!(outcome, Ok(Outcome::NoSpeech), "weightless: no text");
        seen
    };
    // 11 s aloud, 24 s of nothing, 11 s 30 dB down: two windows, about as long.
    let seen = run(&[jfk(), room(24), quiet.clone()]);
    assert!(matches!(seen[..], [0, 450..=560, 1000]), "{seen:?}");
    // Loud again last: detector starts over for what lies between.
    let seen = run(&[jfk(), room(24), quiet, room(24), jfk()]);
    assert!(
        matches!(seen[..], [0, 310..=350, 650..=700, 1000]),
        "{seen:?}"
    );
}

/// #413: stop set between reports is seen mid-window, not after window's work.
#[test]
fn a_stop_set_between_reports_ends_the_run() {
    let mut engine = Engine::load(libs(), &test_model()).expect("load the test model");
    let stop = AtomicBool::new(false);
    let mut seen = Vec::new();
    // Long: four windows' work for stop to cut short.
    let result = engine.transcribe(&longer(&jfk(), 120), &Options::default(), &stop, &mut |p| {
        seen.push(p.permille);
        stop.store(true, Ordering::Relaxed);
        true
    });
    assert_eq!(result, Err(Error::Cancelled));
    assert!(!seen.contains(&1000), "ran to the end: {seen:?}");
}

#[test]
fn a_false_from_progress_cancels() {
    let mut engine = Engine::load(libs(), &test_model()).expect("load the test model");
    let mut calls = 0;
    let result = engine.transcribe(&jfk(), &Options::default(), &NO_STOP, &mut |_| {
        calls += 1;
        false
    });
    assert_eq!(result, Err(Error::Cancelled));
    assert_eq!(calls, 1, "not asked again once told to stop");

    // Engine still good after: runs again.
    let mut started = false;
    let again = engine.transcribe(&one_second(), &Options::default(), &NO_STOP, &mut |_| {
        started = true;
        false
    });
    assert_eq!(again, Err(Error::Cancelled));
    assert!(started);
}

#[test]
fn languages_are_detected_chosen_or_given() {
    let mut engine = Engine::load(libs(), &test_model()).expect("load the test model");
    let speech = one_second();
    // Weightless model detects nothing in particular: chosen and under way, or reported.
    let several = Options {
        languages: vec!["fi".into(), "de".into(), "sv".into()],
        ..Options::default()
    };
    let outcome = engine.transcribe(&speech, &several, &NO_STOP, &mut |_| false);
    assert!(
        matches!(
            outcome,
            Err(Error::Cancelled) | Ok(Outcome::OtherLanguage { .. })
        ),
        "{outcome:?}"
    );
    // One given, known or not: same rule (device run 41883450707: German came out as English).
    for language in ["en", "xx"] {
        let one = Options {
            languages: vec![language.into()],
            ..Options::default()
        };
        let outcome = engine.transcribe(&speech, &one, &NO_STOP, &mut |_| false);
        assert!(
            matches!(
                outcome,
                Err(Error::Cancelled) | Ok(Outcome::OtherLanguage { .. })
            ),
            "{language}: {outcome:?}"
        );
    }
}

#[test]
fn a_language_said_to_be_spoken_is_never_refused() {
    let mut engine = Engine::load(libs(), &test_model()).expect("load the test model");
    for language in ["en", "da"] {
        let certain = Options {
            languages: vec![language.into()],
            certain: true,
            ..Options::default()
        };
        let outcome = engine.transcribe(&one_second(), &certain, &NO_STOP, &mut |_| false);
        assert_eq!(outcome, Err(Error::Cancelled), "{language}: under way");
    }
}

#[test]
fn too_little_sound_is_no_speech() {
    let mut engine = Engine::load(libs(), &test_model()).expect("load the test model");
    for samples in [Vec::new(), vec![0.0; 800]] {
        let outcome = engine.transcribe(&samples, &Options::default(), &NO_STOP, &mut keep_going);
        assert_eq!(outcome, Ok(Outcome::NoSpeech), "{} samples", samples.len());
    }
}

/// App run from the source tree loads them there; `OUT_DIR`'s depth differs by cargo version.
/// Bytes not compared: another toolchain's build (`make msrv`) may have copied last.
#[test]
fn the_libraries_are_also_beside_the_app_binary() {
    let build = libs().ancestors().find(|dir| dir.ends_with("build"));
    let beside = build.unwrap().with_file_name("speech");
    for lib in std::fs::read_dir(libs()).unwrap() {
        let copy = beside.join(lib.unwrap().file_name());
        assert!(copy.is_file(), "{} is missing", copy.display());
    }
}

#[test]
fn a_bad_model_is_a_model_error() {
    let missing = Engine::load(libs(), Path::new("/nonexistent/ggml-small-q5_1.bin"));
    assert!(matches!(missing, Err(Error::Model(_))), "{missing:?}");

    let junk = std::env::temp_dir().join(format!("piirit-speech-junk-{}.bin", std::process::id()));
    std::fs::write(&junk, vec![7u8; 4096]).unwrap();
    let result = Engine::load(libs(), &junk);
    std::fs::remove_file(&junk).unwrap();
    match result {
        Err(Error::Model(why)) => assert_ne!(why, ""),
        other => panic!("junk model: {other:?}"),
    }
}

#[test]
fn without_the_engine_library_the_engine_is_unavailable() {
    let empty = std::env::temp_dir().join(format!("piirit-speech-nolibs-{}", std::process::id()));
    std::fs::create_dir_all(&empty).unwrap();
    let result = Engine::load(&empty, &test_model());
    std::fs::remove_dir_all(&empty).unwrap();
    match result {
        Err(Error::Unavailable(why)) => assert!(why.contains("libpiirit-speech"), "{why}"),
        other => panic!("no library: {other:?}"),
    }
}

#[test]
fn an_engine_unloads_and_loads_again() {
    for _ in 0..2 {
        let mut engine = Engine::load(libs(), &test_model()).expect("load the test model");
        let mut started = false;
        let outcome = engine.transcribe(&one_second(), &Options::default(), &NO_STOP, &mut |_| {
            started = true;
            false
        });
        assert_eq!(outcome, Err(Error::Cancelled));
        assert!(started);
        drop(engine);
    }
}

/// This process's resident memory, kB.
fn resident() -> usize {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))
        .and_then(|rest| rest.trim().strip_suffix(" kB"))
        .and_then(|kb| kb.parse().ok())
        .unwrap()
}

/// Blocks too small for pages of their own, freed by a thread that keeps the last: glibc holds on
/// to the rest, as after a real model's run.
#[cfg(target_env = "gnu")]
#[test]
fn a_dropped_engine_hands_freed_memory_back_to_the_system() {
    const BLOCK: usize = 64 * 1024;
    const BLOCKS: usize = 1600;
    let engine = Engine::load(libs(), &test_model()).expect("load the test model");
    let before = resident();
    let last = std::thread::spawn(|| {
        let mut blocks: Vec<Vec<u8>> = (0..BLOCKS).map(|_| vec![1_u8; BLOCK]).collect();
        blocks.pop()
    })
    .join()
    .unwrap();
    let held = resident() - before;
    let freed = BLOCK * BLOCKS / 1024;
    assert!(
        held > freed / 2,
        "nothing held: {held} of {freed} kB; test proves nothing"
    );
    drop(engine);
    let left = resident().saturating_sub(before);
    assert!(
        left < freed / 10,
        "{left} of {freed} kB still with the process"
    );
    drop(last);
}

/// Field `index` (1-based, after the `(comm)`) of `/proc/self/task/<tid>/stat`.
fn stat_field(stat: &str, index: usize) -> String {
    let (_, after) = stat.rsplit_once(") ").unwrap();
    after.split(' ').nth(index - 3).unwrap().to_owned()
}

/// Nice value and allowed cores of a thread.
fn manners(task: &Path) -> (String, String) {
    let stat = std::fs::read_to_string(task.join("stat")).unwrap();
    let status = std::fs::read_to_string(task.join("status")).unwrap();
    let cpus = status
        .lines()
        .find_map(|line| line.strip_prefix("Cpus_allowed_list:"))
        .unwrap()
        .trim()
        .to_owned();
    (stat_field(&stat, 19), cpus)
}

/// Engine's threads: its own, and ggml's it starts (which inherit its name).
fn engine_threads() -> Vec<PathBuf> {
    std::fs::read_dir("/proc/self/task")
        .unwrap()
        .filter_map(Result::ok)
        .map(|task| task.path())
        .filter(|task| {
            std::fs::read_to_string(task.join("comm"))
                .is_ok_and(|name| name.trim() == "piirit-speech")
        })
        .collect()
}

#[test]
fn a_background_run_is_pinned_and_lowered_on_its_own_threads_only() {
    let caller = PathBuf::from("/proc/thread-self");
    let before = manners(&caller);
    let mut engine = Engine::load(libs(), &test_model()).expect("load the test model");
    // First progress: first window starting, after detection.
    let options = Options {
        languages: vec!["en".into()],
        cpus: vec![0],
        background: true,
        ..Options::default()
    };
    let mut during = Vec::new();
    let result = engine.transcribe(&jfk(), &options, &NO_STOP, &mut |_| {
        during = engine_threads().iter().map(|task| manners(task)).collect();
        false
    });
    assert_eq!(result, Err(Error::Cancelled));
    assert!(!during.is_empty(), "no engine thread seen");
    for (nice, cpus) in &during {
        assert_eq!((nice.as_str(), cpus.as_str()), ("19", "0"));
    }
    assert_eq!(manners(&caller), before, "caller's thread left as it was");
}

/// Real model, if given: `PIIRIT_SPEECH_MODEL`.
fn real_model() -> Option<PathBuf> {
    std::env::var_os("PIIRIT_SPEECH_MODEL").map(PathBuf::from)
}

fn words(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Times of each `word` in `text`, in ms.
fn said_at(text: &str, times: &[Word], word: &str) -> Vec<u32> {
    // English: a char per UTF-16 unit.
    let from = |at: u32| text.get(at as usize..).unwrap_or_default().to_lowercase();
    times
        .iter()
        .filter(|time| from(time.at).starts_with(word))
        .map(|time| time.ms)
        .collect()
}

#[test]
fn real_speech_is_transcribed() {
    let Some(model) = real_model() else {
        eprintln!("PIIRIT_SPEECH_MODEL unset: skipped");
        return;
    };
    let started = Instant::now();
    let mut engine = Engine::load(libs(), &model).expect("load the model");
    let loaded = started.elapsed();
    let speech = jfk();
    let mut partial = Vec::new();
    let started = Instant::now();
    let outcome = engine
        .transcribe(
            &speech,
            &Options {
                cpus: piirit_speech::big_cores(),
                ..Options::default()
            },
            &NO_STOP,
            &mut |progress| {
                partial.push(progress.clone());
                true
            },
        )
        .expect("transcribe");
    let took = started.elapsed();
    eprintln!("load {loaded:?}, transcribe {took:?}: {outcome:?}");
    let Outcome::Text {
        language,
        text,
        words: times,
    } = outcome
    else {
        panic!("no text");
    };
    // Said at 3.3 and 8.2 s; worst word measured is 1.7 s off.
    let asked = said_at(&text, &times, "ask");
    assert!((1800..4800).contains(&asked[0]), "{asked:?}");
    assert!((6700..9700).contains(&asked[1]), "{asked:?}");
    assert_eq!(language, "en");
    assert!(
        words(&text).contains("ask not what your country can do for you"),
        "{text}"
    );
    assert!(partial.iter().any(|progress| !progress.text.is_empty()));
}

#[test]
fn real_speech_in_an_unselected_language_is_reported_not_transcribed() {
    let Some(model) = real_model() else {
        eprintln!("PIIRIT_SPEECH_MODEL unset: skipped");
        return;
    };
    let mut engine = Engine::load(libs(), &model).expect("load the model");
    let speech = jfk();
    let options = |languages: &[&str]| Options {
        languages: languages.iter().map(|&code| code.to_owned()).collect(),
        ..Options::default()
    };
    let other = engine
        .transcribe(&speech, &options(&["fi", "de"]), &NO_STOP, &mut keep_going)
        .expect("detect");
    assert_eq!(
        other,
        Outcome::OtherLanguage {
            language: "en".into()
        }
    );
    let chosen = engine
        .transcribe(&speech, &options(&["fi", "en"]), &NO_STOP, &mut keep_going)
        .expect("transcribe");
    assert!(
        matches!(&chosen, Outcome::Text { language, .. } if language == "en"),
        "{chosen:?}"
    );
}

#[test]
fn real_silence_hiss_and_tones_are_no_speech_whatever_the_languages() {
    let Some(model) = real_model() else {
        eprintln!("PIIRIT_SPEECH_MODEL unset: skipped");
        return;
    };
    let mut engine = Engine::load(libs(), &model).expect("load the model");
    let silence = vec![0.0; 5 * SAMPLE_RATE as usize];
    for sound in [&silence, &hiss(5), &tone(440.0, 5)] {
        for languages in [
            vec![],
            vec!["en".to_owned()],
            vec!["en".into(), "fi".into()],
        ] {
            let options = Options {
                languages,
                ..Options::default()
            };
            let outcome = engine
                .transcribe(sound, &options, &NO_STOP, &mut keep_going)
                .expect("transcribe");
            // Whisper alone says "Thank you.", "you" or "I" here.
            assert_eq!(outcome, Outcome::NoSpeech, "{:?}", options.languages);
        }
    }
}

#[test]
fn real_short_speech_is_transcribed() {
    let Some(model) = real_model() else {
        eprintln!("PIIRIT_SPEECH_MODEL unset: skipped");
        return;
    };
    let mut engine = Engine::load(libs(), &model).expect("load the model");
    let speech = decode(&third_party("samples/jfk.wav"), 2).expect("decode jfk.wav");
    let english = Options {
        languages: vec!["en".into()],
        ..Options::default()
    };
    let outcome = engine
        .transcribe(&speech, &english, &NO_STOP, &mut keep_going)
        .expect("transcribe");
    let Outcome::Text { text, .. } = outcome else {
        panic!("2 s of speech: {outcome:?}");
    };
    assert!(words(&text).starts_with("and so"), "{text}");
    // 1 s mid-sentence ("what"): whisper's own no-speech skip dropped it whole.
    let from = 4 * SAMPLE_RATE as usize + 8_000;
    let word = jfk()[from..from + SAMPLE_RATE as usize].to_vec();
    let outcome = engine
        .transcribe(&word, &english, &NO_STOP, &mut keep_going)
        .expect("transcribe");
    assert!(
        matches!(&outcome, Outcome::Text { text, .. } if !text.is_empty()),
        "{outcome:?}"
    );
}

/// #595.
#[test]
fn real_speech_with_silence_between_and_after_is_whole_and_nothing_more() {
    let Some(model) = real_model() else {
        eprintln!("PIIRIT_SPEECH_MODEL unset: skipped");
        return;
    };
    let mut engine = Engine::load(libs(), &model).expect("load the model");
    let silence = vec![0.0; 34 * SAMPLE_RATE as usize];
    let clip = [jfk(), silence.clone(), jfk(), silence].concat();
    let english = Options {
        languages: vec!["en".into()],
        ..Options::default()
    };
    let outcome = engine
        .transcribe(&clip, &english, &NO_STOP, &mut keep_going)
        .expect("transcribe");
    let Outcome::Text {
        text, words: times, ..
    } = outcome
    else {
        panic!("no text: {outcome:?}");
    };
    // Second time in a later window: 11 s of speech, 34 s of silence on.
    let asked = said_at(&text, &times, "ask");
    assert!(asked[2].abs_diff(asked[0] + 45_000) < 1500, "{asked:?}");
    let text = words(&text);
    let said = "ask not what your country can do for you";
    assert_eq!(text.matches(said).count(), 2, "{text}");
    // Whisper's words for silence.
    assert!(!text.contains("thank"), "{text}");
}

/// What scripted model finds likeliest: tokens (51865-word vocabulary), one as likely as other.
type Tokens = &'static [usize];
const GOOD: Tokens = &[2205];
const POWER: Tokens = &[1347];
/// " word", or another.
const UNSURE: Tokens = &[1349, 1351];
const A: Tokens = &[64];
const OVER: Tokens = &[50257];
/// 0 s; times are 20 ms apart.
const START: Tokens = &[50364];
const SECOND: Tokens = &[50364 + 50];
const THIRD: Tokens = &[50364 + 140];
const END: Tokens = &[50364 + 550];
const LATE: Tokens = &[50364 + 1400];
/// Next to OVER: each time a little less likely, together more.
const UNDECIDED: Tokens = &[50364 + 51, 50364 + 52];
/// First one is a guess, but likely by far for a less strict whisper.cpp (temperature 0.2).
const MUMBLED: Tokens = &[
    2300, 2301, 2302, 2303, 2304, 2305, 2306, 2307, 2308, 2309, 2310, 2311, 2312, 2313, 2314, 2315,
];

/// Width of scripted model.
const STATE: usize = 16;

/// Weights of a model of one block each side, all zero: sound and text said add nothing.
fn no_weights() -> Vec<(String, Vec<usize>)> {
    let mut weights: Vec<(String, Vec<usize>)> = [
        ("encoder.positional_embedding", vec![STATE, 1500]),
        ("encoder.conv1.weight", vec![3, 80, STATE]),
        ("encoder.conv1.bias", vec![1, STATE]),
        ("encoder.conv2.weight", vec![3, STATE, STATE]),
        ("encoder.conv2.bias", vec![1, STATE]),
        ("encoder.ln_post.weight", vec![STATE]),
        ("encoder.ln_post.bias", vec![STATE]),
        ("decoder.ln.bias", vec![STATE]),
    ]
    .map(|(name, shape)| (name.to_owned(), shape))
    .into();
    for (block, attention) in [
        ("encoder", "attn"),
        ("decoder", "attn"),
        ("decoder", "cross_attn"),
    ] {
        let mut add = |part: &str, shape: &[usize]| {
            weights.push((format!("{block}.blocks.0.{part}"), shape.to_vec()));
        };
        for part in ["query", "key", "value", "out"] {
            add(&format!("{attention}.{part}.weight"), &[STATE, STATE]);
            if part != "key" {
                add(&format!("{attention}.{part}.bias"), &[STATE]);
            }
        }
        add(&format!("{attention}_ln.weight"), &[STATE]);
        add(&format!("{attention}_ln.bias"), &[STATE]);
        if attention == "attn" {
            add("mlp_ln.weight", &[STATE]);
            add("mlp_ln.bias", &[STATE]);
            add("mlp.0.weight", &[STATE, 4 * STATE]);
            add("mlp.0.bias", &[4 * STATE]);
            add("mlp.2.weight", &[4 * STATE, STATE]);
            add("mlp.2.bias", &[STATE]);
        }
    }
    weights
}

/// Test model that says what `script` tells whatever it hears: likeliest first, for each token
/// in turn; last entry for all after it. Another pass at a window goes on in script.
fn scripted_model(name: &str, script: &[&[Tokens]]) -> PathBuf {
    let all = [
        GOOD, POWER, UNSURE, A, OVER, START, SECOND, THIRD, END, LATE, UNDECIDED, MUMBLED,
    ];
    let mut words = vec![0.0; 51865 * STATE];
    for (dim, tokens) in all.iter().enumerate() {
        for token in *tokens {
            words[token * STATE + dim] = 0.01;
        }
        if *tokens == MUMBLED {
            words[tokens[0] * STATE + dim] = 0.010_052;
        }
    }
    // After "start", language, "transcribe".
    let mut places = vec![0.0; 448 * STATE];
    for (place, row) in places.chunks_exact_mut(STATE).enumerate().skip(2) {
        let likely = script[(place - 2).min(script.len() - 1)];
        for (rank, tokens) in likely.iter().enumerate() {
            let dim = all.iter().position(|t| t == tokens).expect("in list");
            row[dim] = if *tokens == UNDECIDED {
                2.995
            } else {
                [3.0, 2.5, 2.0][rank]
            };
        }
    }
    let weights = no_weights().into_iter().map(|(name, shape)| {
        let count = shape.iter().product();
        (name, shape, vec![0.0_f32; count])
    });
    let scripted = [
        ("positional_embedding", vec![STATE, 448], places),
        ("token_embedding.weight", vec![STATE, 51865], words),
        ("ln.weight", vec![STATE], vec![6000.0; STATE]),
    ]
    .map(|(name, shape, values)| (format!("decoder.{name}"), shape, values));

    let int = |n: usize| i32::try_from(n).expect("small").to_le_bytes();
    // Sizes; filters, vocabulary follow as they are.
    let mut file = std::fs::read(test_model()).expect("test model");
    for (at, n) in [
        (3, STATE),
        (4, 1),
        (5, 1),
        (7, STATE),
        (8, 1),
        (9, 1),
        (11, 0),
    ] {
        file[at * 4..][..4].copy_from_slice(&int(n));
    }
    for (name, shape, values) in weights.chain(scripted) {
        for n in [shape.len(), name.len(), 0].into_iter().chain(shape) {
            file.extend(int(n));
        }
        file.extend(name.bytes());
        file.extend(values.iter().flat_map(|value| value.to_le_bytes()));
    }
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, file).expect("write model");
    path
}

/// What engine makes of `speech` with a [`scripted_model`].
fn said(name: &str, script: &[&[Tokens]], speech: &[f32]) -> String {
    let mut engine = Engine::load(libs(), &scripted_model(name, script)).expect("load");
    let options = Options {
        languages: vec!["en".into()],
        certain: true,
        // One thread: ggml's spin on a busy machine.
        cpus: vec![0],
        ..Options::default()
    };
    match engine.transcribe(speech, &options, &NO_STOP, &mut keep_going) {
        Ok(Outcome::Text { text, .. }) => text,
        other => panic!("{name}: {other:?}"),
    }
}

/// Pass that wants to end message after its first second, five tokens long: last one is only
/// asked for if whisper is let go on.
const STOP: [&[Tokens]; 5] = [&[START], &[GOOD], &[SECOND], &[OVER, THIRD], &[POWER]];

/// #622: message transcribed up to its first sentence only.
#[test]
fn whisper_goes_on_while_speech_is_left() {
    let quiet = [one_second(), longer(&[0.0], 10)].concat();
    let stop = [&STOP[..], &[&[START], &[POWER], &[END, OVER, POWER]]].concat();
    assert_eq!(
        said("stop.bin", &stop, &jfk()),
        "Good power power power power"
    );
    assert_eq!(said("stop.bin", &stop, &quiet), "Good");
    // Half a second of speech left: phrase's end is told that much too early.
    let little = [&jfk()[..26_000], &longer(&[0.0], 10)].concat();
    assert_eq!(said("stop.bin", &stop, &little), "Good");
    // Ends its first phrase where sound ends: more text, enough for 11 s of speech.
    let long: &[&[Tokens]] = &[&[START], &[GOOD], &[END, OVER, GOOD]];
    assert_eq!(said("long.bin", long, &jfk()), "Good Good Good Good Good");
    assert_eq!(said("long.bin", long, &quiet), "Good");
    let two = [jfk(), longer(&[0.0], 25), jfk()].concat();
    assert_eq!(said("long.bin", long, &two), ["Good"; 10].join(" "));
    // A word more after 11 s, read on its own: measured from there.
    let more = [&jfk()[..], &jfk()[..14_000]].concat();
    assert_eq!(
        said("long.bin", long, &more),
        "Good Good Good Good Good Good"
    );
}

/// Music, voices in background: whisper is right to end message, has nothing to say.
#[test]
fn text_whisper_makes_up_when_held_is_left_out() {
    // Unsure, and what follows; next window is heard anew.
    let unsure = [
        &STOP[..],
        &[
            &[START],
            &[UNSURE],
            &[THIRD],
            &[THIRD],
            &[POWER],
            &[END, OVER, POWER],
        ],
    ]
    .concat();
    assert_eq!(said("unsure.bin", &unsure, &jfk()), "Good");
    let two = [jfk(), longer(&[0.0], 25), jfk()].concat();
    assert_eq!(said("unsure.bin", &unsure, &two), "Good Good");
    // Same phrase again.
    let again = [
        &STOP[..],
        &[
            &[START],
            &[GOOD],
            &[THIRD],
            &[THIRD],
            &[POWER],
            &[END, OVER, POWER],
        ],
    ]
    .concat();
    assert_eq!(said("again.bin", &again, &jfk()), "Good power power power");
    // So is a pass after that: its first token takes entry its end had in one before.
    let third = [
        &STOP[..],
        &[
            &[START],
            &[POWER],
            &[THIRD],
            &[THIRD],
            &[OVER, START],
            &[UNSURE],
            &[END, OVER, UNSURE],
        ],
    ]
    .concat();
    assert_eq!(said("third.bin", &third, &jfk()), "Good power");
    // Poor text: whisper.cpp tries again, less strictly, and then is sure of it.
    let mumbled = [
        &STOP[..],
        &[&[START]],
        &[&[MUMBLED][..]; 8],
        &[&[END], &[END], &[OVER]],
    ]
    .concat();
    assert_eq!(said("mumbled.bin", &mumbled, &jfk()), "Good");
}

#[test]
fn text_whisper_goes_on_with_unasked_is_kept() {
    // Next pass, unsure or not: phrase ended twice, by whisper itself.
    let next: &[&[Tokens]] = &[
        &[START],
        &[GOOD],
        &[SECOND],
        &[SECOND],
        &[OVER],
        &[START],
        &[UNSURE],
        &[END, OVER, UNSURE],
    ];
    assert_eq!(said("next.bin", next, &jfk()), "Good word word word word");
    let undecided: &[&[Tokens]] = &[
        &[START],
        &[GOOD],
        &[SECOND],
        &[OVER, UNDECIDED],
        &[UNSURE],
        &[END, OVER, UNSURE],
    ];
    assert_eq!(
        said("undecided.bin", undecided, &jfk()),
        "Good word word word word"
    );
    // Ends message where speech ends.
    let whole: &[&[Tokens]] = &[
        &[START],
        &[GOOD],
        &[THIRD],
        &[OVER, THIRD],
        &[OVER],
        &[START],
        &[POWER],
        &[SECOND],
    ];
    let sound = [&jfk()[..45_000], &longer(&[0.0], 8)].concat();
    assert_eq!(said("whole.bin", whole, &sound), "Good");
    // More text for a phrase only makes it worse: as whisper likes.
    let endless: &[&[Tokens]] = &[&[START], &[A], &[LATE, OVER, A]];
    let text = said("a.bin", endless, &longer(&jfk(), 29));
    assert!(text.len() < 10, "{text}");
}
