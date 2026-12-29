//! Transcript store: rows by message, deletion paths, search index kept by triggers.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::arithmetic_side_effects
)]

#[allow(dead_code)]
#[path = "../src/transcripts/store.rs"]
mod store;

use rusqlite::Connection;
use store::{Row, Store};

const DONE: u32 = 3;
const FAILED: u32 = 6;

/// Scratch dir, removed when dropped (panic too).
struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "piirit-transcripts-store-{}-{name}",
            std::process::id()
        ));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self) -> std::path::PathBuf {
        self.0.join("transcripts.sqlite")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn row(account: u32, msg: u32, state: u32, text: &str) -> Row {
    Row {
        account,
        msg,
        chat: 7,
        timestamp: 1_700_000_000 + i64::from(msg),
        state,
        language: "en".into(),
        model: "ggml-small-q5_1.bin".into(),
        text: text.into(),
        error: if state == FAILED {
            "audio: broken".into()
        } else {
            String::new()
        },
        words: if state == DONE {
            "[[0, 120], [5, 480]]".into()
        } else {
            String::new()
        },
        updated: 1_800_000_000,
    }
}

/// Messages whose transcript matches `query`, via index only.
fn search(file: &std::path::Path, query: &str) -> Vec<(u32, u32)> {
    let connection = Connection::open(file).unwrap();
    let mut statement = connection
        .prepare(
            "SELECT t.account, t.msg FROM transcripts_fts f JOIN transcripts t ON t.id = f.rowid
             WHERE transcripts_fts MATCH ?1 ORDER BY t.account, t.msg",
        )
        .unwrap();
    let found = statement
        .query_map([query], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    found
}

/// Index entries matching `query`, rows or not: a stale entry counts.
fn hits(file: &std::path::Path, query: &str) -> u32 {
    Connection::open(file)
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM transcripts_fts WHERE transcripts_fts MATCH ?1",
            [query],
            |row| row.get(0),
        )
        .unwrap()
}

#[test]
fn a_row_is_kept_per_message_and_rewritten_in_place() {
    let scratch = Scratch::new("rows");
    let store = Store::open(&scratch.file()).unwrap();
    assert_eq!(store.get(1, 13).unwrap(), None);

    store.put(&row(1, 13, FAILED, "")).unwrap();
    assert_eq!(store.get(1, 13).unwrap(), Some(row(1, 13, FAILED, "")));
    // Try again: same message, new outcome, still one row.
    store
        .put(&row(1, 13, DONE, "meet me at the station"))
        .unwrap();
    assert_eq!(
        store.get(1, 13).unwrap(),
        Some(row(1, 13, DONE, "meet me at the station"))
    );
    // Same message id in another profile is another message.
    store.put(&row(2, 13, DONE, "other profile")).unwrap();
    assert_eq!(
        store.get(1, 13).unwrap().unwrap().text,
        "meet me at the station"
    );
    assert_eq!(store.get(2, 13).unwrap().unwrap().text, "other profile");

    // Survives reopening: it is a file.
    drop(store);
    let store = Store::open(&scratch.file()).unwrap();
    assert_eq!(store.get(2, 13).unwrap().unwrap().text, "other profile");
    let rows: u32 = Connection::open(scratch.file())
        .unwrap()
        .query_row("SELECT COUNT(*) FROM transcripts", [], |row| row.get(0))
        .unwrap();
    assert_eq!(rows, 2);
}

#[test]
fn a_store_from_before_word_times_keeps_its_rows_and_takes_times() {
    let scratch = Scratch::new("schema-1");
    // As Piirit 2.6.0 made it.
    Connection::open(scratch.file())
        .unwrap()
        .execute_batch(
            "CREATE TABLE transcripts (
                 id INTEGER PRIMARY KEY, account INTEGER NOT NULL, msg INTEGER NOT NULL,
                 chat INTEGER NOT NULL, timestamp INTEGER NOT NULL, state INTEGER NOT NULL,
                 language TEXT NOT NULL DEFAULT '', model TEXT NOT NULL DEFAULT '',
                 text TEXT NOT NULL DEFAULT '', error TEXT NOT NULL DEFAULT '',
                 updated INTEGER NOT NULL, UNIQUE (account, msg)
             );
             INSERT INTO transcripts VALUES
                 (1, 1, 13, 7, 1700000013, 3, 'en', 'ggml-small-q5_1.bin', 'an old one', '',
                  1800000000);
             PRAGMA user_version = 1;",
        )
        .unwrap();
    let old = Row {
        words: String::new(),
        ..row(1, 13, DONE, "an old one")
    };
    // Twice: second opening finds column there.
    for _ in 0..2 {
        let store = Store::open(&scratch.file()).unwrap();
        assert_eq!(store.get(1, 13).unwrap(), Some(old.clone()));
        store.put(&row(1, 14, DONE, "a new one")).unwrap();
        assert_eq!(
            store.get(1, 14).unwrap(),
            Some(row(1, 14, DONE, "a new one"))
        );
        // Older version again, in between.
        Connection::open(scratch.file())
            .unwrap()
            .pragma_update(None, "user_version", 1)
            .unwrap();
    }
    assert_eq!(search(&scratch.file(), "new"), [(1, 14)]);
}

#[test]
fn rows_go_with_their_message_or_profile() {
    let store = Store::open_in_memory().unwrap();
    for (account, msg) in [(1, 10), (1, 11), (1, 12), (2, 10), (3, 10)] {
        store.put(&row(account, msg, DONE, "x")).unwrap();
    }
    assert_eq!(store.accounts().unwrap(), vec![1, 2, 3]);
    assert_eq!(store.messages(1).unwrap(), vec![10, 11, 12]);
    assert_eq!(
        store.known(1, &[9, 10, 12, 13]).unwrap(),
        [10, 12].into_iter().collect()
    );

    // MsgDeleted.
    assert_eq!(store.delete(1, 11).unwrap(), 1);
    assert_eq!(store.delete(1, 11).unwrap(), 0);
    assert_eq!(store.get(1, 11).unwrap(), None);
    // Sweep: messages gone while app was closed.
    assert_eq!(store.delete_messages(1, &[10, 99]).unwrap(), 1);
    assert_eq!(store.messages(1).unwrap(), vec![12]);
    // Profiles removed: only listed ones keep rows.
    assert_eq!(store.keep_accounts(&[1, 3]).unwrap(), 1);
    assert_eq!(store.accounts().unwrap(), vec![1, 3]);
    assert!(store.get(2, 10).unwrap().is_none());
}

/// App updated while running finds no engine it knows: its failures are not the messages' own.
#[test]
fn a_message_that_only_lacked_an_engine_is_forgotten_at_the_next_start() {
    let scratch = Scratch::new("no-engine");
    let store = Store::open(&scratch.file()).unwrap();
    store.put(&row(1, 10, FAILED, "")).unwrap();
    store
        .put(&Row {
            error: piirit_speech::Error::Unavailable("no piirit_speech_run".into()).to_string(),
            ..row(1, 11, FAILED, "")
        })
        .unwrap();
    store.put(&row(1, 12, DONE, "hello")).unwrap();
    drop(store);
    let store = Store::open(&scratch.file()).unwrap();
    assert_eq!(store.messages(1).unwrap(), [10, 12]);
}

#[test]
fn only_rows_of_that_state_and_language_are_taken() {
    const OTHER_LANGUAGE: u32 = 5;
    let store = Store::open_in_memory().unwrap();
    let spoken = |account, msg, state, language: &str| Row {
        language: language.into(),
        ..row(account, msg, state, "")
    };
    for row in [
        spoken(1, 1, OTHER_LANGUAGE, "es"),
        spoken(1, 2, OTHER_LANGUAGE, "fi"),
        spoken(1, 3, DONE, "es"),
        spoken(2, 1, OTHER_LANGUAGE, "de"),
        spoken(2, 4, OTHER_LANGUAGE, "es"),
    ] {
        store.put(&row).unwrap();
    }
    let languages = ["es".to_owned(), "de".to_owned()];
    let mut taken = store.take(OTHER_LANGUAGE, &languages).unwrap();
    taken.sort_unstable();
    assert_eq!(taken, vec![(1, 1), (2, 1), (2, 4)]);
    assert_eq!(store.messages(1).unwrap(), vec![2, 3]);
    assert_eq!(store.messages(2).unwrap(), Vec::<u32>::new());
}

#[test]
fn previews_read_done_transcripts_with_text_only() {
    const NO_SPEECH: u32 = 4;
    let store = Store::open_in_memory().unwrap();
    store.put(&row(1, 10, DONE, "hello")).unwrap();
    store.put(&row(1, 11, DONE, "")).unwrap();
    // Text a failed or wordless row may carry never previews.
    store.put(&row(1, 12, FAILED, "half")).unwrap();
    store.put(&row(1, 13, NO_SPEECH, "hiss")).unwrap();
    store.put(&row(2, 14, DONE, "other profile")).unwrap();
    assert_eq!(
        store.texts(1, &[10, 11, 12, 13, 14, 99]).unwrap(),
        std::iter::once((10, "hello".to_owned())).collect()
    );
}

#[test]
fn the_search_index_follows_every_write() {
    let scratch = Scratch::new("search");
    let store = Store::open(&scratch.file()).unwrap();
    assert!(
        store.has_search(),
        "the host SQLite has FTS5, so the store must build its search index"
    );
    store
        .put(&row(1, 1, DONE, "the train leaves at nine"))
        .unwrap();
    store.put(&row(1, 2, DONE, "bring the umbrella")).unwrap();
    store.put(&row(2, 1, DONE, "train tickets bought")).unwrap();
    assert_eq!(search(&scratch.file(), "train"), vec![(1, 1), (2, 1)]);
    assert_eq!(search(&scratch.file(), "umbrella"), vec![(1, 2)]);

    // Rewrite drops old words, adds new ones.
    store
        .put(&row(1, 1, DONE, "the bus leaves at nine"))
        .unwrap();
    assert_eq!(search(&scratch.file(), "train"), vec![(2, 1)]);
    assert_eq!(search(&scratch.file(), "bus"), vec![(1, 1)]);
    assert_eq!(hits(&scratch.file(), "train"), 1);
    // Each delete path leaves no stale entry.
    store.delete(1, 2).unwrap();
    assert_eq!(hits(&scratch.file(), "umbrella"), 0);
    store.keep_accounts(&[1]).unwrap();
    assert_eq!(hits(&scratch.file(), "train"), 0);
    store.delete_messages(1, &[1]).unwrap();
    assert_eq!(hits(&scratch.file(), "bus"), 0);
    // Index agrees with table (FTS5's own check).
    Connection::open(scratch.file())
        .unwrap()
        .execute(
            "INSERT INTO transcripts_fts (transcripts_fts) VALUES ('integrity-check')",
            [],
        )
        .unwrap();
}

#[test]
fn search_finds_any_part_of_done_transcripts_in_any_case() {
    let store = Store::open_in_memory().unwrap();
    store.put(&row(1, 4, DONE, "Äiti soittaa illalla")).unwrap();
    store
        .put(&row(1, 9, DONE, "Soitan äidille huomenna"))
        .unwrap();
    store.put(&row(1, 6, DONE, "bring the umbrella")).unwrap();
    // Failed run's partial text, other profile: never found.
    store.put(&row(1, 7, FAILED, "äiti")).unwrap();
    store.put(&row(2, 5, DONE, "äiti")).unwrap();
    let found = |query: &str| -> Vec<u32> {
        store
            .matching(1, DONE, query)
            .unwrap()
            .into_iter()
            .map(|(msg, _, _)| msg)
            .collect()
    };

    // Core's search: lowercased, anywhere in text, newest message first.
    assert_eq!(found("ÄI"), vec![9, 4]);
    assert_eq!(found("  soit "), vec![9, 4]);
    assert_eq!(found("mbrell"), vec![6]);
    assert_eq!(found("äiti soittaa"), vec![4]);
    assert_eq!(found("soittaa äiti"), Vec::<u32>::new());
    assert_eq!(found(" "), Vec::<u32>::new());
    assert_eq!(
        store.matching(1, DONE, "umbrella").unwrap(),
        vec![(6, 7, "bring the umbrella".to_owned())]
    );
}
