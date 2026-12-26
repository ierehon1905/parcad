//! Finding a newer release and installing it. The window asks quietly every few
//! hours and offers what it finds in a strip; on macOS the app menu asks too,
//! and is answered in the system's own alerts.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use tauri::window::{ProgressBarState, ProgressBarStatus};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};
use tauri_plugin_updater::{Update, UpdaterExt};

const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
/// Bounds a download that stalls, which would otherwise hold the strip and the menu for good.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);

const RELEASES: &str = "https://github.com/ierehon1905/parcad/releases";

/// The event a download reports itself by: a `Download`, or null once it stopped.
const DOWNLOAD_EVENT: &str = "update-download";

#[derive(Default)]
pub struct Updates {
    /// The release the window was last offered, so installing downloads that one
    /// and not whatever the endpoint says a minute later.
    offered: Mutex<Option<Update>>,
    downloading: AtomicBool,
}

#[derive(Clone, serde::Serialize)]
struct Download {
    version: String,
    current: String,
    /// Null until the server says how long the download is.
    percent: Option<u64>,
}

async fn newer<R: Runtime>(app: &AppHandle<R>) -> Result<Option<Update>, String> {
    if cfg!(debug_assertions) {
        return Err("This is a development build, which an update cannot replace.".into());
    }
    app.updater_builder()
        .timeout(CHECK_TIMEOUT)
        .build()
        .map_err(|e| format!("The updater is not configured: {e}"))?
        .check()
        .await
        .map_err(|e| format!("Check the network and try again.\n\n{e}"))
}

/// Download, verify and install, then relaunch: this returns only a failure. On
/// Windows the installer exits this process itself and restarts it.
async fn install<R: Runtime>(app: &AppHandle<R>, update: &Update) -> Result<(), String> {
    let updates = app.state::<Updates>();
    if updates.downloading.swap(true, Ordering::SeqCst) {
        return Err("An update is already being downloaded.".into());
    }
    report(app, update, None);
    let mut update = update.clone();
    update.timeout = Some(DOWNLOAD_TIMEOUT);
    let update = &update;
    let mut received = 0;
    let mut shown = None;
    let installed = update
        .download_and_install(
            |chunk, total| {
                received += chunk as u64;
                let percent = total
                    .filter(|total| *total > 0)
                    .map(|total| (received * 100 / total).min(100));
                if percent != shown {
                    shown = percent;
                    report(app, update, percent);
                }
            },
            || {},
        )
        .await;
    if let Err(e) = installed {
        updates.downloading.store(false, Ordering::SeqCst);
        dock_progress(app, ProgressBarStatus::None, None);
        let _ = app.emit(DOWNLOAD_EVENT, None::<Download>);
        return Err(format!("This copy of ParCAD is unchanged.\n\n{e}"));
    }
    app.restart()
}

fn report<R: Runtime>(app: &AppHandle<R>, update: &Update, percent: Option<u64>) {
    let status = if percent.is_some() {
        ProgressBarStatus::Normal
    } else {
        ProgressBarStatus::Indeterminate
    };
    dock_progress(app, status, percent);
    let download = Download {
        version: update.version.clone(),
        current: update.current_version.clone(),
        percent,
    };
    let _ = app.emit(DOWNLOAD_EVENT, Some(download));
}

fn dock_progress<R: Runtime>(app: &AppHandle<R>, status: ProgressBarStatus, progress: Option<u64>) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_progress_bar(ProgressBarState {
            status: Some(status),
            progress,
        });
    }
}

/// The window's own check. `null` when there is nothing newer, and always in a debug build.
#[tauri::command]
pub async fn check_for_update<R: Runtime>(
    app: AppHandle<R>,
    updates: State<'_, Updates>,
) -> Result<Option<serde_json::Value>, String> {
    if cfg!(debug_assertions) {
        return Ok(None);
    }
    let update = newer(&app).await?;
    let reply = update.as_ref().map(|u| {
        serde_json::json!({ "version": u.version, "current": u.current_version, "notes": u.body })
    });
    *updates.offered.lock().unwrap() = update;
    Ok(reply)
}

#[tauri::command]
pub async fn install_update<R: Runtime>(
    app: AppHandle<R>,
    updates: State<'_, Updates>,
) -> Result<(), String> {
    let update = updates.offered.lock().unwrap().clone().ok_or_else(|| {
        format!(
            "there is no update to install: check for one first, and if this repeats, \
             download the latest release from {RELEASES}"
        )
    })?;
    install(&app, &update).await.map_err(|why| {
        let version = &update.version;
        format!("The update to {version} did not install. Download it by hand from {RELEASES}/tag/v{version}\n{why}")
    })
}

#[cfg(target_os = "macos")]
pub use from_the_menu::{menu, on_menu_event};

#[cfg(target_os = "macos")]
mod from_the_menu {
    use std::cell::Cell;
    use std::ptr::NonNull;

    use super::*;
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
    use objc2_app_kit::{
        NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSModalResponse, NSWindow,
        NSWindowDidDeminiaturizeNotification,
    };
    use objc2_foundation::{MainThreadMarker, NSNotification, NSNotificationCenter, NSString};
    use tauri::menu::{Menu, MenuEvent, MenuItem};
    use tokio::sync::oneshot;

    const CHECK_ITEM: &str = "check-for-updates";
    const BELOW_ABOUT: usize = 1;
    const LATER: &str = "Later";
    /// A sheet begun while its window is still leaving the Dock crashed AppKit (its panel released
    /// twice), so a minimised window is waited for until AppKit says it is out, or this long.
    const OUT_OF_THE_DOCK_AT_MOST: Duration = Duration::from_secs(5);

    thread_local! {
        static DEMINIATURIZED: Cell<Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>> =
            const { Cell::new(None) };
    }

    /// Kept to dim it while a check it started is still being answered.
    struct CheckItem<R: Runtime>(MenuItem<R>);

    /// Tauri's own macOS menu, with "Check for Updates…" under "About ParCAD".
    pub fn menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
        let menu = Menu::default(app)?;
        if let Some(app_menu) = menu.items()?.first().and_then(|item| item.as_submenu()) {
            let check =
                MenuItem::with_id(app, CHECK_ITEM, "Check for Updates…", true, None::<&str>)?;
            app_menu.insert(&check, BELOW_ABOUT)?;
            app.manage(CheckItem(check));
        }
        Ok(menu)
    }

    pub fn on_menu_event<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
        if event.id() != CHECK_ITEM {
            return;
        }
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let item = app.state::<CheckItem<R>>();
            let _ = item.0.set_enabled(false);
            check_and_answer(&app).await;
            let _ = item.0.set_enabled(true);
        });
    }

    async fn check_and_answer<R: Runtime>(app: &AppHandle<R>) {
        if app.state::<Updates>().downloading.load(Ordering::SeqCst) {
            let text = "ParCAD restarts when it is in.".into();
            alert(
                app,
                Alert {
                    title: "An update is already downloading",
                    text,
                    buttons: &["OK"],
                },
            )
            .await;
            return;
        }
        let update = match newer(app).await {
            Err(why) => {
                offer_by_hand(
                    app,
                    "Could not check for updates",
                    why,
                    format!("{RELEASES}/latest"),
                )
                .await;
                return;
            }
            Ok(None) => {
                let text = format!(
                    "ParCAD {} is the latest version.",
                    app.package_info().version
                );
                alert(
                    app,
                    Alert {
                        title: "You’re up to date",
                        text,
                        buttons: &["OK"],
                    },
                )
                .await;
                return;
            }
            Ok(Some(update)) => update,
        };
        let text = format!(
            "ParCAD {} is out, and you have {}. Updating restarts ParCAD, which interrupts any agent working in it.",
            update.version, update.current_version
        );
        let offer = Alert {
            title: "A new version of ParCAD is available",
            text,
            buttons: &["Update and Restart", LATER],
        };
        if !alert(app, offer).await {
            return;
        }
        if let Err(why) = install(app, &update).await {
            let page = format!("{RELEASES}/tag/v{}", update.version);
            offer_by_hand(app, "The update was not installed", why, page).await;
        }
    }

    async fn offer_by_hand<R: Runtime>(
        app: &AppHandle<R>,
        title: &'static str,
        text: String,
        page: String,
    ) {
        let understood = alert(
            app,
            Alert {
                title,
                text,
                buttons: &["OK", "Open Download Page"],
            },
        )
        .await;
        if !understood {
            let _ = std::process::Command::new("open").arg(page).status();
        }
    }

    struct Alert {
        title: &'static str,
        text: String,
        /// The first is the default.
        buttons: &'static [&'static str],
    }

    /// Show the system's alert on the main window and wait for it; true when the
    /// first button was pressed. A sheet, because a free-standing modal alert can
    /// open on a desktop the user has just left and block the app from there.
    async fn alert<R: Runtime>(app: &AppHandle<R>, alert: Alert) -> bool {
        let Some(window) = app.get_webview_window("main") else {
            return false;
        };
        if window.is_minimized().unwrap_or(false) {
            bring_out_of_the_dock(&window).await;
        }
        let (answer, answered) = oneshot::channel();
        let shown = window.clone().run_on_main_thread(move || {
            if let (Some(main_thread), Ok(parent)) = (MainThreadMarker::new(), window.ns_window()) {
                // SAFETY: on the main thread, and `window` keeps its NSWindow alive through this call.
                let parent = unsafe { &*parent.cast::<NSWindow>() };
                show_sheet(main_thread, parent, &alert, answer);
            }
        });
        shown.is_ok() && answered.await.unwrap_or(false)
    }

    async fn bring_out_of_the_dock<R: Runtime>(window: &tauri::WebviewWindow<R>) {
        let (out, came_out) = oneshot::channel();
        let restored = window.clone();
        let asked = window.run_on_main_thread(move || {
            let Ok(ns_window) = restored.ns_window() else {
                return;
            };
            let out = Cell::new(Some(out));
            let on_out = RcBlock::new(move |_: NonNull<NSNotification>| {
                if let Some(out) = out.take() {
                    let _ = out.send(());
                }
                if let Some(observer) = DEMINIATURIZED.with(Cell::take) {
                    // SAFETY: the observer this centre returned for this notification.
                    unsafe { NSNotificationCenter::defaultCenter().removeObserver(observer.as_ref()) };
                }
            });
            // SAFETY: the window outlives the observer, which removes itself on the first notification.
            let observer = unsafe {
                NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                    Some(NSWindowDidDeminiaturizeNotification),
                    Some(&*ns_window.cast::<AnyObject>()),
                    None,
                    &on_out,
                )
            };
            DEMINIATURIZED.with(|kept| kept.set(Some(observer)));
            let _ = restored.unminimize();
        });
        if asked.is_ok() {
            let _ = tokio::time::timeout(OUT_OF_THE_DOCK_AT_MOST, came_out).await;
        }
    }

    fn show_sheet(
        main_thread: MainThreadMarker,
        parent: &NSWindow,
        alert: &Alert,
        answer: oneshot::Sender<bool>,
    ) {
        let panel = NSAlert::new(main_thread);
        panel.setAlertStyle(NSAlertStyle::Informational);
        panel.setMessageText(&NSString::from_str(alert.title));
        panel.setInformativeText(&NSString::from_str(&alert.text));
        for label in alert.buttons {
            let button = panel.addButtonWithTitle(&NSString::from_str(label));
            if *label == LATER {
                button.setKeyEquivalent(&NSString::from_str("\u{1b}"));
            }
        }
        let answer = Cell::new(Some(answer));
        let on_answer = RcBlock::new(move |pressed: NSModalResponse| {
            if let Some(answer) = answer.take() {
                let _ = answer.send(pressed == NSAlertFirstButtonReturn);
            }
        });
        panel.beginSheetModalForWindow_completionHandler(parent, Some(&on_answer));
    }
}
