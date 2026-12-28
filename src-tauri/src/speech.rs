//! Turns speech into text on this computer, a little at a time while someone talks.
//!
//! The model is a streaming one: it hears half a second at a time, remembers what came before, and
//! never takes back a word. It tells English and Turkish apart by itself.

use crate::meaning::environment;
use crate::model_files;
use ort::session::Session;
use ort::value::{Tensor, TensorRef};
use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};
use std::error::Error;
use std::f32::consts::PI;
use std::fs;
use std::path::Path;
use std::sync::Arc;

/// Samples a second, which is what the model was trained on.
pub const RATE: usize = 16_000;

/// A frame is a slice of sound. There are 100 a second, and they overlap.
const FRAME: usize = 512;
const HOP: usize = 160;
const WINDOW: usize = 400;
const BANDS: usize = 128;
/// Keeps the logarithm of silence finite.
const FLOOR: f32 = 1.0 / (1 << 24) as f32;

/// New frames in each step of the model, and frames it hears again from the step before.
const STEP: usize = 56;
const AGAIN: usize = 9;
const LAYERS: usize = 24;
const WIDTH: usize = 1024;
const REMEMBERED: usize = 56;
const NEARBY: usize = 8;
const STATE: usize = 640;
/// The model's answer for "nothing new was said".
const BLANK: usize = 13_087;
const MOST_PIECES_AT_ONCE: usize = 10;
/// Asks the model to work out the language by itself.
const ANY_LANGUAGE: i64 = 101;
/// The last word only comes out once some quiet has followed it.
const TAIL: usize = RATE * 6 / 10;

type Fallible<T> = Result<T, Box<dyn Error + Send + Sync>>;

pub struct Speech {
    encoder: Session,
    decoder: Session,
    joint: Session,
    pieces: Vec<String>,
    /// Whether each piece can be part of an English or Turkish note.
    allowed: Vec<bool>,
}

impl Speech {
    /// `library` is ONNX Runtime, which runs the model.
    pub fn load(folder: &Path, library: &Path) -> Fallible<Speech> {
        let environment = environment(library)?;
        // Half of the processor, so that the rest of the computer stays quick.
        let threads = std::thread::available_parallelism().map_or(2, |all| (all.get() / 2).clamp(1, 4));
        let open = |name: &str, threads: usize| -> Fallible<Session> {
            Ok(Session::builder(environment)?
                .with_intra_threads(threads)
                .map_err(|error| error.to_string())?
                .commit_from_file(folder.join(name))?)
        };
        let pieces = fs::read_to_string(folder.join(model_files::SPEECH_PIECES))?;
        let pieces: Vec<String> = pieces.lines().map(str::to_string).collect();
        if pieces.len() <= BLANK {
            return Err("the word pieces are incomplete".into());
        }
        Ok(Speech {
            encoder: open(model_files::SPEECH_ENCODER, threads)?,
            decoder: open(model_files::SPEECH_DECODER, 1)?,
            joint: open(model_files::SPEECH_JOINT, 1)?,
            allowed: (0..).zip(&pieces).map(|(at, piece)| at == BLANK || allowed(piece)).collect(),
            pieces,
        })
    }

    pub fn listen(&mut self) -> Fallible<Listener<'_>> {
        let mut listener = Listener {
            sound: Sound::new(),
            // Before the first word there was nothing to hear.
            frames: vec![0.0; AGAIN * BANDS],
            channels: vec![0.0; LAYERS * REMEMBERED * WIDTH],
            times: vec![0.0; LAYERS * WIDTH * NEARBY],
            known: 0,
            said: vec![0.0; STATE],
            hidden: vec![0.0; 2 * STATE],
            cell: vec![0.0; 2 * STATE],
            speech: self,
        };
        listener.said(BLANK)?;
        Ok(listener)
    }
}

/// One stretch of speech, with all that the model remembers of it.
pub struct Listener<'a> {
    speech: &'a mut Speech,
    sound: Sound,
    frames: Vec<f32>,
    channels: Vec<f32>,
    times: Vec<f32>,
    known: i64,
    /// What the last piece of a word leads the model to expect.
    said: Vec<f32>,
    hidden: Vec<f32>,
    cell: Vec<f32>,
}

impl Listener<'_> {
    /// Takes more sound and returns the text that it completes, which is often none.
    pub fn hear(&mut self, samples: &[f32]) -> Fallible<String> {
        self.sound.add(samples, &mut self.frames);
        let mut text = String::new();
        while self.frames.len() >= (AGAIN + STEP) * BANDS {
            self.step(&mut text)?;
        }
        Ok(text)
    }

    /// The text of the sound that was still waiting for more.
    pub fn finish(mut self) -> Fallible<String> {
        let mut text = self.hear(&[0.0; TAIL])?;
        if self.frames.len() > AGAIN * BANDS {
            self.frames.resize((AGAIN + STEP) * BANDS, FLOOR.ln());
            self.step(&mut text)?;
        }
        Ok(text)
    }

    fn step(&mut self, text: &mut String) -> Fallible<()> {
        let answer = self.speech.encoder.run(ort::inputs![
            "audio_signal" => TensorRef::from_array_view(
                ([1, AGAIN + STEP, BANDS], &self.frames[..(AGAIN + STEP) * BANDS]))?,
            "length" => Tensor::from_array(([1], vec![(AGAIN + STEP) as i64]))?,
            "cache_last_channel" => TensorRef::from_array_view(
                ([1, LAYERS, REMEMBERED, WIDTH], &*self.channels))?,
            "cache_last_time" => TensorRef::from_array_view(
                ([1, LAYERS, WIDTH, NEARBY], &*self.times))?,
            "cache_last_channel_len" => Tensor::from_array(([1], vec![self.known]))?,
            "lang_id" => Tensor::from_array(([1], vec![ANY_LANGUAGE]))?,
        ])?;
        let (_, moments) = answer["outputs"].try_extract_tensor::<f32>()?;
        let moments = moments.to_vec();
        self.channels.copy_from_slice(answer["cache_last_channel_next"].try_extract_tensor()?.1);
        self.times.copy_from_slice(answer["cache_last_time_next"].try_extract_tensor()?.1);
        self.known = answer["cache_last_channel_len_next"].try_extract_tensor::<i64>()?.1[0];
        drop(answer);
        self.frames.drain(..STEP * BANDS);

        for moment in moments.chunks_exact(WIDTH) {
            for _ in 0..MOST_PIECES_AT_ONCE {
                let answer = self.speech.joint.run(ort::inputs![
                    "encoder_output" => TensorRef::from_array_view(([1, 1, WIDTH], moment))?,
                    "decoder_output" => TensorRef::from_array_view(([1, 1, STATE], &*self.said))?,
                ])?;
                let (_, scores) = answer["joint_output"].try_extract_tensor::<f32>()?;
                let best = (0..scores.len())
                    .filter(|piece| self.speech.allowed.get(*piece) == Some(&true))
                    .max_by(|a, b| scores[*a].total_cmp(&scores[*b]));
                drop(answer);
                let Some(piece) = best.filter(|piece| *piece != BLANK) else {
                    break;
                };
                text.push_str(&spoken(&self.speech.pieces[piece]));
                self.said(piece)?;
            }
        }
        Ok(())
    }

    /// Tells the model which piece it came up with last.
    fn said(&mut self, piece: usize) -> Fallible<()> {
        let answer = self.speech.decoder.run(ort::inputs![
            "targets" => Tensor::from_array(([1, 1], vec![piece as i64]))?,
            "h_in" => TensorRef::from_array_view(([2, 1, STATE], &*self.hidden))?,
            "c_in" => TensorRef::from_array_view(([2, 1, STATE], &*self.cell))?,
        ])?;
        self.said.copy_from_slice(answer["decoder_output"].try_extract_tensor()?.1);
        self.hidden.copy_from_slice(answer["h_out"].try_extract_tensor()?.1);
        self.cell.copy_from_slice(answer["c_out"].try_extract_tensor()?.1);
        Ok(())
    }
}

/// The model knows 40 languages, and can take a short Turkish note for a Russian one. Leaving out
/// what neither English nor Turkish is written with keeps it from drifting away.
fn allowed(piece: &str) -> bool {
    matches!(piece, "<en-US>" | "<en-GB>" | "<tr-TR>")
        || !piece.is_empty()
            && piece.chars().all(|letter| {
                letter.is_ascii_alphanumeric()
                    || "çğıöşüâîûÇĞİÖŞÜÂÎÛ▁.,?!'’\"-:;%()/&+$€£".contains(letter)
            })
}

/// The text of a piece. The model also names the language after a sentence, as in "<tr-TR>", and
/// has a mark for sounds that it can't write.
fn spoken(piece: &str) -> String {
    if piece.len() > 2 && piece.starts_with('<') && piece.ends_with('>') {
        return String::new();
    }
    piece.replace('▁', " ")
}

/// Turns samples into frames: how loud each band of pitches is, the way ears hear them.
struct Sound {
    waiting: Vec<f32>,
    last: f32,
    window: Vec<f32>,
    /// For each band, the first of the pitches in it, and how much each one counts.
    bands: Vec<(usize, Vec<f32>)>,
    transform: Arc<dyn Fft<f32>>,
}

impl Sound {
    fn new() -> Sound {
        let mut window = vec![0.0; FRAME];
        for (index, weight) in window[(FRAME - WINDOW) / 2..][..WINDOW].iter_mut().enumerate() {
            *weight = 0.5 - 0.5 * (2.0 * PI * index as f32 / (WINDOW - 1) as f32).cos();
        }
        Sound {
            // The first frame is centred on the first sample.
            waiting: vec![0.0; FRAME / 2],
            last: 0.0,
            window,
            bands: bands(),
            transform: FftPlanner::new().plan_fft_forward(FRAME),
        }
    }

    fn add(&mut self, samples: &[f32], frames: &mut Vec<f32>) {
        for sample in samples {
            // Speech has less energy in its high pitches, so those are made louder.
            self.waiting.push(sample - 0.97 * self.last);
            self.last = *sample;
        }
        let mut start = 0;
        let mut pitches = vec![Complex::default(); FRAME];
        while start + FRAME <= self.waiting.len() {
            let samples = &self.waiting[start..start + FRAME];
            for ((pitch, sample), weight) in pitches.iter_mut().zip(samples).zip(&self.window) {
                *pitch = Complex::new(sample * weight, 0.0);
            }
            self.transform.process(&mut pitches);
            frames.extend(self.bands.iter().map(|(first, weights)| {
                let energy: f32 = pitches[*first..]
                    .iter()
                    .zip(weights)
                    .map(|(pitch, weight)| pitch.norm_sqr() * weight)
                    .sum();
                (energy + FLOOR).ln()
            }));
            start += HOP;
        }
        self.waiting.drain(..start);
    }
}

/// Bands on the mel scale: evenly spaced up to 1000 Hz, and ever wider above it.
fn bands() -> Vec<(usize, Vec<f32>)> {
    const STRAIGHT: f64 = 200.0 / 3.0;
    let bend = 6.4f64.ln() / 27.0;
    let top = 15.0 + (RATE as f64 / 2.0 / 1000.0).ln() / bend;
    let edges: Vec<f64> = (0..BANDS + 2)
        .map(|edge| {
            let mel = top * edge as f64 / (BANDS + 1) as f64;
            if mel < 15.0 { mel * STRAIGHT } else { 1000.0 * (bend * (mel - 15.0)).exp() }
        })
        .collect();
    edges
        .windows(3)
        .map(|edges| {
            let weights: Vec<f32> = (0..=FRAME / 2)
                .map(|index| {
                    let pitch = index as f64 * RATE as f64 / FRAME as f64;
                    let rising = (pitch - edges[0]) / (edges[1] - edges[0]);
                    let falling = (edges[2] - pitch) / (edges[2] - edges[1]);
                    (rising.min(falling).max(0.0) * 2.0 / (edges[2] - edges[0])) as f32
                })
                .collect();
            let first = weights.iter().position(|weight| *weight > 0.0).unwrap_or(0);
            let end = weights.iter().rposition(|weight| *weight > 0.0).map_or(0, |last| last + 1);
            (first, weights[first..end.max(first)].to_vec())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::microphone::read_wav;

    #[test]
    fn frames_are_what_the_model_was_trained_on() {
        // Compared with what the sums in Python give, as the model's makers describe them.
        let samples: Vec<f32> =
            (0..1600).map(|at| ((at * 7919) % 1000) as f32 / 1000.0 - 0.5).collect();
        let mut frames = Vec::new();
        Sound::new().add(&samples, &mut frames);
        let expected =
            [(0, 0, -11.51), (0, 127, -0.569), (3, 10, -12.838), (5, 64, -2.391), (7, 100, -7.098)];
        for (frame, band, expected) in expected {
            let found = frames[frame * BANDS + band];
            assert!((found - expected as f32).abs() < 0.01, "{frame} {band}: {found}, not {expected}");
        }
        let mut quiet = Vec::new();
        Sound::new().add(&[0.0; 1600], &mut quiet);
        assert!(quiet.iter().all(|band| (band - FLOOR.ln()).abs() < 0.001));
    }

    #[test]
    fn small_parts_give_the_same_frames_as_one_large_part() {
        let samples: Vec<f32> = (0..5000).map(|at| (at as f32 * 0.3).sin()).collect();
        let (mut whole, mut parts) = (Vec::new(), Vec::new());
        Sound::new().add(&samples, &mut whole);
        let mut sound = Sound::new();
        samples.chunks(77).for_each(|part| sound.add(part, &mut parts));
        assert_eq!(whole, parts);
        assert_eq!(whole.len() % BANDS, 0);
    }

    #[test]
    fn only_english_and_turkish_are_written() {
        for piece in ["▁the", "ğı", "▁İstanbul", "'", "7", ".", "<tr-TR>", "<en-GB>"] {
            assert!(allowed(piece), "{piece}");
        }
        for piece in ["", "и", "▁हाथ", "ß", "é", "ā", "<ru-RU>", "<unk>", "日"] {
            assert!(!allowed(piece), "{piece}");
        }
    }

    #[test]
    fn names_of_languages_are_not_written_down() {
        assert_eq!(spoken("<tr-TR>"), "");
        assert_eq!(spoken("▁milk"), " milk");
        assert_eq!(spoken("ler"), "ler");
    }

    /// Point PROJECT_THREAD_SPEECH at the model's folder and ORT_DYLIB_PATH at ONNX Runtime.
    #[test]
    #[ignore = "needs the speech model"]
    fn writes_down_what_was_said_in_both_languages() {
        let path = |name| std::env::var_os(name).unwrap_or_else(|| panic!("set {name}"));
        let mut speech =
            Speech::load(path("PROJECT_THREAD_SPEECH").as_ref(), path("ORT_DYLIB_PATH").as_ref())
                .unwrap();
        let voice = Path::new(env!("CARGO_MANIFEST_DIR")).join("voice");
        // One after the other, because nothing of the first may be left in the second.
        for (file, expected) in [
            ("tomorrow-en.wav", "Remind me tomorrow at eleven to call the dentist"),
            ("monday-tr.wav", "Her pazartesi dokuz buçukta hatırlat"),
            ("tomorrow-en.wav", "Remind me tomorrow at eleven to call the dentist"),
        ] {
            let (rate, sound) = read_wav(&voice.join(file)).unwrap();
            assert_eq!(rate, RATE);
            let start = std::time::Instant::now();
            let mut listener = speech.listen().unwrap();
            let parts: Vec<String> =
                sound.chunks(800).map(|part| listener.hear(part).unwrap()).collect();
            let before_the_end = parts.concat();
            let text = format!("{before_the_end}{}", listener.finish().unwrap());
            println!("{file}: {text:?} in {:?} for {} s", start.elapsed(), sound.len() / RATE);
            assert_eq!(text.trim().trim_end_matches('.'), expected);
            assert!(before_the_end.split_whitespace().count() >= 3, "the words came too late");
        }
        // Nothing is made up out of silence.
        let mut listener = speech.listen().unwrap();
        assert_eq!(listener.hear(&vec![0.0; 5 * RATE]).unwrap(), "");
        assert_eq!(listener.finish().unwrap(), "");
    }
}
