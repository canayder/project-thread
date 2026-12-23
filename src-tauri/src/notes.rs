use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;
use std::collections::HashSet;

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

/// How many of the most recently typed words are used to look for matches.
const MATCH_WORDS: usize = 12;

/// Words too common to say anything about what a note is about.
const COMMON_WORDS: &[&str] = &[
    "about", "all", "also", "and", "any", "are", "been", "but", "can", "could", "did", "does",
    "for", "from", "get", "got", "had", "has", "have", "her", "him", "his", "how", "into", "its",
    "just", "like", "may", "more", "need", "not", "now", "off", "one", "our", "out", "over", "she",
    "should", "some", "than", "that", "the", "their", "them", "then", "there", "these", "they",
    "this", "too", "very", "want", "was", "were", "what", "when", "where", "which", "who", "why",
    "will", "with", "would", "you", "your",
];

#[derive(Debug, Serialize)]
pub struct Note {
    pub id: i64,
    pub content: String,
}

fn note(row: &Row) -> rusqlite::Result<Note> {
    Ok(Note {
        id: row.get(0)?,
        content: row.get(1)?,
    })
}

pub fn initialize(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")?;

    let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version < 1 {
        connection.execute_batch(
            "BEGIN;
             CREATE TABLE IF NOT EXISTS notes (
                 id INTEGER PRIMARY KEY,
                 content TEXT NOT NULL,
                 created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
                 modified_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
             );
             CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(
                 content,
                 content='notes',
                 content_rowid='id'
             );
             CREATE TRIGGER IF NOT EXISTS notes_ai AFTER INSERT ON notes BEGIN
                 INSERT INTO notes_fts(rowid, content) VALUES (new.id, new.content);
             END;
             CREATE TRIGGER IF NOT EXISTS notes_ad AFTER DELETE ON notes BEGIN
                 INSERT INTO notes_fts(notes_fts, rowid, content)
                 VALUES ('delete', old.id, old.content);
             END;
             CREATE TRIGGER IF NOT EXISTS notes_au AFTER UPDATE ON notes BEGIN
                 INSERT INTO notes_fts(notes_fts, rowid, content)
                 VALUES ('delete', old.id, old.content);
                 INSERT INTO notes_fts(rowid, content) VALUES (new.id, new.content);
             END;
             INSERT INTO notes_fts(notes_fts) VALUES ('rebuild');
             PRAGMA user_version = 1;
             COMMIT;",
        )?;
    }
    if version < 2 {
        connection.execute_batch(
            "BEGIN;
             ALTER TABLE notes ADD COLUMN deleted_at TEXT;
             CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             PRAGMA user_version = 2;
             COMMIT;",
        )?;
    }
    Ok(())
}

/// Deleted notes stay restorable while the app runs. This clears them out at the next start.
pub fn purge_deleted(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute("DELETE FROM notes WHERE deleted_at IS NOT NULL", [])?;
    Ok(())
}

/// Saves a page and returns its note id. A new page that is still blank creates nothing, and
/// clearing an existing note deletes it, until something is typed on that page again.
pub fn save(
    connection: &Connection,
    id: Option<i64>,
    content: &str,
) -> rusqlite::Result<Option<i64>> {
    let blank = content.trim().is_empty();
    match id {
        None if blank => Ok(None),
        None => {
            connection.execute("INSERT INTO notes (content) VALUES (?1)", [content])?;
            Ok(Some(connection.last_insert_rowid()))
        }
        Some(id) if blank => {
            delete(connection, id)?;
            Ok(Some(id))
        }
        Some(id) => {
            let changed = connection.execute(
                &format!(
                    "UPDATE notes SET content = ?1, modified_at = {NOW}, deleted_at = NULL
                     WHERE id = ?2"
                ),
                params![content, id],
            )?;
            if changed == 0 {
                return Err(rusqlite::Error::QueryReturnedNoRows);
            }
            Ok(Some(id))
        }
    }
}

pub fn delete(connection: &Connection, id: i64) -> rusqlite::Result<()> {
    connection.execute(
        &format!("UPDATE notes SET deleted_at = {NOW} WHERE id = ?1"),
        [id],
    )?;
    Ok(())
}

pub fn restore(connection: &Connection, id: i64) -> rusqlite::Result<()> {
    connection.execute("UPDATE notes SET deleted_at = NULL WHERE id = ?1", [id])?;
    Ok(())
}

pub fn read(connection: &Connection, id: i64) -> rusqlite::Result<Option<Note>> {
    connection
        .query_row(
            "SELECT id, content FROM notes WHERE id = ?1 AND deleted_at IS NULL",
            [id],
            note,
        )
        .optional()
}

/// The note written just before `id`, or the latest one when starting from a blank page.
pub fn older(connection: &Connection, id: Option<i64>) -> rusqlite::Result<Option<Note>> {
    connection
        .query_row(
            "SELECT id, content FROM notes WHERE id < ?1 AND deleted_at IS NULL
             ORDER BY id DESC LIMIT 1",
            [id.unwrap_or(i64::MAX)],
            note,
        )
        .optional()
}

pub fn newer(connection: &Connection, id: i64) -> rusqlite::Result<Option<Note>> {
    connection
        .query_row(
            "SELECT id, content FROM notes WHERE id > ?1 AND deleted_at IS NULL
             ORDER BY id LIMIT 1",
            [id],
            note,
        )
        .optional()
}

fn match_query(text: &str) -> Option<String> {
    let mut seen = HashSet::new();
    let terms = text
        .split(|character: char| !character.is_alphanumeric())
        .rev()
        .map(str::to_lowercase)
        .filter(|word| word.chars().count() > 2 && !COMMON_WORDS.contains(&word.as_str()))
        .filter(|word| seen.insert(word.clone()))
        .take(MATCH_WORDS)
        // Longer words also match their endings, so "plant" finds "plants".
        .map(|word| match word.chars().count() {
            3 => format!("\"{word}\""),
            _ => format!("\"{word}\"*"),
        })
        .collect::<Vec<_>>();
    (!terms.is_empty()).then(|| terms.join(" OR "))
}

/// Earlier notes that share words with `text`, best match first.
pub fn matching(
    connection: &Connection,
    text: &str,
    exclude: Option<i64>,
    limit: i64,
) -> rusqlite::Result<Vec<Note>> {
    let Some(query) = match_query(text) else {
        return Ok(Vec::new());
    };
    connection
        .prepare_cached(
            "SELECT n.id, n.content FROM notes_fts
             JOIN notes n ON n.id = notes_fts.rowid
             WHERE notes_fts MATCH ?1 AND n.deleted_at IS NULL AND n.id IS NOT ?2
             ORDER BY bm25(notes_fts), n.modified_at DESC
             LIMIT ?3",
        )?
        .query_map(params![query, exclude, limit], note)?
        .collect()
}

pub fn setting(connection: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    connection
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .optional()
}

pub fn set_setting(connection: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn notebook(contents: &[&str]) -> rusqlite::Result<Connection> {
        let connection = Connection::open_in_memory()?;
        initialize(&connection)?;
        for content in contents {
            save(&connection, None, content)?;
        }
        Ok(connection)
    }

    fn matches(connection: &Connection, text: &str) -> rusqlite::Result<Vec<i64>> {
        Ok(matching(connection, text, None, 3)?
            .iter()
            .map(|note| note.id)
            .collect())
    }

    #[test]
    fn upgrades_a_first_version_notebook_without_losing_notes() -> TestResult {
        let connection = Connection::open_in_memory()?;
        connection.execute_batch(
            "CREATE TABLE notes (
                 id INTEGER PRIMARY KEY,
                 content TEXT NOT NULL,
                 created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
                 modified_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
             );
             CREATE VIRTUAL TABLE notes_fts USING fts5(
                 content, content='notes', content_rowid='id'
             );
             INSERT INTO notes (content) VALUES ('Ideas for the garden');
             INSERT INTO notes_fts(notes_fts) VALUES ('rebuild');
             PRAGMA user_version = 1;",
        )?;
        initialize(&connection)?;
        initialize(&connection)?;
        assert_eq!(matches(&connection, "garden")?, [1]);
        Ok(())
    }

    #[test]
    fn autosave_keeps_one_note_per_page() -> TestResult {
        let connection = notebook(&[])?;
        assert_eq!(save(&connection, None, " \n")?, None);
        let id = save(&connection, None, "Fence")?;
        assert_eq!(save(&connection, id, "Fence quote\n")?, id);
        assert_eq!(read(&connection, id.unwrap())?.unwrap().content, "Fence quote\n");
        assert!(older(&connection, id)?.is_none());
        Ok(())
    }

    #[test]
    fn clearing_a_page_deletes_its_note_until_typing_resumes() -> TestResult {
        let connection = notebook(&["Fence quote"])?;
        assert_eq!(save(&connection, Some(1), "")?, Some(1));
        assert!(read(&connection, 1)?.is_none());
        save(&connection, Some(1), "Hedge quote")?;
        assert_eq!(read(&connection, 1)?.unwrap().content, "Hedge quote");
        Ok(())
    }

    #[test]
    fn deleted_notes_can_be_restored_until_the_next_start() -> TestResult {
        let connection = notebook(&["Fence quote"])?;
        delete(&connection, 1)?;
        assert!(matches(&connection, "fence")?.is_empty());
        restore(&connection, 1)?;
        assert_eq!(matches(&connection, "fence")?, [1]);

        delete(&connection, 1)?;
        purge_deleted(&connection)?;
        restore(&connection, 1)?;
        assert!(read(&connection, 1)?.is_none());
        assert!(matches(&connection, "fence")?.is_empty());
        Ok(())
    }

    #[test]
    fn matches_stay_as_more_is_written() -> TestResult {
        let connection = notebook(&["Order native plants for the back garden", "Dentist on Tuesday"])?;
        assert_eq!(matches(&connection, "plant")?, [1]);
        assert_eq!(matches(&connection, "The garden needs more water this week, I think")?, [1]);
        assert!(matches(&connection, "what about the")?.is_empty());
        assert!(matching(&connection, "garden", Some(1), 3)?.is_empty());
        Ok(())
    }

    #[test]
    fn matches_rank_by_shared_words() -> TestResult {
        let connection = notebook(&["Garden party", "Dentist", "Garden fence quote"])?;
        assert_eq!(matches(&connection, "fence for the garden")?, [3, 1]);
        Ok(())
    }

    #[test]
    fn steps_through_notes_in_order() -> TestResult {
        let connection = notebook(&["One", "Two", "Three"])?;
        delete(&connection, 2)?;
        assert_eq!(older(&connection, None)?.unwrap().id, 3);
        assert_eq!(older(&connection, Some(3))?.unwrap().id, 1);
        assert_eq!(newer(&connection, 1)?.unwrap().id, 3);
        assert!(newer(&connection, 3)?.is_none());
        Ok(())
    }
}
