mod injector;
mod recognize;
mod state;
mod stylus_watcher;
mod text_utils;
mod win_overlay;

use injector::RemoteKey;
use recognize::RecognizeResponse;
use state::AppState;
use std::sync::Arc;
use std::time::Duration;
use stylus_watcher::WatcherConfig;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, State, WindowEvent};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use text_utils::StrokePoint;

#[tauri::command]
fn get_app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[tauri::command]
fn load_app_state() -> AppState {
    state::load_state()
}

#[tauri::command]
fn save_app_state(
    app: AppHandle,
    app_state: AppState,
    watcher: State<'_, Arc<WatcherConfig>>,
) -> Result<(), String> {
    watcher.update(
        app_state.auto_show_stylus,
        app_state.auto_hide_outside,
        app_state.dock_mode.clone(),
    );
    #[cfg(windows)]
    if let Some(win) = app.get_webview_window("main") {
        if let Ok(raw) = win.hwnd() {
            win_overlay::set_exclude_from_capture(
                win_overlay::hwnd_from_raw(raw.0 as isize),
                app_state.hide_from_capture,
            );
        }
    }
    state::save_state(app_state)
}

#[tauri::command]
async fn recognize_handwriting(
    strokes: Vec<Vec<StrokePoint>>,
    width: u32,
    height: u32,
    lang: String,
) -> RecognizeResponse {
    recognize::recognize_strokes(strokes, width, height, lang).await
}

#[tauri::command]
fn normalize_case(chunk: String, existing_before: String) -> String {
    text_utils::normalize_sentence_case(&chunk, &existing_before)
}

#[tauri::command]
fn check_swipe_delete(stroke: Vec<StrokePoint>) -> bool {
    text_utils::is_swipe_left_delete_gesture(&stroke)
}

#[tauri::command]
fn copy_text(text: String) -> Result<(), String> {
    injector::copy_to_clipboard(&text)
}

/// Injects text directly into the active external window, restoring focus if WebView2 stole it.
#[tauri::command]
async fn inject_text(
    app: AppHandle,
    text: String,
    send_enter: bool,
    hide_after: bool,
) -> Result<(), String> {
    let _ = injector::copy_to_clipboard(&text);

    #[cfg(windows)]
    let lapiz_raw: Option<isize> = app
        .get_webview_window("main")
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as isize);

    let (inject_res, did_hide) = tokio::task::spawn_blocking(move || {
        #[cfg(windows)]
        let hid = lapiz_raw
            .map(|r| win_overlay::ensure_target_focused(win_overlay::hwnd_from_raw(r)))
            .unwrap_or(false);
        #[cfg(not(windows))]
        let hid = false;

        let res = injector::send_unicode_text(&text).and_then(|_| {
            if send_enter {
                std::thread::sleep(Duration::from_millis(30));
                injector::send_remote_key(RemoteKey::Enter)?;
            }
            Ok(())
        });
        (res, hid)
    })
    .await
    .map_err(|e| format!("Error de hilo de inyección: {e}"))?;

    if hide_after {
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.hide();
        }
    } else if did_hide {
        tokio::time::sleep(Duration::from_millis(70)).await;
        show_main_no_activate(&app);
    }

    inject_res
}

/// Atomically deletes `delete_chars` characters via Backspace and injects `replacement`
/// into the active external window (used for 1-tap live correction and swipe-left delete).
#[tauri::command]
async fn replace_live_text(
    app: AppHandle,
    delete_chars: usize,
    replacement: String,
) -> Result<(), String> {
    if !replacement.is_empty() {
        let _ = injector::copy_to_clipboard(&replacement);
    }

    #[cfg(windows)]
    let lapiz_raw: Option<isize> = app
        .get_webview_window("main")
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as isize);

    let (res, did_hide) = tokio::task::spawn_blocking(move || {
        #[cfg(windows)]
        let hid = lapiz_raw
            .map(|r| win_overlay::ensure_target_focused(win_overlay::hwnd_from_raw(r)))
            .unwrap_or(false);
        #[cfg(not(windows))]
        let hid = false;

        (injector::send_backspaces_and_text(delete_chars, &replacement), hid)
    })
    .await
    .map_err(|e| format!("Error reemplazando texto en vivo: {e}"))?;

    if did_hide {
        tokio::time::sleep(Duration::from_millis(70)).await;
        show_main_no_activate(&app);
    }

    res
}

/// Sends a remote key directly to the active external window, restoring focus if WebView2 stole it.
#[tauri::command]
async fn inject_remote_key(
    app: AppHandle,
    key: RemoteKey,
    hide_after: bool,
) -> Result<(), String> {
    #[cfg(windows)]
    let lapiz_raw: Option<isize> = app
        .get_webview_window("main")
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as isize);

    let (res, did_hide) = tokio::task::spawn_blocking(move || {
        #[cfg(windows)]
        let hid = lapiz_raw
            .map(|r| win_overlay::ensure_target_focused(win_overlay::hwnd_from_raw(r)))
            .unwrap_or(false);
        #[cfg(not(windows))]
        let hid = false;

        (injector::send_remote_key(key), hid)
    })
    .await
    .map_err(|e| format!("Error enviando tecla: {e}"))?;

    if hide_after {
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.hide();
        }
    } else if did_hide {
        tokio::time::sleep(Duration::from_millis(70)).await;
        show_main_no_activate(&app);
    }

    res
}

#[tauri::command]
fn hide_window(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        #[cfg(windows)]
        if let Ok(raw) = win.hwnd() {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(
                    win_overlay::hwnd_from_raw(raw.0 as isize),
                    windows::Win32::UI::WindowsAndMessaging::SW_HIDE,
                );
            }
        }
        let _ = win.hide();
    }
}

#[tauri::command]
fn set_minimized_flag(minimized: bool, watcher: State<'_, Arc<WatcherConfig>>) {
    watcher.set_minimized(minimized);
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
fn get_window_pos(app: AppHandle) -> Option<(i32, i32)> {
    #[cfg(windows)]
    if let Some(win) = app.get_webview_window("main") {
        if let Ok(raw) = win.hwnd() {
            return win_overlay::get_window_pos(win_overlay::hwnd_from_raw(raw.0 as isize));
        }
    }
    None
}

#[tauri::command]
fn set_window_pos(app: AppHandle, x: i32, y: i32) {
    #[cfg(windows)]
    if let Some(win) = app.get_webview_window("main") {
        if let Ok(raw) = win.hwnd() {
            win_overlay::set_window_pos_no_activate(
                win_overlay::hwnd_from_raw(raw.0 as isize),
                x,
                y,
            );
        }
    }
}

#[tauri::command]
fn restore_window_pos(app: AppHandle, x: i32, y: i32) {
    #[cfg(windows)]
    if let Some(win) = app.get_webview_window("main") {
        if let Ok(raw) = win.hwnd() {
            win_overlay::restore_window_pos_clamped(
                win_overlay::hwnd_from_raw(raw.0 as isize),
                x,
                y,
            );
        }
    }
}

#[tauri::command]
fn get_window_size(app: AppHandle) -> Option<(i32, i32)> {
    #[cfg(windows)]
    if let Some(win) = app.get_webview_window("main") {
        if let Ok(raw) = win.hwnd() {
            return win_overlay::get_window_size(win_overlay::hwnd_from_raw(raw.0 as isize));
        }
    }
    None
}

#[tauri::command]
fn set_window_size(app: AppHandle, w: i32, h: i32) {
    #[cfg(windows)]
    if let Some(win) = app.get_webview_window("main") {
        if let Ok(raw) = win.hwnd() {
            win_overlay::set_window_size_no_activate(
                win_overlay::hwnd_from_raw(raw.0 as isize),
                w,
                h,
            );
        }
    }
}

fn show_main_no_activate(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        #[cfg(windows)]
        if let Ok(raw) = win.hwnd() {
            win_overlay::show_without_focus(win_overlay::hwnd_from_raw(raw.0 as isize));
            return;
        }
        let _ = win.show();
    }
}

fn toggle_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        if win.is_visible().unwrap_or(false) {
            let _ = win.hide();
        } else {
            show_main_no_activate(app);
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let toggle_shortcut = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyW);
    let initial_state = state::load_state();
    let initial_hide_capture = initial_state.hide_from_capture;
    let watcher_cfg = Arc::new(WatcherConfig::new(
        initial_state.auto_show_stylus,
        initial_state.auto_hide_outside,
        initial_state.dock_mode.clone(),
    ));
    let watcher_for_setup = Arc::clone(&watcher_cfg);

    tauri::Builder::default()
        .manage(watcher_cfg)
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, shortcut, event| {
                    if shortcut == &toggle_shortcut && event.state() == ShortcutState::Pressed {
                        toggle_main_window(app);
                    }
                })
                .build(),
        )
        .setup(move |app| {
            let handle = app.handle().clone();
            let _ = handle.global_shortcut().register(toggle_shortcut);

            #[cfg(windows)]
            if let Some(win) = app.get_webview_window("main") {
                if let Ok(raw) = win.hwnd() {
                    let hwnd = win_overlay::hwnd_from_raw(raw.0 as isize);
                    win_overlay::apply_overlay_chrome(hwnd);
                    win_overlay::set_exclude_from_capture(hwnd, initial_hide_capture);
                }
            }

            stylus_watcher::start_stylus_watcher(handle.clone(), watcher_for_setup);

            let show_item =
                MenuItem::with_id(app, "toggle", "Mostrar / Ocultar (Ctrl+Alt+W)", true, None::<&str>)?;
            let quit_item =
                MenuItem::with_id(app, "quit", "Salir completamente", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip(concat!("Lápiz a Texto v", env!("CARGO_PKG_VERSION"), " (Ctrl+Alt+W)"))
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "toggle" => toggle_main_window(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        toggle_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            tray_builder.build(app)?;

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_app_version,
            load_app_state,
            save_app_state,
            recognize_handwriting,
            normalize_case,
            check_swipe_delete,
            copy_text,
            inject_text,
            replace_live_text,
            inject_remote_key,
            hide_window,
            set_minimized_flag,
            quit_app,
            get_window_pos,
            set_window_pos,
            restore_window_pos,
            get_window_size,
            set_window_size,
        ])
        .run(tauri::generate_context!())
        .expect("error al iniciar Lápiz a Texto");
}
