//! Sound shapes and heard marks on disk (`SQLite`): local only, core knows neither.

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};

use super::shape::Shape;

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS shapes (
        account INTEGER NOT NULL,
        msg INTEGER NOT NULL,
        ms INTEGER NOT NULL,
        bars TEXT NOT NULL,
        PRIMARY KEY (account, msg)
    ) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS heard (
        account INTEGER NOT NULL,
        msg INTEGER NOT NULL,
        PRIMARY KEY (account, msg)
    ) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS since (at INTEGER NOT NULL);
";

/// Open store.
pub(crate) struct Store {
    connection: Connection,
    /// First opened. Messages sent before count as heard: nobody knows.
    since: i64,
}

impl Store {
    /// Opens or creates `path`; `now` in Unix seconds.
    pub(crate) fn open(path: &Path, now: i64) -> rusqlite::Result<Self> {
        Self::with(Connection::open(path)?, now)
    }

    /// Store in memory: file unusable, session still works.
    pub(crate) fn open_in_memory(now: i64) -> rusqlite::Result<Self> {
        Self::with(Connection::open_in_memory()?, now)
    }

    fn with(connection: Connection, now: i64) -> rusqlite::Result<Self> {
        connection.execute_batch(SCHEMA)?;
        connection.execute(
            "INSERT INTO since (at) SELECT ?1 WHERE NOT EXISTS (SELECT 1 FROM since)",
            [now],
        )?;
        let since = connection.query_row("SELECT at FROM since", [], |row| row.get(0))?;
        Ok(Self { connection, since })
    }

    /// Kept shape of message, if any.
    pub(crate) fn shape(&self, account: u32, msg: u32) -> rusqlite::Result<Option<Shape>> {
        self.connection
            .prepare_cached("SELECT ms, bars FROM shapes WHERE account = ?1 AND msg = ?2")?
            .query_row(params![account, msg], |row| {
                Ok(Shape {
                    ms: row.get(0)?,
                    bars: row.get(1)?,
                })
            })
            .optional()
    }

    /// Keep shape of message.
    pub(crate) fn keep(&self, account: u32, msg: u32, shape: &Shape) -> rusqlite::Result<()> {
        self.connection.execute(
            "INSERT OR REPLACE INTO shapes (account, msg, ms, bars) VALUES (?1, ?2, ?3, ?4)",
            params![account, msg, shape.ms, shape.bars],
        )?;
        Ok(())
    }

    /// Played here, or `sent` (Unix seconds) before anyone kept count.
    pub(crate) fn heard(&self, account: u32, msg: u32, sent: i64) -> rusqlite::Result<bool> {
        if sent <= self.since {
            return Ok(true);
        }
        self.connection
            .prepare_cached("SELECT 1 FROM heard WHERE account = ?1 AND msg = ?2")?
            .exists(params![account, msg])
    }

    /// Mark message played.
    pub(crate) fn mark_heard(&self, account: u32, msg: u32) -> rusqlite::Result<()> {
        self.connection.execute(
            "INSERT OR IGNORE INTO heard (account, msg) VALUES (?1, ?2)",
            params![account, msg],
        )?;
        Ok(())
    }

    /// Every message with something kept: profile, message.
    pub(crate) fn messages(&self) -> rusqlite::Result<Vec<(u32, u32)>> {
        self.connection
            .prepare("SELECT account, msg FROM shapes UNION SELECT account, msg FROM heard")?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect()
    }

    /// Message gone: so is all known of its sound.
    pub(crate) fn delete(&self, account: u32, msg: u32) -> rusqlite::Result<()> {
        for table in ["shapes", "heard"] {
            self.connection.execute(
                &format!("DELETE FROM {table} WHERE account = ?1 AND msg = ?2"),
                params![account, msg],
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Shape, Store};

    const NOW: i64 = 1_800_000_000;

    fn shape() -> Shape {
        Shape {
            bars: "0oK".into(),
            ms: 7300,
        }
    }

    #[test]
    fn a_shape_is_kept_per_message_and_goes_with_it() {
        let store = Store::open_in_memory(NOW).expect("open");
        store.keep(1, 20, &shape()).expect("keep");
        assert_eq!(store.shape(1, 20).expect("read"), Some(shape()));
        assert_eq!(store.shape(2, 20).expect("read"), None);
        store.mark_heard(1, 20).expect("mark");
        store.mark_heard(2, 5).expect("mark");
        assert_eq!(store.messages().expect("all"), [(1, 20), (2, 5)]);
        store.delete(1, 20).expect("delete");
        assert_eq!(store.shape(1, 20).expect("read"), None);
        assert!(!store.heard(1, 20, NOW + 1).expect("heard"));
        assert_eq!(store.messages().expect("all"), [(2, 5)]);
    }

    #[test]
    fn only_messages_sent_since_the_first_start_can_be_unheard() {
        let store = Store::open_in_memory(NOW).expect("open");
        assert!(store.heard(1, 20, NOW - 60).expect("older"));
        assert!(!store.heard(1, 21, NOW + 60).expect("newer"));
        store.mark_heard(1, 21).expect("mark");
        store.mark_heard(1, 21).expect("mark twice");
        assert!(store.heard(1, 21, NOW + 60).expect("played"));
        assert!(!store.heard(2, 21, NOW + 60).expect("other profile"));
    }

    #[test]
    fn a_restart_keeps_shapes_and_the_first_start() {
        let path =
            std::env::temp_dir().join(format!("piirit-sounds-{}.sqlite", std::process::id()));
        std::fs::remove_file(&path).ok();
        {
            let store = Store::open(&path, NOW).expect("open");
            store.keep(1, 20, &shape()).expect("keep");
        }
        let store = Store::open(&path, NOW + 600).expect("open again");
        assert_eq!(store.shape(1, 20).expect("read"), Some(shape()));
        assert!(!store.heard(1, 30, NOW + 60).expect("since first start"));
        std::fs::remove_file(&path).ok();
    }
}
