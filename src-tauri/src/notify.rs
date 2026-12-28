//! Shows Windows notifications.
//!
//! A click on one starts the app with an address, which the running app then receives like any
//! second launch. That also works for notifications that outlive the app.

use crate::reminders::Due;
use crate::store;
use tauri::AppHandle;

/// The kinds of address that open the directly installed app, which was called Project Thread at
/// first, and the one from the Store. Both can be on the same computer.
const INSTALLED: &str = "project-thread";
const STORE: &str = "notecluster";
pub const SCHEMES: [&str; 2] = [INSTALLED, STORE];

/// The kind of address that opens this app.
fn scheme() -> &'static str {
    if store::packaged() { STORE } else { INSTALLED }
}

/// The notification, as Windows takes it. It stays on the screen until it is dealt with.
#[cfg_attr(not(windows), allow(dead_code))]
fn describe(reminder: &Due) -> String {
    let Due { id, note, title, text } = reminder;
    let scheme = scheme();
    let (title, text) = (escape(title), escape(text));
    let button = |name: &str, delay: &str| {
        format!(
            r#"<action content="{name}" activationType="protocol" arguments="{scheme}:snooze/{id}/{delay}"/>"#
        )
    };
    format!(
        r#"<toast scenario="reminder" activationType="protocol" launch="{scheme}:open/{note}"><visual><binding template="ToastGeneric"><text>{title}</text><text>{text}</text></binding></visual><actions>{}{}{}</actions></toast>"#,
        button("Snooze 10 min", "10"),
        button("1 hour", "60"),
        button("Tomorrow", "tomorrow"),
    )
}

fn escape(text: &str) -> String {
    text.chars()
        // XML has no place for control characters.
        .filter(|character| !character.is_control())
        .take(300)
        .map(|character| match character {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            other => other.to_string(),
        })
        .collect()
}

#[cfg(windows)]
mod system {
    use super::*;
    use std::error::Error;
    use std::fs;
    use tauri::Manager;
    use windows::core::HSTRING;
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
    use windows_registry::CURRENT_USER;

    /// Tells Windows the app's name and icon, and that it opens its own addresses. For the app from
    /// the Store, its package does.
    pub fn set_up(app: &AppHandle) -> Result<(), Box<dyn Error>> {
        if store::packaged() {
            return Ok(());
        }
        let icon = app.path().app_data_dir()?.join("notification.png");
        fs::write(&icon, include_bytes!("../icons/notification.png"))?;
        let key = CURRENT_USER.create(format!(r"Software\Classes\AppUserModelId\{}", store::INSTALLED))?;
        key.set_string("DisplayName", "Notecluster")?;
        key.set_string("IconUri", icon.to_string_lossy())?;

        let key = CURRENT_USER.create(format!(r"Software\Classes\{INSTALLED}"))?;
        key.set_string("", "URL:Notecluster")?;
        key.set_string("URL Protocol", "")?;
        let program = std::env::current_exe()?;
        key.create(r"shell\open\command")?
            .set_string("", format!(r#""{}" "%1""#, program.display()))?;
        Ok(())
    }

    pub fn show(reminder: &Due) -> windows::core::Result<()> {
        let document = XmlDocument::new()?;
        document.LoadXml(&HSTRING::from(describe(reminder)))?;
        let toast = ToastNotification::CreateToastNotification(&document)?;
        // A newer one takes the place of the same reminder from before.
        toast.SetTag(&HSTRING::from(reminder.id.to_string()))?;
        let notifier = if store::packaged() {
            ToastNotificationManager::CreateToastNotifier()?
        } else {
            // The installer gives this name to the Start menu shortcut.
            ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(store::INSTALLED))?
        };
        notifier.Show(&toast)
    }
}

#[cfg(windows)]
pub fn set_up(app: &AppHandle) -> Result<(), String> {
    system::set_up(app).map_err(|error| error.to_string())
}

#[cfg(windows)]
pub fn show(reminder: &Due) -> Result<(), String> {
    system::show(reminder).map_err(|error| error.to_string())
}

/// Elsewhere the app is only run to work on it.
#[cfg(not(windows))]
pub fn set_up(_: &AppHandle) -> Result<(), String> {
    Ok(())
}

#[cfg(not(windows))]
pub fn show(reminder: &Due) -> Result<(), String> {
    println!("Reminder: {reminder:?}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_can_hold_any_character() {
        let reminder = Due { id: 1, note: 2, title: "A & B <\"c\">\u{7}".into(), text: "ş".into() };
        let described = describe(&reminder);
        assert!(described.contains("<text>A &amp; B &lt;&quot;c&quot;&gt;</text><text>ş</text>"));
        assert!(described.contains(r#"launch="project-thread:open/2""#));
        assert!(described.contains(r#"arguments="project-thread:snooze/1/10""#));
    }
}
