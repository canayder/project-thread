use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::fs;
use std::sync::{Mutex, MutexGuard};
use tauri::{Manager, State};

struct AppState {
    connection: Mutex<Connection>,
}

#[derive(Serialize)]
struct Note {
    id: i64,
    content: String,
    created_at: String,
    modified_at: String,
}

fn database<'a>(state: &'a State<'a, AppState>) -> Result<MutexGuard<'a, Connection>, String> {
    state
        .connection
        .lock()
        .map_err(|error| format!("Could not access the notes database: {error}"))
}

fn read_note(connection: &Connection, id: i64) -> Result<Option<Note>, rusqlite::Error> {
    connection
        .query_row(
            "SELECT id, content, created_at, modified_at FROM notes WHERE id = ?1",
            [id],
            |row| {
                Ok(Note {
                    id: row.get(0)?,
                    content: row.get(1)?,
                    created_at: row.get(2)?,
                    modified_at: row.get(3)?,
                })
            },
        )
        .optional()
}

fn matching_notes(
    connection: &Connection,
    query: &str,
    limit: i64,
) -> Result<Vec<Note>, rusqlite::Error> {
    let terms = query
        .split(|character: char| !character.is_alphanumeric())
        .filter(|term| term.chars().count() > 1)
        .take(8)
        .map(|term| format!("\"{}\"", term.replace('"', "\"\"")))
        .collect::<Vec<_>>();

    if terms.is_empty() {
        return Ok(Vec::new());
    }

    let match_query = terms.join(" AND ");
    let mut statement = connection.prepare(
        "SELECT n.id, n.content, n.created_at, n.modified_at
         FROM notes_fts
         JOIN notes n ON n.id = notes_fts.rowid
         WHERE notes_fts MATCH ?1
         ORDER BY n.modified_at DESC
         LIMIT ?2",
    )?;
    let rows = statement.query_map(params![match_query, limit], |row| {
        Ok(Note {
            id: row.get(0)?,
            content: row.get(1)?,
            created_at: row.get(2)?,
            modified_at: row.get(3)?,
        })
    })?;
    rows.collect()
}

#[tauri::command]
fn create_note(content: String, state: State<'_, AppState>) -> Result<Note, String> {
    let content = content.trim();
    if content.is_empty() {
        return Err("A note cannot be empty.".to_string());
    }

    let connection = database(&state)?;
    connection
        .execute("INSERT INTO notes (content) VALUES (?1)", [content])
        .map_err(|error| format!("Could not save the note: {error}"))?;
    let id = connection.last_insert_rowid();
    read_note(&connection, id)
        .map_err(|error| format!("Could not read the saved note: {error}"))?
        .ok_or_else(|| "The saved note could not be found.".to_string())
}

#[tauri::command]
fn update_note(id: i64, content: String, state: State<'_, AppState>) -> Result<Note, String> {
    let content = content.trim();
    if content.is_empty() {
        return Err("A note cannot be empty.".to_string());
    }

    let connection = database(&state)?;
    let changed = connection
        .execute(
            "UPDATE notes SET content = ?1, modified_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE id = ?2",
            params![content, id],
        )
        .map_err(|error| format!("Could not update the note: {error}"))?;
    if changed == 0 {
        return Err("That note no longer exists.".to_string());
    }

    read_note(&connection, id)
        .map_err(|error| format!("Could not read the updated note: {error}"))?
        .ok_or_else(|| "The updated note could not be found.".to_string())
}

#[tauri::command]
fn list_notes(query: String, state: State<'_, AppState>) -> Result<Vec<Note>, String> {
    let connection = database(&state)?;
    if query.trim().is_empty() {
        let mut statement = connection
            .prepare(
                "SELECT id, content, created_at, modified_at FROM notes
                 ORDER BY modified_at DESC",
            )
            .map_err(|error| format!("Could not load notes: {error}"))?;
        let rows = statement
            .query_map([], |row| {
                Ok(Note {
                    id: row.get(0)?,
                    content: row.get(1)?,
                    created_at: row.get(2)?,
                    modified_at: row.get(3)?,
                })
            })
            .map_err(|error| format!("Could not load notes: {error}"))?;
        return rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("Could not read notes: {error}"));
    }

    matching_notes(&connection, &query, -1)
        .map_err(|error| format!("Could not search notes: {error}"))
}

#[tauri::command]
fn related_notes(content: String, state: State<'_, AppState>) -> Result<Vec<Note>, String> {
    let connection = database(&state)?;
    matching_notes(&connection, &content, 4)
        .map_err(|error| format!("Could not find related notes: {error}"))
}

fn initialize_database(connection: &Connection) -> Result<(), rusqlite::Error> {
    connection.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")?;

    let schema_version: i64 =
        connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if schema_version == 0 {
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS notes (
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
         PRAGMA user_version = 1;",
        )?;
    }

    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir()?;
            fs::create_dir_all(&app_data_dir)?;
            let connection = Connection::open(app_data_dir.join("project-thread.sqlite"))?;
            initialize_database(&connection)?;
            app.manage(AppState {
                connection: Mutex::new(connection),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            create_note,
            update_note,
            list_notes,
            related_notes
        ])
        .run(tauri::generate_context!())
        .expect("error while running Project Thread");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_keep_creation_time_and_refresh_search_index() -> Result<(), Box<dyn std::error::Error>>
    {
        let connection = Connection::open_in_memory()?;
        initialize_database(&connection)?;
        connection.execute("INSERT INTO notes (content) VALUES (?1)", ["Ideas for the garden"])?;
        let id = connection.last_insert_rowid();
        let created_at: String = connection.query_row(
            "SELECT created_at FROM notes WHERE id = ?1",
            [id],
            |row| row.get(0),
        )?;

        assert_eq!(matching_notes(&connection, "garden", 4)?.len(), 1);
        connection.execute(
            "UPDATE notes SET content = ?1, modified_at = '2000-01-01T00:00:00Z'
             WHERE id = ?2",
            params!["Read about native plants", id],
        )?;
        connection.execute(
            "UPDATE notes SET content = ?1, modified_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE id = ?2",
            params!["Read about native plants", id],
        )?;

        let note = read_note(&connection, id)?.expect("updated note should exist");
        assert_eq!(note.created_at, created_at);
        assert_ne!(note.modified_at, "2000-01-01T00:00:00Z");
        assert!(matching_notes(&connection, "garden", 4)?.is_empty());
        assert_eq!(matching_notes(&connection, "native plants", 4)?.len(), 1);
        Ok(())
    }
}
