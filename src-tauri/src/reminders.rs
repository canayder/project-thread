//! Keeps the reminders that notes ask for, and shows each one when it is due.

use crate::phrases::{self, Repeat};
use crate::{links, notes, notify, AppState};
use chrono::{Local, NaiveDateTime, TimeDelta};
use rusqlite::types::Type;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// The clock is looked at this often, because the computer may sleep or its time may change.
const LOOK: Duration = Duration::from_secs(30);

/// The time that comes up next, for a reminder that may be snoozed as well as coming back.
const NEXT: &str = "min(ifnull(snoozed_until, due_at), ifnull(due_at, snoozed_until))";

/// A reminder that is still to come, as the page shows it.
#[derive(Debug, Serialize)]
pub struct Reminder {
    pub id: i64,
    pub text: String,
}

#[derive(Debug)]
pub struct Due {
    pub id: i64,
    pub note: i64,
    pub title: String,
    pub text: String,
}

/// A note that is done only reminds of things that come back, like a ticked line in a note.
const WANTED: &str = "n.deleted_at IS NULL AND (NOT n.done OR r.repeats IS NOT NULL)";

pub fn now() -> NaiveDateTime {
    Local::now().naive_local()
}

fn repeat(text: Option<String>) -> rusqlite::Result<Option<Repeat>> {
    text.map(|text| serde_json::from_str(&text))
        .transpose()
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(0, Type::Text, error.into()))
}

/// Brings a note's reminders in line with what it says now.
pub fn update(
    connection: &Connection,
    note: i64,
    content: &str,
    now: NaiveDateTime,
) -> rusqlite::Result<()> {
    let phrases = phrases::find(content);
    let known: Vec<(i64, String)> = connection
        .prepare_cached("SELECT id, words FROM reminders WHERE note_id = ?1")?
        .query_map([note], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, words) in &known {
        match phrases.iter().find(|phrase| phrase.words == *words) {
            // "Tomorrow" still means the day after it was written.
            Some(phrase) => connection
                .execute("UPDATE reminders SET line = ?2 WHERE id = ?1", params![id, phrase.line])?,
            None => connection.execute("DELETE FROM reminders WHERE id = ?1", [id])?,
        };
    }
    for phrase in &phrases {
        if known.iter().any(|(_, words)| *words == phrase.words) {
            continue;
        }
        let Some((due, repeat)) = phrase.first(now) else { continue };
        let repeats = repeat.and_then(|repeat| serde_json::to_string(&repeat).ok());
        connection.execute(
            "INSERT INTO reminders (note_id, words, line, due_at, repeats)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![note, phrase.words, phrase.line, due, repeats],
        )?;
    }
    Ok(())
}

/// What a note will still remind of, soonest first.
pub fn of_note(connection: &Connection, note: i64) -> rusqlite::Result<Vec<Reminder>> {
    connection
        .prepare_cached(&format!(
            "SELECT r.id, {NEXT}, r.repeats FROM reminders r JOIN notes n ON n.id = r.note_id
             WHERE n.id = ?1 AND {WANTED} AND {NEXT} IS NOT NULL ORDER BY 2"
        ))?
        .query_map([note], |row| {
            let at: NaiveDateTime = row.get(1)?;
            let mut text = at.format("Reminder: %a %-d %b, %H:%M").to_string();
            if let Some(repeat) = repeat(row.get(2)?)? {
                text.push_str(", ");
                text.push_str(&repeat.describe());
            }
            Ok(Reminder { id: row.get(0)?, text })
        })?
        .collect()
}

pub fn cancel(connection: &Connection, id: i64) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE reminders SET due_at = NULL, snoozed_until = NULL WHERE id = ?1",
        [id],
    )?;
    Ok(())
}

pub fn snooze(connection: &Connection, id: i64, until: NaiveDateTime) -> rusqlite::Result<()> {
    connection.execute("UPDATE reminders SET snoozed_until = ?2 WHERE id = ?1", params![id, until])?;
    Ok(())
}

/// Reminders whose time has come, including those missed while the app was not running.
fn due(connection: &Connection, now: NaiveDateTime) -> rusqlite::Result<Vec<Due>> {
    let pages = notes::pages(connection)?;
    connection
        .prepare_cached(&format!(
            "SELECT r.id, n.id, n.content, r.line FROM reminders r JOIN notes n ON n.id = r.note_id
             WHERE {WANTED} AND {NEXT} <= ?1 ORDER BY {NEXT}"
        ))?
        .query_map([now], |row| {
            let content = links::with_titles(row.get_ref(2)?.as_str()?, &pages);
            let line = links::with_titles(row.get_ref(3)?.as_str()?, &pages);
            let title =
                content.lines().map(phrases::subject_of_line).find(|line| !line.is_empty());
            let about = phrases::subject_of_line(&line);
            let title = title.unwrap_or(line);
            Ok(Due {
                id: row.get(0)?,
                note: row.get(1)?,
                text: if about == title { String::new() } else { about },
                title,
            })
        })?
        .collect()
}

/// Moves a reminder on once it has been shown, to its next time if it comes back.
fn shown(connection: &Connection, id: i64, now: NaiveDateTime) -> rusqlite::Result<()> {
    let found: Option<(Option<NaiveDateTime>, Option<String>)> = connection
        .query_row("SELECT due_at, repeats FROM reminders WHERE id = ?1", [id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()?;
    let Some((due, repeats)) = found else { return Ok(()) };
    let next = match (due, repeat(repeats)?) {
        // Only its snooze was over.
        (Some(due), _) if due > now => Some(due),
        (Some(due), Some(repeat)) => repeat.next(due, now),
        _ => None,
    };
    connection.execute(
        "UPDATE reminders SET due_at = ?2, snoozed_until = NULL WHERE id = ?1",
        params![id, next],
    )?;
    Ok(())
}

fn next(connection: &Connection) -> rusqlite::Result<Option<NaiveDateTime>> {
    connection
        .prepare_cached(&format!(
            "SELECT min({NEXT}) FROM reminders r JOIN notes n ON n.id = r.note_id
             WHERE {WANTED}"
        ))?
        .query_row([], |row| row.get(0))
}

fn show_due(app: &AppHandle) -> Result<Option<NaiveDateTime>, String> {
    let state = app.state::<AppState>();
    let now = now();
    let found = state.notes(|connection| due(connection, now))?;
    for reminder in &found {
        // One that can't be shown stays due, and is tried again.
        notify::show(reminder)?;
        state.notes(|connection| shown(connection, reminder.id, now))?;
    }
    if !found.is_empty() {
        let _ = app.emit("reminders", ());
    }
    state.notes(next)
}

/// Shows reminders as they come due. A wake says that they changed.
pub fn start(app: &AppHandle, wakes: Receiver<()>) {
    let app = app.clone();
    thread::spawn(move || {
        if let Err(error) = notify::set_up(&app) {
            eprintln!("Could not set up notifications: {error}");
        }
        loop {
            let wait = match show_due(&app) {
                Ok(Some(next)) => (next - now()).to_std().unwrap_or_default().min(LOOK),
                Ok(None) => LOOK,
                Err(error) => {
                    eprintln!("Could not show a reminder: {error}");
                    LOOK
                }
            };
            let _ = wakes.recv_timeout(wait);
            while wakes.try_recv().is_ok() {}
        }
    });
}

/// What a click on a notification asks for.
#[derive(Debug, PartialEq)]
pub enum Click {
    Open { note: i64 },
    Snooze { reminder: i64, minutes: i64 },
    /// Until nine tomorrow morning.
    Tomorrow { reminder: i64 },
}

/// Notifications start the app with an address such as "notecluster:open/5".
pub fn click(arguments: impl IntoIterator<Item = String>) -> Option<Click> {
    arguments.into_iter().find_map(|argument| {
        let (scheme, rest) = argument.split_once(':')?;
        if !notify::SCHEMES.contains(&scheme) {
            return None;
        }
        let mut parts = rest.trim_matches('/').split('/');
        let (action, id) = (parts.next()?, parts.next()?.parse().ok()?);
        match (action, parts.next()) {
            ("open", None) => Some(Click::Open { note: id }),
            ("snooze", Some("tomorrow")) => Some(Click::Tomorrow { reminder: id }),
            ("snooze", Some(minutes)) => {
                let minutes = minutes.parse().ok().filter(|minutes| (1..=1440).contains(minutes))?;
                Some(Click::Snooze { reminder: id, minutes })
            }
            _ => None,
        }
    })
}

/// When a snoozed reminder shows again, or None for a click that opens a note.
pub fn until(click: &Click, now: NaiveDateTime) -> Option<(i64, NaiveDateTime)> {
    match *click {
        Click::Open { .. } => None,
        Click::Snooze { reminder, minutes } => {
            Some((reminder, now + TimeDelta::minutes(minutes)))
        }
        Click::Tomorrow { reminder } => {
            let tomorrow = now.date().succ_opt()?.and_hms_opt(9, 0, 0)?;
            Some((reminder, tomorrow))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn at(text: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").expect("a time")
    }

    fn write(connection: &Connection, content: &str, now: &str) -> rusqlite::Result<()> {
        if connection.query_row("SELECT count(*) FROM notes", [], |row| row.get::<_, i64>(0))? == 0 {
            notes::save(connection, None, content)?;
        } else {
            notes::save(connection, Some(1), content)?;
        }
        update(connection, 1, content, at(now))
    }

    fn notebook() -> rusqlite::Result<Connection> {
        let connection = Connection::open_in_memory()?;
        notes::initialize(&connection)?;
        Ok(connection)
    }

    fn texts(connection: &Connection) -> rusqlite::Result<Vec<String>> {
        Ok(of_note(connection, 1)?.into_iter().map(|reminder| reminder.text).collect())
    }

    /// Shows what is due at a time, and answers with the title and text of each.
    fn show(connection: &Connection, now: &str) -> rusqlite::Result<Vec<(String, String)>> {
        let found = due(connection, at(now))?;
        for reminder in &found {
            shown(connection, reminder.id, at(now))?;
        }
        Ok(found.into_iter().map(|reminder| (reminder.title, reminder.text)).collect())
    }

    #[test]
    fn follows_the_words_in_the_note() -> TestResult {
        let connection = notebook()?;
        write(&connection, "Dentist, remind me tomorrow", "2026-12-26 10:00")?;
        assert_eq!(texts(&connection)?, ["Reminder: Sun 27 Dec, 09:00"]);
        write(&connection, "Dentist, remind me tomorrow 11am", "2026-12-26 10:00")?;
        assert_eq!(texts(&connection)?, ["Reminder: Sun 27 Dec, 11:00"]);
        // Editing something else the next day doesn't move it.
        write(&connection, "Dentist, remind me tomorrow 11am\nBring card", "2026-12-27 08:00")?;
        assert_eq!(texts(&connection)?, ["Reminder: Sun 27 Dec, 11:00"]);
        write(&connection, "Dentist", "2026-12-27 08:00")?;
        assert!(texts(&connection)?.is_empty());
        Ok(())
    }

    #[test]
    fn shows_once_even_when_late() -> TestResult {
        let connection = notebook()?;
        write(&connection, "Dentist\n☐ bring the card, remind me tomorrow", "2026-12-26 10:00")?;
        assert!(show(&connection, "2026-12-27 08:59")?.is_empty());
        assert_eq!(next(&connection)?, Some(at("2026-12-27 09:00")));
        let expected = ("Dentist".to_string(), "bring the card".to_string());
        assert_eq!(show(&connection, "2026-12-29 12:00")?, [expected]);
        assert!(show(&connection, "2026-12-29 12:00")?.is_empty());
        write(&connection, "Dentist!\n☐ bring the card, remind me tomorrow", "2026-12-29 12:00")?;
        assert!(texts(&connection)?.is_empty());
        Ok(())
    }

    #[test]
    fn snoozing_keeps_the_next_time() -> TestResult {
        let connection = notebook()?;
        write(&connection, "Vitamins, remind me every day", "2026-12-26 10:00")?;
        assert_eq!(show(&connection, "2026-12-27 09:00")?.len(), 1);
        assert_eq!(texts(&connection)?, ["Reminder: Mon 28 Dec, 09:00, every day"]);
        snooze(&connection, 1, at("2026-12-27 09:10"))?;
        assert_eq!(texts(&connection)?, ["Reminder: Sun 27 Dec, 09:10, every day"]);
        assert_eq!(show(&connection, "2026-12-27 09:10")?.len(), 1);
        assert_eq!(texts(&connection)?, ["Reminder: Mon 28 Dec, 09:00, every day"]);
        cancel(&connection, 1)?;
        write(&connection, "Vitamins! remind me every day", "2026-12-27 10:00")?;
        assert!(texts(&connection)?.is_empty());
        Ok(())
    }

    #[test]
    fn deleted_notes_stay_quiet() -> TestResult {
        let connection = notebook()?;
        write(&connection, "Dentist, remind me tomorrow", "2026-12-26 10:00")?;
        notes::delete(&connection, 1)?;
        assert!(due(&connection, at("2026-12-28 10:00"))?.is_empty());
        assert_eq!(next(&connection)?, None);
        notes::restore(&connection, 1)?;
        assert_eq!(due(&connection, at("2026-12-28 10:00"))?.len(), 1);
        Ok(())
    }

    #[test]
    fn a_note_that_is_done_only_reminds_of_what_comes_back() -> TestResult {
        let connection = notebook()?;
        let text = "Dentist, remind me tomorrow\nVitamins, remind me every day at 10";
        write(&connection, text, "2026-12-26 10:30")?;
        assert_eq!(texts(&connection)?.len(), 2);
        notes::mark(&connection, &[1], true)?;
        assert_eq!(texts(&connection)?, ["Reminder: Sun 27 Dec, 10:00, every day"]);
        assert_eq!(next(&connection)?, Some(at("2026-12-27 10:00")));
        assert!(due(&connection, at("2026-12-27 09:30"))?.is_empty());
        assert_eq!(show(&connection, "2026-12-27 10:00")?.len(), 1);

        // When it turns out not to be done, the reminder is there again.
        notes::mark(&connection, &[1], false)?;
        assert_eq!(due(&connection, at("2026-12-27 10:30"))?.len(), 1);
        Ok(())
    }

    #[test]
    fn notes_deleted_on_the_canvas_stay_quiet() -> TestResult {
        let connection = notebook()?;
        write(&connection, "Dentist, remind me every day", "2026-12-26 10:00")?;
        notes::delete_many(&connection, &[1])?;
        assert!(due(&connection, at("2026-12-28 10:00"))?.is_empty());
        assert_eq!(next(&connection)?, None);
        assert!(texts(&connection)?.is_empty());
        Ok(())
    }

    #[test]
    fn reads_clicks_on_notifications() {
        let read = |address: &str| click(["notecluster.exe".to_string(), address.to_string()]);
        assert_eq!(read("project-thread:open/5"), Some(Click::Open { note: 5 }));
        assert_eq!(read("notecluster:open/5"), Some(Click::Open { note: 5 }));
        assert_eq!(
            read("project-thread:snooze/3/10"),
            Some(Click::Snooze { reminder: 3, minutes: 10 }),
        );
        let tomorrow = read("project-thread:snooze/3/tomorrow").expect("a click");
        assert_eq!(until(&tomorrow, at("2026-12-26 22:30")), Some((3, at("2026-12-27 09:00"))));
        for wrong in ["--hidden", "project-thread:open", "project-thread:snooze/3/-5", "x:open/5"] {
            assert_eq!(read(wrong), None);
        }
    }
}
