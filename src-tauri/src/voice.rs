//! Notes by voice: hears someone talk, and gives the page the words as they come.

use crate::microphone;
use crate::model_files::SPEECH;
use crate::speech::{Speech, RATE};
use crate::worker::Files;
use crate::AppState;
use serde::Serialize;
use std::error::Error;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// The model takes a lot of memory, so it leaves this long after it was last used.
const KEEP: Duration = Duration::from_secs(120);
/// The microphone closes by itself once nobody has said anything for this many samples.
const FORGOTTEN: usize = 60 * RATE;
/// Waits between tries to fetch the model, after which it is up to the person to try again.
const RETRIES: [u64; 4] = [2, 5, 15, 30];

type Fallible<T> = Result<T, Box<dyn Error + Send + Sync>>;

pub struct Voice {
    files: Files,
    speech: Mutex<Option<Speech>>,
    used: Mutex<Instant>,
    /// Closes the microphone that is open, if any.
    stop: Mutex<Option<(u32, Sender<()>)>>,
    fetching: AtomicBool,
}

/// What the page is told while someone talks. `session` is the number it gave.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Heard {
    /// The microphone is open.
    Listening { session: u32 },
    Words { session: u32, text: String },
    /// Every word has been told.
    Ended { session: u32, problem: Option<String> },
}

#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Fetching {
    Progress { percent: u64 },
    Done,
    Failed,
}

impl Voice {
    pub fn new(files: Files) -> Voice {
        Voice {
            files,
            speech: Mutex::new(None),
            used: Mutex::new(Instant::now()),
            stop: Mutex::new(None),
            fetching: AtomicBool::new(false),
        }
    }

    /// Closes the microphone, unless it is already open for another session.
    fn close_microphone(&self, session: u32) {
        if let Ok(mut stop) = self.stop.lock() {
            // Dropping it is what closes the microphone.
            stop.take_if(|(current, _)| *current == session);
        }
    }
}

/// Starts to listen, and returns how many bytes have to be fetched first if it can't yet.
///
/// Not async, so that it can't change places with a `stop_listening` that comes right after it.
#[tauri::command]
pub fn start_listening(session: u32, app: AppHandle) -> Option<u64> {
    let voice = &app.state::<AppState>().voice;
    if !SPEECH.ready(&voice.files.speech) {
        return Some(SPEECH.size());
    }
    let (stop, stopped) = channel();
    if let Ok(mut current) = voice.stop.lock() {
        // This also closes a microphone that was left open.
        *current = Some((session, stop));
    }
    thread::spawn(move || {
        let voice = &app.state::<AppState>().voice;
        let tell = |heard: Heard| {
            let _ = app.emit("voice", heard);
        };
        let problem = microphone::open(stopped).and_then(|samples| {
            tell(Heard::Listening { session });
            write_down(voice, &samples, |text| tell(Heard::Words { session, text }))
                .map_err(|error| format!("Your voice can't be turned into text. {error}"))?
        });
        // It may still be open if it was forgotten, or if the model didn't work.
        voice.close_microphone(session);
        tell(Heard::Ended { session, problem: problem.err() });
        thread::sleep(KEEP);
        forget(voice);
    });
    None
}

/// Closes the microphone. The last words may still be on their way.
#[tauri::command]
pub fn stop_listening(session: u32, app: AppHandle) {
    app.state::<AppState>().voice.close_microphone(session);
}

/// Turns what the microphone hears into text until it closes. The inner result is about the
/// microphone and the outer one about the model.
fn write_down(
    voice: &Voice,
    samples: &microphone::Samples,
    tell: impl Fn(String),
) -> Fallible<Result<(), String>> {
    // While this waits for the model, or for the words said just before, the sound waits too.
    let mut speech = voice.speech.lock().map_err(|error| error.to_string())?;
    if speech.is_none() {
        *speech = Some(Speech::load(&voice.files.speech, &voice.files.library)?);
    }
    let speech = speech.as_mut().ok_or("the model is not loaded")?;
    let outcome = follow(
        samples,
        speech.listen()?,
        |listener, sound| listener.hear(sound),
        |listener| listener.finish(),
        tell,
    );
    if let Ok(mut used) = voice.used.lock() {
        *used = Instant::now();
    }
    outcome
}

/// Gives sound to a listener until the microphone closes, or until nobody has talked for a while.
fn follow<L>(
    samples: &microphone::Samples,
    mut listener: L,
    hear: impl Fn(&mut L, &[f32]) -> Fallible<String>,
    finish: impl FnOnce(L) -> Fallible<String>,
    tell: impl Fn(String),
) -> Fallible<Result<(), String>> {
    let mut quiet = 0;
    let mut problem = Ok(());
    let say = |text: String| {
        if text.is_empty() {
            return false;
        }
        tell(text);
        true
    };
    while let Ok(sound) = samples.recv() {
        let sound = match sound {
            Ok(sound) => sound,
            Err(broken) => {
                problem = Err(broken);
                break;
            }
        };
        quiet += sound.len();
        if say(hear(&mut listener, &sound)?) {
            quiet = 0;
        } else if quiet >= FORGOTTEN {
            break;
        }
    }
    say(finish(listener)?);
    Ok(problem)
}

/// Takes the model out of memory, unless it was used in the meantime.
fn forget(voice: &Voice) {
    // Someone is talking, and will come back here later.
    let Ok(mut speech) = voice.speech.try_lock() else {
        return;
    };
    if voice.used.lock().is_ok_and(|used| used.elapsed() >= KEEP) {
        *speech = None;
    }
}

/// Fetches the model. The page asks for it once the person has agreed.
#[tauri::command]
pub fn fetch_speech(app: AppHandle) {
    if app.state::<AppState>().voice.fetching.swap(true, Ordering::Relaxed) {
        return;
    }
    thread::spawn(move || {
        let voice = &app.state::<AppState>().voice;
        let tell = |fetching: Fetching| {
            let _ = app.emit("speech-model", fetching);
        };
        let mut told = None;
        let mut fetch = || {
            SPEECH.fetch(&voice.files.speech, |have| {
                let percent = have * 100 / SPEECH.size();
                if told.replace(percent) != Some(percent) {
                    tell(Fetching::Progress { percent });
                }
            })
        };
        let done = with_retries(&mut fetch, |seconds| thread::sleep(Duration::from_secs(seconds)));
        voice.fetching.store(false, Ordering::Relaxed);
        tell(if done { Fetching::Done } else { Fetching::Failed });
    });
}

fn with_retries(mut action: impl FnMut() -> Fallible<()>, wait: impl Fn(u64)) -> bool {
    for seconds in RETRIES.into_iter().map(Some).chain([None]) {
        match action() {
            Ok(()) => return true,
            Err(error) => eprintln!("Could not fetch the speech model: {error}"),
        }
        if let Some(seconds) = seconds {
            wait(seconds);
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::sync::mpsc::Receiver;

    type Part = Result<Vec<f32>, String>;

    /// Follows sound with a listener that "hears" how many samples it got, unless they are zero.
    fn told(parts: Vec<Part>, keep_open: bool) -> (Vec<String>, Result<(), String>) {
        let (send, samples): (Sender<Part>, Receiver<Part>) = channel();
        parts.into_iter().for_each(|part| send.send(part).unwrap());
        // A microphone that stays open would keep a listener waiting for ever.
        let _open = keep_open.then_some(send);
        let told = RefCell::new(Vec::new());
        let outcome = follow(
            &samples,
            0,
            |count, sound| {
                *count += 1;
                Ok(if sound[0] == 0.0 { String::new() } else { format!("{} ", sound.len()) })
            },
            |count| Ok(format!("after {count}")),
            |text| told.borrow_mut().push(text),
        );
        (told.into_inner(), outcome.unwrap())
    }

    #[test]
    fn words_come_as_they_are_said_and_the_last_ones_after_closing() {
        let (told, outcome) =
            told(vec![Ok(vec![1.0; 3]), Ok(vec![0.0; 2]), Ok(vec![1.0; 5])], false);
        assert_eq!(told, ["3 ", "5 ", "after 3"]);
        assert_eq!(outcome, Ok(()));
    }

    #[test]
    fn a_microphone_that_breaks_keeps_the_words_said_before() {
        let (told, outcome) =
            told(vec![Ok(vec![1.0; 3]), Err("Gone.".into()), Ok(vec![1.0; 5])], true);
        assert_eq!(told, ["3 ", "after 1"]);
        assert_eq!(outcome, Err("Gone.".into()));
    }

    #[test]
    fn a_forgotten_microphone_is_not_listened_to_for_ever() {
        let second = || Ok(vec![0.0; RATE]);
        let mut parts: Vec<Part> = (0..59).map(|_| second()).collect();
        parts.push(Ok(vec![1.0; 7]));
        // Talking starts the minute again.
        parts.extend((0..60).map(|_| second()));
        let (told, outcome) = told(parts, true);
        assert_eq!(told, ["7 ", "after 120"]);
        assert_eq!(outcome, Ok(()));
    }

    #[test]
    fn a_download_is_tried_a_few_times() {
        let run = |failures: usize| {
            let (mut tries, waits) = (0, RefCell::new(Vec::new()));
            let done = with_retries(
                || {
                    tries += 1;
                    if tries <= failures { Err("offline".into()) } else { Ok(()) }
                },
                |seconds| waits.borrow_mut().push(seconds),
            );
            (done, tries, waits.into_inner())
        };
        assert_eq!(run(0), (true, 1, vec![]));
        assert_eq!(run(2), (true, 3, vec![2, 5]));
        assert_eq!(run(9), (false, 5, RETRIES.to_vec()));
    }

    #[test]
    fn the_page_gets_the_names_it_expects() {
        let json = |heard: &Heard| serde_json::to_string(heard).unwrap();
        assert_eq!(json(&Heard::Listening { session: 1 }), r#"{"kind":"listening","session":1}"#);
        assert_eq!(
            json(&Heard::Words { session: 2, text: " hi".into() }),
            r#"{"kind":"words","session":2,"text":" hi"}"#
        );
        assert_eq!(
            json(&Heard::Ended { session: 3, problem: None }),
            r#"{"kind":"ended","session":3,"problem":null}"#
        );
        assert_eq!(serde_json::to_string(&Fetching::Progress { percent: 7 }).unwrap(), r#"{"kind":"progress","percent":7}"#);
        assert_eq!(serde_json::to_string(&Fetching::Done).unwrap(), r#"{"kind":"done"}"#);
    }
}
