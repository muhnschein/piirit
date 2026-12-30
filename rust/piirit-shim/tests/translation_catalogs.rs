//! Every language catalog carries every string, translated.
//!
//! Scans `.ts` files, not Qt: `lupdate` keeps catalogs in step with source
//! (`ci/packaging-lint.sh` proves it), not whether strings are translated. An
//! `unfinished` string shows English to that reader; with forty catalogs, nobody
//! notices in the diff.
//!
//! `piirit.ts` is untranslated source; `piirit-en.ts` exists only for plural
//! forms: both held to different rules.

#![allow(clippy::arithmetic_side_effects, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

fn translations_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../translations")
}

/// `(context, source)` pairs a catalog carries; how many are still unfinished.
fn read_catalog(text: &str) -> (BTreeSet<(String, String)>, Vec<String>) {
    let mut context = String::new();
    let mut sources = BTreeSet::new();
    let mut unfinished = Vec::new();
    let mut source = String::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(name) = line
            .strip_prefix("<name>")
            .and_then(|rest| rest.strip_suffix("</name>"))
        {
            name.clone_into(&mut context);
        } else if let Some(text) = line
            .strip_prefix("<source>")
            .and_then(|rest| rest.strip_suffix("</source>"))
        {
            text.clone_into(&mut source);
            sources.insert((context.clone(), source.clone()));
        } else if line.starts_with("<translation type=\"unfinished\"") {
            unfinished.push(format!("{context}: {source}"));
        }
    }
    (sources, unfinished)
}

#[test]
fn every_language_catalog_is_complete() {
    let dir = translations_dir();
    let (wanted, _) =
        read_catalog(&fs::read_to_string(dir.join("piirit.ts")).expect("read the source catalog"));
    assert!(
        wanted.len() > 100,
        "the source catalog holds only {} strings; did lupdate stop running?",
        wanted.len()
    );

    let mut catalogs: Vec<PathBuf> = fs::read_dir(&dir)
        .expect("read translations/")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
            name.is_some_and(|n| n.starts_with("piirit-"))
                && path.extension().is_some_and(|ext| ext == "ts")
        })
        .collect();
    catalogs.sort();
    assert!(
        catalogs.len() >= 40,
        "only {} language catalogs; Sailfish ships in more languages than that",
        catalogs.len()
    );

    let mut problems = Vec::new();
    for path in &catalogs {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let text = fs::read_to_string(path).unwrap_or_else(|err| panic!("read {name}: {err}"));
        // Language attribute: lupdate counts plural forms from it; names reader.
        let language = name.trim_start_matches("piirit-").trim_end_matches(".ts");
        if !text.contains(&format!("<TS version=\"2.1\" language=\"{language}\"")) {
            problems.push(format!("{name}: its language attribute is not {language}"));
        }
        let (sources, unfinished) = read_catalog(&text);
        if sources != wanted {
            let missing: Vec<_> = wanted.difference(&sources).take(3).collect();
            let extra: Vec<_> = sources.difference(&wanted).take(3).collect();
            problems.push(format!(
                "{name}: not the source catalog's strings (missing {missing:?}, extra {extra:?}); \
                 run scripts/update-translations.sh"
            ));
        }
        // English needs only plurals; rest falls back to source, already English.
        if language == "en" {
            let plurals_untranslated: Vec<_> = unfinished
                .iter()
                .filter(|entry| entry.contains("%n"))
                .collect();
            if !plurals_untranslated.is_empty() {
                problems.push(format!(
                    "{name}: plural forms untranslated: {plurals_untranslated:?}"
                ));
            }
        } else if !unfinished.is_empty() {
            problems.push(format!(
                "{name}: {} untranslated, starting with {:?}",
                unfinished.len(),
                &unfinished[..unfinished.len().min(3)]
            ));
        }
    }
    assert!(
        problems.is_empty(),
        "these catalogs would show a reader English where their language was promised:\n  {}",
        problems.join("\n  ")
    );
}

/// `%1`, `%2$s` etc. in a string, in first-appearance order: Qt `arg()` markers
/// and core's printf ones. `%n` is a plural count, left to lupdate.
fn placeholders(text: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut rest = text;
    while let Some((_, after)) = rest.split_once('%') {
        rest = after;
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() {
            continue;
        }
        let after = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        let printf = ["$s", "$d"]
            .into_iter()
            .find(|tail| after.starts_with(tail));
        found.insert(format!("%{digits}{}", printf.unwrap_or_default()));
    }
    found
}

/// Markdown marks in a string, sorted: words around them may change places.
fn marks(text: &str) -> String {
    let mut found: Vec<char> = text.chars().filter(|c| "*_`".contains(*c)).collect();
    found.sort_unstable();
    found.into_iter().collect()
}

/// Each `<message>`'s source and translation as written. `read_catalog` reads by
/// line; here across lines too, since a multi-line source is split.
fn messages(text: &str) -> Vec<(String, String)> {
    let between = |chunk: &str, open: &str, close: &str| -> String {
        chunk
            .split_once(open)
            .and_then(|(_, body)| body.split_once(close))
            .map(|(inside, _)| inside.to_owned())
            .unwrap_or_default()
    };
    text.split("<message")
        .skip(1)
        .map(|chunk| {
            let source = between(chunk, "<source>", "</source>");
            // `<translation>` or `<translation type="unfinished">`.
            let translation = chunk
                .split_once("<translation")
                .and_then(|(_, tag)| tag.split_once('>'))
                .map(|(_, body)| between(body, "", "</translation>"))
                .unwrap_or_default();
            (source, translation)
        })
        .collect()
}

#[test]
fn every_translation_keeps_its_placeholders() {
    let dir = translations_dir();
    let mut problems = Vec::new();
    let mut checked = 0;
    for entry in fs::read_dir(&dir).expect("read translations/").flatten() {
        let path = entry.path();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !(name.starts_with("piirit-") && path.extension().is_some_and(|ext| ext == "ts")) {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {name}: {err}"));
        for (source, translation) in messages(&text) {
            // Unfinished, or plural forms: nothing to compare.
            if translation.is_empty() || translation.contains("<numerusform>") {
                continue;
            }
            checked += 1;
            let (wanted, found) = (placeholders(&source), placeholders(&translation));
            if wanted != found {
                problems.push(format!(
                    "{name}: {source:?} has {wanted:?}, its translation {found:?}"
                ));
            }
            if marks(&source) != marks(&translation) {
                problems.push(format!(
                    "{name}: {source:?} and {translation:?} differ in Markdown marks"
                ));
            }
        }
    }
    assert!(
        checked > 1000,
        "only {checked} translations read; did the catalog format change?"
    );
    assert!(
        problems.is_empty(),
        "a placeholder lost or invented in translation shows the reader a \
         raw marker, or the wrong name in the wrong place:\n  {}",
        problems.join("\n  ")
    );
}

struct Entry {
    catalog: String,
    context: String,
    source: String,
    translation: String,
}

/// Every plain translation of every language but English; plural forms left out.
fn entries() -> Vec<Entry> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(translations_dir())
        .unwrap_or_else(|err| panic!("read translations/: {err}"))
        .flatten()
    {
        let catalog = entry.file_name().to_string_lossy().into_owned();
        if !(catalog.starts_with("piirit-")
            && entry.path().extension().is_some_and(|ext| ext == "ts"))
            || catalog == "piirit-en.ts"
        {
            continue;
        }
        let text =
            fs::read_to_string(entry.path()).unwrap_or_else(|err| panic!("read {catalog}: {err}"));
        for chunk in text.split("<context>").skip(1) {
            let context = chunk
                .split("<name>")
                .nth(1)
                .and_then(|rest| rest.split("</name>").next())
                .unwrap_or_default();
            for (source, translation) in messages(chunk) {
                if translation.is_empty() || translation.contains("<numerusform>") {
                    continue;
                }
                entries.push(Entry {
                    catalog: catalog.clone(),
                    context: context.to_owned(),
                    source,
                    translation,
                });
            }
        }
    }
    entries.sort_by(|a, b| (&a.catalog, &a.source).cmp(&(&b.catalog, &b.source)));
    assert!(
        entries.len() > 20_000,
        "only {} translations read; did the catalog format change?",
        entries.len()
    );
    entries
}

/// Chat list shows only these words: "missed" that says "cancelled", or one
/// week that says one day, is a wrong fact.
#[test]
fn different_calls_and_timers_read_differently() {
    let mut seen: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut problems = Vec::new();
    for entry in entries() {
        let source = &entry.source;
        if entry.context != "StockStrings"
            || !(source.ends_with(" call")
                || source.starts_with("Disappearing messages timer set to")
                || source.starts_with("You set disappearing messages timer to"))
        {
            continue;
        }
        let key = (entry.catalog.clone(), entry.translation.clone());
        if let Some(other) = seen.insert(key, source.clone()) {
            problems.push(format!(
                "{}: {source:?} and {other:?} are both {:?}",
                entry.catalog, entry.translation
            ));
        }
    }
    assert!(
        seen.len() > 700,
        "only {} calls and timers found",
        seen.len()
    );
    assert!(problems.is_empty(), "\n  {}", problems.join("\n  "));
}

/// Letter of a script written with spaces: Latin, Greek, Cyrillic.
fn spaced_letter(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_alphabetic() && c < '\u{530}')
}

#[test]
fn a_placeholder_is_not_glued_to_a_word() {
    let mut problems = Vec::new();
    for entry in entries() {
        let text = &entry.translation;
        for (at, _) in text.match_indices('%') {
            let (before, mark) = text.split_at(at);
            let rest = mark
                .strip_prefix('%')
                .unwrap_or(mark)
                .trim_start_matches(|c: char| c.is_ascii_digit());
            if rest.len() == text.len() - at - 1 {
                continue; // A percent sign.
            }
            let after = rest.strip_prefix("$s").unwrap_or(rest);
            if spaced_letter(before.chars().next_back()) || spaced_letter(after.chars().next()) {
                problems.push(format!("{}: {text:?}", entry.catalog));
            }
        }
    }
    assert!(problems.is_empty(), "\n  {}", problems.join("\n  "));
}

/// Translation of an older source text shows here: other paragraphs.
#[test]
fn every_translation_has_the_paragraphs_of_its_source() {
    let mut problems = Vec::new();
    for entry in entries() {
        let paragraphs = |text: &str| text.split("\n\n").count();
        let (wanted, found) = (paragraphs(&entry.source), paragraphs(&entry.translation));
        if wanted != found || entry.source.contains('\n') != entry.translation.contains('\n') {
            problems.push(format!(
                "{}: {:?} has {wanted} paragraphs, its translation {found}",
                entry.catalog, entry.source
            ));
        }
    }
    assert!(problems.is_empty(), "\n  {}", problems.join("\n  "));
}

/// Site a text points to: gone or misspelt, reader finds nothing. Path may name the language.
#[test]
fn every_translation_keeps_the_sites_of_its_source() {
    let sites = |text: &str| -> BTreeSet<String> {
        text.split("https://")
            .skip(1)
            .map(|rest| {
                rest.chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '.' || *c == '-')
                    .collect::<String>()
                    .trim_end_matches('.')
                    .to_owned()
            })
            .collect()
    };
    let mut problems = Vec::new();
    for entry in entries() {
        let (wanted, found) = (sites(&entry.source), sites(&entry.translation));
        if wanted != found {
            problems.push(format!(
                "{}: {:?} names {wanted:?}, its translation {found:?}",
                entry.catalog, entry.source
            ));
        }
    }
    assert!(problems.is_empty(), "\n  {}", problems.join("\n  "));
}

/// Pronouns and verbs of the form a language does not use (docs/PROJECT.md, "The words
/// on screen"). Verbs: only forms no button, noun or third person shares; the rest unseen.
const WRONG_ADDRESS: [(&str, &str); 11] = [
    (
        "cs",
        "tvůj tvoje tvá tvé tvého tvému tvým tvých tvou tebe tobě tě zkus vyber otevři použij \
         přejdi klepni naskenuj zvol nastav přejeď udělej chceš můžeš budeš",
    ),
    (
        "el",
        "εσύ εσένα σου δοκίμασε φύλαξε χρησιμοποίησε ρύθμισε επίλεξε σάρωσε πήγαινε πάτα \
         βεβαιώσου μπορείς στέλνεις",
    ),
    ("es", "usted ustedes elija apúntelo disfrute comparta podrá"),
    (
        "hu",
        "te téged neked tőled veled nálad rólad általad válassz nyisd használd állítsd húzd \
         tartsd koppints olvasd ügyelj szeretnéd kapsz koppintasz használtál szeretnél próbálj kilépsz indítsd módosításodat \
         szükséged",
    ),
    (
        "lt",
        "tu tave tavo tau tavęs pabandyk pasirink atverk naudok eik bakstelėk nuskaityk \
         nustatyk padaryk laikyk pasirūpink nori",
    ),
    (
        "lv",
        "tu tevi tev tavs tava tavu tavas tavam tavā tavai tavām mēģini izvēlies atver dodies \
         pieskaries noskenē iestati pavelc parūpējies vēlies vari sūti",
    ),
    ("pt", "teu teus tua tuas contigo estás tiveres foste clica"),
    ("ro", "dumneavoastră dvs ați veți doriți scanați glisați"),
    (
        "sk",
        "tvoj tvoja tvoje tvoju tvojho tvojmu tvojich teba tebe ťa skús vyber otvor použi \
         prejdi ťukni naskenuj zvoľ nastav potiahni urob chceš môžeš budeš",
    ),
    ("sl", "tvoj tvoja tvoje tvojo tvojega tvojih tebe tebi potrebuješ pridrži \
         dotakni"),
    ("tr", "sen seni sana senin sende senden yaptığın ihtiyacın dokun"),
];

#[test]
fn a_catalog_addresses_the_user_in_one_form() {
    let mut problems = Vec::new();
    for entry in entries() {
        let language = entry.catalog.trim_start_matches("piirit-");
        let language = language.trim_end_matches(".ts");
        let text = &entry.translation;
        let wrong = match language {
            // "You ..." told as "I ...": Delta Chat's older lines.
            "zh_CN" | "zh_HK" | "zh_TW" => {
                text.contains('您') || (entry.source.starts_with("You ") && text.starts_with('我'))
            }
            // After a verb or "wenn"; at a sentence's start it may be "they".
            "de" => text.contains("n Sie "),
            _ => WRONG_ADDRESS
                .iter()
                .filter(|(of, _)| *of == language)
                .any(|(_, pronouns)| {
                    text.to_lowercase()
                        .split(|c: char| !c.is_alphabetic())
                        .any(|word| pronouns.split(' ').any(|pronoun| pronoun == word))
                }),
        };
        if wrong {
            problems.push(format!("{}: {text:?}", entry.catalog));
        }
    }
    assert!(problems.is_empty(), "\n  {}", problems.join("\n  "));
}
