//! Tray icon, menu and the popup with details.

use std::{
    cell::Cell,
    fs,
    path::PathBuf,
    sync::{
        mpsc::{channel, Sender},
        Mutex,
    },
    thread,
    time::{Duration, Instant},
};

use chrono::Utc;
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, Rect, WebviewWindow, WindowEvent,
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_opener::OpenerExt;

use crate::{
    claude,
    icon::{ring, Tone},
    poller::{self, State},
};

const TRAY: &str = "main";
const POPUP: &str = "popup";
const POPUP_WIDTH: f64 = 320.0;
const POPUP_HEIGHTS: (f64, f64) = (160.0, 640.0);
const USAGE_PAGE: &str = "https://claude.ai/settings/usage";
/// The breakdown reads the whole local session history, so ask less often.
const SESSIONS_INTERVAL: Duration = Duration::from_secs(10 * 60);

struct Shared {
    state: Mutex<State>,
    wake: Mutex<Sender<()>>,
    /// An empty folder of our own, so no project settings apply.
    workdir: PathBuf,
    /// Clicking the icon first takes focus from the popup, which hides it.
    /// Without this mark the same click would open the popup again.
    hidden_at: Mutex<Option<Instant>>,
}

#[tauri::command]
fn get_state(shared: tauri::State<Shared>) -> State {
    shared.state.lock().unwrap().clone()
}

#[tauri::command]
fn refresh(shared: tauri::State<Shared>) {
    let _ = shared.wake.lock().unwrap().send(());
}

#[tauri::command]
fn open_usage_page(app: AppHandle) {
    let _ = app.opener().open_url(USAGE_PAGE, None::<&str>);
}

#[tauri::command]
fn fit_popup(popup: WebviewWindow, height: f64) {
    let height = height.clamp(POPUP_HEIGHTS.0, POPUP_HEIGHTS.1);
    let _ = popup.set_size(LogicalSize::new(POPUP_WIDTH, height));
}

#[tauri::command]
async fn sign_in(app: AppHandle) -> bool {
    let workdir = app.state::<Shared>().workdir.clone();
    let signed_in = tauri::async_runtime::spawn_blocking(move || claude::sign_in(&workdir))
        .await
        .unwrap_or(false);
    refresh(app.state());
    signed_in
}

fn publish(app: &AppHandle, state: &State) {
    let now = Utc::now();
    let title = state.title(now);
    let (percent, tone) = state
        .snapshot
        .as_ref()
        .and_then(|s| s.fullest(now))
        .map_or((0.0, Tone::Normal), |limit| {
            (limit.percent, Tone::from_severity(&limit.severity))
        });

    if let Some(tray) = app.tray_by_id(TRAY) {
        let icon = Some(ring(percent, tone));
        let _ = if tone.is_template() {
            tray.set_icon_templated(icon)
        } else {
            tray.set_icon(icon)
        };
        // Windows shows no text next to the icon, so there it is only in the tooltip.
        let _ = tray.set_title(Some(&title));
        let _ = tray.set_tooltip(Some(format!("Claude: {title}")));
    }
    let _ = app.emit("state", state);
}

fn place_near(popup: &WebviewWindow, icon: Rect) -> tauri::Result<()> {
    let scale = popup.scale_factor()?;
    let origin = icon.position.to_physical::<f64>(scale);
    let icon_size = icon.size.to_physical::<f64>(scale);
    let size = popup.outer_size()?;
    let (width, height) = (f64::from(size.width), f64::from(size.height));
    let gap = 6.0 * scale;

    let mut x = origin.x + (icon_size.width - width) / 2.0;
    let mut y = origin.y + icon_size.height + gap;
    if let Some(monitor) = popup.monitor_from_point(origin.x, origin.y)? {
        let left = f64::from(monitor.position().x);
        let bottom = f64::from(monitor.position().y) + f64::from(monitor.size().height);
        let right = left + f64::from(monitor.size().width);
        x = x.min(right - width - gap).max(left + gap);
        if y + height > bottom {
            y = origin.y - height - gap;
        }
    }
    popup.set_position(PhysicalPosition::new(x, y))
}

fn toggle_popup(app: &AppHandle, icon: Rect) {
    let Some(popup) = app.get_webview_window(POPUP) else {
        return;
    };
    let just_hidden = app
        .state::<Shared>()
        .hidden_at
        .lock()
        .unwrap()
        .is_some_and(|t| t.elapsed() < Duration::from_millis(300));
    if popup.is_visible().unwrap_or(false) {
        let _ = popup.hide();
    } else if !just_hidden {
        let _ = place_near(&popup, icon);
        let _ = popup.show();
        let _ = popup.set_focus();
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let autostart_on = app.autolaunch().is_enabled().unwrap_or(false);
    let refresh_item = MenuItem::with_id(app, "refresh", "Refresh now", true, None::<&str>)?;
    let autostart_item = CheckMenuItem::with_id(
        app,
        "autostart",
        "Launch at login",
        true,
        autostart_on,
        None::<&str>,
    )?;
    let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(
        app,
        &[&refresh_item, &autostart_item, &separator, &quit_item],
    )?;

    TrayIconBuilder::with_id(TRAY)
        .icon_templated(ring(0.0, Tone::Normal))
        .title("…")
        .tooltip("Claude: …")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "refresh" => refresh(app.state()),
            "autostart" => {
                let manager = app.autolaunch();
                let _ = if manager.is_enabled().unwrap_or(false) {
                    manager.disable()
                } else {
                    manager.enable()
                };
                let _ = autostart_item.set_checked(manager.is_enabled().unwrap_or(false));
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } = event
            {
                toggle_popup(tray.app_handle(), rect);
            }
        })
        .build(app)?;
    Ok(())
}

pub fn run() {
    let (wake, wake_receiver) = channel();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|_, _, _| {}))
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            get_state,
            refresh,
            sign_in,
            open_usage_page,
            fit_popup
        ])
        .on_window_event(|window, event| match event {
            WindowEvent::Focused(false) => {
                if let Some(shared) = window.try_state::<Shared>() {
                    *shared.hidden_at.lock().unwrap() = Some(Instant::now());
                }
                let _ = window.hide();
            }
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _ = window.hide();
            }
            _ => {}
        })
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let workdir = app.path().app_local_data_dir()?.join("workdir");
            fs::create_dir_all(&workdir)?;
            app.manage(Shared {
                state: Mutex::default(),
                wake: Mutex::new(wake),
                workdir,
                hidden_at: Mutex::default(),
            });

            let handle = app.handle().clone();
            build_tray(&handle)?;

            thread::spawn(move || {
                let shared = handle.state::<Shared>();
                let sessions_at = Cell::new(None::<Instant>);
                poller::run(
                    &shared.state,
                    wake_receiver,
                    || claude::fetch(&shared.workdir),
                    |state| {
                        publish(&handle, state);
                        let due = sessions_at
                            .get()
                            .map_or(true, |t| t.elapsed() >= SESSIONS_INTERVAL);
                        if state.error.is_none() && due {
                            let sessions = claude::heaviest_sessions(&shared.workdir);
                            sessions_at.set(Some(Instant::now()));
                            let state = {
                                let mut state = shared.state.lock().unwrap();
                                state.sessions = sessions;
                                state.clone()
                            };
                            let _ = handle.emit("state", state);
                        }
                    },
                );
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("failed to start Tokens Monitor");
}
