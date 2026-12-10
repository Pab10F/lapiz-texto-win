mod injector;
mod recognize;
mod state;
mod text_utils;

use injector::RemoteKey;
use recognize::RecognizeResponse;
use state::AppState;
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WindowEvent};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use text_utils::StrokePoint;

#[tauri::command]
fn load_app_state() -> AppState {
    state::load_state()
}

#[tauri::command]
fn save_app_state(app_state: AppState) -> Result<(), String> {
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

#[tauri::command]
async fn inject_text(
    app: AppHandle,
    text: String,
    send_enter: bool,
    reopen_after: bool,
) -> Result<(), String> {
    let _ = injector::copy_to_clipboard(&text);

    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }

    // Give Windows time to restore focus to the previously active window.
    tokio::time::sleep(Duration::from_millis(110)).await;

    let inject_res = tokio::task::spawn_blocking(move || {
        injector::send_unicode_text(&text)?;
        if send_enter {
            std::thread::sleep(Duration::from_millis(35));
            injector::send_remote_key(RemoteKey::Enter)?;
        }
        Ok::<(), String>(())
    })
    .await
    .map_err(|e| format!("Error de hilo de inyección: {e}"))?;

    if reopen_after {
        tokio::time::sleep(Duration::from_millis(90)).await;
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.show();
            let _ = win.set_focus();
        }
    }

    inject_res
}

#[tauri::command]
async fn inject_remote_key(
    app: AppHandle,
    key: RemoteKey,
    reopen_after: bool,
) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }

    tokio::time::sleep(Duration::from_millis(110)).await;

    let res = tokio::task::spawn_blocking(move || injector::send_remote_key(key))
        .await
        .map_err(|e| format!("Error enviando tecla: {e}"))?;

    if reopen_after {
        tokio::time::sleep(Duration::from_millis(90)).await;
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.show();
            let _ = win.set_focus();
        }
    }

    res
}

#[tauri::command]
fn hide_window(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }
}

fn toggle_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        if win.is_visible().unwrap_or(false) {
            let _ = win.hide();
        } else {
            let _ = win.show();
            let _ = win.unminimize();
            let _ = win.set_focus();
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let toggle_shortcut = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyW);

    tauri::Builder::default()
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
            let handle = app.handle();
            let _ = handle.global_shortcut().register(toggle_shortcut);

            let show_item = MenuItem::with_id(app, "toggle", "Mostrar / Ocultar (Ctrl+Alt+W)", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Salir completamente", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("Lápiz a Texto (Ctrl+Alt+W)")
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
            load_app_state,
            save_app_state,
            recognize_handwriting,
            normalize_case,
            check_swipe_delete,
            copy_text,
            inject_text,
            inject_remote_key,
            hide_window,
        ])
        .run(tauri::generate_context!())
        .expect("error al iniciar Lápiz a Texto");
}
