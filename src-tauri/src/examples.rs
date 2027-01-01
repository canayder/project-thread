//! Shows someone new what groups are, with a few notes that are already in some.
//!
//! The examples are only on the canvas. They are never suggested while writing, and one that is
//! rewritten is an ordinary note from then on.

use crate::arrange::{CARD, GAP};
use crate::notes;
use rusqlite::{params, Connection};

/// Whether someone still has to be told about the canvas: "yes" until they have opened it.
const WELCOME: &str = "welcome";
/// Someone with this many notes knows the app, even if none of them are alike.
const FEW: i64 = 10;

/// The cells of each group: three columns, which can be read when they all fit in the window.
const SHAPES: [[(i32, i32); 3]; 3] =
    [[(0, 0), (0, 1), (0, 2)], [(2, 0), (2, 1), (2, 2)], [(4, 0), (4, 1), (4, 2)]];

type Examples = [(&'static str, [&'static str; 3]); 3];

const ENGLISH: Examples = [
    (
        "Trip to Lisbon",
        [
            "Ask Anna which hotel near the beach she liked",
            "Tram 28 goes all the way up to the castle",
            "Try the custard tarts in Belém",
        ],
    ),
    (
        "Groceries",
        ["Milk, eggs and bread", "We are almost out of coffee", "Tomatoes and basil for the pasta"],
    ),
    (
        "Home repairs",
        [
            "The kitchen tap is dripping again",
            "Paint for the hall, warm white",
            "Find someone to look at the boiler",
        ],
    ),
];

const TURKISH: Examples = [
    (
        "Lizbon gezisi",
        [
            "Ayşe'ye sahildeki hangi oteli beğendiğini sor",
            "28 numaralı tramvay kaleye kadar çıkıyor",
            "Belém'deki kremalı tartları dene",
        ],
    ),
    (
        "Market alışverişi",
        ["Süt, yumurta ve ekmek", "Kahve bitmek üzere", "Makarna için domates ve fesleğen"],
    ),
    (
        "Evdeki tamirler",
        [
            "Mutfak musluğu yine damlatıyor",
            "Koridor için kırık beyaz boya",
            "Kombiye bakacak bir usta bul",
        ],
    ),
];

/// Adds the examples the first time the app runs, for someone who has no groups yet. Returns
/// whether that person still has to be told about the canvas.
pub fn welcome(connection: &Connection, language: &str) -> rusqlite::Result<bool> {
    if let Some(welcome) = notes::setting(connection, WELCOME)? {
        return Ok(welcome == "yes");
    }
    let new: bool = connection.query_row(
        "SELECT (SELECT count(*) FROM notes) < ?1 AND NOT EXISTS (SELECT 1 FROM groups)",
        [FEW],
        |row| row.get(0),
    )?;
    let change = connection.unchecked_transaction()?;
    if new {
        let turkish = language.to_lowercase().split('-').next() == Some("tr");
        add(&change, if turkish { &TURKISH } else { &ENGLISH })?;
    }
    notes::set_setting(&change, WELCOME, if new { "yes" } else { "no" })?;
    change.commit()?;
    Ok(new)
}

/// Remembers that someone found the canvas.
pub fn canvas_found(connection: &Connection) -> rusqlite::Result<()> {
    if notes::setting(connection, WELCOME)?.as_deref() == Some("yes") {
        notes::set_setting(connection, WELCOME, "no")?;
    }
    Ok(())
}

fn add(connection: &Connection, examples: &Examples) -> rusqlite::Result<()> {
    let (across, down) = (CARD.0 + GAP, CARD.1 + GAP);
    // To the right of any notes that are there already.
    let (left, top): (f64, f64) = connection.query_row(
        "SELECT ifnull(max(x) + 2 * ?1, 0), ifnull(min(y), 0) FROM places",
        [across],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    for ((title, contents), cells) in examples.iter().zip(SHAPES) {
        let spot = |(column, row): (i32, i32)| {
            (left + f64::from(column) * across, top + f64::from(row) * down)
        };
        let (x, y) = spot(cells[0]);
        // Named like a group that someone made, so that it stays whole whatever is written.
        connection.execute(
            "INSERT INTO groups (title, by_hand, x, y, example) VALUES (?1, 1, ?2, ?3, 1)",
            params![title, x, y],
        )?;
        let group = connection.last_insert_rowid();
        for (content, cell) in contents.iter().zip(cells) {
            connection
                .execute("INSERT INTO notes (content, example) VALUES (?1, 1)", [content])?;
            let (x, y) = spot(cell);
            connection.execute(
                "INSERT INTO places (note_id, group_id, x, y, seen_at)
                 SELECT id, ?2, ?3, ?4, modified_at FROM notes WHERE id = ?1",
                params![connection.last_insert_rowid(), group, x, y],
            )?;
        }
    }
    Ok(())
}

/// The examples that are still on the canvas.
pub fn left(connection: &Connection) -> rusqlite::Result<Vec<i64>> {
    connection
        .prepare_cached("SELECT id FROM notes WHERE example AND deleted_at IS NULL ORDER BY id")?
        .query_map([], |row| row.get(0))?
        .collect()
}

/// Takes the examples away with their groups. Notes that joined one of those by themselves are
/// placed afresh, and a group that someone chose for a note stays, with an automatic title.
pub fn remove(connection: &Connection) -> rusqlite::Result<()> {
    let change = connection.unchecked_transaction()?;
    notes::clear_away(&change, &left(&change)?)?;
    change.execute(
        "DELETE FROM places WHERE NOT by_hand
         AND group_id IN (SELECT id FROM groups WHERE example)",
        [],
    )?;
    change.execute(
        "DELETE FROM groups WHERE example AND id NOT IN
             (SELECT group_id FROM places WHERE group_id IS NOT NULL)",
        [],
    )?;
    change.execute("UPDATE groups SET by_hand = 0, example = 0 WHERE example", [])?;
    change.commit()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::{Reason, Target};

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn notebook(contents: &[&str]) -> rusqlite::Result<Connection> {
        let connection = Connection::open_in_memory()?;
        notes::initialize(&connection)?;
        for content in contents {
            notes::save(&connection, None, content)?;
        }
        Ok(connection)
    }

    fn arrange(connection: &Connection, reason: Reason) -> rusqlite::Result<()> {
        if let Some(waiting) = notes::to_arrange(connection, reason)? {
            let arrangement =
                crate::arrange::arrange(&waiting.items, &waiting.named, waiting.by_meaning);
            notes::save_arrangement(connection, &arrangement, &waiting)?;
        }
        Ok(())
    }

    /// The titles on the canvas, each with the notes under it, in the order they were written.
    fn groups(connection: &Connection) -> rusqlite::Result<Vec<(String, Vec<String>)>> {
        connection
            .prepare("SELECT id, title FROM groups ORDER BY id")?
            .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get(1)?)))?
            .map(|group| {
                let (id, title) = group?;
                let written = notes::contents(connection, id)?.notes;
                Ok((title, written.into_iter().map(|note| note.text).collect()))
            })
            .collect()
    }

    fn count(connection: &Connection, query: &str) -> rusqlite::Result<i64> {
        connection.query_row(query, [], |row| row.get(0))
    }

    #[test]
    fn someone_new_finds_three_groups_in_their_language() -> TestResult {
        for (language, examples) in
            [("en-GB", ENGLISH), ("tr-TR", TURKISH), ("tr", TURKISH), ("trv-TW", ENGLISH), ("", ENGLISH)]
        {
            let connection = notebook(&[])?;
            assert!(welcome(&connection, language)?);
            let expected: Vec<(String, Vec<String>)> = examples
                .iter()
                .map(|(title, notes)| (title.to_string(), notes.map(str::to_string).to_vec()))
                .collect();
            assert_eq!(groups(&connection)?, expected, "{language}");
            assert_eq!(notes::canvas(&connection)?.examples.len(), 9);
            // They are where they belong, so there is nothing to do before the canvas opens.
            assert!(notes::to_arrange(&connection, Reason::Changes)?.is_none());
        }
        Ok(())
    }

    #[test]
    fn the_welcome_lasts_until_the_canvas_is_opened_and_the_examples_come_once() -> TestResult {
        let connection = notebook(&[])?;
        assert!(welcome(&connection, "en")?);
        assert!(welcome(&connection, "en")?);
        assert_eq!(left(&connection)?.len(), 9);
        canvas_found(&connection)?;
        assert!(!welcome(&connection, "en")?);
        remove(&connection)?;
        notes::purge_deleted(&connection)?;
        assert!(!welcome(&connection, "en")?);
        assert_eq!(count(&connection, "SELECT count(*) FROM notes")?, 0);
        Ok(())
    }

    #[test]
    fn someone_who_knows_groups_gets_no_examples() -> TestResult {
        let garden = ["garden fence", "garden plants", "garden hedge"];
        let connection = notebook(&garden)?;
        arrange(&connection, Reason::Changes)?;
        assert_eq!(groups(&connection)?.len(), 1);
        assert!(!welcome(&connection, "en")?);
        assert!(left(&connection)?.is_empty());

        let many: Vec<String> = (0..FEW).map(|number| format!("unlike{number}")).collect();
        let connection = notebook(&many.iter().map(String::as_str).collect::<Vec<_>>())?;
        assert!(!welcome(&connection, "en")?);
        canvas_found(&connection)?;
        assert!(left(&connection)?.is_empty());
        Ok(())
    }

    #[test]
    fn a_few_notes_without_a_group_stay_where_they_are_beside_the_examples() -> TestResult {
        let connection = notebook(&["dentist", "call the bank"])?;
        arrange(&connection, Reason::Changes)?;
        let mine = "SELECT group_concat(x || ' ' || y) FROM places WHERE note_id <= 2";
        let place = |connection: &Connection| {
            connection.query_row(mine, [], |row| row.get::<_, String>(0))
        };
        let before = place(&connection)?;
        assert!(welcome(&connection, "en")?);
        arrange(&connection, Reason::ByHand)?;
        assert_eq!(place(&connection)?, before);
        let spots = "SELECT count(DISTINCT x || ' ' || y) FROM places";
        assert_eq!(count(&connection, spots)?, 11);
        Ok(())
    }

    #[test]
    fn the_first_notes_can_be_read_together_with_the_examples() -> TestResult {
        let connection = notebook(&[])?;
        welcome(&connection, "en")?;
        for content in ["dentist", "passport photo", "birthday card"] {
            notes::save(&connection, None, content)?;
            arrange(&connection, Reason::Changes)?;
            let (width, height): (f64, f64) = connection.query_row(
                "SELECT max(x) - min(x), max(y) - min(y) FROM places",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            // The same sums as `fit` in src/scene.ts, for the size that the window starts with.
            let scale = (600.0 / (width + CARD.0)).min(370.0 / (height + CARD.1));
            assert!(scale >= 0.3, "{scale} with {content}");
        }
        Ok(())
    }

    #[test]
    fn examples_keep_their_groups_when_the_canvas_moves_to_meaning() -> TestResult {
        let connection = notebook(&[])?;
        welcome(&connection, "en")?;
        let before = groups(&connection)?;
        for (note, modified_at) in notes::without_meaning(&connection, 100)? {
            // All alike, which would otherwise make one group.
            let mut meaning = vec![0.0; crate::meaning::SIZE];
            meaning[0] = 1.0;
            notes::save_meaning(&connection, note.id, &modified_at, &meaning)?;
        }
        arrange(&connection, Reason::Afresh)?;
        assert_eq!(groups(&connection)?, before);
        Ok(())
    }

    #[test]
    fn examples_are_only_on_the_canvas() -> TestResult {
        let connection = notebook(&[])?;
        welcome(&connection, "en")?;
        assert!(notes::matching(&connection, "custard tarts", None, None, 3)?.is_empty());
        assert!(notes::older(&connection, None)?.is_none());
        let mine = notes::save(&connection, None, "custard recipe")?;
        assert_eq!(notes::older(&connection, None)?.map(|note| note.id), mine);
        assert!(notes::older(&connection, mine)?.is_none());
        assert!(notes::newer(&connection, 1)?.is_some_and(|note| Some(note.id) == mine));

        // The same when they are compared by meaning.
        let mut meaning = vec![0.0; crate::meaning::SIZE];
        meaning[0] = 1.0;
        for (note, modified_at) in notes::without_meaning(&connection, 100)? {
            notes::save_meaning(&connection, note.id, &modified_at, &meaning)?;
        }
        let found = notes::matching(&connection, "custard", Some(&meaning), None, 3)?;
        assert_eq!(found.iter().map(|note| Some(note.id)).collect::<Vec<_>>(), [mine]);
        Ok(())
    }

    #[test]
    fn removing_them_leaves_only_what_someone_wrote() -> TestResult {
        let connection = notebook(&[])?;
        welcome(&connection, "en")?;
        let examples = left(&connection)?;
        // One is rewritten, which makes it theirs.
        notes::save(&connection, Some(examples[0]), "Anna liked the hotel Miramar")?;
        // One joins "Groceries" by itself, and one is dropped on "Home repairs".
        let joined = notes::save(&connection, None, "more groceries")?.unwrap();
        let dropped = notes::save(&connection, None, "new doorbell")?.unwrap();
        arrange(&connection, Reason::Changes)?;
        assert_eq!(groups(&connection)?[1].1.last().unwrap(), "more groceries");
        notes::move_notes(&connection, &[dropped], Target::Group(3), (0.0, 0.0))?;

        remove(&connection)?;
        arrange(&connection, Reason::ByHand)?;
        assert!(left(&connection)?.is_empty());
        assert_eq!(groups(&connection)?, [("Doorbell".into(), vec!["new doorbell".into()])]);
        let canvas = notes::canvas(&connection)?;
        assert_eq!(canvas.cards.len(), 3);
        assert!(canvas.empty.is_empty());
        let loose = format!("SELECT count(*) FROM places WHERE group_id IS NULL AND note_id = {joined}");
        assert_eq!(count(&connection, &loose)?, 1);
        Ok(())
    }

    #[test]
    fn a_group_that_someone_renamed_or_made_stays() -> TestResult {
        let connection = notebook(&[])?;
        welcome(&connection, "en")?;
        notes::rename_group(&connection, 2, "Shopping")?;
        notes::add_group(&connection, "Groceries", (0.0, 3000.0))?;
        remove(&connection)?;
        arrange(&connection, Reason::ByHand)?;
        let empty = |title: &str| (title.to_string(), Vec::new());
        assert_eq!(groups(&connection)?, [empty("Shopping"), empty("Groceries")]);
        Ok(())
    }
}
