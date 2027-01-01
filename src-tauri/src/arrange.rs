//! Decides which notes belong together and where each one sits on the canvas.
//!
//! Notes in a group never move, because people find things by remembering where they were. Only
//! new notes, loose notes that now fit a group, and rewritten notes are given a new place.

use crate::meaning::{self, Meaning};
use crate::notes::COMMON_WORDS;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

/// Size of a note on the canvas and the space between notes. The page draws with the same numbers.
pub const CARD: (f64, f64) = (240.0, 160.0);
pub const GAP: f64 = 24.0;

/// How alike notes must be to belong together (0 to 1).
struct Limits {
    /// Two notes, for their clusters to be compared at all.
    pair: f32,
    /// Two clusters, or a note and a group.
    alike: f32,
    /// A note that nothing else wants, and the group nearest to it.
    leftover: f32,
    /// A rewritten note leaves its group only when it has clearly stopped fitting.
    unlike: f32,
    /// A note and a group that has too few notes to be sure what it is about.
    sure: f32,
    /// A new group is put near one that is at least this much like it.
    near: f32,
}

/// Few notes share too few words to say what a group is about, so none is ever sure.
const BY_WORDS: Limits = Limits {
    pair: 0.2,
    alike: 0.2,
    leftover: 0.2,
    unlike: 0.06,
    sure: f32::INFINITY,
    near: 0.02,
};
/// Found by trying sample notes in English and Turkish.
const BY_MEANING: Limits =
    Limits { pair: 0.3, alike: 0.28, leftover: 0.2, unlike: 0.1, sure: 0.35, near: 0.05 };

/// How alike the meaning of a typed title and of a note must be for the note to go there. It is
/// better to leave a note out than to put it in the wrong place.
const TITLE_FITS: f32 = 0.27;
/// The same, for a note that has a word from the title.
const TITLE_FITS_WITH_WORD: f32 = 0.1;
/// Title words of less than this many letters must be whole words in a note, not the start of one.
const STEM: usize = 4;

/// Only this many of a note's nearest others are looked at when clustering by meaning.
const NEIGHBOURS: usize = 24;
/// How well an everyday word must fit a group to be its title.
const LABEL_FITS: f32 = 0.35;
/// The same for a group that someone started with a note or two, whose own words say more.
const LABEL_FITS_FEW: f32 = 0.5;
/// Groups with more notes than this are not split.
const LARGE_GROUP: usize = 300;
/// Fewer notes than this stay loose.
const SMALLEST_GROUP: usize = 3;
/// Free cells kept around a new group so it has room to grow.
const MARGIN: i32 = 2;
/// The same for the first loose notes, which leave once they have a group. They are close enough to
/// be seen together with the groups.
const LOOSE_MARGIN: i32 = 1;

/// A word that no other note has can't link notes, so it only dilutes a note's topic a little.
const UNSHARED: f32 = 0.35;

/// Words that turn up in notes about anything, on top of `COMMON_WORDS`.
const PASSING_WORDS: &[&str] = &[
    "after", "again", "april", "august", "back", "bad", "because", "before", "best", "better",
    "big", "bring", "buy", "call", "check", "come", "day", "december", "don", "due", "each",
    "early", "february", "find", "first", "friday", "give", "going", "good", "great", "here",
    "idea", "ideas", "january", "july", "june", "keep", "know", "last", "late", "less", "let",
    "look", "made", "make", "many", "march", "maybe", "minute", "minutes", "monday", "month",
    "morning", "most", "much", "must", "near", "new", "next", "night", "note", "notes", "november",
    "october", "old", "only", "other", "put", "really", "remember", "same", "saturday", "see",
    "send", "september", "small", "still", "sunday", "take", "tell", "thing", "things", "think",
    "thursday", "time", "today", "tomorrow", "try", "tuesday", "twice", "two", "use", "way",
    "wednesday", "week", "weeks", "well", "work", "year", "years",
];

/// Words that say nothing about the notes under a title, on top of the words above.
const VAGUE_TITLES: &[&str] = &[
    "do", "etc", "extra", "general", "important", "inbox", "later", "list", "lists", "misc",
    "miscellaneous", "my", "personal", "project", "random", "someday", "stuff", "to", "todo",
    "todos", "urgent", "x", //
    "acil", "diğer", "fikir", "fikirler", "fikirlerim", "genel", "karışık", "kişisel", "liste",
    "listeler", "not", "notlar", "notlarım", "önemli", "proje", "sonra", "yapılacak",
    "yapılacaklar", "yeni",
];

type Cell = (i32, i32);
type Words = HashMap<u32, f32>;

/// What a note is about: its meaning once that is known for all notes, its words until then.
#[derive(Clone, Copy)]
struct About<'a> {
    words: &'a Words,
    meaning: Option<&'a [f32]>,
    turkish: bool,
}

#[cfg_attr(test, derive(Clone))]
pub struct Item {
    pub id: i64,
    pub content: String,
    pub place: Option<Place>,
    /// The text changed since the note was placed.
    pub changed: bool,
    pub meaning: Option<Meaning>,
    /// Someone put the note where it is, so it stays there.
    pub by_hand: bool,
    /// Someone named the note's group, so the group stays whole.
    pub in_named_group: bool,
}

/// A group whose title someone typed. It may have no notes yet.
pub struct Named {
    pub group: i64,
    pub title: String,
    /// None until the title has been read.
    pub meaning: Option<Meaning>,
    /// Where the group is when it has no notes.
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// None for loose notes, which share an area of their own.
    pub group: Option<i64>,
    pub x: f64,
    pub y: f64,
}

#[derive(Default)]
pub struct Arrangement {
    /// Notes that got a new place.
    pub placed: Vec<(i64, Place)>,
    /// The title of every group that has notes.
    pub titles: HashMap<i64, String>,
}

/// Splits text into words, each as (form used for comparing, form as written).
fn words(text: &str) -> impl Iterator<Item = (String, String)> + '_ {
    text.split(|character: char| !character.is_alphanumeric())
        .filter(|word| word.chars().count() > 2 && word.chars().any(char::is_alphabetic))
        .map(|word| (word.to_lowercase(), word))
        .filter(|(lower, _)| !COMMON_WORDS.contains(&lower.as_str()))
        .filter(|(lower, _)| !PASSING_WORDS.contains(&lower.as_str()))
        .map(|(lower, word)| {
            let plural = lower.chars().count() > 3 && lower.ends_with('s') && !lower.ends_with("ss");
            let compared = if plural { lower[..lower.len() - 1].to_string() } else { lower };
            (compared, word.to_string())
        })
}

/// Weighs each note's words so that rare words count for more, and gives every note length 1.
fn weigh(items: &[Item]) -> (Vec<Words>, Vec<String>) {
    let mut ids: HashMap<String, u32> = HashMap::new();
    let mut written: Vec<HashMap<String, u32>> = Vec::new();
    let mut in_notes: Vec<usize> = Vec::new();
    let counts: Vec<HashMap<u32, f32>> = items
        .iter()
        .map(|item| {
            let mut count = HashMap::new();
            for (compared, word) in words(&item.content) {
                let next = ids.len() as u32;
                let id = *ids.entry(compared).or_insert(next);
                if id == next {
                    written.push(HashMap::new());
                    in_notes.push(0);
                }
                *written[id as usize].entry(word).or_default() += 1;
                *count.entry(id).or_insert(0.0) += 1.0;
            }
            for id in count.keys() {
                in_notes[*id as usize] += 1;
            }
            count
        })
        .collect();

    // In a large collection, a word in a quarter of the notes says nothing about any of them.
    let too_common = if items.len() < 50 { usize::MAX } else { items.len() / 4 };
    // With only a few notes, a word that several share would wrongly count as common.
    let collection = items.len().max(30) as f32;
    let weights = counts
        .into_iter()
        .map(|count| {
            let words = count
                .into_iter()
                .filter(|(id, _)| in_notes[*id as usize] <= too_common)
                .map(|(id, times)| {
                    let rarity = (1.0 + collection / in_notes[id as usize] as f32).ln();
                    let shared = if in_notes[id as usize] > 1 { 1.0 } else { UNSHARED };
                    (id, (1.0 + times.ln()) * rarity * shared)
                })
                .collect();
            unit(words)
        })
        .collect();
    let spelling = written
        .into_iter()
        .map(|forms| {
            forms
                .into_iter()
                .max_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)))
                .map(|(word, _)| word)
                .unwrap_or_default()
        })
        .collect();
    (weights, spelling)
}

fn length(words: &Words) -> f32 {
    words.values().map(|weight| weight * weight).sum::<f32>().sqrt()
}

fn unit(mut words: Words) -> Words {
    let length = length(&words);
    if length > 0.0 {
        words.values_mut().for_each(|weight| *weight /= length);
    }
    words
}

/// The words and meanings of a set of notes added together.
#[derive(Clone, Default)]
struct Topic {
    words: Words,
    words_length: f32,
    meaning: Vec<f32>,
    notes: f32,
}

impl Topic {
    fn add(&mut self, note: About) {
        for (id, weight) in note.words {
            *self.words.entry(*id).or_insert(0.0) += weight;
        }
        self.words_length = length(&self.words);
        if let Some(meaning) = note.meaning {
            self.meaning.resize(meaning.len(), 0.0);
            self.meaning.iter_mut().zip(meaning).for_each(|(sum, number)| *sum += number);
        }
        self.notes += 1.0;
    }

    /// Likeness to a note: the average over the notes in this topic when compared by meaning.
    fn like(&self, note: About) -> f32 {
        if let Some(meaning) = note.meaning {
            return meaning::alike(&self.meaning, meaning) / self.notes.max(1.0);
        }
        let shared = shared(&self.words, note.words);
        if self.words_length > 0.0 { shared / self.words_length } else { 0.0 }
    }

    /// Likeness of a note already in this topic to the rest of it.
    fn like_others(&self, note: About) -> f32 {
        if let Some(meaning) = note.meaning {
            let others = (self.notes - 1.0).max(1.0);
            return (meaning::alike(&self.meaning, meaning) - 1.0) / others;
        }
        let shared = shared(&self.words, note.words);
        let others = (self.words_length.powi(2) - 2.0 * shared + 1.0).max(0.0).sqrt();
        if others > 0.01 { (shared - 1.0) / others } else { 0.0 }
    }

    fn like_topic(&self, other: &Topic) -> f32 {
        if !self.meaning.is_empty() && !other.meaning.is_empty() {
            return meaning::alike(&self.meaning, &other.meaning) / (self.notes * other.notes);
        }
        let lengths = self.words_length * other.words_length;
        if lengths > 0.0 { shared(&self.words, &other.words) / lengths } else { 0.0 }
    }
}

fn shared(a: &Words, b: &Words) -> f32 {
    let (small, large) = if a.len() < b.len() { (a, b) } else { (b, a) };
    small.iter().filter_map(|(id, weight)| Some(weight * large.get(id)?)).sum()
}

/// Pairs of loose notes that share enough words, as (likeness, position, position).
fn pairs_by_words(loose: &[usize], about: &[About]) -> Vec<(f32, usize, usize)> {
    let mut holders: HashMap<u32, Vec<usize>> = HashMap::new();
    let mut pairs = Vec::new();
    let mut shared: HashMap<usize, f32> = HashMap::new();
    for (position, &note) in loose.iter().enumerate() {
        shared.clear();
        for (id, weight) in about[note].words {
            let holders = holders.entry(*id).or_default();
            for &other in holders.iter() {
                *shared.entry(other).or_default() += weight * about[loose[other]].words[id];
            }
            holders.push(position);
        }
        pairs.extend(
            shared
                .iter()
                .filter(|(_, alike)| **alike >= BY_WORDS.pair)
                .map(|(&other, &alike)| (alike, other, position)),
        );
    }
    pairs
}

fn pairs_by_meaning(loose: &[usize], about: &[About]) -> Vec<(f32, usize, usize)> {
    let meanings: Vec<&[f32]> = loose.iter().filter_map(|note| about[*note].meaning).collect();
    let mut pairs = Vec::new();
    for (position, meaning) in meanings.iter().enumerate() {
        let mut near: Vec<(f32, usize, usize)> = meanings[..position]
            .iter()
            .enumerate()
            .map(|(other, theirs)| (meaning::alike(meaning, theirs), other, position))
            .filter(|(alike, ..)| *alike >= BY_MEANING.pair)
            .collect();
        if near.len() > NEIGHBOURS {
            near.select_nth_unstable_by(NEIGHBOURS, |a, b| b.0.total_cmp(&a.0));
            near.truncate(NEIGHBOURS);
        }
        pairs.append(&mut near);
    }
    pairs
}

/// Sorts loose notes into clusters: the most alike pairs join first, and clusters merge only while
/// they are alike as a whole, so a chain of unrelated notes can't form one big group.
fn cluster(loose: &[usize], about: &[About], by_meaning: bool) -> Vec<Vec<usize>> {
    let (mut pairs, limits) = if by_meaning {
        (pairs_by_meaning(loose, about), BY_MEANING)
    } else {
        (pairs_by_words(loose, about), BY_WORDS)
    };
    pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| (a.1, a.2).cmp(&(b.1, b.2))));

    let mut cluster_of: Vec<usize> = (0..loose.len()).collect();
    // Members are positions in `loose`.
    let mut clusters: Vec<(Vec<usize>, Topic)> = loose
        .iter()
        .enumerate()
        .map(|(position, &note)| {
            let mut topic = Topic::default();
            topic.add(about[note]);
            (vec![position], topic)
        })
        .collect();
    let mut refused: HashSet<(usize, usize, usize)> = HashSet::new();
    for (_, a, b) in pairs {
        let (a, b) = (cluster_of[a], cluster_of[b]);
        if a == b {
            continue;
        }
        let (into, from) = if clusters[a].0.len() >= clusters[b].0.len() { (a, b) } else { (b, a) };
        // Two clusters are compared again only after one of them has grown.
        let size = clusters[into].0.len() + clusters[from].0.len();
        if refused.contains(&(into, from, size)) {
            continue;
        }
        if clusters[into].1.like_topic(&clusters[from].1) < limits.alike {
            refused.insert((into, from, size));
            continue;
        }
        let (members, _) = std::mem::take(&mut clusters[from]);
        for position in members {
            cluster_of[position] = into;
            clusters[into].0.push(position);
            clusters[into].1.add(about[loose[position]]);
        }
    }

    let mut found: Vec<Vec<usize>> = clusters
        .into_iter()
        .map(|(members, _)| members.into_iter().map(|position| loose[position]).collect())
        .filter(|members: &Vec<usize>| members.len() >= SMALLEST_GROUP)
        .collect();
    found.sort_by_key(|members| (std::cmp::Reverse(members.len()), members[0]));
    found
}

/// Notes in a group that would not be grouped with most of it if they were all new.
fn strays_in(notes: &[usize], about: &[About]) -> Vec<usize> {
    // Large groups are settled, and take long to compare.
    if notes.len() <= SMALLEST_GROUP || notes.len() > LARGE_GROUP {
        return Vec::new();
    }
    // The first cluster is the largest, and the oldest among equals.
    let clusters = cluster(notes, about, true);
    let Some(main) = clusters.first() else { return Vec::new() };
    notes.iter().copied().filter(|note| !main.contains(note)).collect()
}

type Fit = (f32, i64);

fn better(a: &Fit, b: &Fit) -> Ordering {
    a.0.total_cmp(&b.0).then_with(|| b.1.cmp(&a.1))
}

/// The topic most like a note, if it is like it enough. With only a few notes in a group, one odd
/// note could draw in many others, so those need to be more alike.
fn best_topic(
    topics: &HashMap<i64, Topic>,
    note: About,
    enough: f32,
    enough_for_few: f32,
) -> Option<Fit> {
    topics
        .iter()
        .map(|(group, topic)| (topic.like(note), *group, topic.notes))
        .filter(|(alike, _, notes)| {
            *alike >= if *notes < SMALLEST_GROUP as f32 { enough_for_few } else { enough }
        })
        .map(|(alike, group, _)| (alike, group))
        .max_by(better)
}

/// A typed title that says something about the notes that belong under it.
struct Title<'a> {
    group: i64,
    words: Vec<String>,
    meaning: Option<&'a [f32]>,
}

impl<'a> Title<'a> {
    /// None for a title such as "Ideas". What belongs there can only be learned from its notes.
    fn new(named: &'a Named) -> Option<Title<'a>> {
        let words: Vec<String> = lowercase_words(&named.title)
            .filter(|word| word.chars().any(char::is_alphabetic))
            .filter(|word| {
                [COMMON_WORDS, PASSING_WORDS, VAGUE_TITLES]
                    .iter()
                    .all(|list| !list.contains(&word.as_str()))
            })
            .collect();
        let meaning = named.meaning.as_deref();
        (!words.is_empty()).then_some(Title { group: named.group, words, meaning })
    }

    /// How well a note fits, if it clearly does. `words` are those of the note.
    fn fits(&self, note: About, words: &[String]) -> Option<f32> {
        let says = |title: &String| {
            let stem = singular(title);
            let long = stem.chars().count() >= STEM;
            words.iter().any(|word| word == title || long && word.starts_with(stem))
        };
        match (self.meaning, note.meaning) {
            (Some(title), Some(note)) => {
                let alike = meaning::alike(title, note);
                let has_word = self.words.iter().any(says);
                let enough = if has_word { TITLE_FITS_WITH_WORD } else { TITLE_FITS };
                (alike >= enough).then_some(alike)
            }
            _ => self.words.iter().all(says).then_some(1.0),
        }
    }
}

/// Without the plural ending, so that "faturalar" finds "faturası" and "recipes" finds "recipe".
fn singular(word: &str) -> &str {
    ["ler", "lar", "s"].iter().find_map(|ending| word.strip_suffix(ending)).unwrap_or(word)
}

fn lowercase_words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
}

fn step() -> (f64, f64) {
    (CARD.0 + GAP, CARD.1 + GAP)
}

fn cell_at(x: f64, y: f64) -> Cell {
    ((x / step().0).round() as i32, (y / step().1).round() as i32)
}

/// The canvas as a grid with one note to a cell.
struct Grid {
    taken: HashMap<Cell, Option<i64>>,
    /// Steps away from a cell, nearest first.
    around: Vec<Cell>,
}

impl Grid {
    fn new(size: usize) -> Self {
        let reach = 24 + 2 * (size as f64).sqrt() as i32;
        let mut around: Vec<Cell> = (-reach..=reach)
            .flat_map(|column| (-reach..=reach).map(move |row| (column, row)))
            .collect();
        around.sort_by(|a, b| distance(*a).total_cmp(&distance(*b)).then_with(|| a.cmp(b)));
        Grid { taken: HashMap::new(), around }
    }

    /// The nearest free cell that doesn't touch another group.
    fn beside(&self, (column, row): Cell, group: Option<i64>) -> Cell {
        self.nearest((column, row), |cell| {
            !self.taken.contains_key(&cell)
                && square(1).all(|(x, y)| {
                    self.taken
                        .get(&(cell.0 + x, cell.1 + y))
                        .is_none_or(|neighbour| *neighbour == group)
                })
        })
    }

    /// The middle of the nearest empty area that fits a new group with a margin.
    fn empty_area(&self, near: Cell, size: usize, margin: i32) -> Cell {
        let reach = ((size as f64).sqrt() / 2.0).ceil() as i32 + margin;
        self.nearest(near, |cell| {
            square(reach).all(|(x, y)| !self.taken.contains_key(&(cell.0 + x, cell.1 + y)))
        })
    }

    fn nearest(&self, (column, row): Cell, fits: impl Fn(Cell) -> bool) -> Cell {
        self.around
            .iter()
            .map(|(x, y)| (column + x, row + y))
            .find(|cell| fits(*cell))
            .unwrap_or_else(|| {
                // Everything nearby is full, so start past the right edge.
                let edge = self.taken.keys().map(|cell| cell.0).max().unwrap_or(0);
                (edge + 2 * MARGIN + 8, row)
            })
    }
}

/// Measured from the corner between four cells, so a small group fills a block, not a column.
fn distance((column, row): Cell) -> f64 {
    ((f64::from(column) - 0.5) * step().0).hypot((f64::from(row) - 0.5) * step().1)
}

fn square(reach: i32) -> impl Iterator<Item = Cell> {
    (-reach..=reach).flat_map(move |column| (-reach..=reach).map(move |row| (column, row)))
}

fn middle(cells: &[Cell]) -> Cell {
    let count = cells.len().max(1) as f64;
    let sum = cells.iter().fold((0.0, 0.0), |sum, cell| {
        (sum.0 + f64::from(cell.0), sum.1 + f64::from(cell.1))
    });
    ((sum.0 / count).round() as i32, (sum.1 / count).round() as i32)
}

/// Letters that English doesn't have, and that few Turkish notes go without.
fn is_turkish(text: &str) -> bool {
    text.contains(['ı', 'İ', 'ğ', 'Ğ', 'ş', 'Ş', 'ç', 'Ç', 'ö', 'Ö', 'ü', 'Ü'])
}

/// Whether a label already has this word, such as "Guitars" in "Guitar" or "app" in "App ideas".
fn label_says(label: &str, word: &str) -> bool {
    let singular = |word: &str| word.to_lowercase().trim_end_matches('s').to_string();
    label.split(' ').any(|part| singular(part) == singular(word))
}

/// Names a group after what it is about and the words that set it apart.
fn title(topic: &Topic, members: &[usize], about: &[About], spelling: &[String]) -> String {
    let holders = |id: &u32| members.iter().filter(|note| about[**note].words.contains_key(id)).count();
    let mut words: Vec<(u32, f32)> = topic.words.iter().map(|(id, weight)| (*id, *weight)).collect();
    words.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let needed = members.len().min(2);
    let mut names: Vec<&str> = words
        .iter()
        .filter(|(id, _)| holders(id) >= needed)
        .take(2)
        .map(|(id, _)| spelling[*id as usize].as_str())
        .collect();
    if !topic.meaning.is_empty() {
        let (english, turkish, fits) = meaning::label(&meaning::unit(topic.meaning.clone()));
        let in_turkish = members.iter().filter(|note| about[**note].turkish).count();
        let label = if in_turkish * 2 > members.len() { turkish } else { english };
        let enough = if members.len() < SMALLEST_GROUP { LABEL_FITS_FEW } else { LABEL_FITS };
        if fits >= enough || names.is_empty() {
            names.retain(|name| !label_says(english, name) && !label_says(turkish, name));
            names.truncate(1);
            names.insert(0, label);
        }
    }
    if names.is_empty() {
        // Notes that someone put together may share nothing.
        names.push(words.first().map_or("Notes", |(id, _)| spelling[*id as usize].as_str()));
    }
    let title = names.join(", ");
    let mut characters = title.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

/// Free places near a point for notes that someone moves there, given the notes that stay.
pub fn places_near(
    point: (f64, f64),
    group: Option<i64>,
    count: usize,
    staying: &[Place],
) -> Vec<Place> {
    let mut grid = Grid::new(staying.len() + count);
    for place in staying {
        grid.taken.insert(cell_at(place.x, place.y), place.group);
    }
    (0..count)
        .map(|_| {
            let cell = grid.beside(cell_at(point.0, point.1), group);
            grid.taken.insert(cell, group);
            Place { group, x: f64::from(cell.0) * step().0, y: f64::from(cell.1) * step().1 }
        })
        .collect()
}

/// How far a group really moves when someone drags it by a distance. It keeps its shape, and goes to
/// the nearest place where it doesn't touch anything, given everything else on the canvas.
pub fn shift(shape: &[(f64, f64)], by: (f64, f64), staying: &[Place]) -> (f64, f64) {
    let cells: Vec<Cell> = shape.iter().map(|(x, y)| cell_at(*x, *y)).collect();
    let Some(left) = cells.iter().map(|cell| cell.0).min() else { return (0.0, 0.0) };
    let top = cells.iter().map(|cell| cell.1).min().unwrap_or(0);
    let (right, down) = cell_at(by.0, by.1);
    if (right, down) == (0, 0) {
        return (0.0, 0.0);
    }
    let mut grid = Grid::new(staying.len() + shape.len());
    for place in staying {
        // The space around each note is taken as well.
        let (column, row) = cell_at(place.x, place.y);
        grid.taken.extend(square(1).map(|(x, y)| ((column + x, row + y), place.group)));
    }
    let to = grid.nearest((left + right, top + down), |corner| {
        cells.iter().all(|cell| {
            !grid.taken.contains_key(&(corner.0 + cell.0 - left, corner.1 + cell.1 - top))
        })
    });
    (f64::from(to.0 - left) * step().0, f64::from(to.1 - top) * step().1)
}

/// By meaning, a note whose meaning is not known yet waits among the loose notes.
pub fn arrange(items: &[Item], named: &[Named], by_meaning: bool) -> Arrangement {
    let limits = if by_meaning { BY_MEANING } else { BY_WORDS };
    let (weights, spelling) = weigh(items);
    let about: Vec<About> = items
        .iter()
        .zip(&weights)
        .map(|(item, words)| About {
            words,
            meaning: item.meaning.as_deref().filter(|_| by_meaning),
            turkish: is_turkish(&item.content),
        })
        .collect();
    let titles: Vec<Title> = named.iter().filter_map(Title::new).collect();
    let titled = |note: usize| -> Option<Fit> {
        if titles.is_empty() {
            return None;
        }
        let words: Vec<String> = lowercase_words(&items[note].content).collect();
        titles
            .iter()
            .filter_map(|title| Some((title.fits(about[note], &words)?, title.group)))
            .max_by(better)
    };
    let mut topics: HashMap<i64, Topic> = HashMap::new();
    let mut members: HashMap<Option<i64>, Vec<usize>> = HashMap::new();
    for (note, item) in items.iter().enumerate() {
        if let Some(Place { group: Some(group), .. }) = item.place {
            topics.entry(group).or_default().add(about[note]);
        }
    }

    // Notes that keep their group, and notes that still need one.
    let mut open: Vec<usize> = Vec::new();
    for (note, item) in items.iter().enumerate() {
        match item.place {
            Some(Place { group, .. }) if item.by_hand => {
                members.entry(group).or_default().push(note);
            }
            Some(Place { group: Some(group), .. })
                if !item.changed
                    || topics[&group].like_others(about[note]) >= limits.unlike
                    || titled(note).is_some_and(|(_, best)| best == group) =>
            {
                members.entry(Some(group)).or_default().push(note);
            }
            _ => open.push(note),
        }
    }
    topics = members
        .iter()
        .filter_map(|(group, notes)| {
            let mut topic = Topic::default();
            notes.iter().for_each(|note| topic.add(about[*note]));
            Some(((*group)?, topic))
        })
        .collect();

    // Existing groups take the notes that fit them.
    let mut joining: Vec<(usize, Option<i64>)> = Vec::new();
    let mut loose: Vec<usize> = Vec::new();
    for note in open {
        if by_meaning && about[note].meaning.is_none() {
            joining.push((note, None));
            continue;
        }
        let like_notes = best_topic(&topics, about[note], limits.alike, limits.sure);
        match like_notes.into_iter().chain(titled(note)).max_by(better) {
            Some((_, group)) => joining.push((note, Some(group))),
            None => loose.push(note),
        }
    }
    for (note, group) in &joining {
        if let Some(group) = group {
            topics.entry(*group).or_default().add(about[*note]);
        }
    }

    // The rest may form new groups among themselves, or else join the nearest group.
    let mut next_group = items
        .iter()
        .filter_map(|item| item.place?.group)
        .chain(named.iter().map(|named| named.group))
        .max()
        .unwrap_or(0);
    let mut new_groups: Vec<(i64, usize)> = Vec::new();
    let mut grouped: HashSet<usize> = HashSet::new();
    for found in cluster(&loose, &about, by_meaning) {
        next_group += 1;
        let topic = topics.entry(next_group).or_default();
        found.iter().for_each(|note| topic.add(about[*note]));
        new_groups.push((next_group, found.len()));
        grouped.extend(&found);
        joining.extend(found.into_iter().map(|note| (note, Some(next_group))));
    }
    let leftover: Vec<(usize, Option<i64>)> = loose
        .into_iter()
        .filter(|note| !grouped.contains(note))
        .map(|note| {
            let nearest = best_topic(&topics, about[note], limits.leftover, limits.sure);
            (note, nearest.map(|(_, group)| group))
        })
        .collect();
    for (note, group) in leftover {
        if let Some(group) = group {
            topics.entry(group).or_default().add(about[note]);
        }
        joining.push((note, group));
    }

    // The nearest group may be the only one. Once there are enough notes about something else in a
    // group, they leave it together.
    if by_meaning {
        let mut whole: HashMap<i64, Vec<usize>> = HashMap::new();
        let mut free: Vec<usize> = Vec::new();
        let kept = members.iter().flat_map(|(group, notes)| notes.iter().map(|note| (*note, *group)));
        for (note, group) in kept.chain(joining.iter().copied()) {
            match group {
                Some(group) => whole.entry(group).or_default().push(note),
                None if about[note].meaning.is_some() && !items[note].by_hand => free.push(note),
                None => {}
            }
        }
        for notes in whole.values_mut() {
            // Until all of its notes have been read, there is no telling which ones don't fit.
            let unknown = |note: &usize| about[*note].meaning.is_none();
            if notes.iter().any(|note| items[*note].in_named_group || unknown(note)) {
                continue;
            }
            notes.sort_unstable();
            let strays = strays_in(notes, &about);
            free.extend(strays.into_iter().filter(|note| !items[*note].by_hand));
        }
        free.sort_unstable();
        for found in cluster(&free, &about, true) {
            next_group += 1;
            new_groups.push((next_group, found.len()));
            let found: HashSet<usize> = found.into_iter().collect();
            members.values_mut().for_each(|notes| notes.retain(|note| !found.contains(note)));
            joining.retain(|(note, _)| !found.contains(note));
            joining.extend(found.into_iter().map(|note| (note, Some(next_group))));
        }
        // What the groups are about now that notes have left them.
        topics.clear();
        let staying = members.iter().flat_map(|(group, notes)| notes.iter().map(|note| (*note, *group)));
        for (note, group) in staying.chain(joining.iter().copied()) {
            if let Some(group) = group {
                topics.entry(group).or_default().add(about[note]);
            }
        }
    }
    // Loose notes that stay loose stay where they are.
    joining.retain(|(note, group)| {
        let stays = group.is_none() && matches!(items[*note].place, Some(Place { group: None, .. }));
        if stays {
            members.entry(None).or_default().push(*note);
        }
        !stays
    });

    let mut grid = Grid::new(items.len());
    let mut cells: HashMap<Option<i64>, Vec<Cell>> = HashMap::new();
    for (group, notes) in &members {
        for place in notes.iter().filter_map(|note| items[*note].place) {
            let cell = cell_at(place.x, place.y);
            grid.taken.insert(cell, *group);
            cells.entry(*group).or_default().push(cell);
        }
    }

    // A title without notes keeps its place free for the first one.
    let held: HashMap<i64, Cell> = named
        .iter()
        .filter(|named| !cells.contains_key(&Some(named.group)))
        .map(|named| (named.group, cell_at(named.x, named.y)))
        .collect();
    for (group, cell) in &held {
        grid.taken.insert(*cell, Some(*group));
        cells.insert(Some(*group), vec![*cell]);
    }

    // New groups start near the group they resemble most, on the side towards the middle, so that
    // the canvas grows evenly.
    let mut centres: HashMap<Option<i64>, Cell> =
        cells.iter().map(|(group, cells)| (*group, middle(cells))).collect();
    let mut result = Arrangement::default();
    let mut settle = |note: usize, group: Option<i64>, grid: &mut Grid, centre: Cell| {
        let cell = grid.beside(centre, group);
        grid.taken.insert(cell, group);
        let place = Place {
            group,
            x: f64::from(cell.0) * step().0,
            y: f64::from(cell.1) * step().1,
        };
        result.placed.push((items[note].id, place));
        members.entry(group).or_default().push(note);
    };
    let mut waiting: HashMap<Option<i64>, Vec<usize>> = HashMap::new();
    for (note, group) in joining {
        waiting.entry(group).or_default().push(note);
    }
    for (group, size) in new_groups {
        let near = topics
            .iter()
            .filter(|(other, _)| **other != group && centres.contains_key(&Some(**other)))
            .map(|(other, topic)| (topic.like_topic(&topics[&group]), *other))
            .filter(|(alike, _)| *alike > limits.near)
            .max_by(|a, b| a.0.total_cmp(&b.0).then_with(|| b.1.cmp(&a.1)))
            .map_or((0, 0), |(_, other)| {
                let all: Vec<Cell> = centres.values().copied().collect();
                middle(&[centres[&Some(other)], middle(&all)])
            });
        let centre = grid.empty_area(near, size, MARGIN);
        centres.insert(Some(group), centre);
        for note in waiting.remove(&Some(group)).unwrap_or_default() {
            settle(note, Some(group), &mut grid, centre);
        }
    }
    let mut waiting: Vec<_> = waiting.into_iter().collect();
    // Loose notes go last, so they never take the space a group needs.
    waiting.sort_by_key(|(group, _)| group.unwrap_or(i64::MAX));
    for (group, notes) in waiting {
        if let Some(cell) = group.and_then(|group| held.get(&group)) {
            grid.taken.remove(cell);
        }
        let margin = if group.is_none() { LOOSE_MARGIN } else { MARGIN };
        let centre = centres
            .get(&group)
            .copied()
            .unwrap_or_else(|| grid.empty_area((0, 0), notes.len(), margin));
        for note in notes {
            settle(note, group, &mut grid, centre);
        }
    }

    result.titles = topics
        .iter()
        .filter_map(|(group, topic)| {
            let members = members.get(&Some(*group))?;
            Some((*group, title(topic, members, &about, &spelling)))
        })
        .collect();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const GARDEN: [&str; 4] = [
        "Order native plants for the back garden",
        "Garden fence quote came back high",
        "Plants that like shade in the garden",
        "Fence panels or a hedge for the garden",
    ];
    const TRIP: [&str; 3] = [
        "Book flights to Lisbon",
        "Lisbon hotel near the river, flights land late",
        "Lisbon restaurants to try",
    ];

    fn items(contents: &[&str]) -> Vec<Item> {
        contents
            .iter()
            .enumerate()
            .map(|(index, content)| Item {
                id: index as i64 + 1,
                content: content.to_string(),
                place: None,
                changed: false,
                meaning: None,
                by_hand: false,
                in_named_group: false,
            })
            .collect()
    }

    fn apply(items: &mut [Item], arrangement: &Arrangement) {
        for (id, place) in &arrangement.placed {
            let item = items.iter_mut().find(|item| item.id == *id).unwrap();
            item.place = Some(*place);
            item.changed = false;
        }
    }

    fn group(items: &[Item], index: usize) -> Option<i64> {
        items[index].place.unwrap().group
    }

    fn sample() -> Vec<Item> {
        let mut notes = items(&[&GARDEN[..], &TRIP[..], &["Call the dentist"]].concat());
        let arrangement = arrange(&notes, &[], false);
        apply(&mut notes, &arrangement);
        notes
    }

    #[test]
    fn groups_notes_by_topic_and_leaves_the_rest_loose() {
        let notes = sample();
        assert!(group(&notes, 0).is_some());
        assert!((1..4).all(|index| group(&notes, index) == group(&notes, 0)));
        assert!(group(&notes, 4).is_some());
        assert!((5..7).all(|index| group(&notes, index) == group(&notes, 4)));
        assert_ne!(group(&notes, 0), group(&notes, 4));
        assert_eq!(group(&notes, 7), None);
    }

    #[test]
    fn names_groups_after_their_words() {
        let notes = sample();
        let titles = arrange(&notes, &[], false).titles;
        assert!(titles[&group(&notes, 0).unwrap()].to_lowercase().contains("garden"));
        assert!(titles[&group(&notes, 4).unwrap()].contains("Lisbon"));
    }

    #[test]
    fn a_moved_group_keeps_its_shape_and_finds_room() {
        let shape = [(0.0, 0.0), (264.0, 0.0), (0.0, 184.0)];
        let alone = |by| shift(&shape, by, &[]);
        assert_eq!(alone((2640.0, -1840.0)), (2640.0, -1840.0));
        // Places are on a grid, so a small nudge changes nothing.
        assert_eq!(alone((2700.0, -1800.0)), (2640.0, -1840.0));
        assert_eq!(alone((100.0, 80.0)), (0.0, 0.0));
        assert_eq!(shift(&[], (2640.0, 0.0), &[]), (0.0, 0.0));

        // Dropped on top of another group, it ends up close by, with a free cell between them.
        let other: Vec<Place> = [(2640.0, 0.0), (2904.0, 0.0), (2640.0, 184.0)]
            .map(|(x, y)| Place { group: Some(2), x, y })
            .into();
        let (x, y) = shift(&shape, (2640.0, 0.0), &other);
        assert!((x - 2640.0).hypot(y) < 1000.0);
        for (from_x, from_y) in shape {
            let (column, row) = cell_at(from_x + x, from_y + y);
            for place in &other {
                let cell = cell_at(place.x, place.y);
                assert!((column - cell.0).abs() > 1 || (row - cell.1).abs() > 1);
            }
        }
    }

    #[test]
    fn a_moved_group_finds_room_past_a_full_canvas() {
        let full: Vec<Place> = square(60)
            .map(|(column, row)| Place {
                group: None,
                x: f64::from(column) * step().0,
                y: f64::from(row) * step().1,
            })
            .collect();
        // Its first note is not its leftmost one.
        let shape = [(26400.0, 0.0), (26136.0, 184.0)];
        let (x, y) = shift(&shape, (-26400.0, 0.0), &full);
        for (from_x, from_y) in shape {
            let (column, row) = cell_at(from_x + x, from_y + y);
            assert!(column.abs() > 61 || row.abs() > 61, "{column}, {row}");
        }
    }

    #[test]
    fn a_new_note_joins_its_group_without_moving_anything() {
        let mut notes = sample();
        notes.push(Item {
            id: 99,
            content: "Water the garden plants".into(),
            place: None,
            changed: false,
            meaning: None,
            by_hand: false,
            in_named_group: false,
        });
        let arrangement = arrange(&notes, &[], false);
        assert_eq!(arrangement.placed.len(), 1);
        assert_eq!(arrangement.placed[0].0, 99);
        assert_eq!(arrangement.placed[0].1.group, group(&notes, 0));
        apply(&mut notes, &arrangement);
        assert!(arrange(&notes, &[], false).placed.is_empty());
    }

    #[test]
    fn loose_notes_form_a_group_once_there_are_enough() {
        let mut notes = items(&["Dentist appointment Tuesday", "Ask the dentist about price"]);
        let arrangement = arrange(&notes, &[], false);
        apply(&mut notes, &arrangement);
        assert_eq!(group(&notes, 0), None);
        notes.push(Item {
            id: 3,
            content: "Dentist phone number".into(),
            place: None,
            changed: false,
            meaning: None,
            by_hand: false,
            in_named_group: false,
        });
        let arrangement = arrange(&notes, &[], false);
        apply(&mut notes, &arrangement);
        assert!(group(&notes, 0).is_some());
        assert!((1..3).all(|index| group(&notes, index) == group(&notes, 0)));
    }

    #[test]
    fn a_rewritten_note_moves_and_a_small_edit_does_not() {
        let mut notes = sample();
        notes[0].content.push_str(" on Friday");
        notes[0].changed = true;
        assert!(arrange(&notes, &[], false).placed.is_empty());
        notes[0].content = "Lisbon flights on Friday".into();
        let arrangement = arrange(&notes, &[], false);
        assert_eq!(arrangement.placed.len(), 1);
        assert_eq!(arrangement.placed[0].1.group, group(&notes, 4));
    }

    /// Notes that each point along the numbers they are about.
    fn about(subjects: &[&[usize]]) -> Vec<Item> {
        let mut notes = items(&vec!["note"; subjects.len()]);
        for (note, subjects) in notes.iter_mut().zip(subjects) {
            let mut numbers = vec![0.0; meaning::SIZE];
            subjects.iter().for_each(|subject| numbers[*subject] = 1.0);
            note.meaning = Some(meaning::unit(numbers));
        }
        notes
    }

    /// Arranges notes while they are written, so many at a time.
    fn arrive(notes: &[Item], at_a_time: usize) -> Vec<Item> {
        let mut written = Vec::new();
        for some in notes.chunks(at_a_time) {
            written.extend_from_slice(some);
            let arrangement = arrange(&written, &[], true);
            apply(&mut written, &arrangement);
        }
        written
    }

    /// Three notes on one subject, then three on another that are a little like the first ones.
    fn mixed() -> Vec<Item> {
        about(&[&[0, 9], &[0, 9], &[0, 9], &[1, 2, 3, 9], &[1, 2, 3, 9], &[1, 2, 3, 9], &[1, 2, 3]])
    }

    #[test]
    fn a_second_subject_leaves_a_group_once_it_has_enough_notes() {
        // Someone may write several notes before the canvas is arranged again.
        for at_a_time in 1..=7 {
            let notes = arrive(&mixed(), at_a_time);
            let groups: Vec<_> = (0..7).map(|index| group(&notes, index)).collect();
            assert_ne!(groups[0], groups[3], "{at_a_time} at a time");
            assert_eq!(groups[..3], [groups[0]; 3], "{at_a_time} at a time");
            assert_eq!(groups[3..], [groups[3]; 4], "{at_a_time} at a time");
        }
    }

    #[test]
    fn what_someone_did_by_hand_stays() {
        let together = Place { group: Some(1), x: 0.0, y: 0.0 };
        let mut notes = mixed();
        for (index, note) in notes.iter_mut().enumerate() {
            note.place = Some(Place { x: index as f64 * step().0, ..together });
        }
        notes[3].by_hand = true;
        notes[6].place = None;
        notes[6].by_hand = false;
        let arrangement = arrange(&notes, &[], true);
        assert!(arrangement.placed.iter().all(|(id, _)| *id != 4));
        notes.iter_mut().for_each(|note| note.in_named_group = note.place.is_some());
        assert!(arrange(&notes, &[], true).placed.iter().all(|(id, _)| *id == 7));
    }

    fn named(group: i64, title: &str, subjects: &[usize]) -> Named {
        let meaning = about(&[subjects])[0].meaning.clone();
        Named { group, title: title.into(), meaning, x: 2640.0, y: 0.0 }
    }

    #[test]
    fn a_title_takes_the_loose_notes_that_clearly_fit() {
        // The second note is a little like the title, and the third is about something else.
        let mut notes = about(&[&[0, 1], &[0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16], &[20]]);
        let first = arrange(&notes, &[], true);
        apply(&mut notes, &first);
        let arrangement = arrange(&notes, &[named(7, "Lisbon", &[0])], true);
        let joined = Place { group: Some(7), x: 2640.0, y: 0.0 };
        assert_eq!(arrangement.placed, [(1, joined)]);
        // A word from the title makes up for some of the likeness.
        notes[1].content = "Lisbon'da otel".into();
        assert_eq!(arrange(&notes, &[named(7, "Lisbon", &[0])], true).placed.len(), 2);
    }

    #[test]
    fn a_title_leaves_other_groups_alone() {
        let mut notes = arrive(&about(&[&[0], &[0], &[0], &[20]]), 4);
        let before: Vec<_> = notes.iter().map(|note| note.place).collect();
        let titles = [named(7, "Lisbon", &[0])];
        let arrangement = arrange(&notes, &titles, true);
        assert!(arrangement.placed.is_empty());
        apply(&mut notes, &arrangement);
        assert!(notes.iter().zip(before).all(|(note, before)| note.place == before));
        // New groups don't get its number or its place.
        notes.extend(about(&[&[30], &[30], &[30]]));
        notes.iter_mut().enumerate().for_each(|(index, note)| note.id = index as i64 + 1);
        let arrangement = arrange(&notes, &titles, true);
        assert_eq!(arrangement.placed.len(), 3);
        assert!(arrangement.placed.iter().all(|(_, place)| {
            place.group > Some(7) && (place.x, place.y) != (2640.0, 0.0)
        }));
    }

    #[test]
    fn a_vague_title_learns_from_its_notes() {
        let notes = about(&[&[0], &[0, 1], &[20], &[21]]);
        for title in ["Ideas", "Önemli", "To do", "2027", "My stuff"] {
            let arrangement = arrange(&notes, &[named(7, title, &[0])], true);
            assert!(arrangement.placed.iter().all(|(_, place)| place.group.is_none()), "{title}");
        }
        let mut notes = notes;
        notes[0].place = Some(Place { group: Some(7), x: 0.0, y: 0.0 });
        (notes[0].by_hand, notes[0].in_named_group) = (true, true);
        let arrangement = arrange(&notes, &[named(7, "Ideas", &[50])], true);
        let groups: Vec<_> = arrangement.placed.iter().map(|(id, place)| (*id, place.group)).collect();
        assert_eq!(groups[0], (2, Some(7)));
        assert!(groups[1..].iter().all(|(_, group)| group.is_none()));
    }

    #[test]
    fn a_title_works_by_words_until_it_has_been_read() {
        let notes = items(&["Lisbon trip hotel", "Lizbon'da otel", "Trip to Rome", "Filmler"]);
        let titles = |title: &str| {
            let mut named = named(7, title, &[0]);
            named.meaning = None;
            let arrangement = arrange(&notes, &[named], false);
            let joined = arrangement.placed.iter().filter(|(_, place)| place.group == Some(7));
            let mut joined: Vec<i64> = joined.map(|(id, _)| *id).collect();
            joined.sort_unstable();
            joined
        };
        assert_eq!(titles("Lisbon trip"), [1]);
        assert_eq!(titles("Lizbon"), [2]);
        assert_eq!(titles("Film"), [4]);
        assert_eq!(titles("Hotels"), [1]);
        assert!(titles("Football").is_empty());
    }

    #[test]
    fn moved_notes_land_beside_each_other() {
        let staying = [Place { group: Some(1), x: 0.0, y: 0.0 }];
        let joined = places_near((0.0, 0.0), Some(1), 2, &staying);
        assert!(joined.iter().all(|place| place.x.hypot(place.y) < 400.0 && *place != staying[0]));
        assert_ne!(joined[0], joined[1]);
        // A new group doesn't touch the others.
        let apart = places_near((step().0, 0.0), Some(2), 1, &staying);
        assert!(apart[0].x.abs() > step().0 || apart[0].y.abs() > step().1);
    }

    #[test]
    fn no_two_notes_share_a_place() {
        let topics = ["garden", "lisbon", "invoice", "guitar", "recipe"];
        let contents: Vec<String> = (0..400)
            .map(|index| format!("{} idea{} detail{}", topics[index % 5], index % 7, index))
            .collect();
        let mut notes = items(&contents.iter().map(String::as_str).collect::<Vec<_>>());
        let arrangement = arrange(&notes, &[], false);
        apply(&mut notes, &arrangement);
        let cells: HashSet<Cell> = notes
            .iter()
            .map(|item| item.place.unwrap())
            .map(|place| cell_at(place.x, place.y))
            .collect();
        assert_eq!(cells.len(), notes.len());
    }

    /// Run with `cargo test --release -- --ignored --nocapture`.
    #[test]
    #[ignore = "measures speed"]
    fn speed_with_ten_thousand_notes() {
        // Words follow a skewed spread, as real ones do: a few common, most rare.
        let mut seed = 7u64;
        let mut random = move |below: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % below
        };
        let contents: Vec<String> = (0..10_000)
            .map(|_| {
                let topic = random(150);
                (0..14)
                    .map(|_| match random(3) {
                        0 => format!("topic{topic}word{}", random(12)),
                        _ => {
                            let limit = 1 + random(4000);
                            format!("general{}", random(limit))
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        let mut notes = items(&contents.iter().map(String::as_str).collect::<Vec<_>>());
        let start = std::time::Instant::now();
        let arrangement = arrange(&notes, &[], false);
        println!("first time: {:?}, {} groups", start.elapsed(), arrangement.titles.len());
        apply(&mut notes, &arrangement);
        let loose = notes.iter().filter(|item| item.place.unwrap().group.is_none()).count();
        println!("{loose} loose");
        notes.extend(items(&[&contents[0]]));
        let start = std::time::Instant::now();
        arrange(&notes, &[], false);
        println!("one new note: {:?}", start.elapsed());

        let topics: Vec<Vec<f32>> = (0..150)
            .map(|_| (0..meaning::SIZE).map(|_| random(2000) as f32 / 1000.0 - 1.0).collect())
            .collect();
        for note in &mut notes {
            let topic = &topics[random(150) as usize];
            let mix = topic.iter().map(|number| number + random(3000) as f32 / 1000.0 - 1.5);
            note.meaning = Some(meaning::unit(mix.collect()));
            note.place = None;
        }
        let start = std::time::Instant::now();
        let arrangement = arrange(&notes, &[], true);
        println!("by meaning: {:?}, {} groups", start.elapsed(), arrangement.titles.len());
        apply(&mut notes, &arrangement);
        notes[0].place = None;
        let start = std::time::Instant::now();
        arrange(&notes, &[], true);
        println!("one new note by meaning: {:?}", start.elapsed());
    }

    /// Sample notes in English and Turkish as (subject, note). A subject of "-" has just the one.
    fn samples() -> Vec<(&'static str, &'static str)> {
        let lines = include_str!("../meaning/samples.txt").lines();
        lines.map(|line| line.split_once('|').expect("subject|note")).collect()
    }

    fn read_samples(model: &mut meaning::Model) -> Vec<Item> {
        let mut notes = items(&samples().iter().map(|(_, note)| *note).collect::<Vec<_>>());
        for note in &mut notes {
            note.meaning = Some(model.meaning(&note.content).unwrap());
        }
        notes
    }

    /// How many pairs of notes are rightly together, wrongly together and wrongly apart.
    fn compare_pairs(notes: &[Item]) -> (f32, f32, f32) {
        let subject = |note: &Item| samples()[note.id as usize - 1].0;
        let (mut right, mut wrong, mut missed) = (0.0, 0.0, 0.0);
        for (index, a) in notes.iter().enumerate() {
            for b in &notes[..index] {
                let same = subject(a) == subject(b) && subject(a) != "-";
                let group = a.place.unwrap().group;
                match (same, group.is_some() && group == b.place.unwrap().group) {
                    (true, true) => right += 1.0,
                    (false, true) => wrong += 1.0,
                    (true, false) => missed += 1.0,
                    _ => {}
                }
            }
        }
        (right, wrong, missed)
    }

    /// The numbers below are a little under what this version reaches, so that a change that makes
    /// grouping worse is noticed.
    #[test]
    #[ignore = "needs the model"]
    fn sample_notes_are_grouped_by_subject() {
        let mut notes = read_samples(&mut meaning::tests::model());
        let mut seed = 5u64;
        let (mut total, runs) = (0.0, 12);
        for run in 0..runs {
            // Written in another order every time, and up to four between two arrangements.
            for last in (1..notes.len()).rev() {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                notes.swap(last, (seed >> 33) as usize % (last + 1));
            }
            let (right, wrong, missed) = compare_pairs(&arrive(&notes, 1 + run % 4));
            let score = 2.0 * right / (2.0 * right + wrong + missed);
            println!("{right} right, {wrong} wrong, {missed} missed: {score:.2}");
            assert!(score > 0.72);
            total += score;
        }
        println!("average {:.2}", total / runs as f32);
        assert!(total / runs as f32 > 0.8);
    }

    #[test]
    #[ignore = "needs the model"]
    fn titles_take_the_sample_notes_about_them() {
        let mut model = meaning::tests::model();
        let notes = read_samples(&mut model);
        let titles = [
            ("garden", ["Garden", "Bahçe"]),
            ("lisbon", ["Lisbon trip", "Lizbon"]),
            ("baking", ["Baking", "Recipes"]),
            ("guitar", ["Guitar", "Müzik"]),
            ("space", ["Space", "Uzay"]),
            ("health", ["Health", "Sağlık"]),
            ("money", ["Bills", "Faturalar"]),
            ("film", ["Films to watch", "Filmler"]),
            ("-", ["Football", "Ideas"]),
            ("-", ["Japonca", "Önemli"]),
        ];
        let (mut right, mut wrong, mut all) = (0, 0, 0);
        for (subject, title) in titles.iter().flat_map(|(subject, two)| two.map(|title| (subject, title))) {
            let named = Named { meaning: Some(model.meaning_of_title(title).unwrap()), ..named(9, title, &[]) };
            // Only the title decides here, without what the group learns from its notes.
            let title_only = Title::new(&named);
            let taken: Vec<_> = notes
                .iter()
                .zip(samples())
                .filter(|(note, _)| {
                    let words: Vec<String> = lowercase_words(&note.content).collect();
                    let nothing = Words::new();
                    let about = About { words: &nothing, meaning: note.meaning.as_deref(), turkish: false };
                    title_only.as_ref().is_some_and(|title| title.fits(about, &words).is_some())
                })
                .map(|(_, sample)| sample)
                .collect();
            let fitting = taken.iter().filter(|(about, _)| about == subject && *subject != "-").count();
            println!("{title}: {fitting} right, wrong: {:?}", taken.iter().filter(|(about, _)| about != subject || *subject == "-").collect::<Vec<_>>());
            right += fitting;
            wrong += taken.len() - fitting;
            all += samples().iter().filter(|(about, _)| about == subject && *subject != "-").count();
        }
        println!("{right} of {all} right, {wrong} wrong");
        assert!(right * 10 > all * 5 && wrong * 10 < right);
    }
}
