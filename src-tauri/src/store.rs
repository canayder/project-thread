//! What is different when the app comes from the Microsoft Store.
//!
//! Windows gives such an app a private place for its files, which goes away with the app. It has an
//! identifier of its own there, so that it never shares files with a directly installed one.

use crate::model_files::Model;
use rusqlite::{Connection, DatabaseName, OpenFlags};
use std::error::Error;
use std::fs;
use std::path::Path;

/// The directly installed app was called Project Thread at first, and its notes are still in the
/// folder with that name.
pub const INSTALLED: &str = "com.projectthread.desktop";
const STORE: &str = "com.canmakes.notecluster";

/// Names the app's folders, and tells a second launch which app is already running.
pub fn identifier() -> &'static str {
    if packaged() { STORE } else { INSTALLED }
}

/// Copies the notes of the directly installed app, for someone who moves to the Store version.
/// That app can be running, and keeps its own notes.
pub fn bring_notes(from: &Path, to: &Path) -> Result<(), Box<dyn Error>> {
    if to.exists() || !from.is_file() {
        return Ok(());
    }
    // A copy that broke off must not pass for the notes.
    let part = to.with_extension("part");
    if part.exists() {
        fs::remove_file(&part)?;
    }
    Connection::open_with_flags(from, OpenFlags::SQLITE_OPEN_READ_ONLY)?
        .backup(DatabaseName::Main, &part, None)?;
    fs::rename(&part, to)?;
    Ok(())
}

/// Saves downloading a model again that the directly installed app already has.
pub fn bring_model(model: &Model, from: &Path, to: &Path) -> std::io::Result<()> {
    if model.ready(to) || !model.ready(from) {
        return Ok(());
    }
    fs::create_dir_all(to)?;
    for name in model.names() {
        let (source, target) = (from.join(name), to.join(name));
        if target.exists() {
            continue;
        }
        // The files never change, so both apps can use the same ones.
        if fs::hard_link(&source, &target).is_err() {
            let part = to.join(format!("{name}.copy"));
            fs::copy(&source, &part)?;
            fs::rename(&part, &target)?;
        }
    }
    Ok(())
}

#[cfg(windows)]
mod system {
    use std::sync::LazyLock;
    use windows::core::{HSTRING, PCWSTR};
    use windows::ApplicationModel::Activation::ActivationKind;
    use windows::ApplicationModel::{AppInstance, StartupTask, StartupTaskState};
    use windows::Win32::Foundation::APPMODEL_ERROR_NO_PACKAGE;
    use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;

    /// Whether the app came from the Microsoft Store.
    pub fn packaged() -> bool {
        static PACKAGED: LazyLock<bool> = LazyLock::new(|| {
            let mut length = 0;
            unsafe { GetCurrentPackageFullName(&mut length, None) != APPMODEL_ERROR_NO_PACKAGE }
        });
        *PACKAGED
    }

    /// Whether Windows started the app at sign-in. The Store version is not told so by an argument.
    pub fn started_by_windows() -> bool {
        packaged()
            && AppInstance::GetActivatedEventArgs()
                .and_then(|start| start.Kind())
                .is_ok_and(|kind| kind == ActivationKind::StartupTask)
    }

    /// Whether the window through which later launches reach the first one is there.
    pub fn running() -> bool {
        let class = HSTRING::from(format!("{}-sic", super::identifier()));
        unsafe { FindWindowW(&class, PCWSTR::null()) }.is_ok()
    }

    /// The name of the task in the package's manifest.
    fn task() -> windows::core::Result<StartupTask> {
        StartupTask::GetAsync(&HSTRING::from("Notecluster"))?.join()
    }

    fn on(state: StartupTaskState) -> bool {
        state == StartupTaskState::Enabled || state == StartupTaskState::EnabledByPolicy
    }

    pub fn starts_with_windows() -> bool {
        task().and_then(|task| task.State()).is_ok_and(on)
    }

    /// Returns whether it is on now. Only the user can turn it on again after turning it off in
    /// Windows, so this opens the page where that is done.
    pub fn start_with_windows(wanted: bool) -> bool {
        let state = task().and_then(|task| {
            if wanted {
                task.RequestEnableAsync()?.join()
            } else {
                task.Disable()?;
                task.State()
            }
        });
        let now = state.is_ok_and(on);
        if wanted && !now {
            let _ = std::process::Command::new("explorer").arg("ms-settings:startupapps").spawn();
        }
        now
    }
}

/// Elsewhere the app is only run to work on it.
#[cfg(not(windows))]
mod system {
    pub fn packaged() -> bool {
        false
    }

    pub fn started_by_windows() -> bool {
        false
    }

    pub fn running() -> bool {
        false
    }

    pub fn starts_with_windows() -> bool {
        false
    }

    pub fn start_with_windows(_: bool) -> bool {
        false
    }
}

pub use system::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model_files, notes};
    use std::path::PathBuf;

    type TestResult = Result<(), Box<dyn Error>>;

    fn empty_folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("notecluster-store-{name}"));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn contents(connection: &Connection) -> rusqlite::Result<Vec<String>> {
        connection
            .prepare("SELECT content FROM notes ORDER BY id")?
            .query_map([], |row| row.get(0))?
            .collect()
    }

    #[test]
    fn notes_come_over_once_and_go_their_own_way() -> TestResult {
        let folder = empty_folder("notes");
        let (from, to) = (folder.join("installed.sqlite"), folder.join("store.sqlite"));
        // The installed app is still running, so its last notes are not in the main file yet.
        let installed = Connection::open(&from)?;
        notes::initialize(&installed)?;
        notes::save(&installed, None, "yarın süt al")?;
        notes::set_setting(&installed, "shortcut", "Ctrl+Alt+N")?;

        bring_notes(&from, &to)?;
        let store = Connection::open(&to)?;
        notes::initialize(&store)?;
        assert_eq!(contents(&store)?, ["yarın süt al"]);
        assert_eq!(notes::setting(&store, "shortcut")?.as_deref(), Some("Ctrl+Alt+N"));

        notes::save(&store, None, "only here")?;
        notes::save(&installed, None, "only there")?;
        drop(store);
        bring_notes(&from, &to)?;
        assert_eq!(contents(&Connection::open(&to)?)?, ["yarın süt al", "only here"]);
        assert_eq!(contents(&installed)?, ["yarın süt al", "only there"]);
        drop(installed);
        fs::remove_dir_all(&folder)?;
        Ok(())
    }

    #[test]
    fn a_copy_that_broke_off_starts_again() -> TestResult {
        let folder = empty_folder("broken");
        let (from, to) = (folder.join("installed.sqlite"), folder.join("store.sqlite"));
        fs::write(folder.join("store.part"), "half a file")?;
        bring_notes(&from, &to)?;
        assert!(!to.exists(), "there was nothing to copy");

        let installed = Connection::open(&from)?;
        notes::initialize(&installed)?;
        notes::save(&installed, None, "whole")?;
        drop(installed);
        bring_notes(&from, &to)?;
        assert_eq!(contents(&Connection::open(&to)?)?, ["whole"]);
        assert!(!folder.join("store.part").exists());
        fs::remove_dir_all(&folder)?;
        Ok(())
    }

    #[test]
    fn a_model_comes_over_only_when_it_is_whole() -> TestResult {
        let folder = empty_folder("model");
        let (from, to) = (folder.join("installed"), folder.join("store"));
        fs::create_dir_all(&from)?;
        let model = &model_files::MEANING;
        let names: Vec<&str> = model.names().collect();
        for name in &names[1..] {
            fs::write(from.join(name), name)?;
        }
        bring_model(model, &from, &to)?;
        assert!(!to.exists());

        fs::write(from.join(names[0]), names[0])?;
        bring_model(model, &from, &to)?;
        assert!(model.ready(&to));
        fs::remove_dir_all(&from)?;
        for name in names {
            assert_eq!(fs::read_to_string(to.join(name))?, name);
        }
        fs::remove_dir_all(&folder)?;
        Ok(())
    }
}
