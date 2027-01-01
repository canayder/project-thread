use crate::arrange::{self, Arrangement, Item, Named, Place};
use crate::export::{Contents, Written};
use crate::meaning::{self, Meaning};
use crate::links::{self, Outcome, Page, Pages};
use crate::{examples, model_files, phrases};
use chrono::{DateTime, Local, Utc};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

/// How many of the most recently typed words are used to look for matches.
const MATCH_WORDS: usize = 12;

/// How alike in meaning a note must be to be suggested, and what sharing words adds to that.
const MATCH: f32 = 0.35;
const SHARED_WORDS: f32 = 0.25;

/// Words too common to say anything about what a note is about.
pub const COMMON_WORDS: &[&str] = &[
    "about", "all", "also", "and", "any", "are", "been", "but", "can", "could", "did", "does",
    "for", "from", "get", "got", "had", "has", "have", "her", "him", "his", "how", "into", "its",
    "just", "like", "may", "more", "need", "not", "now", "off", "one", "our", "out", "over", "she",
    "should", "some", "than", "that", "the", "their", "them", "then", "there", "these", "they",
    "this", "too", "very", "want", "was", "were", "what", "when", "where", "which", "who", "why",
    "will", "with", "would", "you", "your", //
    "acaba", "ama", "ancak", "aynı", "bana", "bazı", "belki", "ben", "beni", "benim", "beri",
    "bile", "bir", "biraz", "biri", "biz", "bize", "bizim", "bunu", "bunun", "bütün", "çok",
    "çünkü", "daha", "değil", "diye", "eğer", "fakat", "gibi", "göre", "hangi", "hem", "hep",
    "hepsi", "her", "hiç", "için", "ile", "ise", "işte", "kadar", "karşı", "kendi", "kim",
    "lazım", "nasıl", "neden", "nerede", "niye", "olan", "olarak", "oldu", "olduğu", "olsun",
    "olur", "ona", "onu", "onun", "oysa", "sana", "sanki", "sen", "seni", "senin", "siz", "şey",
    "şimdi", "şöyle", "şunu", "tüm", "var", "veya", "yani", "yok", "zaten",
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
    if version < 3 {
        connection.execute_batch(
            "BEGIN;
             CREATE TABLE groups (id INTEGER PRIMARY KEY, title TEXT NOT NULL);
             -- seen_at is the note's modified_at when it was placed.
             CREATE TABLE places (
                 note_id INTEGER PRIMARY KEY REFERENCES notes (id) ON DELETE CASCADE,
                 group_id INTEGER,
                 x REAL NOT NULL,
                 y REAL NOT NULL,
                 seen_at TEXT NOT NULL
             );
             PRAGMA user_version = 3;
             COMMIT;",
        )?;
    }
    if version < 4 {
        connection.execute_batch(
            "BEGIN;
             -- seen_at is the note's modified_at when its meaning was worked out.
             CREATE TABLE meanings (
                 note_id INTEGER PRIMARY KEY REFERENCES notes (id) ON DELETE CASCADE,
                 seen_at TEXT NOT NULL,
                 meaning BLOB NOT NULL
             );
             PRAGMA user_version = 4;
             COMMIT;",
        )?;
    }
    if version < 5 {
        connection.execute_batch(
            "BEGIN;
             -- What the pages behind links say. The title is empty when a page could not be read,
             -- and again_at says when to try again, if ever.
             CREATE TABLE links (
                 link TEXT PRIMARY KEY,
                 title TEXT NOT NULL,
                 summary TEXT NOT NULL,
                 tries INTEGER NOT NULL,
                 again_at TEXT
             );
             -- Notes with links were read without their pages.
             DELETE FROM meanings
             WHERE note_id IN (SELECT id FROM notes WHERE content LIKE '%http%');
             PRAGMA user_version = 5;
             COMMIT;",
        )?;
    }
    if version < 6 {
        connection.execute_batch(
            "BEGIN;
             -- Times are local. A reminder that is over or cancelled keeps its row without times,
             -- so that the same words in the note don't start it again.
             CREATE TABLE reminders (
                 id INTEGER PRIMARY KEY,
                 note_id INTEGER NOT NULL REFERENCES notes (id) ON DELETE CASCADE,
                 words TEXT NOT NULL,
                 line TEXT NOT NULL,
                 due_at TEXT,
                 repeats TEXT,
                 snoozed_until TEXT,
                 UNIQUE (note_id, words)
             );
             PRAGMA user_version = 6;
             COMMIT;",
        )?;
    }
    if version < 7 {
        connection.execute_batch(
            "BEGIN;
             -- What someone placed or named is left as it is.
             ALTER TABLE places ADD COLUMN by_hand INTEGER NOT NULL DEFAULT 0;
             ALTER TABLE groups ADD COLUMN by_hand INTEGER NOT NULL DEFAULT 0;
             -- Groups could not split before, so all of them are looked at once more.
             UPDATE places SET seen_at = '';
             PRAGMA user_version = 7;
             COMMIT;",
        )?;
    }
    if version < 8 {
        connection.execute_batch(
            "BEGIN;
             -- Where a group with a typed name is while it has no notes, and what its name means.
             -- read_title is the name that the meaning belongs to.
             ALTER TABLE groups ADD COLUMN x REAL;
             ALTER TABLE groups ADD COLUMN y REAL;
             ALTER TABLE groups ADD COLUMN meaning BLOB;
             ALTER TABLE groups ADD COLUMN read_title TEXT;
             UPDATE groups SET (x, y) = (SELECT x, y FROM places WHERE group_id = groups.id);
             PRAGMA user_version = 8;
             COMMIT;",
        )?;
    }
    if version < 9 {
        connection.execute_batch(
            "BEGIN;
             ALTER TABLE notes ADD COLUMN done INTEGER NOT NULL DEFAULT 0;
             -- Someone chose where the group is.
             ALTER TABLE groups ADD COLUMN moved INTEGER NOT NULL DEFAULT 0;
             PRAGMA user_version = 9;
             COMMIT;",
        )?;
    }
    if version < 10 {
        connection.execute_batch(
            "BEGIN;
             -- Someone wants to see the group's notes as a list.
             ALTER TABLE groups ADD COLUMN listed INTEGER NOT NULL DEFAULT 0;
             PRAGMA user_version = 10;
             COMMIT;",
        )?;
    }
    if version < 11 {
        connection.execute_batch(
            "BEGIN;
             -- Came with the app, and nobody has changed it.
             ALTER TABLE notes ADD COLUMN example INTEGER NOT NULL DEFAULT 0;
             ALTER TABLE groups ADD COLUMN example INTEGER NOT NULL DEFAULT 0;
             PRAGMA user_version = 11;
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
                    "UPDATE notes SET content = ?1, modified_at = {NOW}, deleted_at = NULL,
                         example = 0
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

/// Deletes notes for good, as far as anyone can tell. They leave the canvas at once, and are
/// cleared out at the next start like all deleted notes.
pub fn delete_many(connection: &Connection, notes: &[i64]) -> rusqlite::Result<()> {
    let change = connection.unchecked_transaction()?;
    clear_away(&change, notes)?;
    change.commit()
}

pub fn clear_away(connection: &Connection, notes: &[i64]) -> rusqlite::Result<()> {
    for note in notes {
        delete(connection, *note)?;
        // Nothing brings the note back, so its place is free.
        connection.execute("DELETE FROM places WHERE note_id = ?1", [note])?;
    }
    Ok(())
}

/// Deletes a group with the notes that someone was told about, for good. A note that joined it
/// after that was not agreed to, so it stays, and the group with it.
pub fn delete_group(connection: &Connection, group: i64, notes: &[i64]) -> rusqlite::Result<()> {
    let change = connection.unchecked_transaction()?;
    clear_away(&change, notes)?;
    change.execute(
        "DELETE FROM groups WHERE id = ?1 AND id NOT IN
             (SELECT p.group_id FROM places p JOIN notes n ON n.id = p.note_id
              WHERE p.group_id IS NOT NULL AND n.deleted_at IS NULL)",
        [group],
    )?;
    change.commit()
}

/// Shows a group as a list, or as cards again. Its notes keep their places for when that happens.
pub fn list_group(connection: &Connection, group: i64, listed: bool) -> rusqlite::Result<()> {
    connection.execute("UPDATE groups SET listed = ?2 WHERE id = ?1", params![group, listed])?;
    Ok(())
}

/// Marks notes as done, or as not done. That is not a change to what they say.
pub fn mark(connection: &Connection, notes: &[i64], done: bool) -> rusqlite::Result<()> {
    let change = connection.unchecked_transaction()?;
    for note in notes {
        change.execute("UPDATE notes SET done = ?2 WHERE id = ?1", params![note, done])?;
    }
    change.commit()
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
            "SELECT id, content FROM notes WHERE id < ?1 AND deleted_at IS NULL AND NOT example
             ORDER BY id DESC LIMIT 1",
            [id.unwrap_or(i64::MAX)],
            note,
        )
        .optional()
}

pub fn newer(connection: &Connection, id: i64) -> rusqlite::Result<Option<Note>> {
    connection
        .query_row(
            "SELECT id, content FROM notes WHERE id > ?1 AND deleted_at IS NULL AND NOT example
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

/// Earlier notes about the same thing as `text`, best match first, with page titles in place of
/// links. Without its meaning, only
/// notes that share words with it are found.
pub fn matching(
    connection: &Connection,
    text: &str,
    meaning: Option<&Meaning>,
    exclude: Option<i64>,
    limit: usize,
) -> rusqlite::Result<Vec<Note>> {
    let Some(query) = match_query(text) else {
        return Ok(Vec::new());
    };
    // Sharing words counts towards a match too, so more of them are ranked than are returned.
    let by_words: Vec<i64> = connection
        .prepare_cached(
            "SELECT n.id FROM notes_fts
             JOIN notes n ON n.id = notes_fts.rowid
             WHERE notes_fts MATCH ?1 AND n.deleted_at IS NULL AND NOT n.example AND n.id IS NOT ?2
             ORDER BY bm25(notes_fts), n.modified_at DESC
             LIMIT ?3",
        )?
        .query_map(params![query, exclude, 3 * limit as i64], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let ranked = match meaning {
        None => by_words,
        Some(meaning) => {
            let mut found: Vec<(f32, i64)> = connection
                .prepare_cached(
                    "SELECT n.id, m.meaning FROM meanings m JOIN notes n ON n.id = m.note_id
                     WHERE n.deleted_at IS NULL AND NOT n.example AND n.id IS NOT ?1",
                )?
                .query_map([exclude], |row| {
                    let id = row.get(0)?;
                    let theirs = meaning::from_bytes(row.get_ref(1)?.as_blob()?);
                    Ok((meaning::alike(meaning, &theirs), id))
                })?
                .collect::<rusqlite::Result<_>>()?;
            for (alike, id) in &mut found {
                if let Some(rank) = by_words.iter().position(|other| other == id) {
                    *alike += SHARED_WORDS / (1.0 + rank as f32);
                }
            }
            found.retain(|(alike, _)| *alike >= MATCH);
            found.sort_by(|a, b| b.0.total_cmp(&a.0));
            // Notes the model has not read yet can still match by their words.
            let mut ranked: Vec<i64> = found.into_iter().map(|(_, id)| id).take(limit).collect();
            let unread = without_meaning(connection, 50)?;
            ranked.extend(
                by_words.iter().filter(|id| unread.iter().any(|(note, _)| note.id == **id)),
            );
            let mut seen = HashSet::new();
            ranked.retain(|id| seen.insert(*id));
            ranked
        }
    };
    let pages = pages(connection)?;
    ranked
        .into_iter()
        .take(limit)
        .filter_map(|id| read(connection, id).transpose())
        .map(|note| {
            let note = note?;
            Ok(Note { content: links::with_titles(&note.content, &pages), ..note })
        })
        .collect()
}

/// The part of a note that says what it is about, with the pages behind its links.
pub fn about(content: &str, pages: &Pages) -> String {
    links::with_pages(&phrases::subject(content), pages)
}

/// What is known about the pages behind links.
pub fn pages(connection: &Connection) -> rusqlite::Result<Pages> {
    connection
        .prepare_cached("SELECT link, title, summary FROM links WHERE title <> ''")?
        .query_map([], |row| {
            Ok((row.get(0)?, Page { title: row.get(1)?, summary: row.get(2)? }))
        })?
        .collect()
}

fn linked(connection: &Connection, writing: bool) -> rusqlite::Result<Vec<String>> {
    let contents = connection
        .prepare_cached(
            "SELECT content FROM notes WHERE deleted_at IS NULL AND content LIKE '%http%'
             ORDER BY modified_at DESC",
        )?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    let mut seen = HashSet::new();
    let mut links: Vec<String> =
        contents.iter().flat_map(|content| links::in_text(content, writing)).collect();
    links.retain(|link| seen.insert(link.clone()));
    Ok(links)
}

/// Links whose pages should be read now, latest note first. While someone is writing, a link at
/// the end of a note is left out, because it may be half typed.
pub fn links_to_read(connection: &Connection, writing: bool) -> rusqlite::Result<Vec<String>> {
    let links = linked(connection, writing)?;
    if links.is_empty() {
        return Ok(links);
    }
    let settled: HashSet<String> = connection
        .prepare_cached(&format!(
            "SELECT link FROM links WHERE again_at IS NULL OR again_at > {NOW}"
        ))?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(links.into_iter().filter(|link| !settled.contains(link)).collect())
}

/// Keeps what a page says, and has the notes that link to it read and placed again.
pub fn save_page(connection: &Connection, link: &str, outcome: &Outcome) -> rusqlite::Result<()> {
    let change = connection.unchecked_transaction()?;
    let nothing = Page::default();
    let page = if let Outcome::Read(page) = outcome { page } else { &nothing };
    // A busy site is tried again after 2 minutes, then 4, 8 and so on.
    let tries: u32 = change
        .query_row("SELECT tries FROM links WHERE link = ?1", [link], |row| row.get(0))
        .optional()?
        .unwrap_or(0);
    let again = (*outcome == Outcome::Unreachable && tries < 10)
        .then(|| format!("+{} minutes", 2 << tries));
    change.execute(
        "INSERT INTO links (link, title, summary, tries, again_at) VALUES (?1, ?2, ?3, 1,
             CASE WHEN ?4 IS NOT NULL THEN strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?4) END)
         ON CONFLICT (link) DO UPDATE
         SET title = excluded.title, summary = excluded.summary, tries = tries + 1,
             again_at = excluded.again_at",
        params![link, page.title, page.summary, again],
    )?;
    if matches!(outcome, Outcome::Read(_)) {
        let notes = change
            .prepare("SELECT id, content FROM notes WHERE instr(content, ?1) > 0")?
            .query_map([link], note)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for Note { id, content } in notes {
            change.execute("DELETE FROM meanings WHERE note_id = ?1", [id])?;
            if links::is_only_links(&content) {
                // Its place was a guess from the address alone.
                change.execute("DELETE FROM places WHERE note_id = ?1", [id])?;
            } else {
                change.execute("UPDATE places SET seen_at = '' WHERE note_id = ?1", [id])?;
            }
        }
    }
    change.commit()
}

/// Forgets pages that no note links to any more.
pub fn forget_unused_links(connection: &Connection) -> rusqlite::Result<()> {
    let used: HashSet<String> = linked(connection, false)?.into_iter().collect();
    let known = connection
        .prepare("SELECT link FROM links")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    for link in known.iter().filter(|link| !used.contains(*link)) {
        connection.execute("DELETE FROM links WHERE link = ?1", [link])?;
    }
    Ok(())
}

/// Notes whose meaning is unknown or out of date, latest first, each with its modified_at.
pub fn without_meaning(
    connection: &Connection,
    limit: i64,
) -> rusqlite::Result<Vec<(Note, String)>> {
    connection
        .prepare_cached(
            "SELECT n.id, n.content, n.modified_at
             FROM notes n LEFT JOIN meanings m ON m.note_id = n.id
             WHERE n.deleted_at IS NULL AND m.seen_at IS NOT n.modified_at
             ORDER BY n.modified_at DESC LIMIT ?1",
        )?
        .query_map([limit], |row| Ok((note(row)?, row.get(2)?)))?
        .collect()
}

pub fn save_meaning(
    connection: &Connection,
    id: i64,
    modified_at: &str,
    meaning: &[f32],
) -> rusqlite::Result<()> {
    // The note may have been cleared out meanwhile.
    connection
        .prepare_cached(
            "INSERT INTO meanings (note_id, seen_at, meaning)
             SELECT id, ?2, ?3 FROM notes WHERE id = ?1
             ON CONFLICT (note_id) DO UPDATE
             SET seen_at = excluded.seen_at, meaning = excluded.meaning",
        )?
        .execute(params![id, modified_at, meaning::to_bytes(meaning)])?;
    Ok(())
}

/// Names that someone typed and whose meaning is unknown, each with its group.
pub fn titles_without_meaning(connection: &Connection) -> rusqlite::Result<Vec<(i64, String)>> {
    connection
        .prepare_cached("SELECT id, title FROM groups WHERE by_hand AND read_title IS NOT title")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect()
}

pub fn save_title_meaning(
    connection: &Connection,
    group: i64,
    title: &str,
    meaning: &[f32],
) -> rusqlite::Result<()> {
    // If the name was changed meanwhile, it is read again.
    connection.execute(
        "UPDATE groups SET meaning = ?2, read_title = ?3 WHERE id = ?1",
        params![group, meaning::to_bytes(meaning), title],
    )?;
    Ok(())
}

/// Forgets meanings that came from another model, which can't be compared with new ones.
pub fn use_model(connection: &Connection) -> rusqlite::Result<()> {
    if setting(connection, "model")?.as_deref() != Some(model_files::VERSION) {
        connection.execute("DELETE FROM meanings", [])?;
        connection.execute("UPDATE groups SET read_title = NULL", [])?;
        set_setting(connection, "model", model_files::VERSION)?;
    }
    Ok(())
}

/// Whether the canvas is grouped by meaning. Until the model has read every note, it is by words.
pub fn by_meaning(connection: &Connection) -> rusqlite::Result<bool> {
    Ok(setting(connection, "grouped_by")?.as_deref() == Some(model_files::VERSION))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Reason {
    /// Notes may have changed since the last time.
    Changes,
    /// Someone moved notes or renamed a group, so titles may be out of date.
    ByHand,
    /// All notes get new places by meaning, except where someone chose the place.
    Afresh,
}

pub struct ToArrange {
    pub items: Vec<Item>,
    pub named: Vec<Named>,
    pub by_meaning: bool,
    /// The modified_at of each note that will be up to date once this is arranged.
    seen: HashMap<i64, String>,
}

/// Every note with its place, for arranging, or None when nothing changed since the last time.
pub fn to_arrange(
    connection: &Connection,
    reason: Reason,
) -> rusqlite::Result<Option<ToArrange>> {
    let afresh = reason == Reason::Afresh;
    let by_meaning = afresh || by_meaning(connection)?;
    // By meaning, a note that has a place waits until its new meaning is known.
    let waiting: bool = connection.query_row(
        "SELECT EXISTS (
             SELECT 1 FROM notes n
             LEFT JOIN places p ON p.note_id = n.id
             LEFT JOIN meanings m ON m.note_id = n.id
             WHERE n.deleted_at IS NULL AND (p.seen_at IS NULL OR
                 (p.seen_at <> n.modified_at AND (NOT ?1 OR m.seen_at = n.modified_at)))
         )",
        [by_meaning],
        |row| row.get(0),
    )?;
    if !waiting && reason == Reason::Changes {
        return Ok(None);
    }
    let pages = pages(connection)?;
    let mut seen = HashMap::new();
    let items = connection
        .prepare(
            "SELECT n.id, n.content, n.modified_at, p.seen_at, p.group_id, p.x, p.y,
                 m.seen_at IS n.modified_at, CASE WHEN ?1 THEN m.meaning END,
                 ifnull(p.by_hand, 0), ifnull(g.by_hand, 0),
                 ifnull(g.moved OR g.listed, 0)
             FROM notes n
             LEFT JOIN places p ON p.note_id = n.id
             LEFT JOIN meanings m ON m.note_id = n.id
             LEFT JOIN groups g ON g.id = p.group_id
             WHERE n.deleted_at IS NULL ORDER BY n.id",
        )?
        .query_map([by_meaning], |row| {
            let id = row.get(0)?;
            let modified_at: String = row.get(2)?;
            let seen_at: Option<String> = row.get(3)?;
            let known = !by_meaning || row.get(7)?;
            let changed = known && seen_at.as_ref().is_some_and(|seen_at| *seen_at != modified_at);
            let (by_hand, in_named_group, chosen) = (row.get(9)?, row.get(10)?, row.get(11)?);
            let place = match seen_at {
                Some(_) if !afresh || by_hand || in_named_group || chosen => Some(Place {
                    group: row.get(4)?,
                    x: row.get(5)?,
                    y: row.get(6)?,
                }),
                _ => None,
            };
            if known {
                seen.insert(id, modified_at);
            }
            let meaning = row.get_ref(8)?.as_blob_or_null()?.map(meaning::from_bytes);
            let content = about(&row.get::<_, String>(1)?, &pages);
            Ok(Item { id, content, place, changed, meaning, by_hand, in_named_group })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let named = connection
        .prepare(
            "SELECT id, title, x, y, CASE WHEN ?1 AND read_title = title THEN meaning END
             FROM groups WHERE by_hand AND x IS NOT NULL ORDER BY id",
        )?
        .query_map([by_meaning], |row| {
            Ok(Named {
                group: row.get(0)?,
                title: row.get(1)?,
                x: row.get(2)?,
                y: row.get(3)?,
                meaning: row.get_ref(4)?.as_blob_or_null()?.map(meaning::from_bytes),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Some(ToArrange { items, named, by_meaning, seen }))
}

pub fn save_arrangement(
    connection: &Connection,
    arrangement: &Arrangement,
    arranged: &ToArrange,
) -> rusqlite::Result<()> {
    let change = connection.unchecked_transaction()?;
    {
        let mut place = change.prepare(
            "INSERT INTO places (note_id, group_id, x, y, seen_at) VALUES (?1, ?2, ?3, ?4, '')
             ON CONFLICT (note_id) DO UPDATE
             SET group_id = excluded.group_id, x = excluded.x, y = excluded.y",
        )?;
        for (id, spot) in &arrangement.placed {
            place.execute(params![id, spot.group, spot.x, spot.y])?;
        }
        let mut mark = change
            .prepare("UPDATE places SET seen_at = ?2 WHERE note_id = ?1 AND seen_at <> ?2")?;
        for (id, modified_at) in &arranged.seen {
            mark.execute(params![id, modified_at])?;
        }
        // A group with a name someone typed stays, even without notes. It keeps the place of its
        // oldest note for when that happens.
        change.execute(
            "DELETE FROM groups WHERE NOT by_hand AND id NOT IN
                 (SELECT p.group_id FROM places p JOIN notes n ON n.id = p.note_id
                  WHERE p.group_id IS NOT NULL AND n.deleted_at IS NULL)",
            [],
        )?;
        change.execute(
            "UPDATE groups SET (x, y) = (p.x, p.y)
             FROM (SELECT group_id, min(note_id), x, y FROM places GROUP BY group_id) p
             WHERE p.group_id = groups.id",
            [],
        )?;
        let mut group = change.prepare(
            "INSERT INTO groups (id, title) VALUES (?1, ?2)
             ON CONFLICT (id) DO UPDATE SET title = excluded.title WHERE NOT by_hand",
        )?;
        for (id, title) in &arrangement.titles {
            group.execute(params![id, title])?;
        }
        if arranged.by_meaning {
            set_setting(&change, "grouped_by", model_files::VERSION)?;
        }
    }
    change.commit()
}

/// Where someone drops notes on the canvas.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    New,
    Loose,
    Group(i64),
}

fn next_group(connection: &Connection) -> rusqlite::Result<i64> {
    connection.query_row(
        "SELECT 1 + max(ifnull((SELECT max(id) FROM groups), 0),
             ifnull((SELECT max(group_id) FROM places), 0))",
        [],
        |row| row.get(0),
    )
}

struct Taken {
    group: Option<i64>,
    x: f64,
    y: f64,
    /// Held by the title of a group without notes.
    empty: bool,
}

/// Every place on the canvas that is taken when some notes are not counted.
fn taken(connection: &Connection, without: &[i64]) -> rusqlite::Result<Vec<Taken>> {
    let mut taken = connection
        .prepare("SELECT note_id, group_id, x, y FROM places")?
        .query_map([], |row| {
            let (group, x, y) = (row.get(1)?, row.get(2)?, row.get(3)?);
            Ok((row.get(0)?, Taken { group, x, y, empty: false }))
        })?
        .filter(|found| !matches!(found, Ok((note, _)) if without.contains(note)))
        .map(|found| found.map(|(_, place)| place))
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let named = connection
        .prepare("SELECT id, x, y FROM groups WHERE by_hand AND x IS NOT NULL")?
        .query_map([], |row| {
            Ok(Taken { group: Some(row.get(0)?), x: row.get(1)?, y: row.get(2)?, empty: true })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for title in named {
        if taken.iter().all(|place| place.group != title.group) {
            taken.push(title);
        }
    }
    Ok(taken)
}

/// Puts notes where someone dropped them, near a point on the canvas.
pub fn move_notes(
    connection: &Connection,
    notes: &[i64],
    target: Target,
    point: (f64, f64),
) -> rusqlite::Result<()> {
    let change = connection.unchecked_transaction()?;
    let group = match target {
        Target::Loose => None,
        Target::Group(group) => Some(group),
        Target::New => Some(next_group(&change)?),
    };
    let (mut staying, mut point) = (taken(&change, notes)?, point);
    if group.is_some() && taken(&change, &[])?.iter().all(|place| place.group != group || place.empty) {
        // The first notes of a group without notes go where its title is.
        if let Some(place) = staying.iter().find(|place| place.group == group) {
            point = (place.x, place.y);
        }
    }
    staying.retain(|place| !place.empty || place.group != group);
    let staying: Vec<Place> = staying
        .into_iter()
        .map(|Taken { group, x, y, .. }| Place { group, x, y })
        .collect();
    let places = arrange::places_near(point, group, notes.len(), &staying);
    for (note, place) in notes.iter().zip(places) {
        change.execute(
            "UPDATE places SET group_id = ?2, x = ?3, y = ?4, by_hand = 1 WHERE note_id = ?1",
            params![note, place.group, place.x, place.y],
        )?;
    }
    change.commit()
}

/// Moves a whole group by a distance on the canvas, or the loose notes when there is no group. What
/// belongs to the group doesn't change.
pub fn move_group(
    connection: &Connection,
    group: Option<i64>,
    by: (f64, f64),
) -> rusqlite::Result<()> {
    let change = connection.unchecked_transaction()?;
    let spot = |row: &Row| Ok((row.get(0)?, row.get(1)?));
    let mut shape: Vec<(f64, f64)> = change
        .prepare(
            "SELECT p.x, p.y FROM places p JOIN notes n ON n.id = p.note_id
             WHERE p.group_id IS ?1 AND n.deleted_at IS NULL",
        )?
        .query_map([group], spot)?
        .collect::<rusqlite::Result<_>>()?;
    if shape.is_empty() {
        // Only its title is on the canvas.
        shape = change
            .prepare("SELECT x, y FROM groups WHERE id = ?1 AND x IS NOT NULL")?
            .query_map([group], spot)?
            .collect::<rusqlite::Result<_>>()?;
    }
    let staying: Vec<Place> = taken(&change, &[])?
        .into_iter()
        .filter(|place| place.group != group)
        .map(|Taken { group, x, y, .. }| Place { group, x, y })
        .collect();
    let (x, y) = arrange::shift(&shape, by, &staying);
    change.execute(
        "UPDATE places SET x = x + ?2, y = y + ?3 WHERE group_id IS ?1",
        params![group, x, y],
    )?;
    change.execute(
        "UPDATE groups SET x = x + ?2, y = y + ?3, moved = 1 WHERE id = ?1",
        params![group, x, y],
    )?;
    change.commit()
}

fn tidy(title: &str) -> String {
    title.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Starts a group without notes near a point on the canvas.
pub fn add_group(
    connection: &Connection,
    title: &str,
    point: (f64, f64),
) -> rusqlite::Result<()> {
    let title = tidy(title);
    if title.is_empty() {
        return Ok(());
    }
    let group = next_group(connection)?;
    let staying: Vec<Place> = taken(connection, &[])?
        .into_iter()
        .map(|Taken { group, x, y, .. }| Place { group, x, y })
        .collect();
    let place = arrange::places_near(point, Some(group), 1, &staying)[0];
    connection.execute(
        "INSERT INTO groups (id, title, by_hand, x, y) VALUES (?1, ?2, 1, ?3, ?4)",
        params![group, title, place.x, place.y],
    )?;
    Ok(())
}

/// Gives a group a name of someone's own. Without one, it is named automatically again, or is gone
/// if it has no notes.
pub fn rename_group(connection: &Connection, id: i64, title: &str) -> rusqlite::Result<()> {
    let title = tidy(title);
    connection.execute(
        "UPDATE groups SET title = ?2, by_hand = ?3, example = 0 WHERE id = ?1",
        params![id, title, !title.is_empty()],
    )?;
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct Card {
    id: i64,
    /// The start of the note, as much as fits on its card.
    text: String,
    group: Option<i64>,
    x: f64,
    y: f64,
    done: bool,
}

#[derive(Debug, Serialize)]
pub struct Canvas {
    pub cards: Vec<Card>,
    pub titles: HashMap<i64, String>,
    /// Groups that have a title and no notes.
    pub empty: Vec<Empty>,
    /// Groups that are shown as a list.
    pub listed: Vec<i64>,
    /// Notes that came with the app.
    pub examples: Vec<i64>,
}

#[derive(Debug, Serialize)]
pub struct Empty {
    pub id: i64,
    x: f64,
    y: f64,
}

/// As much of a note as fits on its card, in characters.
const CARD_TEXT: usize = 240;

pub fn canvas(connection: &Connection) -> rusqlite::Result<Canvas> {
    let pages = pages(connection)?;
    let cards = connection
        .prepare(
            "SELECT n.id, substr(trim(n.content, char(9, 10, 13, 32)), 1, 2000), p.group_id, p.x, p.y,
                 n.done
             FROM notes n JOIN places p ON p.note_id = n.id
             WHERE n.deleted_at IS NULL ORDER BY n.id",
        )?
        .query_map([], |row| {
            let text = links::with_titles(row.get_ref(1)?.as_str()?, &pages);
            Ok(Card {
                id: row.get(0)?,
                text: text.chars().take(CARD_TEXT).collect(),
                group: row.get(2)?,
                x: row.get(3)?,
                y: row.get(4)?,
                done: row.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let titles = connection
        .prepare("SELECT id, title FROM groups")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let empty = connection
        .prepare(
            "SELECT id, x, y FROM groups WHERE by_hand AND x IS NOT NULL AND id NOT IN
                 (SELECT p.group_id FROM places p JOIN notes n ON n.id = p.note_id
                  WHERE p.group_id IS NOT NULL AND n.deleted_at IS NULL)
             ORDER BY id",
        )?
        .query_map([], |row| Ok(Empty { id: row.get(0)?, x: row.get(1)?, y: row.get(2)? }))?
        .collect::<rusqlite::Result<_>>()?;
    let listed = connection
        .prepare("SELECT id FROM groups WHERE listed ORDER BY id")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Canvas { cards, titles, empty, listed, examples: examples::left(connection)? })
}

/// Everything in a group, oldest note first, to take out of the app.
pub fn contents(connection: &Connection, group: i64) -> rusqlite::Result<Contents> {
    let title =
        connection.query_row("SELECT title FROM groups WHERE id = ?1", [group], |row| row.get(0))?;
    let notes = connection
        .prepare(
            "SELECT n.content, n.created_at, n.done FROM notes n JOIN places p ON p.note_id = n.id
             WHERE p.group_id = ?1 AND n.deleted_at IS NULL ORDER BY n.id",
        )?
        .query_map([group], |row| {
            let written: DateTime<Utc> = row.get(1)?;
            Ok(Written {
                text: row.get(0)?,
                date: written.with_timezone(&Local).date_naive(),
                done: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Contents { title, notes })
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
        Ok(matching(connection, text, None, None, 3)?
            .iter()
            .map(|note| note.id)
            .collect())
    }

    fn arrange(connection: &Connection, reason: Reason) -> rusqlite::Result<()> {
        let waiting = to_arrange(connection, reason)?.expect("something to arrange");
        let arrangement = crate::arrange::arrange(&waiting.items, &waiting.named, waiting.by_meaning);
        save_arrangement(connection, &arrangement, &waiting)
    }

    /// Gives each note without a meaning one that points along its first letter.
    fn read_all(connection: &Connection) -> rusqlite::Result<()> {
        for (note, modified_at) in without_meaning(connection, 100)? {
            save_meaning(connection, note.id, &modified_at, &pretend_meaning(&note.content))?;
        }
        Ok(())
    }

    fn pretend_meaning(text: &str) -> Meaning {
        let mut meaning = vec![0.0; meaning::SIZE];
        meaning[usize::from(text.as_bytes()[0])] = 1.0;
        meaning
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
        assert!(matching(&connection, "garden", None, Some(1), 3)?.is_empty());
        Ok(())
    }

    #[test]
    fn matches_rank_by_shared_words() -> TestResult {
        let connection = notebook(&["Garden party", "Dentist", "Garden fence quote"])?;
        assert_eq!(matches(&connection, "fence for the garden")?, [3, 1]);
        Ok(())
    }

    #[test]
    fn arranging_places_every_note_once() -> TestResult {
        let connection = notebook(&["Garden fence", "Garden plants", "Garden hedge", "Dentist"])?;
        arrange(&connection, Reason::Changes)?;
        assert!(to_arrange(&connection, Reason::Changes)?.is_none());

        let before = canvas(&connection)?;
        assert_eq!(before.cards.len(), 4);
        assert_eq!(before.titles.len(), 1);

        save(&connection, None, "Garden bench")?;
        delete(&connection, 4)?;
        arrange(&connection, Reason::Changes)?;
        let after = canvas(&connection)?;
        assert_eq!(after.cards.len(), 4);
        for (old, new) in before.cards.iter().zip(&after.cards).take(3) {
            assert_eq!((old.x, old.y, old.group), (new.x, new.y, new.group));
        }

        purge_deleted(&connection)?;
        let places: i64 =
            connection.query_row("SELECT count(*) FROM places", [], |row| row.get(0))?;
        assert_eq!(places, 4);
        Ok(())
    }

    #[test]
    fn moves_and_names_by_hand_are_kept() -> TestResult {
        let connection = notebook(&["Garden fence", "Garden plants", "Garden hedge", "Dentist"])?;
        arrange(&connection, Reason::Changes)?;
        let group = |id: i64| -> rusqlite::Result<Option<i64>> {
            connection.query_row("SELECT group_id FROM places WHERE note_id = ?1", [id], |row| row.get(0))
        };
        let garden = group(1)?.expect("a group");
        rename_group(&connection, garden, "  My  garden ")?;
        move_notes(&connection, &[3, 4], Target::New, (2000.0, 0.0))?;
        arrange(&connection, Reason::ByHand)?;
        let own = group(3)?.expect("a new group");
        assert_ne!(own, garden);
        assert_eq!(group(4)?, Some(own));
        let titles = canvas(&connection)?.titles;
        assert_eq!(titles[&garden], "My garden");
        assert!(!titles[&own].is_empty());

        // Neither a rewrite nor a whole new arrangement undoes it.
        save(&connection, Some(3), "Garden plants and fence")?;
        read_all(&connection)?;
        arrange(&connection, Reason::Afresh)?;
        assert_eq!((group(1)?, group(3)?, group(4)?), (Some(garden), Some(own), Some(own)));
        assert_eq!(canvas(&connection)?.titles[&garden], "My garden");

        move_notes(&connection, &[4], Target::Loose, (0.0, 2000.0))?;
        rename_group(&connection, garden, "")?;
        arrange(&connection, Reason::ByHand)?;
        assert_eq!(group(4)?, None);
        let title = &canvas(&connection)?.titles[&garden];
        assert!(!title.is_empty() && title != "My garden");
        Ok(())
    }

    #[test]
    fn upgrading_splits_a_group_that_was_mixed_before() -> TestResult {
        let connection =
            notebook(&["Space", "Sun", "Stars", "Saturn", "Test", "Trial", "Try"])?;
        read_all(&connection)?;
        // Everything in one group, the way versions before 7 left it.
        connection.execute_batch(
            "INSERT INTO places (note_id, group_id, x, y, seen_at)
             SELECT id, 1, 264 * id, 0, modified_at FROM notes;
             INSERT INTO groups (id, title) VALUES (1, 'Study');
             ALTER TABLE places DROP COLUMN by_hand;
             ALTER TABLE groups DROP COLUMN by_hand;
             ALTER TABLE groups DROP COLUMN x;
             ALTER TABLE groups DROP COLUMN y;
             ALTER TABLE groups DROP COLUMN meaning;
             ALTER TABLE groups DROP COLUMN read_title;
             ALTER TABLE groups DROP COLUMN moved;
             ALTER TABLE groups DROP COLUMN listed;
             ALTER TABLE notes DROP COLUMN done;
             ALTER TABLE notes DROP COLUMN example;
             ALTER TABLE groups DROP COLUMN example;
             PRAGMA user_version = 6;",
        )?;
        set_setting(&connection, "grouped_by", model_files::VERSION)?;
        initialize(&connection)?;
        arrange(&connection, Reason::Changes)?;
        let Canvas { cards, titles, .. } = canvas(&connection)?;
        let groups: Vec<_> = cards.iter().map(|card| card.group).collect();
        assert_eq!(groups[..4], [Some(1); 4]);
        assert!(groups[4].is_some_and(|group| group != 1));
        assert_eq!(groups[4..], [groups[4]; 3]);
        assert_eq!(titles.len(), 2);
        // The notes that stay did not move, and nothing is left to do.
        assert!(cards[..4].iter().all(|card| (card.x, card.y) == (264.0 * card.id as f64, 0.0)));
        assert!(to_arrange(&connection, Reason::Changes)?.is_none());
        Ok(())
    }

    #[test]
    fn a_new_note_joins_a_named_group_and_leaves_its_name() -> TestResult {
        let connection = notebook(&["Garden fence", "Garden plants", "Garden hedge"])?;
        arrange(&connection, Reason::Changes)?;
        rename_group(&connection, 1, "Outside")?;
        save(&connection, None, "Garden shed")?;
        arrange(&connection, Reason::Changes)?;
        let Canvas { cards, titles, .. } = canvas(&connection)?;
        assert!(cards.iter().all(|card| card.group == Some(1)));
        assert_eq!(titles, HashMap::from([(1, "Outside".to_string())]));
        Ok(())
    }

    #[test]
    fn a_name_comes_back_with_a_restored_note() -> TestResult {
        let connection = notebook(&["Garden fence", "Dentist"])?;
        arrange(&connection, Reason::Changes)?;
        move_notes(&connection, &[1], Target::New, (0.0, 0.0))?;
        arrange(&connection, Reason::ByHand)?;
        rename_group(&connection, 1, "Outside")?;
        delete(&connection, 1)?;
        arrange(&connection, Reason::ByHand)?;
        restore(&connection, 1)?;
        arrange(&connection, Reason::ByHand)?;
        assert_eq!(canvas(&connection)?.titles[&1], "Outside");
        // Even when the note is gone for good, the group stays until its name is cleared.
        delete(&connection, 1)?;
        purge_deleted(&connection)?;
        arrange(&connection, Reason::ByHand)?;
        let Canvas { titles, empty, .. } = canvas(&connection)?;
        assert_eq!((titles[&1].as_str(), empty.len()), ("Outside", 1));
        rename_group(&connection, 1, " ")?;
        arrange(&connection, Reason::ByHand)?;
        let Canvas { titles, empty, .. } = canvas(&connection)?;
        assert!(titles.is_empty() && empty.is_empty());
        Ok(())
    }

    #[test]
    fn a_title_waits_for_notes_that_fit_it() -> TestResult {
        let connection = notebook(&["Alarm", "Zebra"])?;
        set_setting(&connection, "grouped_by", model_files::VERSION)?;
        read_all(&connection)?;
        arrange(&connection, Reason::Changes)?;
        add_group(&connection, "  ", (0.0, 0.0))?;
        assert!(canvas(&connection)?.empty.is_empty());

        add_group(&connection, " Animals  I know ", (2640.0, 0.0))?;
        arrange(&connection, Reason::ByHand)?;
        let Canvas { cards, titles, empty, .. } = canvas(&connection)?;
        let group = empty[0].id;
        assert_eq!((empty[0].x, empty[0].y), (2640.0, 0.0));
        assert_eq!(titles[&group], "Animals I know");
        assert!(cards.iter().all(|card| card.group.is_none()));

        // Once the title has been read, a loose note that fits moves to where the title is.
        let waiting = titles_without_meaning(&connection)?;
        assert_eq!(waiting, [(group, "Animals I know".to_string())]);
        save_title_meaning(&connection, group, "Animals I know", &pretend_meaning("Animals"))?;
        assert!(titles_without_meaning(&connection)?.is_empty());
        arrange(&connection, Reason::ByHand)?;
        let Canvas { cards, empty, .. } = canvas(&connection)?;
        assert!(empty.is_empty());
        assert_eq!((cards[0].group, cards[0].x, cards[0].y), (Some(group), 2640.0, 0.0));
        assert_eq!(cards[1].group, None);

        // So does one that is written later. A new name is read again.
        save(&connection, None, "Ant")?;
        read_all(&connection)?;
        arrange(&connection, Reason::Changes)?;
        assert_eq!(canvas(&connection)?.cards[2].group, Some(group));
        rename_group(&connection, group, "Zoo")?;
        assert_eq!(titles_without_meaning(&connection)?.len(), 1);
        Ok(())
    }

    #[test]
    fn groups_without_notes_keep_their_places() -> TestResult {
        let connection = notebook(&["Garden", "Dentist"])?;
        arrange(&connection, Reason::Changes)?;
        // Two titles on one spot end up beside each other, and away from the notes.
        for title in ["Lisbon", "Recipes"] {
            add_group(&connection, title, (0.0, 0.0))?;
        }
        arrange(&connection, Reason::ByHand)?;
        let Canvas { cards, empty, .. } = canvas(&connection)?;
        let mut spots: Vec<_> = cards.iter().map(|card| (card.x, card.y)).collect();
        spots.extend(empty.iter().map(|group| (group.x, group.y)));
        for (index, a) in spots.iter().enumerate() {
            assert!(spots[..index].iter().all(|b| a != b));
        }

        // A note dropped on a title takes the place of the empty group.
        let (lisbon, recipes) = (&empty[0], &empty[1]);
        move_notes(&connection, &[2], Target::Group(lisbon.id), (lisbon.x + 90.0, lisbon.y - 70.0))?;
        arrange(&connection, Reason::ByHand)?;
        let Canvas { cards, empty, .. } = canvas(&connection)?;
        assert_eq!((cards[1].x, cards[1].y), (lisbon.x, lisbon.y));
        assert_eq!(empty.iter().map(|group| group.id).collect::<Vec<_>>(), [recipes.id]);

        // When its last note leaves, the title is still there.
        move_notes(&connection, &[2], Target::New, (lisbon.x, lisbon.y))?;
        arrange(&connection, Reason::ByHand)?;
        let Canvas { cards, titles, empty, .. } = canvas(&connection)?;
        assert_eq!((empty[0].id, empty[0].x, empty[0].y), (lisbon.id, lisbon.x, lisbon.y));
        assert_ne!((cards[1].x, cards[1].y), (lisbon.x, lisbon.y));
        assert_eq!(titles[&lisbon.id], "Lisbon");
        Ok(())
    }

    #[test]
    fn a_whole_group_moves_with_its_name() -> TestResult {
        let connection = notebook(&["Garden", "Dentist"])?;
        arrange(&connection, Reason::Changes)?;
        add_group(&connection, "Mine", (2640.0, 0.0))?;
        move_notes(&connection, &[1, 2], Target::Group(1), (2640.0, 0.0))?;
        move_notes(&connection, &[1, 2], Target::Group(1), (0.0, 3680.0))?;
        arrange(&connection, Reason::ByHand)?;
        let Canvas { cards, empty, .. } = canvas(&connection)?;
        assert!(empty.is_empty());
        assert_eq!((cards[0].group, cards[0].x, cards[0].y), (Some(1), 0.0, 3680.0));
        Ok(())
    }

    #[test]
    fn upgrades_from_the_version_before_done_and_moved() -> TestResult {
        let connection = notebook(&["Garden fence", "Garden plants", "Garden hedge", "Dentist"])?;
        arrange(&connection, Reason::Changes)?;
        rename_group(&connection, 1, "Outside")?;
        let before = canvas(&connection)?;
        connection.execute_batch(
            "ALTER TABLE groups DROP COLUMN listed;
             ALTER TABLE groups DROP COLUMN moved;
             ALTER TABLE notes DROP COLUMN done;
             ALTER TABLE notes DROP COLUMN example;
             ALTER TABLE groups DROP COLUMN example;
             PRAGMA user_version = 8;",
        )?;
        initialize(&connection)?;
        let after = canvas(&connection)?;
        assert_eq!(spots(&after), spots(&before));
        assert_eq!(after.titles, before.titles);
        assert!(after.cards.iter().all(|card| !card.done));
        assert!(to_arrange(&connection, Reason::Changes)?.is_none());
        Ok(())
    }

    fn spots(canvas: &Canvas) -> Vec<(i64, Option<i64>, f64, f64)> {
        canvas.cards.iter().map(|card| (card.id, card.group, card.x, card.y)).collect()
    }

    #[test]
    fn a_note_that_is_done_stays_where_it_is() -> TestResult {
        let connection = notebook(&["Garden fence", "Garden plants", "Garden hedge", "Dentist"])?;
        arrange(&connection, Reason::Changes)?;
        let before = canvas(&connection)?;
        let done = |connection: &Connection| -> rusqlite::Result<Vec<i64>> {
            let cards = canvas(connection)?.cards;
            Ok(cards.iter().filter(|card| card.done).map(|card| card.id).collect())
        };
        mark(&connection, &[2, 4], true)?;
        assert_eq!(done(&connection)?, [2, 4]);
        // Its words didn't change, so there is nothing to arrange.
        assert!(to_arrange(&connection, Reason::Changes)?.is_none());
        assert_eq!(spots(&canvas(&connection)?), spots(&before));
        assert_eq!(matches(&connection, "plants")?, [2]);

        // It stays done when it is rewritten, moved, or deleted and restored.
        save(&connection, Some(2), "Garden plants, all of them")?;
        move_notes(&connection, &[4], Target::New, (2640.0, 0.0))?;
        arrange(&connection, Reason::ByHand)?;
        delete(&connection, 2)?;
        assert_eq!(done(&connection)?, [4]);
        restore(&connection, 2)?;
        assert_eq!(done(&connection)?, [2, 4]);
        mark(&connection, &[2], false)?;
        assert_eq!(done(&connection)?, [4]);
        Ok(())
    }

    #[test]
    fn notes_deleted_on_the_canvas_leave_everything_else_alone() -> TestResult {
        let connection = notebook(&[
            "Garden fence", "Garden plants", "Garden hedge", "Garden bench", "Dentist", "Milk",
        ])?;
        arrange(&connection, Reason::Changes)?;
        let before = canvas(&connection)?;
        delete_many(&connection, &[2, 5])?;
        arrange(&connection, Reason::ByHand)?;
        let kept: Vec<_> =
            spots(&before).into_iter().filter(|(id, ..)| ![2, 5].contains(id)).collect();
        assert_eq!(spots(&canvas(&connection)?), kept);
        assert!(read(&connection, 2)?.is_none());
        assert!(matches(&connection, "plants dentist")?.is_empty());
        // The space is free again, and the next start clears the notes out.
        let places = "SELECT count(*) FROM places";
        assert_eq!(connection.query_row(places, [], |row| row.get::<_, i64>(0))?, 4);
        purge_deleted(&connection)?;
        let left = "SELECT count(*) FROM notes";
        assert_eq!(connection.query_row(left, [], |row| row.get::<_, i64>(0))?, 4);
        assert_eq!(spots(&canvas(&connection)?), kept);
        Ok(())
    }

    #[test]
    fn deleting_every_note_of_a_group_leaves_only_a_typed_title() -> TestResult {
        let connection = notebook(&[
            "Garden fence", "Garden plants", "Garden hedge", "Lisbon hotel", "Lisbon flights",
            "Lisbon tram",
        ])?;
        arrange(&connection, Reason::Changes)?;
        let before = canvas(&connection)?;
        let (garden, lisbon) = (before.cards[0].group.unwrap(), before.cards[3].group.unwrap());
        assert_ne!(garden, lisbon);
        rename_group(&connection, lisbon, "Trip")?;
        arrange(&connection, Reason::ByHand)?;
        delete_many(&connection, &[1, 2, 3, 4, 5, 6])?;
        arrange(&connection, Reason::ByHand)?;
        let Canvas { cards, titles, empty, .. } = canvas(&connection)?;
        assert!(cards.is_empty());
        assert_eq!(titles, HashMap::from([(lisbon, "Trip".to_string())]));
        assert_eq!((empty[0].x, empty[0].y), (before.cards[3].x, before.cards[3].y));
        Ok(())
    }

    /// Two groups of three and a loose note.
    fn two_groups() -> rusqlite::Result<(Connection, i64, i64)> {
        let connection = notebook(&[
            "Garden fence", "Garden plants", "Garden hedge", "Lisbon hotel", "Lisbon flights",
            "Lisbon tram", "Dentist",
        ])?;
        arrange(&connection, Reason::Changes)?;
        let cards = canvas(&connection)?.cards;
        let (garden, lisbon) = (cards[0].group.unwrap(), cards[3].group.unwrap());
        assert_ne!(garden, lisbon);
        Ok((connection, garden, lisbon))
    }

    #[test]
    fn a_deleted_group_takes_its_notes_and_nothing_else() -> TestResult {
        let (connection, garden, lisbon) = two_groups()?;
        // A name of someone's own doesn't keep it.
        rename_group(&connection, garden, "Outside")?;
        let before = canvas(&connection)?;
        delete_group(&connection, garden, &[1, 2, 3])?;
        arrange(&connection, Reason::ByHand)?;
        let after = canvas(&connection)?;
        assert_eq!(spots(&after), spots(&before)[3..]);
        assert_eq!(after.titles.keys().collect::<Vec<_>>(), [&lisbon]);
        assert!(after.empty.is_empty());
        assert!(matches(&connection, "garden")?.is_empty());
        assert!(read(&connection, 1)?.is_none());

        // The next start clears the notes out, and no part of the group comes back.
        purge_deleted(&connection)?;
        let left = "SELECT count(*) FROM notes";
        assert_eq!(connection.query_row(left, [], |row| row.get::<_, i64>(0))?, 4);
        save(&connection, None, "Garden bench")?;
        arrange(&connection, Reason::Changes)?;
        let cards = canvas(&connection)?.cards;
        assert_eq!(cards.last().map(|card| card.group), Some(None));
        Ok(())
    }

    #[test]
    fn a_note_that_joined_after_the_warning_stays() -> TestResult {
        let (connection, garden, _) = two_groups()?;
        rename_group(&connection, garden, "Outside")?;
        move_notes(&connection, &[7], Target::Group(garden), (0.0, 0.0))?;
        delete_group(&connection, garden, &[1, 2, 3])?;
        arrange(&connection, Reason::ByHand)?;
        let after = canvas(&connection)?;
        assert_eq!(after.titles[&garden], "Outside");
        let kept: Vec<_> = after.cards.iter().filter(|card| card.group == Some(garden)).collect();
        assert_eq!(kept.iter().map(|card| card.id).collect::<Vec<_>>(), [7]);
        Ok(())
    }

    #[test]
    fn deletes_a_group_without_notes() -> TestResult {
        let connection = notebook(&["Dentist"])?;
        arrange(&connection, Reason::Changes)?;
        add_group(&connection, "Ideas", (2640.0, 0.0))?;
        let group = canvas(&connection)?.empty[0].id;
        delete_group(&connection, group, &[])?;
        arrange(&connection, Reason::ByHand)?;
        let after = canvas(&connection)?;
        assert!(after.empty.is_empty() && after.titles.is_empty());
        assert_eq!(after.cards.len(), 1);
        Ok(())
    }

    #[test]
    fn a_list_is_remembered_and_moves_nothing() -> TestResult {
        let (connection, garden, lisbon) = two_groups()?;
        let before = canvas(&connection)?;
        assert!(before.listed.is_empty());
        list_group(&connection, garden, true)?;
        assert_eq!(canvas(&connection)?.listed, [garden]);
        assert_eq!(spots(&canvas(&connection)?), spots(&before));
        assert!(to_arrange(&connection, Reason::Changes)?.is_none());

        // It stays a list with other notes, another name and another place.
        save(&connection, None, "Garden bench")?;
        arrange(&connection, Reason::Changes)?;
        rename_group(&connection, garden, "Outside")?;
        move_group(&connection, Some(garden), (0.0, 3680.0))?;
        arrange(&connection, Reason::ByHand)?;
        initialize(&connection)?;
        let after = canvas(&connection)?;
        assert_eq!(after.listed, [garden]);
        assert_eq!(after.cards.last().map(|card| card.group), Some(Some(garden)));

        list_group(&connection, lisbon, true)?;
        list_group(&connection, garden, false)?;
        assert_eq!(canvas(&connection)?.listed, [lisbon]);
        // It goes away with the group, so that a new one never starts as a list.
        delete_group(&connection, lisbon, &[4, 5, 6])?;
        arrange(&connection, Reason::ByHand)?;
        assert!(canvas(&connection)?.listed.is_empty());
        Ok(())
    }

    #[test]
    fn a_list_stays_one_when_notes_are_first_grouped_by_meaning() -> TestResult {
        let (connection, garden, _) = two_groups()?;
        list_group(&connection, garden, true)?;
        let before = canvas(&connection)?;
        read_all(&connection)?;
        arrange(&connection, Reason::Afresh)?;
        let after = canvas(&connection)?;
        assert_eq!(after.listed, [garden]);
        assert_eq!(spots(&after)[..3], spots(&before)[..3]);
        Ok(())
    }

    #[test]
    fn a_group_comes_out_whole_and_in_order() -> TestResult {
        let (connection, garden, _) = two_groups()?;
        // More than its card shows, with the address of a link instead of its title.
        let long = format!("Garden plants\nhttps://example.com/{}\nend", "a".repeat(3000));
        save(&connection, Some(2), &long)?;
        mark(&connection, &[3], true)?;
        connection.execute(
            "UPDATE notes SET created_at = '2026-06-' || (10 + id) || 'T12:00:00.000Z'",
            [],
        )?;
        rename_group(&connection, garden, "Outside")?;
        let found = contents(&connection, garden)?;
        assert_eq!(found.title, "Outside");
        let texts: Vec<&str> = found.notes.iter().map(|note| note.text.as_str()).collect();
        assert_eq!(texts, ["Garden fence", &long, "Garden hedge"]);
        assert_eq!(found.notes.iter().map(|note| note.done).collect::<Vec<_>>(), [false, false, true]);
        assert_eq!(found.notes[0].date.to_string(), "2026-06-11");

        delete(&connection, 1)?;
        assert_eq!(contents(&connection, garden)?.notes.len(), 2);
        assert!(contents(&connection, 999).is_err());
        Ok(())
    }

    #[test]
    fn a_moved_group_stays_where_it_was_put() -> TestResult {
        let connection = notebook(&["Garden fence", "Garden plants", "Garden hedge", "Dentist"])?;
        arrange(&connection, Reason::Changes)?;
        let before = canvas(&connection)?;
        move_group(&connection, Some(1), (2700.0, -1900.0))?;
        arrange(&connection, Reason::ByHand)?;
        let moved = canvas(&connection)?;
        for (old, new) in before.cards.iter().zip(&moved.cards) {
            let by = if old.group == Some(1) { (2640.0, -1840.0) } else { (0.0, 0.0) };
            assert_eq!((new.x, new.y, new.group), (old.x + by.0, old.y + by.1, old.group));
        }
        assert_eq!(moved.titles, before.titles);

        // A new note finds it there, and neither that nor a whole new arrangement moves it back.
        save(&connection, None, "Garden shed")?;
        arrange(&connection, Reason::Changes)?;
        assert_eq!(canvas(&connection)?.cards[4].group, Some(1));
        read_all(&connection)?;
        arrange(&connection, Reason::Afresh)?;
        assert_eq!(spots(&canvas(&connection)?)[..3], spots(&moved)[..3]);
        Ok(())
    }

    #[test]
    fn a_moved_group_can_still_change() -> TestResult {
        // Moving a group says where it is, not what belongs in it.
        let connection = notebook(&["Ax", "Apple", "Ant", "Arrow", "Bee"])?;
        use_model(&connection)?;
        read_all(&connection)?;
        arrange(&connection, Reason::Afresh)?;
        let group = canvas(&connection)?.cards[0].group;
        move_group(&connection, group, (5280.0, 0.0))?;
        arrange(&connection, Reason::ByHand)?;
        let title = canvas(&connection)?.titles[&group.unwrap()].clone();
        assert!(!title.is_empty());
        save(&connection, Some(4), "Bird")?;
        read_all(&connection)?;
        arrange(&connection, Reason::Changes)?;
        let cards = canvas(&connection)?.cards;
        assert!(cards[..3].iter().all(|card| card.group == group));
        assert_eq!(cards[3].group, None);
        Ok(())
    }

    #[test]
    fn a_group_dropped_on_another_stays_a_group_of_its_own() -> TestResult {
        let connection = notebook(&[
            "Garden fence", "Garden plants", "Garden hedge", "Lisbon hotel", "Lisbon flights",
            "Lisbon tram",
        ])?;
        arrange(&connection, Reason::Changes)?;
        let before = canvas(&connection)?;
        let (from, to) = (&before.cards[0], &before.cards[3]);
        move_group(&connection, from.group, (to.x - from.x, to.y - from.y))?;
        arrange(&connection, Reason::ByHand)?;
        let after = canvas(&connection)?;
        for (index, (old, new)) in before.cards.iter().zip(&after.cards).enumerate() {
            assert_eq!(old.group, new.group);
            assert!(index < 3 || (old.x, old.y) == (new.x, new.y));
        }
        for a in &after.cards[..3] {
            for b in &after.cards[3..] {
                assert!((a.x - b.x).abs() > 264.0 || (a.y - b.y).abs() > 184.0);
            }
        }
        Ok(())
    }

    #[test]
    fn moves_groups_without_notes_and_the_loose_notes() -> TestResult {
        let connection = notebook(&["Garden", "Dentist"])?;
        arrange(&connection, Reason::Changes)?;
        add_group(&connection, "Lisbon", (2640.0, 0.0))?;
        let before = canvas(&connection)?;
        move_group(&connection, Some(before.empty[0].id), (0.0, 1840.0))?;
        move_group(&connection, None, (-2640.0, 0.0))?;
        // A group that is gone by now.
        move_group(&connection, Some(77), (264.0, 0.0))?;
        arrange(&connection, Reason::ByHand)?;
        let after = canvas(&connection)?;
        assert_eq!((after.empty[0].x, after.empty[0].y), (2640.0, 1840.0));
        for (old, new) in before.cards.iter().zip(&after.cards) {
            assert_eq!((new.x, new.y, new.group), (old.x - 2640.0, old.y, None));
        }
        // They are still free to join a group.
        save(&connection, None, "Garden fence")?;
        save(&connection, None, "Garden hedge")?;
        arrange(&connection, Reason::Changes)?;
        assert!(canvas(&connection)?.cards[0].group.is_some());
        Ok(())
    }

    #[test]
    fn groups_by_meaning_once_every_note_has_one() -> TestResult {
        let connection = notebook(&["Ax", "Bee", "Apple", "Ant"])?;
        use_model(&connection)?;
        arrange(&connection, Reason::Changes)?;
        assert!(canvas(&connection)?.titles.is_empty());

        read_all(&connection)?;
        arrange(&connection, Reason::Afresh)?;
        let groups = |cards: &[Card]| cards.iter().map(|card| card.group).collect::<Vec<_>>();
        let before = canvas(&connection)?;
        assert_eq!(groups(&before.cards), [Some(1), None, Some(1), Some(1)]);

        // A new note waits among the loose ones until its meaning is known.
        save(&connection, None, "Arrow")?;
        arrange(&connection, Reason::Changes)?;
        assert_eq!(canvas(&connection)?.cards[4].group, None);
        assert!(to_arrange(&connection, Reason::Changes)?.is_none());
        read_all(&connection)?;
        arrange(&connection, Reason::Changes)?;
        let after = canvas(&connection)?;
        assert_eq!(after.cards[4].group, Some(1));
        for (old, new) in before.cards.iter().zip(&after.cards) {
            assert_eq!((old.x, old.y, old.group), (new.x, new.y, new.group));
        }

        // Another model's meanings are dropped, and so are those of rewritten notes.
        save(&connection, Some(1), "Bird")?;
        assert_eq!(without_meaning(&connection, 9)?.len(), 1);
        set_setting(&connection, "model", "another")?;
        use_model(&connection)?;
        assert_eq!(without_meaning(&connection, 9)?.len(), 5);
        Ok(())
    }

    #[test]
    fn a_link_counts_as_the_page_behind_it() -> TestResult {
        let link = "https://a.com/x7";
        let connection =
            notebook(&["Lisbon hotel", "Lisbon flights", "Lisbon tram", link, "Read https://b.com"])?;
        arrange(&connection, Reason::Changes)?;
        assert_eq!(canvas(&connection)?.cards[3].group, None);
        assert!(!links_to_read(&connection, true)?.contains(&link.to_string()));
        assert_eq!(links_to_read(&connection, false)?.len(), 2);

        let page = Page { title: "Alfama guide".into(), summary: "Lisbon on foot".into() };
        save_page(&connection, link, &Outcome::Read(page))?;
        save_page(&connection, "https://b.com", &Outcome::Unreachable)?;
        assert!(links_to_read(&connection, false)?.is_empty());
        arrange(&connection, Reason::Changes)?;
        let after = canvas(&connection)?;
        assert_eq!(after.cards[3].text, "Alfama guide · a.com");
        assert_eq!(after.cards[3].group, after.cards[0].group);
        assert!(after.cards[3].group.is_some());
        // The note itself stays as it was written.
        assert_eq!(read(&connection, 4)?.unwrap().content, link);

        // An unreachable page is tried again later.
        connection.execute("UPDATE links SET again_at = '2000' WHERE title = ''", [])?;
        assert_eq!(links_to_read(&connection, false)?, ["https://b.com"]);
        for _ in 0..10 {
            save_page(&connection, "https://b.com", &Outcome::Unreachable)?;
        }
        connection.execute("UPDATE links SET again_at = '2000' WHERE again_at <> ''", [])?;
        assert!(links_to_read(&connection, false)?.is_empty(), "gives up in the end");

        save(&connection, Some(4), "No link")?;
        forget_unused_links(&connection)?;
        assert!(pages(&connection)?.is_empty());
        Ok(())
    }

    #[test]
    fn matches_by_meaning_and_by_words() -> TestResult {
        let connection = notebook(&["Hornbeam", "Hedge", "Dentist"])?;
        read_all(&connection)?;
        save(&connection, None, "Dentist price")?;
        let find = |text: &str| -> rusqlite::Result<Vec<i64>> {
            let found = matching(&connection, text, Some(&pretend_meaning(text)), None, 3)?;
            Ok(found.iter().map(|note| note.id).collect())
        };
        assert_eq!(find("Hedge height")?, [2, 1]);
        // The last note has not been read by the model yet.
        assert_eq!(find("Dentist")?, [3, 4]);
        assert!(find("Zebra")?.is_empty());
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

    /// Run with `cargo test --release -- --ignored --nocapture`.
    #[test]
    #[ignore = "measures speed"]
    fn speed_of_matching_ten_thousand_notes() -> TestResult {
        let connection = notebook(&[])?;
        connection.execute_batch("BEGIN")?;
        for index in 0..10_000 {
            save(&connection, None, &format!("{} garden note {index}", index % 97))?;
        }
        for (note, modified_at) in without_meaning(&connection, 10_000)? {
            save_meaning(&connection, note.id, &modified_at, &pretend_meaning(&note.content))?;
        }
        connection.execute_batch("COMMIT")?;
        let meaning = pretend_meaning("1");
        let start = std::time::Instant::now();
        assert_eq!(matching(&connection, "garden plants", Some(&meaning), None, 3)?.len(), 3);
        println!("matching: {:?}", start.elapsed());
        let start = std::time::Instant::now();
        to_arrange(&connection, Reason::Afresh)?;
        println!("reading everything: {:?}", start.elapsed());
        Ok(())
    }
}
