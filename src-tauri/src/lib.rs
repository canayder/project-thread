mod arrange;
mod examples;
mod export;
mod links;
mod meaning;
mod microphone;
mod model_files;
mod notes;
mod notify;
mod phrases;
mod reminders;
mod speech;
mod spoken;
mod startup;
mod store;
mod voice;
mod worker;

use notes::{Canvas, Note, Target};
use reminders::{Click, Reminder};
use rusqlite::Connection;
use serde::Serialize;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use voice::Voice;
use worker::{Files, Worker};

const DEFAULT_SHORTCUT: &str = "Ctrl+Shift+Space";
const DATABASE: &str = "project-thread.sqlite";

struct AppState {
    connection: Mutex<Connection>,
    worker: Worker,
    voice: Voice,
    /// The page is loaded and can save its own text before the window hides or the app quits.
    page_ready: AtomicBool,
    /// The page was asked for before it had loaded.
    wanted: AtomicBool,
    /// The note to open once the page has loaded, from a click on a notification.
    wanted_note: Mutex<Option<i64>>,
    reminders: Sender<()>,
}

impl AppState {
    fn notes<T>(
        &self,
        action: impl FnOnce(&Connection) -> rusqlite::Result<T>,
    ) -> Result<T, String> {
        let connection = self.connection.lock().map_err(|error| error.to_string())?;
        action(&connection).map_err(|error| error.to_string())
    }
}

#[tauri::command(async)]
fn save_note(
    id: Option<i64>,
    content: String,
    state: State<'_, AppState>,
) -> Result<Option<i64>, String> {
    let id = state.notes(|connection| {
        let id = notes::save(connection, id, &content)?;
        if let Some(id) = id {
            reminders::update(connection, id, &content, reminders::now())?;
        }
        Ok(id)
    })?;
    let _ = state.reminders.send(());
    state.worker.wake(true);
    Ok(id)
}

#[tauri::command(async)]
fn delete_note(id: i64, state: State<'_, AppState>) -> Result<(), String> {
    state.notes(|connection| notes::delete(connection, id))
}

#[tauri::command(async)]
fn restore_note(id: i64, state: State<'_, AppState>) -> Result<Option<Note>, String> {
    state.notes(|connection| {
        notes::restore(connection, id)?;
        notes::read(connection, id)
    })
}

#[tauri::command(async)]
fn read_note(id: i64, state: State<'_, AppState>) -> Result<Option<Note>, String> {
    state.notes(|connection| notes::read(connection, id))
}

#[tauri::command(async)]
fn older_note(id: Option<i64>, state: State<'_, AppState>) -> Result<Option<Note>, String> {
    state.notes(|connection| notes::older(connection, id))
}

#[tauri::command(async)]
fn newer_note(id: i64, state: State<'_, AppState>) -> Result<Option<Note>, String> {
    state.notes(|connection| notes::newer(connection, id))
}

#[tauri::command(async)]
fn reminders_of(note: i64, state: State<'_, AppState>) -> Result<Vec<Reminder>, String> {
    state.notes(|connection| reminders::of_note(connection, note))
}

#[tauri::command(async)]
fn cancel_reminder(id: i64, state: State<'_, AppState>) -> Result<(), String> {
    state.notes(|connection| reminders::cancel(connection, id))
}

#[tauri::command(async)]
fn matching_notes(
    text: String,
    exclude: Option<i64>,
    state: State<'_, AppState>,
) -> Result<Vec<Note>, String> {
    let text = state.notes(|connection| Ok(notes::about(&text, &notes::pages(connection)?)))?;
    let meaning = state.worker.meaning(&text);
    state.notes(|connection| notes::matching(connection, &text, meaning.as_ref(), exclude, 3))
}

#[tauri::command(async)]
fn canvas(state: State<'_, AppState>) -> Result<Canvas, String> {
    state.worker.arrange_now()?;
    state.worker.wake(false);
    state.notes(|connection| {
        examples::canvas_found(connection)?;
        notes::canvas(connection)
    })
}

/// Takes away the notes that came with the app.
#[tauri::command(async)]
fn remove_examples(state: State<'_, AppState>) -> Result<Canvas, String> {
    state.worker.by_hand(examples::remove)?;
    state.notes(notes::canvas)
}

#[tauri::command(async)]
fn move_notes(
    ids: Vec<i64>,
    target: Target,
    x: f64,
    y: f64,
    state: State<'_, AppState>,
) -> Result<Canvas, String> {
    state.worker.by_hand(|connection| notes::move_notes(connection, &ids, target, (x, y)))?;
    state.notes(notes::canvas)
}

#[tauri::command(async)]
fn rename_group(id: i64, title: String, state: State<'_, AppState>) -> Result<Canvas, String> {
    state.worker.by_hand(|connection| notes::rename_group(connection, id, &title))?;
    state.notes(notes::canvas)
}

/// Moves a whole group by a distance, or the loose notes when there is no id.
#[tauri::command(async)]
fn move_group(id: Option<i64>, x: f64, y: f64, state: State<'_, AppState>) -> Result<Canvas, String> {
    state.worker.by_hand(|connection| notes::move_group(connection, id, (x, y)))?;
    state.notes(notes::canvas)
}

/// Deletes notes from the canvas, where nothing brings them back.
#[tauri::command(async)]
fn delete_notes(ids: Vec<i64>, state: State<'_, AppState>) -> Result<Canvas, String> {
    state.worker.by_hand(|connection| notes::delete_many(connection, &ids))?;
    state.notes(notes::canvas)
}

#[tauri::command(async)]
fn mark_notes(ids: Vec<i64>, done: bool, state: State<'_, AppState>) -> Result<Canvas, String> {
    state.notes(|connection| notes::mark(connection, &ids, done))?;
    // A note that is done has fewer reminders.
    let _ = state.reminders.send(());
    state.notes(notes::canvas)
}

#[tauri::command(async)]
fn list_group(id: i64, listed: bool, state: State<'_, AppState>) -> Result<Canvas, String> {
    state.notes(|connection| notes::list_group(connection, id, listed))?;
    state.notes(notes::canvas)
}

/// Deletes a group together with the notes that the warning was about.
#[tauri::command(async)]
fn delete_group(id: i64, notes: Vec<i64>, state: State<'_, AppState>) -> Result<Canvas, String> {
    state.worker.by_hand(|connection| notes::delete_group(connection, id, &notes))?;
    state.notes(notes::canvas)
}

/// All notes of a group as text, for the clipboard.
#[tauri::command(async)]
fn group_text(id: i64, state: State<'_, AppState>) -> Result<String, String> {
    Ok(state.notes(|connection| notes::contents(connection, id))?.text())
}

/// Asks where to save the notes of a group, and as what. Returns the name of the file, or None if
/// nothing was saved.
#[tauri::command]
async fn export_group(id: i64, app: AppHandle) -> Result<Option<String>, String> {
    // The dialog stays open for as long as someone likes, which must not hold up anything else.
    tauri::async_runtime::spawn_blocking(move || {
        let contents = app.state::<AppState>().notes(|connection| notes::contents(connection, id))?;
        let mut dialog = export::dialog(&contents.title);
        if let Some(window) = app.get_webview_window("main") {
            dialog = dialog.set_parent(&window);
        }
        let Some(chosen) = dialog.save_file() else { return Ok(None) };
        contents.save(&chosen).map(Some).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Starts a group that has a title and no notes yet.
#[tauri::command(async)]
fn add_group(title: String, x: f64, y: f64, state: State<'_, AppState>) -> Result<Canvas, String> {
    state.worker.by_hand(|connection| notes::add_group(connection, &title, (x, y)))?;
    state.notes(notes::canvas)
}

fn current_shortcut(app: &AppHandle) -> String {
    app.state::<AppState>()
        .notes(|connection| notes::setting(connection, "shortcut"))
        .ok()
        .flatten()
        .unwrap_or_else(|| DEFAULT_SHORTCUT.to_string())
}

fn describe_shortcut(app: &AppHandle, shortcut: &str) {
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(format!("Notecluster ({shortcut})")));
    }
}

#[tauri::command]
fn set_shortcut(shortcut: String, app: AppHandle) -> Result<(), String> {
    let shortcuts = app.global_shortcut();
    let previous = current_shortcut(&app);
    if shortcut == previous && shortcuts.is_registered(previous.as_str()) {
        return Ok(());
    }
    shortcuts
        .register(shortcut.as_str())
        .map_err(|_| format!("{shortcut} is not available."))?;
    if shortcuts.is_registered(previous.as_str()) {
        let _ = shortcuts.unregister(previous.as_str());
    }
    describe_shortcut(&app, &shortcut);
    app.state::<AppState>()
        .notes(|connection| notes::set_setting(connection, "shortcut", &shortcut))
}

#[derive(Serialize)]
struct Start {
    /// The shortcut, if another app is already using it, so the page can ask for a different one.
    taken: Option<String>,
    /// The note to open.
    note: Option<i64>,
    pinned: bool,
    /// In percent.
    transparency: u8,
    /// Someone is new, and has not found the canvas yet.
    welcome: bool,
}

/// The page calls this once it can take text, with the language that Windows is in.
#[tauri::command]
fn page_ready(language: String, app: AppHandle) -> Start {
    let state = app.state::<AppState>();
    state.page_ready.store(true, Ordering::Relaxed);
    let wanted = state.wanted.swap(false, Ordering::Relaxed);
    let shortcut = current_shortcut(&app);
    // Anything left over from last time, such as notes that were never read.
    state.worker.wake(false);
    let taken = !app.global_shortcut().is_registered(shortcut.as_str());
    if taken || wanted || !(quiet(std::env::args()) || store::started_by_windows()) {
        show(&app);
    }
    let note = state.wanted_note.lock().ok().and_then(|mut note| note.take());
    Start {
        taken: taken.then_some(shortcut),
        note,
        pinned: pinned(&state),
        transparency: state
            .notes(|connection| notes::setting(connection, "transparency"))
            .ok()
            .flatten()
            .and_then(|percent| percent.parse().ok())
            .unwrap_or(0),
        welcome: state
            .notes(|connection| examples::welcome(connection, &language))
            .unwrap_or_else(|error| {
                eprintln!("Could not add the examples: {error}");
                false
            }),
    }
}

fn pinned(state: &AppState) -> bool {
    let setting = state.notes(|connection| notes::setting(connection, "pinned"));
    matches!(setting, Ok(Some(pinned)) if pinned == "yes")
}

/// Keeps the window above all others, or stops doing so.
#[tauri::command]
fn set_pinned(
    pinned: bool,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Result<(), String> {
    window.set_always_on_top(pinned).map_err(|error| error.to_string())?;
    let value = if pinned { "yes" } else { "no" };
    state.notes(|connection| notes::set_setting(connection, "pinned", value))
}

/// Only remembers it. The page draws its own paper.
#[tauri::command]
fn set_transparency(transparency: u8, state: State<'_, AppState>) -> Result<(), String> {
    state.notes(|connection| {
        notes::set_setting(connection, "transparency", &transparency.to_string())
    })
}

#[tauri::command]
fn show_window(app: AppHandle) {
    show(&app);
}

#[tauri::command]
fn hide_window(window: WebviewWindow) -> Result<(), String> {
    window.hide().map_err(|error| error.to_string())?;
    // Tidy up out of sight, so the canvas is ready when it is next opened.
    window.state::<AppState>().worker.wake(false);
    Ok(())
}

#[tauri::command]
fn quit(app: AppHandle) {
    app.exit(0);
}

/// Shows the page, or remembers to once it has loaded. Shown any earlier, it would look ready but
/// lose whatever is typed, which can happen just after signing in, while the computer is busy.
fn show(app: &AppHandle) {
    let state = app.state::<AppState>();
    if !state.page_ready.load(Ordering::Relaxed) {
        state.wanted.store(true, Ordering::Relaxed);
        return;
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// Whether the app was started without anyone asking to see it.
fn quiet(arguments: impl IntoIterator<Item = String>) -> bool {
    let arguments: Vec<String> = arguments.into_iter().collect();
    arguments.iter().any(|argument| argument == startup::HIDDEN)
        || matches!(reminders::click(arguments), Some(Click::Snooze { .. } | Click::Tomorrow { .. }))
}

/// Does what a click on a notification asks for.
fn answer(app: &AppHandle, click: &Click) {
    let state = app.state::<AppState>();
    if let Click::Open { note } = click {
        if state.page_ready.load(Ordering::Relaxed) {
            let _ = app.emit("open-note", note);
        } else if let Ok(mut wanted) = state.wanted_note.lock() {
            *wanted = Some(*note);
        }
    } else if let Some((id, until)) = reminders::until(click, reminders::now()) {
        let _ = state.notes(|connection| reminders::snooze(connection, id, until));
        let _ = state.reminders.send(());
        let _ = app.emit("reminders", ());
    }
}

/// Lets the page save first. Without a working page there is nothing to save.
fn ask_page(app: &AppHandle, event: &str, otherwise: impl FnOnce()) {
    if app.state::<AppState>().page_ready.load(Ordering::Relaxed) {
        let _ = app.emit(event, ());
    } else {
        otherwise();
    }
}

fn put_away(app: &AppHandle) {
    ask_page(app, "put-away", || {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.hide();
        }
    });
}

fn toggle(app: &AppHandle) {
    let in_use = app.get_webview_window("main").is_some_and(|window| {
        window.is_visible().unwrap_or(false) && window.is_focused().unwrap_or(false)
    });
    if in_use {
        put_away(app);
    } else {
        show(app);
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let new_note = MenuItem::with_id(app, "new", "New note", true, None::<&str>)?;
    let change = MenuItem::with_id(app, "shortcut", "Change shortcut", true, None::<&str>)?;
    let autostart = CheckMenuItem::with_id(
        app,
        "autostart",
        "Start with Windows",
        true,
        false,
        None::<&str>,
    )?;
    // Windows takes a moment to say, which must not hold up opening the page.
    let (handle, item) = (app.clone(), autostart.clone());
    std::thread::spawn(move || item.set_checked(startup::enabled(&handle)));
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&new_note, &separator, &change, &autostart, &quit])?;

    let mut tray = TrayIconBuilder::with_id("main")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "new" => {
                show(app);
                let _ = app.emit("new-note", ());
            }
            "shortcut" => {
                show(app);
                let _ = app.emit("change-shortcut", ());
            }
            "autostart" => {
                let (app, item) = (app.clone(), autostart.clone());
                std::thread::spawn(move || {
                    let _ = item.set_checked(startup::set(&app, !startup::enabled(&app)));
                });
            }
            "quit" => ask_page(app, "quit", || app.exit(0)),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

pub fn run() {
    if store::started_by_windows() && store::running() {
        // Someone opened the app before Windows got to it.
        return;
    }
    let mut context = tauri::generate_context!();
    context.config_mut().identifier = store::identifier().into();
    tauri::Builder::default()
        // Must come first, so that a second launch hands over before doing anything else.
        .plugin(tauri_plugin_single_instance::init(|app, arguments, _| {
            if let Some(click) = reminders::click(arguments.clone()) {
                answer(app, &click);
            }
            if !quiet(arguments) {
                show(app);
            }
        }))
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .arg(startup::HIDDEN)
                .build(),
        )
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _, event| {
                    if event.state() == ShortcutState::Pressed {
                        toggle(app);
                    }
                })
                .build(),
        )
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir()?;
            fs::create_dir_all(&app_data_dir)?;
            let file = app_data_dir.join(DATABASE);
            if store::packaged() {
                let installed = app.path().data_dir()?.join(store::INSTALLED).join(DATABASE);
                if let Err(error) = store::bring_notes(&installed, &file) {
                    eprintln!("Could not bring over the notes: {error}");
                }
            }
            let connection = Connection::open(&file)?;
            notes::initialize(&connection)?;
            notes::purge_deleted(&connection)?;
            notes::use_model(&connection)?;
            let second = Connection::open(&file)?;
            notes::initialize(&second)?;
            let (worker, wakes) = Worker::new(second);
            let (remind, reminded) = channel();
            let files = Files::locate(app.handle())?;
            app.manage(AppState {
                connection: Mutex::new(connection),
                worker,
                voice: Voice::new(files.clone()),
                page_ready: AtomicBool::new(false),
                wanted: AtomicBool::new(false),
                wanted_note: Mutex::new(None),
                reminders: remind,
            });

            let handle = app.handle();
            worker::start(handle, wakes, files);
            if let Some(click) = reminders::click(std::env::args()) {
                answer(handle, &click);
            }
            reminders::start(handle, reminded);
            if pinned(&app.state::<AppState>()) {
                if let Some(window) = app.get_webview_window("main") {
                    window.set_always_on_top(true)?;
                }
            }
            startup::prepare(handle);
            build_tray(handle)?;
            let shortcut = current_shortcut(handle);
            // A clash with another app is reported to the page by `page_ready`.
            let _ = app.global_shortcut().register(shortcut.as_str());
            describe_shortcut(handle, &shortcut);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                put_away(window.app_handle());
            }
        })
        .invoke_handler(tauri::generate_handler![
            save_note,
            delete_note,
            restore_note,
            read_note,
            older_note,
            newer_note,
            reminders_of,
            cancel_reminder,
            matching_notes,
            canvas,
            remove_examples,
            move_notes,
            move_group,
            delete_notes,
            mark_notes,
            rename_group,
            add_group,
            list_group,
            delete_group,
            group_text,
            export_group,
            set_shortcut,
            set_pinned,
            set_transparency,
            voice::start_listening,
            voice::stop_listening,
            voice::fetch_speech,
            page_ready,
            show_window,
            hide_window,
            quit
        ])
        .run(context)
        .expect("error while running Notecluster");
}
