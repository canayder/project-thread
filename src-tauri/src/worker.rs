//! Works out what notes are about and arranges them, on a thread of its own.
//!
//! The model is only in memory while there is something for it to do, or while the page is open
//! and may ask for matching notes.

use crate::meaning::{Meaning, Model};
use crate::notes::Reason;
use crate::{arrange, links, model_files, notes, store, AppState};
use rusqlite::Connection;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// Work starts once nothing has changed for this long, so it stays out of the way of typing.
const QUIET: Duration = Duration::from_millis(800);
/// The model leaves memory after this long with nothing to do and the window hidden.
const IDLE: Duration = Duration::from_secs(60);
/// The model is fetched this long after the page has opened, so that it doesn't slow that down.
const AFTER_OPENING: Duration = Duration::from_secs(15);
/// Matching looks at this many characters before the end, which is where someone is writing.
const RECENT: usize = 400;

pub struct Worker {
    /// A connection of its own, so that reading every note never holds up a save. Holding it also
    /// keeps two runs from placing the same note.
    connection: Mutex<Connection>,
    model: Mutex<Option<Model>>,
    /// Someone is writing, so arranging can wait until they are done.
    writing: AtomicBool,
    /// Pages behind links are being read.
    reading_links: AtomicBool,
    wake: Sender<()>,
}

type Fallible<T> = Result<T, Box<dyn Error + Send + Sync>>;

impl Worker {
    pub fn new(connection: Connection) -> (Worker, Receiver<()>) {
        let (wake, wakes) = channel();
        let worker = Worker {
            connection: Mutex::new(connection),
            model: Mutex::new(None),
            writing: AtomicBool::new(false),
            reading_links: AtomicBool::new(false),
            wake,
        };
        (worker, wakes)
    }

    /// Says that notes changed, or that they are about to be looked at.
    pub fn wake(&self, writing: bool) {
        self.writing.store(writing, Ordering::Relaxed);
        let _ = self.wake.send(());
    }

    /// What the end of `text` is about, if the model is ready to say so at once.
    pub fn meaning(&self, text: &str) -> Option<Meaning> {
        let start = text.char_indices().rev().nth(RECENT).map_or(0, |(index, _)| index);
        self.model.try_lock().ok()?.as_mut()?.meaning(&text[start..]).ok()
    }

    /// Gives new notes a place before the canvas shows. If the worker is busy it does so itself,
    /// and tells the canvas.
    pub fn arrange_now(&self) -> Result<(), String> {
        match self.connection.try_lock() {
            Ok(connection) => arrange(&connection, Reason::Changes).map(|_| ()).map_err(|error| error.to_string()),
            Err(_) => Ok(()),
        }
    }

    /// Does what someone did to the canvas, and brings the titles up to date.
    pub fn by_hand(
        &self,
        action: impl FnOnce(&Connection) -> rusqlite::Result<()>,
    ) -> Result<(), String> {
        self.with(|connection| {
            action(connection)?;
            arrange(connection, Reason::ByHand).map(|_| ())
        })
        .map_err(|error| error.to_string())?;
        // A new title has to be read before notes can be compared with it.
        self.wake(false);
        Ok(())
    }

    fn with<T>(&self, action: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Fallible<T> {
        let connection = self.connection.lock().map_err(|error| error.to_string())?;
        Ok(action(&connection)?)
    }

    /// Works out the meaning of every note that needs it.
    fn read_notes(&self, files: &Files) -> Fallible<()> {
        let pages = self.with(notes::pages)?;
        while let Some((note, modified_at)) =
            self.with(|connection| notes::without_meaning(connection, 1))?.pop()
        {
            let text = notes::about(&note.content, &pages);
            let meaning = self.with_model(files, |model| model.meaning(&text))?;
            self.with(|connection| {
                notes::save_meaning(connection, note.id, &modified_at, &meaning)
            })?;
        }
        Ok(())
    }

    /// Works out the meaning of titles that someone typed. Returns whether there were any.
    fn read_titles(&self, files: &Files) -> Fallible<bool> {
        let titles = self.with(notes::titles_without_meaning)?;
        for (group, title) in &titles {
            let meaning = self.with_model(files, |model| model.meaning_of_title(title))?;
            self.with(|connection| {
                notes::save_title_meaning(connection, *group, title, &meaning)
            })?;
        }
        Ok(!titles.is_empty())
    }

    fn with_model<T>(
        &self,
        files: &Files,
        action: impl FnOnce(&mut Model) -> Fallible<T>,
    ) -> Fallible<T> {
        if !self.loaded() {
            // Loaded before taking the lock, so that matching doesn't wait for it.
            let model = Model::load(&files.model, &files.library)?;
            *self.model.lock().map_err(|error| error.to_string())? = Some(model);
        }
        // Only the worker's own thread takes the model out of memory.
        let mut model = self.model.lock().map_err(|error| error.to_string())?;
        action(model.as_mut().ok_or("the model is not loaded")?)
    }

    fn unload(&self) {
        if let Ok(mut model) = self.model.lock() {
            *model = None;
        }
    }

    fn loaded(&self) -> bool {
        self.model.lock().is_ok_and(|model| model.is_some())
    }
}

/// Gives new and changed notes a place. Returns whether anything was arranged.
fn arrange(connection: &Connection, reason: Reason) -> rusqlite::Result<bool> {
    let Some(waiting) = notes::to_arrange(connection, reason)? else {
        return Ok(false);
    };
    let arrangement = arrange::arrange(&waiting.items, &waiting.named, waiting.by_meaning);
    notes::save_arrangement(connection, &arrangement, &waiting)?;
    Ok(true)
}

#[derive(Clone)]
pub struct Files {
    /// The folder that holds the model that says what notes are about.
    pub model: PathBuf,
    /// The folder for the model that turns speech into text.
    pub speech: PathBuf,
    /// ONNX Runtime, which runs the models.
    pub library: PathBuf,
}

impl Files {
    pub fn locate(app: &AppHandle) -> tauri::Result<Files> {
        let library = if cfg!(windows) {
            app.path().resource_dir()?.join("onnxruntime.dll")
        } else {
            // Only for trying the app out while working on it.
            std::env::var_os("ORT_DYLIB_PATH").unwrap_or_default().into()
        };
        let models = app.path().app_local_data_dir()?;
        Ok(Files {
            model: models.join(model_files::MEANING.folder),
            speech: models.join(model_files::SPEECH.folder),
            library,
        })
    }
}

pub fn start(app: &AppHandle, wakes: Receiver<()>, files: Files) {
    let (folder, speech) = (files.model.clone(), files.speech.clone());
    let handle = app.clone();
    thread::spawn(move || {
        while !handle.state::<AppState>().page_ready.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_secs(1));
        }
        thread::sleep(AFTER_OPENING);
        if store::packaged() {
            bring_models(&handle, &[(&model_files::MEANING, &folder), (&model_files::SPEECH, &speech)]);
        }
        fetch_model(&handle, &folder);
    });
    let handle = app.clone();
    thread::spawn(move || work(&handle, &wakes, &files));
}

/// Takes over the models that the directly installed app has.
fn bring_models(app: &AppHandle, models: &[(&model_files::Model, &Path)]) {
    let Ok(local) = app.path().local_data_dir() else { return };
    for (model, folder) in models {
        let from = local.join(store::INSTALLED).join(model.folder);
        if let Err(error) = store::bring_model(model, &from, folder) {
            // It is downloaded instead.
            eprintln!("Could not take over a model: {error}");
        }
    }
}

/// Tries until it works, because the computer may be offline for a while.
fn fetch_model(app: &AppHandle, folder: &Path) {
    let mut wait = Duration::from_secs(60);
    while let Err(error) = model_files::MEANING.fetch(folder, |_| ()) {
        eprintln!("Could not fetch the language model: {error}");
        thread::sleep(wait);
        wait = (wait * 2).min(Duration::from_secs(3600));
    }
    let _ = app.state::<AppState>().worker.wake.send(());
}

/// Reads new links on a thread of its own, because a slow site can take many seconds. Each page
/// wakes the worker, which then places the notes that link to it.
fn read_links(app: &AppHandle) -> Fallible<()> {
    let worker = &app.state::<AppState>().worker;
    let writing = worker.writing.load(Ordering::Relaxed);
    let found = worker.with(|connection| notes::links_to_read(connection, writing))?;
    if found.is_empty() || worker.reading_links.swap(true, Ordering::Relaxed) {
        return Ok(());
    }
    let app = app.clone();
    thread::spawn(move || {
        let worker = &app.state::<AppState>().worker;
        let reader = links::Reader::new();
        for link in found {
            let outcome = reader.read(&link);
            if let Err(error) =
                worker.with(|connection| notes::save_page(connection, &link, &outcome))
            {
                eprintln!("Could not keep a page: {error}");
                worker.reading_links.store(false, Ordering::Relaxed);
                return;
            }
            let _ = worker.wake.send(());
        }
        worker.reading_links.store(false, Ordering::Relaxed);
        // Links that were added meanwhile.
        let _ = worker.wake.send(());
    });
    Ok(())
}

fn work(app: &AppHandle, wakes: &Receiver<()>, files: &Files) {
    let worker = &app.state::<AppState>().worker;
    // Without a working model, notes stay grouped by their words.
    let mut works = true;
    let mut first = true;
    let mut new_titles = false;
    loop {
        let woken = if worker.loaded() {
            wakes.recv_timeout(IDLE)
        } else {
            wakes.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match woken {
            Ok(()) => while wakes.recv_timeout(QUIET).is_ok() {},
            Err(RecvTimeoutError::Timeout) => {
                let window = app.get_webview_window("main");
                if !window.is_some_and(|window| window.is_visible().unwrap_or(false)) {
                    worker.unload();
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if std::mem::take(&mut first) {
            let _ = worker.with(notes::forget_unused_links);
        }
        if let Err(error) = read_links(app) {
            eprintln!("Could not look for links: {error}");
        }
        let mut all_read = false;
        if works && model_files::MEANING.ready(&files.model) {
            match worker.read_notes(files).and_then(|()| worker.read_titles(files)) {
                Ok(found) => {
                    all_read = true;
                    new_titles |= found;
                }
                Err(error) => {
                    eprintln!("Could not read notes by meaning: {error}");
                    works = false;
                }
            }
        }
        let arranged = worker.with(|connection| {
            // The first time every note has been read, the canvas moves from words to meaning.
            let afresh = all_read && !notes::by_meaning(connection)?;
            if worker.writing.load(Ordering::Relaxed) && !afresh {
                return Ok(false);
            }
            arrange(connection, match (afresh, new_titles) {
                (true, _) => Reason::Afresh,
                (_, true) => Reason::ByHand,
                _ => Reason::Changes,
            })
        });
        match arranged {
            Ok(true) => {
                new_titles = false;
                let _ = app.emit("arranged", ());
            }
            Ok(false) => {}
            Err(error) => eprintln!("Could not arrange the notes: {error}"),
        }
    }
}
