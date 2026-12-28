//! Starts the app with Windows.

use crate::{notes, store, AppState};
use tauri::{AppHandle, Manager};
use tauri_plugin_autostart::ManagerExt;

/// Passed when Windows starts the app, so that it waits out of sight.
pub const HIDDEN: &str = "--hidden";

pub fn enabled(app: &AppHandle) -> bool {
    if store::packaged() {
        store::starts_with_windows()
    } else {
        app.autolaunch().is_enabled().unwrap_or(false)
    }
}

/// Returns whether it is on now.
pub fn set(app: &AppHandle, wanted: bool) -> bool {
    if store::packaged() {
        return store::start_with_windows(wanted);
    }
    let launcher = app.autolaunch();
    let _ = if wanted { launcher.enable() } else { launcher.disable() };
    enabled(app)
}

/// Turns it on the first time only, so that turning it off sticks. For the app from the Store, its
/// package does.
pub fn prepare(app: &AppHandle) {
    if cfg!(debug_assertions) || store::packaged() {
        return;
    }
    let state = app.state::<AppState>();
    let offered = state.notes(|connection| notes::setting(connection, "autostart_offered"));
    let wanted = match offered {
        Ok(None) => true,
        Ok(Some(_)) => under_first_name(),
        Err(_) => false,
    };
    if wanted && app.autolaunch().enable().is_ok() {
        let _ =
            state.notes(|connection| notes::set_setting(connection, "autostart_offered", "yes"));
    }
}

/// Whether the app started with Windows while it was called Project Thread. Asking also takes that
/// name off the list.
#[cfg(windows)]
fn under_first_name() -> bool {
    use windows_registry::{Key, CURRENT_USER, LOCAL_MACHINE};
    const FIRST: &str = "Project Thread";
    const LISTS: &str = r"Software\Microsoft\Windows\CurrentVersion";
    let listed = |root: &Key| {
        let open = |list: &str| root.options().read().write().open(format!(r"{LISTS}\{list}"));
        let Ok(list) = open("Run") else { return false };
        if list.remove_value(FIRST).is_err() {
            return false;
        }
        // Task Manager keeps the name on the list, and notes the time it was turned off.
        let Ok(switches) = open(r"Explorer\StartupApproved\Run") else { return true };
        let turned_off = switches
            .get_value(FIRST)
            .is_ok_and(|switch| switch.iter().skip(4).any(|byte| *byte != 0));
        let _ = switches.remove_value(FIRST);
        !turned_off
    };
    // An app that runs as administrator is on the list of the whole computer.
    let own = listed(CURRENT_USER);
    let shared = listed(LOCAL_MACHINE);
    own || shared
}

#[cfg(not(windows))]
fn under_first_name() -> bool {
    false
}
