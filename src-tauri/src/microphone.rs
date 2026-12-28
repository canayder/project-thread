//! Listens to the computer's usual microphone, and gives its sound in the form that `speech` needs.

use crate::speech::RATE;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Data, ErrorKind, FromSample, SampleFormat};
use std::f64::consts::PI;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

/// Sound, or what went wrong with the microphone. It ends when the microphone is closed.
pub type Samples = Receiver<Result<Vec<f32>, String>>;

/// Names a WAV file to hear instead of the microphone, for trying the app out on a computer that
/// has none.
const PRETEND: &str = "PROJECT_THREAD_MICROPHONE";

/// People let go of the button while they still say the last word.
const LAST_WORD: Duration = Duration::from_millis(300);

const NONE: &str = "No microphone was found. Connect one and try again.";
const REFUSED: &str =
    "Windows keeps apps from using the microphone. Allow it in Settings, Privacy & security, Microphone.";
const GONE: &str = "The microphone stopped working.";

/// Opens the microphone until `stop` gets a message or goes away. Returns once it is listening.
pub fn open(stop: Receiver<()>) -> Result<Samples, String> {
    let (send, samples) = channel();
    if let Some(file) = std::env::var_os(PRETEND) {
        let (rate, sound) = read_wav(Path::new(&file))?;
        thread::spawn(move || play(rate, &sound, &send, &stop));
        return Ok(samples);
    }
    let (ready, opened) = channel();
    // The microphone can only be closed by the thread that opened it.
    thread::spawn(move || match start(send) {
        Ok(stream) => {
            let _ = ready.send(Ok(()));
            let _ = stop.recv();
            thread::sleep(LAST_WORD);
            drop(stream);
        }
        Err(problem) => {
            let _ = ready.send(Err(problem));
        }
    });
    opened.recv().map_err(|_| GONE.to_string())??;
    Ok(samples)
}

fn start(send: Sender<Result<Vec<f32>, String>>) -> Result<cpal::Stream, String> {
    let device = cpal::default_host().default_input_device().ok_or(NONE)?;
    let config = device.default_input_config().map_err(|error| explain(&error))?;
    let channels = usize::from(config.channels()).max(1);
    let mut resampler = Resampler::new(config.sample_rate() as usize);
    let problems = send.clone();
    let stream = device
        .build_input_stream_raw(
            config.config(),
            config.sample_format(),
            move |data, _| {
                let _ = send.send(Ok(resampler.add(&mix(data, channels))));
            },
            move |error| {
                // The rest are hiccups that the microphone gets over by itself.
                if !matches!(
                    error.kind(),
                    ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied
                ) {
                    let _ = problems.send(Err(GONE.to_string()));
                }
            },
            None,
        )
        .map_err(|error| explain(&error))?;
    stream.play().map_err(|error| explain(&error))?;
    Ok(stream)
}

fn explain(error: &cpal::Error) -> String {
    let text = error.to_string();
    match error.kind() {
        ErrorKind::PermissionDenied => REFUSED.into(),
        // The number is the same in every language that Windows speaks.
        _ if text.contains("-2147024891") || text.contains("0x80070005") => REFUSED.into(),
        ErrorKind::DeviceNotAvailable => NONE.into(),
        ErrorKind::DeviceBusy => "Another app is using the microphone.".into(),
        _ => format!("The microphone can't be used. {text}"),
    }
}

/// One channel from however many the microphone has.
fn mix(data: &Data, channels: usize) -> Vec<f32> {
    fn all<T: cpal::SizedSample>(data: &Data, channels: usize) -> Vec<f32>
    where
        f32: FromSample<T>,
    {
        let samples: Vec<f32> =
            data.as_slice::<T>().unwrap_or(&[]).iter().map(|sample| f32::from_sample_(*sample)).collect();
        average(&samples, channels)
    }
    match data.sample_format() {
        SampleFormat::I8 => all::<i8>(data, channels),
        SampleFormat::I16 => all::<i16>(data, channels),
        SampleFormat::I24 => all::<cpal::I24>(data, channels),
        SampleFormat::I32 => all::<i32>(data, channels),
        SampleFormat::U8 => all::<u8>(data, channels),
        SampleFormat::U16 => all::<u16>(data, channels),
        SampleFormat::F32 => all::<f32>(data, channels),
        SampleFormat::F64 => all::<f64>(data, channels),
        _ => Vec::new(),
    }
}

fn average(samples: &[f32], channels: usize) -> Vec<f32> {
    samples
        .chunks_exact(channels)
        .map(|together| together.iter().sum::<f32>() / channels as f32)
        .collect()
}

/// Changes how many samples there are in a second to `RATE`, without adding false tones.
struct Resampler {
    from: usize,
    to: usize,
    /// How far to look to each side, in samples.
    reach: usize,
    /// For each place between two samples that comes up, how much the samples around it count.
    weights: Vec<Vec<f32>>,
    waiting: Vec<f32>,
    /// The next sample to work out, counted in steps of 1/`to` from the first one waiting.
    next: usize,
}

impl Resampler {
    fn new(rate: usize) -> Resampler {
        fn common(a: usize, b: usize) -> usize {
            if b == 0 { a } else { common(b, a % b) }
        }
        let shared = common(rate, RATE);
        let (from, to) = (rate / shared, RATE / shared);
        // Pitches above half of the lower rate can't be kept.
        let keep = (RATE as f64 / rate as f64).min(1.0) * 0.95;
        let reach = (16.0 / keep).ceil() as usize;
        let weights = (0..to)
            .map(|place| {
                let weights: Vec<f64> = (0..2 * reach)
                    .map(|index| {
                        let away = index as f64 - (reach - 1) as f64 - place as f64 / to as f64;
                        let wave = if away == 0.0 { 1.0 } else { (PI * keep * away).sin() / (PI * keep * away) };
                        let fade = (PI * away / (2.0 * reach as f64)).cos().max(0.0);
                        wave * fade * fade
                    })
                    .collect();
                let sum: f64 = weights.iter().sum();
                weights.iter().map(|weight| (weight / sum) as f32).collect()
            })
            .collect();
        Resampler { from, to, reach, weights, waiting: vec![0.0; reach - 1], next: 0 }
    }

    fn add(&mut self, samples: &[f32]) -> Vec<f32> {
        if self.from == self.to {
            return samples.to_vec();
        }
        self.waiting.extend_from_slice(samples);
        let mut out = Vec::with_capacity(samples.len() * self.to / self.from + 1);
        while self.next / self.to + 2 * self.reach <= self.waiting.len() {
            let around = &self.waiting[self.next / self.to..];
            let weights = &self.weights[self.next % self.to];
            out.push(weights.iter().zip(around).map(|(weight, sample)| weight * sample).sum());
            self.next += self.from;
        }
        let done = (self.next / self.to).min(self.waiting.len());
        self.waiting.drain(..done);
        self.next -= done * self.to;
        out
    }
}

/// Plays a file as fast as someone would speak it, and then stays quiet, like a microphone.
fn play(rate: usize, sound: &[f32], send: &Sender<Result<Vec<f32>, String>>, stop: &Receiver<()>) {
    let mut resampler = Resampler::new(rate);
    let size = rate / 20;
    let quiet = vec![0.0; size];
    for part in sound.chunks(size).chain(std::iter::repeat(&*quiet)) {
        if stop.recv_timeout(Duration::from_millis(50)) != Err(RecvTimeoutError::Timeout)
            || send.send(Ok(resampler.add(part))).is_err()
        {
            return;
        }
    }
}

/// Reads a WAV file with one channel of 16-bit samples. Returns its rate and its sound.
pub fn read_wav(path: &Path) -> Result<(usize, Vec<f32>), String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let number = |at: usize| bytes.get(at..at + 4).map(|four| u32::from_le_bytes(four.try_into().unwrap()) as usize);
    let rate = number(24).filter(|rate| *rate > 0).ok_or("the WAV file is too short")?;
    let sound = bytes.get(44..).unwrap_or(&[]);
    let sound = sound.chunks_exact(2).map(|two| f32::from(i16::from_le_bytes([two[0], two[1]])) / 32768.0);
    Ok((rate, sound.collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: usize, pitch: f64) -> Vec<f32> {
        (0..rate).map(|at| (2.0 * PI * pitch * at as f64 / rate as f64).sin() as f32).collect()
    }

    fn loudness(samples: &[f32]) -> f32 {
        (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32).sqrt()
    }

    #[test]
    fn keeps_speech_and_drops_what_is_too_high() {
        for rate in [8_000, 22_050, 44_100, 48_000, 96_000, 192_000] {
            let resampled = Resampler::new(rate).add(&tone(rate, 440.0));
            assert!(resampled.len().abs_diff(RATE) < 100, "{rate}: {}", resampled.len());
            let expected = tone(RATE, 440.0);
            let off = resampled[200..15_000]
                .iter()
                .zip(&expected[200..])
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f32::max);
            assert!(off < 0.01, "{rate}: {off}");
            if rate > 32_000 {
                // It would come out as a false tone of 4000 Hz.
                let high = Resampler::new(rate).add(&tone(rate, 12_000.0));
                assert!(loudness(&high[200..15_000]) < 0.01, "{rate}");
            }
        }
    }

    #[test]
    fn small_parts_give_the_same_sound_as_one_large_part() {
        let sound = tone(44_100, 300.0);
        let whole = Resampler::new(44_100).add(&sound);
        let mut resampler = Resampler::new(44_100);
        let parts: Vec<f32> = sound.chunks(441).flat_map(|part| resampler.add(part)).collect();
        assert_eq!(whole, parts);
        assert_eq!(Resampler::new(RATE).add(&sound), sound);
    }

    #[test]
    fn mixes_channels_into_one() {
        assert_eq!(average(&[1.0, 0.0, 0.5, 0.5, -1.0, 1.0], 2), [0.5, 0.5, 0.0]);
        assert_eq!(average(&[1.0, 0.5], 1), [1.0, 0.5]);
    }
}
