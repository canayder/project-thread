//! Turns text into numbers that say what it is about, so that notes can be compared by meaning.
//!
//! The language model runs on this computer. Its files are fetched by `model_files`.

use crate::model_files;
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use std::error::Error;
use std::fs;
use std::ops::Range;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

/// How many of the model's 768 numbers are kept. It is made so that the first ones matter most.
pub const SIZE: usize = 512;

/// The model is trained to be told what its answer is for.
const TASK: &str = "task: clustering | query: ";
/// Longer text is cut here. The start of a note is enough to tell what it is about.
const MAX_TOKENS: usize = 256;
const START: i64 = 2;
const END: i64 = 1;

/// Made from the text files beside it by the ignored test `make_built_in`: the average meaning of
/// everyday notes in each language, that of a few words in each, then the meaning of each label.
static BUILT_IN: &[u8] = include_bytes!("../meaning/built-in.bin");
const LABELS: &str = include_str!("../meaning/labels.txt");
const NOTES: Range<usize> = 0..2;
const TITLES: Range<usize> = 2..4;

type Fallible<T> = Result<T, Box<dyn Error + Send + Sync>>;

/// Always of length 1 and of size `SIZE`.
pub type Meaning = Vec<f32>;

pub fn alike(a: &[f32], b: &[f32]) -> f32 {
    // Fixed blocks let the compiler use the processor's wide instructions.
    let mut sums = [0.0f32; 16];
    let (a, b) = (a.chunks_exact(16), b.chunks_exact(16));
    for (a, b) in a.zip(b) {
        for lane in 0..16 {
            sums[lane] += a[lane] * b[lane];
        }
    }
    sums.iter().sum()
}

pub fn unit(mut numbers: Vec<f32>) -> Meaning {
    let length = alike(&numbers, &numbers).sqrt();
    if length > 0.0 {
        numbers.iter_mut().for_each(|number| *number /= length);
    }
    numbers
}

pub fn to_bytes(meaning: &[f32]) -> Vec<u8> {
    meaning.iter().flat_map(|number| number.to_le_bytes()).collect()
}

pub fn from_bytes(bytes: &[u8]) -> Meaning {
    bytes
        .chunks_exact(4)
        .map(|number| f32::from_le_bytes([number[0], number[1], number[2], number[3]]))
        .collect()
}

fn built_in() -> &'static [Vec<f32>] {
    static ROWS: OnceLock<Vec<Vec<f32>>> = OnceLock::new();
    ROWS.get_or_init(|| BUILT_IN.chunks_exact(SIZE * 4).map(from_bytes).collect())
}

/// Takes away what all notes in a language have in common, or all titles. What is left is what a
/// text is about, so an English and a Turkish note on one subject come out alike.
fn centre(raw: Vec<f32>, averages: Range<usize>) -> Meaning {
    let raw = unit(raw);
    let average = built_in()[averages]
        .iter()
        .max_by(|a, b| {
            let near = |average: &[f32]| alike(&raw, average) / alike(average, average).sqrt();
            near(a).total_cmp(&near(b))
        })
        .expect("built-in.bin holds every language");
    unit(raw.iter().zip(average).map(|(number, common)| number - common).collect())
}

/// The everyday word that fits a meaning best, in English and Turkish, and how well it fits.
pub fn label(meaning: &[f32]) -> (&'static str, &'static str, f32) {
    let (names, alike) = LABELS
        .lines()
        .zip(&built_in()[TITLES.end..])
        .map(|(names, label)| (names, alike(label, meaning)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .expect("there are labels");
    let (english, turkish) = names.split_once('|').unwrap_or((names, names));
    (english, turkish, alike)
}

/// Starts ONNX Runtime the first time a model needs it.
pub fn environment(library: &Path) -> Fallible<&'static Environment> {
    static ENVIRONMENT: OnceLock<Environment> = OnceLock::new();
    static STARTING: Mutex<()> = Mutex::new(());
    let _starting = STARTING.lock().map_err(|error| error.to_string())?;
    if let Some(environment) = ENVIRONMENT.get() {
        return Ok(environment);
    }
    let environment = ort::init_from(library)?.with_telemetry(false).build()?;
    Ok(ENVIRONMENT.get_or_init(|| environment))
}

pub struct Model {
    session: Session,
    pieces: Pieces,
}

impl Model {
    /// `library` is ONNX Runtime, which runs the model.
    pub fn load(folder: &Path, library: &Path) -> Fallible<Model> {
        let environment = environment(library)?;
        // Two threads leave the rest of the computer to whatever else is going on.
        let session = Session::builder(environment)?
            .with_intra_threads(2)
            .map_err(|error| error.to_string())?
            .commit_from_file(folder.join(model_files::MODEL))?;
        let pieces = Pieces::read(&fs::read(folder.join(model_files::PIECES))?)?;
        Ok(Model { session, pieces })
    }

    pub fn meaning(&mut self, text: &str) -> Fallible<Meaning> {
        Ok(centre(self.raw(text)?, NOTES))
    }

    /// The meaning of a word or two, which can be compared with that of notes.
    pub fn meaning_of_title(&mut self, title: &str) -> Fallible<Meaning> {
        Ok(centre(self.raw_title(title)?, TITLES))
    }

    /// A Turkish word alone tells the model little. In a phrase, "notes about ...", sample notes
    /// matched titles in both languages better than with an English phrase or none.
    fn raw_title(&mut self, title: &str) -> Fallible<Vec<f32>> {
        self.raw(&format!("{} hakkında notlar", title.trim()))
    }

    fn raw(&mut self, text: &str) -> Fallible<Vec<f32>> {
        let mut tokens = vec![START];
        tokens.extend(self.pieces.split(&format!("{TASK}{}", text.trim())));
        tokens.truncate(MAX_TOKENS - 1);
        tokens.push(END);
        let shape = [1, tokens.len()];
        let mask = vec![1i64; tokens.len()];
        let answer = self.session.run(ort::inputs![
            "input_ids" => Tensor::from_array((shape, tokens))?,
            "attention_mask" => Tensor::from_array((shape, mask))?,
        ])?;
        let (_, numbers) = answer["sentence_embedding"].try_extract_tensor::<f32>()?;
        Ok(numbers[..SIZE].to_vec())
    }
}

/// The pieces of words that the model knows, each with its number and rank.
struct Pieces {
    known: HashMap<Box<str>, (u32, f32)>,
    /// The number of byte 0. Characters without a piece are given to the model byte by byte.
    bytes: u32,
}

impl Pieces {
    /// Reads a SentencePiece file, which is a list of pieces in the Protocol Buffers format.
    fn read(file: &[u8]) -> Fallible<Pieces> {
        let mut known = HashMap::with_capacity(270_000);
        let mut number = 0;
        for_each_field(file, |field, value| {
            if let (1, Value::Bytes(piece)) = (field, value) {
                let (mut text, mut rank) = (None, 0.0);
                for_each_field(piece, |field, value| {
                    match (field, value) {
                        (1, Value::Bytes(bytes)) => text = std::str::from_utf8(bytes).ok(),
                        (2, Value::Fixed(bits)) => rank = f32::from_bits(bits),
                        _ => {}
                    }
                    Ok(())
                })?;
                if let Some(text) = text {
                    known.insert(text.into(), (number, rank));
                }
                number += 1;
            }
            Ok(())
        })?;
        let bytes = known.get("<0x00>").ok_or("the word pieces are incomplete")?.0;
        Ok(Pieces { known, bytes })
    }

    /// Splits text the way the model was trained on: starting from single characters, the
    /// neighbours that form the best ranked piece are joined until nothing joins any more.
    fn split(&self, text: &str) -> Vec<i64> {
        // More characters than this can't fit in `MAX_TOKENS` pieces of ordinary text.
        let text: String = text
            .chars()
            .take(MAX_TOKENS * 16)
            .map(|character| if character == ' ' { '▁' } else { character })
            .collect();
        // Part `i` covers text[start[i]..end[i]]. A joined part keeps the place of its left half.
        let start: Vec<usize> = text.char_indices().map(|(index, _)| index).collect();
        let count = start.len();
        let mut end: Vec<usize> = start.iter().skip(1).copied().chain([text.len()]).collect();
        let mut next: Vec<usize> = (1..=count).collect();
        let mut previous: Vec<Option<usize>> = (0..count).map(|part| part.checked_sub(1)).collect();
        let mut gone = vec![false; count];

        let mut joins = BinaryHeap::new();
        let join = |left: usize, right: usize, end: &[usize]| {
            let (_, rank) = self.known.get(&text[start[left]..end[right]])?;
            Some(Join { rank: *rank, left, right, end: end[right] })
        };
        joins.extend((1..count).filter_map(|right| join(right - 1, right, &end)));
        while let Some(Join { left, right, end: until, .. }) = joins.pop() {
            if gone[left] || gone[right] || next[left] != right || end[right] != until {
                continue;
            }
            end[left] = until;
            gone[right] = true;
            next[left] = next[right];
            if next[left] < count {
                previous[next[left]] = Some(left);
                joins.extend(join(left, next[left], &end));
            }
            if let Some(before) = previous[left] {
                joins.extend(join(before, left, &end));
            }
        }

        let mut tokens = Vec::new();
        for part in (0..count).filter(|part| !gone[*part]) {
            let piece = &text[start[part]..end[part]];
            match self.known.get(piece) {
                Some((number, _)) => tokens.push(i64::from(*number)),
                None => tokens.extend(piece.bytes().map(|byte| i64::from(self.bytes) + i64::from(byte))),
            }
        }
        tokens
    }
}

struct Join {
    rank: f32,
    left: usize,
    right: usize,
    /// Where the right half ended when this was found. If that changed, the join is out of date.
    end: usize,
}

impl Ord for Join {
    fn cmp(&self, other: &Self) -> Ordering {
        self.rank.total_cmp(&other.rank).then_with(|| other.left.cmp(&self.left))
    }
}

impl PartialOrd for Join {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Join {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Join {}

enum Value<'a> {
    Bytes(&'a [u8]),
    Fixed(u32),
    Other,
}

fn for_each_field<'a>(mut data: &'a [u8], mut each: impl FnMut(u64, Value<'a>) -> Fallible<()>) -> Fallible<()> {
    fn number(data: &mut &[u8]) -> Fallible<u64> {
        let mut value = 0;
        for shift in (0..64).step_by(7) {
            let (byte, rest) = data.split_first().ok_or("the file ends too soon")?;
            *data = rest;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err("a number is too long".into())
    }
    fn take<'a>(data: &mut &'a [u8], size: usize) -> Fallible<&'a [u8]> {
        let (taken, rest) = data.split_at_checked(size).ok_or("the file ends too soon")?;
        *data = rest;
        Ok(taken)
    }
    while !data.is_empty() {
        let key = number(&mut data)?;
        let value = match key & 7 {
            0 => {
                number(&mut data)?;
                Value::Other
            }
            1 => {
                take(&mut data, 8)?;
                Value::Other
            }
            2 => {
                let size = number(&mut data)? as usize;
                Value::Bytes(take(&mut data, size)?)
            }
            5 => {
                let bytes = take(&mut data, 4)?;
                Value::Fixed(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
            }
            _ => return Err("the file has an unknown format".into()),
        };
        each(key >> 3, value)?;
    }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// The real model, for the tests that need it. Point PROJECT_THREAD_MODEL at its folder and
    /// ORT_DYLIB_PATH at ONNX Runtime.
    pub fn model() -> Model {
        let path = |name| std::env::var_os(name).unwrap_or_else(|| panic!("set {name}"));
        Model::load(path("PROJECT_THREAD_MODEL").as_ref(), path("ORT_DYLIB_PATH").as_ref()).unwrap()
    }

    #[test]
    fn built_in_meanings_match_the_labels() {
        assert_eq!(BUILT_IN.len(), (TITLES.end + LABELS.lines().count()) * SIZE * 4);
        assert!(LABELS.lines().all(|line| line.split('|').count() == 2));
    }

    #[test]
    fn joins_the_best_ranked_pieces_first() {
        let pieces = ["<0x00>", "a", "b", "c", "bc", "ab"];
        let known = pieces
            .iter()
            .enumerate()
            .map(|(number, piece)| ((*piece).into(), (number as u32, -(number as f32))))
            .collect();
        let pieces = Pieces { known, bytes: 0 };
        assert_eq!(pieces.split("abc"), [1, 4]);
        assert_eq!(pieces.split("abab"), [5, 5]);
        assert_eq!(pieces.split("a!"), [1, i64::from(b'!')]);
        assert!(pieces.split("").is_empty());
    }

    #[test]
    #[ignore = "needs the model"]
    fn notes_in_two_languages_on_one_subject_are_alike() {
        let mut model = model();
        let mut meaning = |text| model.meaning(text).unwrap();
        let flight = meaning("Flights to Lisbon are cheapest on Tuesday");
        assert!(alike(&flight, &meaning("Lizbon'da nehir kenarında otel bak")) > 0.3);
        assert!(alike(&flight, &meaning("Sourdough: 500g flour, 350g water")) < 0.2);
        assert_eq!(label(&meaning("Tomato seedlings, compost and a new spade")).0, "Garden");
    }

    #[test]
    #[ignore = "needs the model"]
    fn a_title_is_like_the_notes_about_it() {
        let mut model = model();
        let notes = [
            "Day trip from Lisbon to Sintra, go early",
            "Lizbon oteli",
            "Sourdough recipe: 500g flour, 350g water",
            "Mercimek çorbası",
            "just a test",
            "space",
        ]
        .map(|note| model.meaning(note).unwrap());
        for (title, its) in [("Lisbon trip", 0..2), ("Recipes", 2..4), ("Tests", 4..5), ("Uzay", 5..6)] {
            let title = model.meaning_of_title(title).unwrap();
            for (index, note) in notes.iter().enumerate() {
                let fits = alike(&title, note);
                assert!(if its.contains(&index) { fits > 0.25 } else { fits < 0.15 }, "{its:?} {index} {fits}");
            }
        }
    }

    /// Run again after changing one of the text files in `meaning` or the model.
    #[test]
    #[ignore = "writes meaning/built-in.bin"]
    fn make_built_in() {
        let mut model = model();
        let mut rows: Vec<Vec<f32>> = Vec::new();
        let everyday = [
            include_str!("../meaning/everyday-en.txt"),
            include_str!("../meaning/everyday-tr.txt"),
            include_str!("../meaning/short-en.txt"),
            include_str!("../meaning/short-tr.txt"),
        ];
        for (index, texts) in everyday.into_iter().enumerate() {
            let count = texts.lines().count() as f32;
            let mut average = vec![0.0; SIZE];
            for text in texts.lines() {
                let titles = TITLES.contains(&index);
                let raw = if titles { model.raw_title(text) } else { model.raw(text) };
                let raw = unit(raw.unwrap());
                average.iter_mut().zip(raw).for_each(|(sum, number)| *sum += number / count);
            }
            rows.push(average);
        }
        // Labels are in English, the first language.
        for line in LABELS.lines() {
            let raw = unit(model.raw(line.split('|').next().unwrap()).unwrap());
            rows.push(unit(raw.iter().zip(&rows[NOTES.start]).map(|(number, common)| number - common).collect()));
        }
        let bytes: Vec<u8> = rows.iter().flat_map(|row| to_bytes(row)).collect();
        fs::write("meaning/built-in.bin", bytes).unwrap();
    }
}
